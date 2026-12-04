//! «Send to Steam Deck»: the PC side (link a Deck, send a game) and the Deck side (receive
//! games from linked PCs). The protocol is in `native_hub_core::link`.
//!
//! Settings: `device_id` (this computer), `linked_decks` (PC: the Decks it can send to),
//! `linked_pcs` (Deck: the only PCs it accepts games from), `receiver` ("on" to receive).

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use native_hub_core::link::{self, Device, Linked, Manifest};
use native_hub_core::{Error, Result, install};
use rusqlite::Connection;
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::{AppState, setting};

/// A pairing code lasts this long.
const CODE_LIFETIME: Duration = Duration::from_secs(10 * 60);
/// Wrong codes before pairing closes (a new code has to be asked for).
const MAX_FAILURES: u8 = 5;

#[derive(Default)]
pub struct LinkState {
    /// The receiver threads run while this is true.
    running: Arc<AtomicBool>,
    pairing: Mutex<Option<(String, Instant)>>,
    failures: AtomicU8,
    /// Last receiver error (port in use...).
    error: Mutex<Option<String>>,
    sending: AtomicBool,
}

fn set_setting(c: &Connection, key: &str, value: &str) -> Result<()> {
    c.execute("INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value", [key, value])?;
    Ok(())
}

fn device_name() -> String {
    let name = std::env::var("COMPUTERNAME")
        .ok()
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok())
        .map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty());
    match name {
        Some(n) if n == "steamdeck" || native_hub_core::platform::is_steam_deck() => format!("Steam Deck ({n})"),
        Some(n) => n,
        None => "NATIVE HUB".into(),
    }
}

fn me(c: &Connection) -> Result<Device> {
    let id = match setting(c, "device_id") {
        Some(id) => id,
        None => {
            let id = link::random_id();
            set_setting(c, "device_id", &id)?;
            id
        }
    };
    Ok(Device { id, name: device_name() })
}

/// This computer as linked devices see it (for the save sync).
pub fn me_pub(c: &Connection) -> Result<Device> {
    me(c)
}

/// Steam Decks this PC is linked with.
pub fn linked_decks(c: &Connection) -> Vec<Linked> {
    linked_list(c, "linked_decks")
}

fn linked_list(c: &Connection, key: &str) -> Vec<Linked> {
    setting(c, key).and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default()
}

fn save_linked(c: &Connection, key: &str, list: &[Linked]) -> Result<()> {
    set_setting(c, key, &serde_json::to_string(list)?)
}

/// Linked devices for the interface: never the key.
fn public(list: &[Linked]) -> Vec<Value> {
    list.iter().map(|l| json!({"id": l.id, "name": l.name, "host": l.host, "linkedAt": l.linked_at})).collect()
}

fn upsert(list: &mut Vec<Linked>, l: Linked) {
    list.retain(|o| o.id != l.id);
    list.push(l);
}

// ---------- PC side ----------

#[tauri::command]
pub async fn deck_discover() -> Result<Vec<link::Found>> {
    tauri::async_runtime::spawn_blocking(|| link::discover(Duration::from_millis(1500))).await.map_err(|e| Error::Invalid(e.to_string()))?
}

/// Links with the Deck at `host` using the code it shows.
#[tauri::command]
pub async fn deck_pair(app: AppHandle, host: String, code: String) -> Result<Value> {
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<AppState>();
        let host = host.trim().to_owned();
        let code: String = code.chars().filter(char::is_ascii_digit).collect();
        if code.len() != 6 {
            return Err(Error::Invalid(native_hub_core::i18n::tr("el código tiene 6 cifras", "the code has 6 digits").into()));
        }
        let mine = s.with(me)?;
        let stream = link::connect(&host, link::PORT)?;
        let deck = link::pair_client(stream, &code, &mine, &host)?;
        log::info!("linked with {} ({host})", deck.name);
        let out = json!({"id": deck.id, "name": deck.name, "host": deck.host});
        s.with(|c| {
            let mut list = linked_list(c, "linked_decks");
            upsert(&mut list, deck);
            save_linked(c, "linked_decks", &list)
        })?;
        Ok(out)
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))?
}

#[tauri::command]
pub fn decks_list(s: State<AppState>) -> Result<Vec<Value>> {
    s.with(|c| Ok(public(&linked_list(c, "linked_decks"))))
}

#[tauri::command]
pub fn deck_forget(s: State<AppState>, id: String) -> Result<Vec<Value>> {
    s.with(|c| {
        let mut list = linked_list(c, "linked_decks");
        list.retain(|l| l.id != id);
        save_linked(c, "linked_decks", &list)?;
        Ok(public(&list))
    })
}

