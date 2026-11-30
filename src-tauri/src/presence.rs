// Discord Rich Presence: while a game opened from NATIVE HUB is running, Discord shows
// "Playing <game>". Talks to the Discord desktop app over its local IPC pipe
// (\\.\pipe\discord-ipc-0 on Windows); nothing goes over the network from here.
//
// A game counts as running while any process whose executable lives in the game's folder
// is alive. That covers the process we start and anything it starts in turn (many ports
// open through a small launcher that exits right away).

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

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

pub struct Launch {
    pub installation: i64,
    pub title: String,
    /// Shown under the title, e.g. "Zelda64Recomp · N64".
    pub subtitle: Option<String>,
    /// IGDB cover image id (e.g. "co3pah").
    pub cover: Option<String>,
    pub pid: u32,
    /// Folder whose processes belong to the game.
    pub dir: PathBuf,
}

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
    pub fn start(app: AppHandle) -> Self {
        let (tx, rx) = channel();
        let status = Arc::new(Mutex::new(Status::default()));
        let st = status.clone();
        std::thread::Builder::new()
            .name("discord-presence".into())
            .spawn(move || run(app, rx, st))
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
    launch: Launch,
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

/// `canonicalize` on Windows returns `\\?\C:\...`; process paths come without it.
fn strip_verbatim(p: &str) -> &str {
    p.strip_prefix(r"\\?\").unwrap_or(p)
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// One look at the process list: counts a miss for each game with none of its processes
/// alive and drops the games that are over.
fn check_alive(sys: &mut System, sessions: &mut Vec<Session>) {
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet));
    let me = sysinfo::get_current_pid().ok();
    let exes: Vec<String> = sys
        .processes()
        .iter()
        .filter(|(pid, _)| Some(**pid) != me)
        .filter_map(|(_, p)| p.exe().map(|e| e.to_string_lossy().to_lowercase()))
        .collect();
    for s in sessions.iter_mut() {
        let own = sys.process(Pid::from_u32(s.launch.pid)).is_some();
        let inside = exes.iter().any(|e| strip_verbatim(e).starts_with(&s.prefix));
        s.misses = if own || inside { 0 } else { s.misses + 1 };
    }
    sessions.retain(|s| {
        let over = s.misses >= MISSES_TO_END;
        if over {
            log::info!("game closed: installation {}", s.launch.installation);
        }
        !over
    });
}

fn activity(s: &Session) -> Activity<'_> {
    let l = &s.launch;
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

fn run(app: AppHandle, rx: Receiver<Msg>, status: Arc<Mutex<Status>>) {
    let mut sys = System::new();
    let mut sessions: Vec<Session> = Vec::new();
    let mut enabled = false;
    let mut app_id = String::new();
    let mut client: Option<DiscordIpcClient> = None;
    // (installation shown, ticks since it was sent)
    let mut shown: Option<(i64, u32)> = None;
    let mut last_running: Vec<i64> = Vec::new();
    let mut last_problem: Option<String> = None;

    loop {
        let wait = if sessions.is_empty() { Duration::from_secs(3600) } else { TICK };
        match rx.recv_timeout(wait) {
            Ok(Msg::Launched(l)) => {
                sessions.retain(|s| s.launch.installation != l.installation);
                let prefix = prefix_of(&l.dir);
                sessions.push(Session { launch: l, prefix, started_ms: now_ms(), misses: 0 });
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
        if !sessions.is_empty() {
            check_alive(&mut sys, &mut sessions);
        }

        let running: Vec<i64> = sessions.iter().map(|s| s.launch.installation).collect();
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
                        Some((id, ticks)) => id != s.launch.installation || ticks >= RESEND_EVERY,
                        None => true,
                    };
                    if due {
                        match c.set_activity(activity(s)) {
                            Ok(()) => shown = Some((s.launch.installation, 0)),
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
        st.playing = shown.and_then(|(id, _)| sessions.iter().find(|s| s.launch.installation == id)).map(|s| s.launch.title.clone());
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

    /// A copy of `sleep` in its own folder stands in for a game.
    #[cfg(unix)]
    #[test]
    fn tracks_a_game_until_its_processes_end() {
        let dir = std::env::temp_dir().join(format!("nh-presence-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("game");
        std::fs::copy("/bin/sleep", &exe).unwrap();
        let mut child = std::process::Command::new(&exe).arg("30").spawn().unwrap();
        let launch = Launch { installation: 1, title: "Game".into(), subtitle: None, cover: None, pid: child.id(), dir: dir.clone() };
        let mut sessions = vec![Session { prefix: prefix_of(&dir), launch, started_ms: now_ms(), misses: 0 }];
        let mut sys = System::new();
        check_alive(&mut sys, &mut sessions);
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].misses, 0);
        child.kill().unwrap();
        child.wait().unwrap();
        check_alive(&mut sys, &mut sessions);
        assert_eq!(sessions.len(), 1, "one miss is not enough to end it");
        check_alive(&mut sys, &mut sessions);
        assert!(sessions.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn strips_windows_verbatim_prefix() {
        assert_eq!(strip_verbatim(r"\\?\C:\Games\x"), r"C:\Games\x");
        assert_eq!(strip_verbatim(r"C:\Games\x"), r"C:\Games\x");
    }
}
