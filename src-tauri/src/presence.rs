// Discord Rich Presence: while a game from the Library is running, Discord shows
// "Playing <game>", whether it was opened from NATIVE HUB or not (a desktop shortcut, its
// own launcher, Steam…). Talks to the Discord desktop app over its local IPC pipe
// (\\.\pipe\discord-ipc-0 on Windows); nothing goes over the network from here.
//
// A game counts as running while any process whose executable lives in the game's folder
// is alive. That covers the process we start and anything it starts in turn (many ports
// open through a small launcher that exits right away). Games opened outside NATIVE HUB are
// found by looking every few seconds for a process inside an installed game's folder.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use discord_rich_presence::activity::{Activity, ActivityType, Assets, StatusDisplayType, Timestamps};
use discord_rich_presence::{DiscordIpc, DiscordIpcClient};
use native_hub_core::i18n::tr;
use serde::Serialize;
use serde_json::json;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
use tauri::{AppHandle, Emitter};

/// Application ID of the "NATIVE HUB" app in the Discord Developer Portal (public, not a
/// secret). Discord shows that app's name and icon around the activity. An ID pasted in
/// Settings (`discord_app_id`) takes its place.
pub const BUILT_IN_APP_ID: &str = "1576635043181367366";

/// How often running games are checked.
const TICK: Duration = Duration::from_secs(5);
/// A game is over after this many checks in a row with none of its processes alive, so a
/// launcher that hands over to the real game does not end the session.
const MISSES_TO_END: u8 = 2;
/// The activity is sent again every this many checks, which also notices a restarted Discord.
const RESEND_EVERY: u32 = 12;
/// How often installed games are looked for among the running processes (games opened
/// outside NATIVE HUB).
const SCAN: Duration = Duration::from_secs(15);

/// An installed game: what Discord shows and the folder its processes run from.
#[derive(Clone)]
pub struct Game {
    pub installation: i64,
    pub title: String,
    /// Shown under the title, e.g. "Zelda64Recomp · N64".
    pub subtitle: Option<String>,
    /// IGDB cover image id (e.g. "co3pah").
    pub cover: Option<String>,
    /// Folder whose processes belong to the game.
    pub dir: PathBuf,
}

/// A game NATIVE HUB has just started.
pub struct Launch {
    pub game: Game,
    pub pid: u32,
}

/// Lists the installed games. Called from the presence thread every [`SCAN`].
pub type Lister = Box<dyn Fn() -> Vec<Game> + Send>;

enum Msg {
    Launched(Launch),
    Config { enabled: bool, app_id: String },
}

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// Connected to Discord and showing (or ready to show) a game.
    pub connected: bool,
    /// Title of the game Discord is showing now.
    pub playing: Option<String>,
    /// Why nothing is shown although it is on (Discord closed, ID rejected…).
    pub problem: Option<String>,
    /// Installations whose game is running (tracked even with the presence off).
    pub running: Vec<i64>,
}

pub struct Presence {
    tx: Mutex<Sender<Msg>>,
    status: Arc<Mutex<Status>>,
}

impl Presence {
    pub fn start(app: AppHandle, list: Lister) -> Self {
        let (tx, rx) = channel();
        let status = Arc::new(Mutex::new(Status::default()));
        let st = status.clone();
        std::thread::Builder::new()
            .name("discord-presence".into())
            .spawn(move || run(app, list, rx, st))
            .expect("discord presence thread");
        Presence { tx: Mutex::new(tx), status }
    }

    pub fn launched(&self, l: Launch) {
        let _ = self.tx.lock().expect("presence").send(Msg::Launched(l));
    }

    pub fn configure(&self, enabled: bool, app_id: String) {
        let _ = self.tx.lock().expect("presence").send(Msg::Config { enabled, app_id });
    }

    pub fn status(&self) -> Status {
        self.status.lock().expect("presence status").clone()
    }
}