/// What will be sent for an installation: its folder, the manifest and the size.
fn prepare(c: &Connection, installation: i64) -> Result<(PathBuf, Manifest)> {
    let (project, tag, dir, exe, config, data): (String, Option<String>, String, Option<String>, Option<String>, Option<String>) = c
        .query_row(
            "SELECT i.project, i.release_tag, i.install_dir, i.executable_path, i.config, p.data FROM installations i LEFT JOIN projects p ON p.slug = i.project WHERE i.id = ?1",
            [installation],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .map_err(|_| Error::NotFound(native_hub_core::t!("instalación {installation}", "installation {installation}")))?;
    let config: Value = config.and_then(|c| serde_json::from_str(&c).ok()).unwrap_or(Value::Null);
    let data: Value = data.and_then(|d| serde_json::from_str(&d).ok()).unwrap_or(Value::Null);
    let dir = PathBuf::from(dir);
    let exe = exe.map(PathBuf::from).ok_or_else(|| Error::Invalid(native_hub_core::i18n::tr("primero elige el ejecutable del juego", "choose the game's executable first").into()))?;
    let rel = exe
        .canonicalize()
        .ok()
        .zip(dir.canonicalize().ok())
        .and_then(|(e, d)| e.strip_prefix(&d).ok().map(Path::to_path_buf))
        .ok_or_else(|| Error::Invalid(native_hub_core::i18n::tr(
            "el ejecutable está fuera de la carpeta del juego (instalado con su propio instalador): no se puede enviar",
            "the executable is outside the game folder (installed with its own installer): it cannot be sent",
        ).into()))?;
    let rel: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().to_string()).collect();
    let asset_os = match config["assetOs"].as_str() {
        // A Mac build cannot run on the Steam Deck.
        Some("macos") => {
            return Err(Error::Invalid(native_hub_core::i18n::tr(
                "es la versión para macOS y no funciona en la Steam Deck: instala allí la versión de Linux o la de Windows",
                "it is the macOS build and it does not run on the Steam Deck: install the Linux or Windows build there",
            ).into()));
        }
        Some("linux") => "linux",
        _ if native_hub_core::launch::is_windows_exe(&exe) => "windows",
        _ if cfg!(windows) => "windows",
        _ => "linux",
    };
    let manifest = Manifest {
        title: data["gameTitle"].as_str().unwrap_or(&project).to_owned(),
        project,
        release_tag: tag,
        asset_os: asset_os.into(),
        executable: rel.join("/"),
        files: link::list_files(&dir)?,
    };
    Ok((dir, manifest))
}

/// Size of what «Send to Steam Deck» would send.
#[tauri::command]
pub fn deck_send_plan(s: State<AppState>, installation: i64) -> Result<Value> {
    let (_, m) = s.with(|c| prepare(c, installation))?;
    Ok(json!({"files": m.files.len(), "bytes": m.total(), "assetOs": m.asset_os, "executable": m.executable}))
}

/// Sends an installed game to a linked Deck. Progress: `deck-send-progress` events.
#[tauri::command]
pub async fn deck_send(app: AppHandle, installation: i64, deck: String) -> Result<Value> {
    let ls = app.state::<LinkState>();
    if ls.sending.swap(true, Ordering::SeqCst) {
        return Err(Error::Invalid(native_hub_core::i18n::tr("ya se está enviando un juego", "a game is already being sent").into()));
    }
    let app2 = app.clone();
    let r = tauri::async_runtime::spawn_blocking(move || {
        let s = app2.state::<AppState>();
        let (mine, target, (dir, manifest)) = s.with(|c| {
            let target = linked_list(c, "linked_decks").into_iter().find(|l| l.id == deck).ok_or_else(|| Error::NotFound("Steam Deck".into()))?;
            Ok((me(c)?, target, prepare(c, installation)?))
        })?;
        // Its address may have changed (DHCP): look for it first.
        let host = link::discover(Duration::from_millis(1200))
            .ok()
            .and_then(|f| f.into_iter().find(|f| f.id == target.id).map(|f| f.host))
            .or_else(|| target.host.clone())
            .ok_or_else(|| Error::Invalid(native_hub_core::i18n::tr("no se encuentra la Steam Deck en la red", "the Steam Deck cannot be found on the network").into()))?;
        if target.host.as_deref() != Some(host.as_str()) {
            let mut t = target.clone();
            t.host = Some(host.clone());
            let _ = s.with(|c| {
                let mut list = linked_list(c, "linked_decks");
                upsert(&mut list, t);
                save_linked(c, "linked_decks", &list)
            });
        }
        log::info!("sending {} ({} files, {} bytes) to {} at {host}", manifest.project, manifest.files.len(), manifest.total(), target.name);
        let stream = link::connect(&host, link::PORT)?;
        let last = Mutex::new(Instant::now() - Duration::from_secs(1));
        let res = link::send_game(stream, &mine, &target, &dir, &manifest, &|done, total| {
            let mut l = last.lock().expect("lock");
            if done == total || l.elapsed() >= Duration::from_millis(250) {
                *l = Instant::now();
                let _ = app2.emit("deck-send-progress", json!({"installation": installation, "done": done, "total": total}));
            }
        })?;
        log::info!("sent {} to {}: {}", manifest.project, target.name, res);
        Ok(json!({"deck": target.name, "result": res["result"]}))
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()));
    ls.sending.store(false, Ordering::SeqCst);
    r?
}