struct Session {
    game: Game,
    /// The process NATIVE HUB started, or the first one found in the game's folder.
    pid: u32,
    /// Lowercased folder prefix with a trailing separator (Windows paths ignore case).
    prefix: String,
    started_ms: i64,
    misses: u8,
}

fn prefix_of(dir: &Path) -> String {
    let dir = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    let mut s = strip_verbatim(&dir.to_string_lossy()).to_lowercase();
    if !s.ends_with(std::path::MAIN_SEPARATOR) {
        s.push(std::path::MAIN_SEPARATOR);
    }
    s
}

/// A folder too broad to stand for one game (a drive root, or `/home` on Linux): watching it
/// would take any program for the game.
fn too_broad(prefix: &str) -> bool {
    let parts = prefix.split(['/', '\\']).filter(|p| !p.is_empty() && !p.ends_with(':')).count();
    parts == 0 || (prefix.starts_with('/') && parts < 2)
}


/// `canonicalize` on Windows returns `\\?\C:\...`; process paths come without it.
fn strip_verbatim(p: &str) -> &str {
    p.strip_prefix(r"\\?\").unwrap_or(p)
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// Running processes (pid, lowercased executable path without `\\?\\`), NATIVE HUB itself left out.
fn processes(sys: &mut System) -> Vec<(u32, String)> {
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet));
    let me = sysinfo::get_current_pid().ok();
    sys.processes()
        .iter()
        .filter(|(pid, _)| Some(**pid) != me)
        .filter_map(|(pid, p)| p.exe().map(|e| (pid.as_u32(), strip_verbatim(&e.to_string_lossy()).to_lowercase())))
        .collect()
}

/// Counts a miss for each game with none of its processes alive and drops the games that
/// are over.
fn check_alive(sys: &System, procs: &[(u32, String)], sessions: &mut Vec<Session>) {
    for s in sessions.iter_mut() {
        let own = sys.process(Pid::from_u32(s.pid)).is_some();
        let inside = procs.iter().any(|(_, e)| e.starts_with(&s.prefix));
        s.misses = if own || inside { 0 } else { s.misses + 1 };
    }
    sessions.retain(|s| {
        let over = s.misses >= MISSES_TO_END;
        if over {
            log::info!("game closed: installation {}", s.game.installation);
        }
        !over
    });
}

/// Starts a session for each installed game that is running without NATIVE HUB having
/// opened it.
fn discover(games: Vec<Game>, procs: &[(u32, String)], sessions: &mut Vec<Session>) {
    for game in games {
        if sessions.iter().any(|s| s.game.installation == game.installation) {
            continue;
        }
        let prefix = prefix_of(&game.dir);
        if too_broad(&prefix) {
            continue;
        }
        if let Some((pid, exe)) = procs.iter().find(|(_, e)| e.starts_with(&prefix)) {
            log::info!("game running outside NATIVE HUB: installation {} ({exe})", game.installation);
            sessions.push(Session { game, pid: *pid, prefix, started_ms: now_ms(), misses: 0 });
        }
    }
}

fn activity(s: &Session) -> Activity<'_> {
    let l = &s.game;
    let mut a = Activity::new()
        .details(l.title.as_str())
        .activity_type(ActivityType::Playing)
        // "Playing <details>" in the member list, whatever the Discord app is called.
        .status_display_type(StatusDisplayType::Details)
        .timestamps(Timestamps::new().start(s.started_ms));
    if let Some(sub) = &l.subtitle {
        a = a.state(sub.as_str());
    }
    // Discord only shows images from a URL: a cover the user set on this computer has none.
    if let Some(cover) = l.cover.as_ref().filter(|c| !native_hub_core::cover::is_custom(c)) {
        a = a.assets(Assets::new().large_image(native_hub_core::cover::url("t_cover_big", cover)).large_text(l.title.as_str()));
    }
    a
}