// ---------- Deck side ----------

struct Incoming {
    app: AppHandle,
}

impl Incoming {
    fn state(&self) -> tauri::State<'_, AppState> {
        self.app.state::<AppState>()
    }
    fn link_state(&self) -> tauri::State<'_, LinkState> {
        self.app.state::<LinkState>()
    }
}

fn temp_dir_for(root: &Path, slug: &str) -> PathBuf {
    root.join(format!(".receiving-{slug}"))
}

impl link::Receiver for Incoming {
    fn me(&self) -> Device {
        self.state().with(me).unwrap_or(Device { id: String::new(), name: device_name() })
    }
    fn pairing_code(&self) -> Option<String> {
        let ls = self.link_state();
        let mut p = ls.pairing.lock().expect("lock");
        match &*p {
            Some((code, at)) if at.elapsed() < CODE_LIFETIME => Some(code.clone()),
            _ => {
                *p = None;
                None
            }
        }
    }
    fn linked(&self, id: &str) -> Option<Linked> {
        self.state().with(|c| Ok(linked_list(c, "linked_pcs"))).ok()?.into_iter().find(|l| l.id == id)
    }
    fn link(&self, l: Linked) {
        log::info!("linked with PC {}", l.name);
        let name = l.name.clone();
        let _ = self.state().with(|c| {
            let mut list = linked_list(c, "linked_pcs");
            upsert(&mut list, l);
            save_linked(c, "linked_pcs", &list)
        });
        // A code is used once.
        *self.link_state().pairing.lock().expect("lock") = None;
        let _ = self.app.emit("deck-linked", json!({"name": name}));
    }
    fn pair_failed(&self) {
        let ls = self.link_state();
        if ls.failures.fetch_add(1, Ordering::SeqCst) + 1 >= MAX_FAILURES {
            log::warn!("too many wrong pairing codes: pairing closed");
            *ls.pairing.lock().expect("lock") = None;
            let _ = self.app.emit("deck-pairing-closed", json!({}));
        }
    }
    fn accept(&self, from: &Linked, m: &Manifest) -> Result<PathBuf> {
        let root = self.state().install_root()?;
        let slug_ok = !m.project.is_empty() && m.project.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) && !m.project.starts_with('.');
        if !slug_ok {
            return Err(Error::Invalid("invalid project".into()));
        }
        let tmp = temp_dir_for(&root, &m.project);
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).map_err(|e| Error::Invalid(native_hub_core::t!("no se puede crear la carpeta del juego: {e}", "cannot create the game folder: {e}")))?;
        log::info!("receiving {} from {} ({} files, {} bytes)", m.project, from.name, m.files.len(), m.total());
        let _ = self.app.emit("deck-receive", json!({"phase": "started", "title": m.title, "from": from.name, "done": 0, "total": m.total()}));
        Ok(tmp)
    }
    fn progress(&self, done: u64, total: u64) {
        // Every ~4 MB is plenty for a progress bar.
        if done == total || done % (4 << 20) < 256 * 1024 {
            let _ = self.app.emit("deck-receive", json!({"phase": "progress", "done": done, "total": total}));
        }
    }
    fn received(&self, from: &Linked, m: &Manifest, tmp: &Path) -> Result<Value> {
        let s = self.state();
        let root = s.install_root()?;
        let dir = install::install_dir_for(&root, &m.project);
        // The previous copy (an earlier send) is replaced only once the new one is complete.
        if dir.exists() {
            let old = root.join(format!(".old-{}", m.project));
            let _ = std::fs::remove_dir_all(&old);
            std::fs::rename(&dir, &old).map_err(|e| Error::Invalid(native_hub_core::t!("no se puede reemplazar {}: {e}", "cannot replace {}: {e}", dir.display())))?;
            let _ = std::fs::remove_dir_all(&old);
        }
        std::fs::rename(tmp, &dir).map_err(|e| Error::Invalid(e.to_string()))?;
        let exe = dir.join(&m.executable);
        let inst = s.with(|c| install::register_received(c, &m.project, m.release_tag.as_deref(), &dir, &exe, &m.asset_os, &from.name))?;
        let id = inst["id"].as_i64().unwrap_or_default();
        // Straight into Steam when it is closed; otherwise the Deck asks (Steam has to restart).
        let steam = if !native_hub_core::platform::is_linux() {
            json!("unsupported")
        } else if native_hub_core::steam::steam_running() {
            json!("pending")
        } else {
            match crate::add_to_steam(&self.app, Some(id), false) {
                Ok(_) => json!("added"),
                Err(e) => {
                    log::warn!("received {} but could not add it to Steam: {e}", m.project);
                    json!("pending")
                }
            }
        };
        log::info!("received {} from {}: Steam {steam}", m.project, from.name);
        let _ = self.app.emit("deck-receive", json!({"phase": "done", "title": m.title, "from": from.name, "installation": id, "steam": steam, "windows": m.asset_os == "windows"}));
        Ok(json!({"installation": id, "steam": steam}))
    }

    fn saves_list(&self) -> Result<Vec<link::SaveState>> {
        let s = self.state();
        let data = crate::savesync::data_dir(&s.db_path);
        s.with(|c| crate::savesync::local_states(c, &data))
    }
    fn saves_dir(&self, project: &str) -> Result<(PathBuf, bool)> {
        let s = self.state();
        let data = crate::savesync::data_dir(&s.db_path);
        let dir = s
            .with(|c| crate::savesync::save_dir_of(c, &data, project))?
            .ok_or_else(|| Error::NotFound(native_hub_core::t!("no se sabe dónde guarda partidas {project}", "it is not known where {project} keeps its saves")))?;
        Ok((dir.0, native_hub_core::saves::is_running(&data, project)))
    }
    fn saves_incoming(&self, project: &str) -> Result<PathBuf> {
        Ok(crate::savesync::data_dir(&self.state().db_path).join("saves-incoming").join(project))
    }
    fn saves_store(&self, project: &str, incoming: &Path) -> Result<String> {
        let (dir, running) = self.saves_dir(project)?;
        if running {
            return Err(Error::Invalid(native_hub_core::i18n::tr("el juego está abierto en la Steam Deck", "the game is open on the Steam Deck").into()));
        }
        let data = crate::savesync::data_dir(&self.state().db_path);
        native_hub_core::saves::replace(&dir, incoming, &native_hub_core::saves::backups_dir(&data, project), "deck")?;
        let hash = native_hub_core::saves::snapshot(&dir)?.map(|s| s.hash).unwrap_or_default();
        log::info!("saves of {project} received from the PC");
        let _ = self.app.emit("saves-received", json!({"project": project}));
        Ok(hash)
    }
}

/// Starts the receiver (TCP listener + discovery) if it is not running.
pub fn start_receiver(app: &AppHandle) {
    let ls = app.state::<LinkState>();
    if ls.running.swap(true, Ordering::SeqCst) {
        return;
    }
    *ls.error.lock().expect("lock") = None;
    let running = ls.running.clone();
    let listener = match TcpListener::bind(("0.0.0.0", link::PORT)) {
        Ok(l) => l,
        Err(e) => {
            log::warn!("receiver: port {} busy: {e}", link::PORT);
            *ls.error.lock().expect("lock") = Some(native_hub_core::t!("no se puede usar el puerto {}: {e}", "cannot use port {}: {e}", link::PORT));
            running.store(false, Ordering::SeqCst);
            return;
        }
    };
    let _ = listener.set_nonblocking(true);
    log::info!("receiving games on port {}", link::PORT);
    let me_dev = app.state::<AppState>().with(me).unwrap_or(Device { id: String::new(), name: device_name() });
    let r1 = running.clone();
    std::thread::spawn(move || {
        if let Err(e) = link::discovery_responder(&me_dev, || r1.load(Ordering::SeqCst)) {
            log::warn!("discovery: {e}");
        }
    });
    let app = app.clone();
    std::thread::spawn(move || {
        let incoming = Incoming { app: app.clone() };
        while running.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((stream, from)) => {
                    let _ = stream.set_nonblocking(false);
                    if let Err(e) = link::serve(stream, &incoming) {
                        log::warn!("connection from {from}: {e}");
                        let _ = app.emit("deck-receive", json!({"phase": "error", "error": e.to_string()}));
                    }
                    // Leftovers of a cut transfer.
                    if let Ok(root) = app.state::<AppState>().install_root()
                        && let Ok(rd) = std::fs::read_dir(&root)
                    {
                        for e in rd.flatten() {
                            if e.file_name().to_string_lossy().starts_with(".receiving-") {
                                let _ = std::fs::remove_dir_all(e.path());
                            }
                        }
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(300)),
                Err(e) => {
                    log::warn!("receiver: {e}");
                    std::thread::sleep(Duration::from_secs(1));
                }
            }
        }
        log::info!("receiver stopped");
    });
}