fn run(app: AppHandle, list: Lister, rx: Receiver<Msg>, status: Arc<Mutex<Status>>) {
    let mut sys = System::new();
    // The first look happens a few seconds after start, once the app is up.
    let mut last_scan = Instant::now() - SCAN + TICK;
    let mut sessions: Vec<Session> = Vec::new();
    let mut enabled = false;
    let mut app_id = String::new();
    let mut client: Option<DiscordIpcClient> = None;
    // (installation shown, ticks since it was sent)
    let mut shown: Option<(i64, u32)> = None;
    let mut last_running: Vec<i64> = Vec::new();
    let mut last_problem: Option<String> = None;

    loop {
        let wait = if sessions.is_empty() { SCAN.saturating_sub(last_scan.elapsed()).max(Duration::from_millis(100)) } else { TICK };
        match rx.recv_timeout(wait) {
            Ok(Msg::Launched(Launch { game, pid })) => {
                sessions.retain(|s| s.game.installation != game.installation);
                let prefix = prefix_of(&game.dir);
                sessions.push(Session { game, pid, prefix, started_ms: now_ms(), misses: 0 });
                shown = None;
            }
            Ok(Msg::Config { enabled: e, app_id: id }) => {
                if id != app_id || !e {
                    if let Some(mut c) = client.take() {
                        let _ = c.clear_activity();
                        let _ = c.close();
                    }
                    shown = None;
                }
                enabled = e;
                app_id = id;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        let scan = last_scan.elapsed() >= SCAN;
        if !sessions.is_empty() || scan {
            let procs = processes(&mut sys);
            check_alive(&sys, &procs, &mut sessions);
            if scan {
                last_scan = Instant::now();
                discover(list(), &procs, &mut sessions);
            }
        }

        let running: Vec<i64> = sessions.iter().map(|s| s.game.installation).collect();
        if running != last_running {
            let _ = app.emit("games-running", json!(running));
            last_running = running;
        }

        let mut problem = None;
        // The most recently launched game that is still running.
        let current = if enabled && !app_id.is_empty() { sessions.last() } else { None };
        match current {
            Some(s) => {
                if client.is_none() {
                    let mut c = DiscordIpcClient::new(&app_id);
                    match c.connect() {
                        Ok(()) => {
                            log::info!("connected to Discord");
                            client = Some(c);
                        }
                        Err(e) => {
                            log::debug!("discord connect: {e}");
                            problem = Some(tr("Discord no está abierto", "Discord is not open").to_owned());
                        }
                    }
                }
                if let Some(c) = client.as_mut() {
                    let due = match shown {
                        Some((id, ticks)) => id != s.game.installation || ticks >= RESEND_EVERY,
                        None => true,
                    };
                    if due {
                        match c.set_activity(activity(s)) {
                            Ok(()) => shown = Some((s.game.installation, 0)),
                            Err(e) => {
                                log::warn!("discord set activity: {e}");
                                let _ = c.close();
                                client = None;
                                shown = None;
                                problem = Some(tr("Se perdió la conexión con Discord", "Lost the connection to Discord").to_owned());
                            }
                        }
                    } else if let Some((_, t)) = shown.as_mut() {
                        *t += 1;
                    }
                }
            }
            None => {
                if let Some(mut c) = client.take() {
                    let _ = c.clear_activity();
                    let _ = c.close();
                    log::info!("Discord activity cleared");
                }
                shown = None;
            }
        }
        if problem != last_problem {
            if let Some(p) = &problem {
                log::info!("discord presence: {p}");
            }
            last_problem = problem.clone();
        }
        let mut st = status.lock().expect("presence status");
        st.connected = client.is_some();
        st.playing = shown.and_then(|(id, _)| sessions.iter().find(|s| s.game.installation == id)).map(|s| s.game.title.clone());
        st.problem = problem;
        st.running = last_running.clone();
    }
}

/// Discord application ids are snowflakes: 17 to 20 digits.
pub fn valid_app_id(id: &str) -> bool {
    (17..=20).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_ids() {
        assert!(valid_app_id("1234567890123456789"));
        assert!(!valid_app_id("12345"));
        assert!(!valid_app_id("12345678901234567a9"));
        assert!(!valid_app_id(""));
    }

    #[test]
    fn prefix_ends_with_separator_and_ignores_case() {
        let p = prefix_of(Path::new("/Some/Missing/Dir"));
        assert!(p.ends_with(std::path::MAIN_SEPARATOR));
        assert_eq!(p, p.to_lowercase());
    }

    /// Starts a copy of `sleep` in `dir`, which stands in for a game.
    #[cfg(unix)]
    fn fake_game(dir: &Path) -> std::process::Child {
        let exe = dir.join("game");
        std::fs::copy("/bin/sleep", &exe).unwrap();
        // Another test forking while the copy is still open makes exec fail with "text file
        // busy" for a moment.
        for _ in 0..50 {
            match std::process::Command::new(&exe).arg("30").spawn() {
                Ok(child) => return child,
                Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy => std::thread::sleep(Duration::from_millis(20)),
                Err(e) => panic!("{e}"),
            }
        }
        panic!("{} stayed busy", exe.display());
    }

    #[cfg(unix)]
    #[test]
    fn tracks_a_game_until_its_processes_end() {
        let dir = std::env::temp_dir().join(format!("nh-presence-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut child = fake_game(&dir);
        let game = Game { installation: 1, title: "Game".into(), subtitle: None, cover: None, dir: dir.clone() };
        let mut sessions = vec![Session { prefix: prefix_of(&dir), game, pid: child.id(), started_ms: now_ms(), misses: 0 }];
        let mut sys = System::new();
        let tick = |sys: &mut System, sessions: &mut Vec<Session>| {
            let procs = processes(sys);
            check_alive(sys, &procs, sessions);
        };
        tick(&mut sys, &mut sessions);
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].misses, 0);
        child.kill().unwrap();
        child.wait().unwrap();
        tick(&mut sys, &mut sessions);
        assert_eq!(sessions.len(), 1, "one miss is not enough to end it");
        tick(&mut sys, &mut sessions);
        assert!(sessions.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A game opened outside NATIVE HUB is found by its folder, once.
    #[cfg(unix)]
    #[test]
    fn finds_a_game_opened_elsewhere() {
        let dir = std::env::temp_dir().join(format!("nh-discover-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut child = fake_game(&dir);
        let game = Game { installation: 7, title: "Game".into(), subtitle: None, cover: None, dir: dir.clone() };
        let other = Game { installation: 8, title: "Other".into(), subtitle: None, cover: None, dir: dir.join("missing") };
        let mut sys = System::new();
        let mut sessions = Vec::new();
        // Right after spawn the child may not have switched to its own executable yet.
        let mut procs = Vec::new();
        for _ in 0..50 {
            procs = processes(&mut sys);
            discover(vec![game.clone(), other.clone()], &procs, &mut sessions);
            if !sessions.is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].game.installation, 7);
        assert_eq!(sessions[0].pid, child.id());
        discover(vec![game], &procs, &mut sessions);
        assert_eq!(sessions.len(), 1, "a game already tracked is not added twice");
        child.kill().unwrap();
        child.wait().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn broad_folders_are_not_watched() {
        assert!(too_broad(r"c:\"));
        assert!(too_broad("/home/"));
        assert!(!too_broad(r"d:\fire emblem fortune's weave\"));
        assert!(!too_broad("/home/deck/games/zelda/"));
    }

    #[test]
    fn strips_windows_verbatim_prefix() {
        assert_eq!(strip_verbatim(r"\\?\C:\Games\x"), r"C:\Games\x");
        assert_eq!(strip_verbatim(r"C:\Games\x"), r"C:\Games\x");
    }
}