/// On startup: receive games if it was left on.
pub fn init(app: &AppHandle) {
    let on = app.state::<AppState>().with(|c| Ok(setting(c, "receiver").as_deref() == Some("on"))).unwrap_or(false);
    if on {
        start_receiver(app);
    }
}

fn receiver_info(app: &AppHandle) -> Result<Value> {
    let s = app.state::<AppState>();
    let ls = app.state::<LinkState>();
    let (enabled, linked, mine) = s.with(|c| Ok((setting(c, "receiver").as_deref() == Some("on"), linked_list(c, "linked_pcs"), me(c)?)))?;
    let code = ls.pairing.lock().expect("lock").as_ref().filter(|(_, at)| at.elapsed() < CODE_LIFETIME).map(|(c, at)| json!({"code": c, "secondsLeft": CODE_LIFETIME.saturating_sub(at.elapsed()).as_secs()}));
    let addresses = local_addresses();
    Ok(json!({
        "enabled": enabled,
        "running": ls.running.load(Ordering::SeqCst),
        "error": ls.error.lock().expect("lock").clone(),
        "name": mine.name,
        "addresses": addresses,
        "pairing": code,
        "linked": public(&linked),
    }))
}

/// This computer's local network addresses (shown on the Deck so the PC can type one in when
/// discovery does not find it).
fn local_addresses() -> Vec<String> {
    // The address the system would use to reach the network; nothing is sent.
    let Ok(sock) = std::net::UdpSocket::bind(("0.0.0.0", 0)) else { return vec![] };
    if sock.connect(("192.168.255.255", 9)).is_err() {
        return vec![];
    }
    sock.local_addr().ok().map(|a| a.ip()).filter(|ip| !ip.is_unspecified() && !ip.is_loopback()).map(|ip| vec![ip.to_string()]).unwrap_or_default()
}

#[tauri::command]
pub fn receiver_status(app: AppHandle) -> Result<Value> {
    receiver_info(&app)
}

#[tauri::command]
pub fn receiver_set(app: AppHandle, enabled: bool) -> Result<Value> {
    app.state::<AppState>().with(|c| set_setting(c, "receiver", if enabled { "on" } else { "off" }))?;
    let ls = app.state::<LinkState>();
    if enabled {
        start_receiver(&app);
    } else {
        ls.running.store(false, Ordering::SeqCst);
        *ls.pairing.lock().expect("lock") = None;
    }
    // Give a busy port a moment to report.
    std::thread::sleep(Duration::from_millis(100));
    receiver_info(&app)
}

/// Shows a new pairing code (and turns receiving on).
#[tauri::command]
pub fn receiver_pair_start(app: AppHandle) -> Result<Value> {
    app.state::<AppState>().with(|c| set_setting(c, "receiver", "on"))?;
    start_receiver(&app);
    let ls = app.state::<LinkState>();
    ls.failures.store(0, Ordering::SeqCst);
    *ls.pairing.lock().expect("lock") = Some((link::pairing_code(), Instant::now()));
    receiver_info(&app)
}

#[tauri::command]
pub fn receiver_pair_stop(app: AppHandle) -> Result<Value> {
    *app.state::<LinkState>().pairing.lock().expect("lock") = None;
    receiver_info(&app)
}

#[tauri::command]
pub fn receiver_forget(app: AppHandle, id: String) -> Result<Value> {
    app.state::<AppState>().with(|c| {
        let mut list = linked_list(c, "linked_pcs");
        list.retain(|l| l.id != id);
        save_linked(c, "linked_pcs", &list)
    })?;
    receiver_info(&app)
}
