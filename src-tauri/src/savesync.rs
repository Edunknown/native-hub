//! Save games synced between the PC and the Steam Deck, over the local network only.
//!
//! The PC drives everything (the Deck only answers, as it does for «Send to Steam Deck"):
//! - every minute while a linked Deck is on the network, it compares the saves of every game
//!   installed on both and brings each side up to date;
//! - before a game opens on the PC it brings newer saves from the Deck, and after it closes it
//!   sends them.
//!
//! The last synced fingerprint of each game (`save_base`) tells which side changed. When both
//! changed, nothing is overwritten: the game is marked in conflict and the user chooses. Saves
//! are never replaced without a backup, and never while the game is open on either side.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use native_hub_core::link::{self, SaveState, SavesSession};
use native_hub_core::saves::{self, Plan};
use native_hub_core::{Error, Result, platform, proton};
use rusqlite::Connection;
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::{AppState, setting};

const INTERVAL: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct SyncState {
    busy: AtomicBool,
}

/// Data folder (database, prefixes, backups) from the database path.
pub fn data_dir(db_path: &Path) -> PathBuf {
    db_path.parent().map(Path::to_path_buf).unwrap_or_default()
}

/// Save folder of an installed game on this computer, and where it comes from ("custom": a
/// folder the user chose; "adapter": the reviewed adapter). None if it is not known.
pub fn save_dir_of(c: &Connection, data_dir: &Path, slug: &str) -> Result<Option<(PathBuf, &'static str)>> {
    let row: Option<(String, Option<String>, Option<String>)> = c
        .query_row(
            "SELECT i.install_dir, i.config, p.data FROM installations i LEFT JOIN projects p ON p.slug = i.project WHERE i.project = ?1",
            [slug],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .ok();
    let Some((dir, config, data)) = row else { return Ok(None) };
    let config: Value = config.and_then(|c| serde_json::from_str(&c).ok()).unwrap_or(Value::Null);
    if let Some(p) = config["savesPath"].as_str().filter(|p| !p.is_empty()) {
        return Ok(Some((PathBuf::from(p), "custom")));
    }
    let data: Value = data.and_then(|d| serde_json::from_str(&d).ok()).unwrap_or(Value::Null);
    let rules = saves::rules_of(&data);
    let asset_os = config["assetOs"].as_str().unwrap_or(if cfg!(windows) { "windows" } else { "linux" }).to_owned();
    let prefix = (platform::is_linux() && asset_os == "windows").then(|| proton::prefix_dir(data_dir, slug));
    let env = saves::Env::here(Path::new(&dir), &asset_os, prefix);
    Ok(saves::resolve(&rules, &env).map(|p| (p, "adapter")))
}

fn installed(c: &Connection) -> Result<Vec<String>> {
    let mut st = c.prepare("SELECT project FROM installations ORDER BY project")?;
    let v = st.query_map([], |r| r.get(0))?.collect::<std::result::Result<Vec<String>, _>>()?;
    Ok(v)
}

/// Deck side: save state of every installed game (for the PC).
pub fn local_states(c: &Connection, data_dir: &Path) -> Result<Vec<SaveState>> {
    let mut out = Vec::new();
    for slug in installed(c)? {
        let mut st = SaveState { project: slug.clone(), running: saves::is_running(data_dir, &slug), ..Default::default() };
        match save_dir_of(c, data_dir, &slug) {
            Ok(Some((dir, _))) => match saves::snapshot(&dir) {
                Ok(s) => {
                    st.modified = s.as_ref().map(|s| s.modified).unwrap_or(0);
                    st.hash = s.map(|s| s.hash);
                }
                Err(e) => st.error = Some(e.to_string()),
            },
            Ok(None) => st.error = Some("unknown".into()),
            Err(e) => st.error = Some(e.to_string()),
        }
        out.push(st);
    }
    Ok(out)
}

// ---------- Stored state (PC) ----------

fn json_setting(c: &Connection, key: &str) -> Value {
    setting(c, key).and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_else(|| json!({}))
}

fn set_json(c: &Connection, key: &str, v: &Value) -> Result<()> {
    c.execute("INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value", [key, &v.to_string()])?;
    Ok(())
}

/// Fingerprint both sides had after the last sync of `slug` with `deck`.
fn base(c: &Connection, deck: &str, slug: &str) -> Option<String> {
    json_setting(c, "save_base")[format!("{deck}:{slug}")]["hash"].as_str().map(str::to_owned)
}

fn set_base(c: &Connection, deck: &str, slug: &str, hash: Option<&str>) -> Result<()> {
    let mut all = json_setting(c, "save_base");
    all[format!("{deck}:{slug}")] = json!({"hash": hash, "at": native_hub_core::time::now_iso()});
    set_json(c, "save_base", &all)
}

fn set_conflict(c: &Connection, slug: &str, v: Option<Value>) -> Result<()> {
    let mut all = json_setting(c, "save_conflicts");
    match v {
        Some(v) => all[slug] = v,
        None => {
            if let Some(o) = all.as_object_mut() {
                o.remove(slug);
            }
        }
    }
    set_json(c, "save_conflicts", &all)
}

pub fn enabled(c: &Connection) -> bool {
    setting(c, "save_sync").as_deref() != Some("off")
}

// ---------- Syncing (PC) ----------

/// What happened to one game.
fn outcome(slug: &str, what: &str, detail: Option<String>) -> Value {
    json!({"project": slug, "result": what, "detail": detail})
}

/// Which way to force a game (resolving a conflict), or None to decide by the fingerprints.
#[derive(Clone, Copy, PartialEq)]
pub enum Force {
    Pc,
    Deck,
}

/// Syncs the saves of `only` (or every game) with the first linked Deck found on the network.
/// Returns None when no linked Deck is reachable.
pub fn sync(app: &AppHandle, only: Option<&str>, force: Option<Force>) -> Result<Option<Value>> {
    let s = app.state::<AppState>();
    let ss = app.state::<SyncState>();
    if ss.busy.swap(true, Ordering::SeqCst) {
        return Err(Error::Invalid(native_hub_core::i18n::tr("ya se están sincronizando las partidas", "saves are already being synced").into()));
    }
    let r = (|| -> Result<Option<Value>> {
        let data = data_dir(&s.db_path);
        let (mine, decks) = s.with(|c| Ok((crate::deck::me_pub(c)?, crate::deck::linked_decks(c))))?;
        if decks.is_empty() {
            return Ok(None);
        }
        let found = link::discover(Duration::from_millis(1200)).unwrap_or_default();
        let Some((deck, host)) = decks.iter().find_map(|d| found.iter().find(|f| f.id == d.id).map(|f| (d.clone(), f.host.clone()))) else {
            return Ok(None);
        };
        let stream = link::connect(&host, link::PORT)?;
        let mut session = SavesSession::open(stream, &mine, &deck)?;
        let remote = session.list()?;
        let mut results = Vec::new();
        let slugs: Vec<String> = match only {
            Some(x) => vec![x.to_owned()],
            None => s.with(installed)?,
        };
        for slug in slugs {
            let Some(rs) = remote.iter().find(|r| r.project == slug) else { continue };
            let res = sync_one(&s, &data, &mut session, &deck.id, &slug, rs, force);
            let v = match res {
                Ok(v) => v,
                Err(e) => {
                    log::warn!("saves of {slug}: {e}");
                    outcome(&slug, "error", Some(e.to_string()))
                }
            };
            if v["result"] != "same" && v["result"] != "skip" {
                log::info!("saves {}: {}", slug, v["result"]);
            }
            results.push(v);
        }
        session.close();
        let report = json!({"deck": deck.name, "games": results, "at": native_hub_core::time::now_iso()});
        let _ = s.with(|c| set_json(c, "save_last", &report));
        Ok(Some(report))
    })();
    ss.busy.store(false, Ordering::SeqCst);
    let out = r?;
    if let Some(rep) = &out {
        let _ = app.emit("saves-synced", rep);
    }
    Ok(out)
}

fn sync_one(s: &AppState, data: &Path, session: &mut SavesSession, deck: &str, slug: &str, remote: &SaveState, force: Option<Force>) -> Result<Value> {
    if remote.error.is_some() {
        return Ok(outcome(slug, "skip", Some("deck: no save folder".into())));
    }
    let Some((dir, _)) = s.with(|c| save_dir_of(c, data, slug))? else {
        return Ok(outcome(slug, "skip", Some("pc: no save folder".into())));
    };
    if remote.running || saves::is_running(data, slug) {
        return Ok(outcome(slug, "skip", Some("running".into())));
    }
    let local = saves::snapshot(&dir)?;
    let lh = local.as_ref().map(|l| l.hash.clone());
    let rh = remote.hash.clone();
    let b = s.with(|c| Ok(base(c, deck, slug)))?;
    let plan = match force {
        Some(Force::Pc) if lh.is_some() => Plan::Push,
        Some(Force::Deck) if rh.is_some() => Plan::Pull,
        _ if lh == rh => Plan::Same,
        Some(_) => Plan::Nothing,
        None => saves::plan(lh.as_deref(), rh.as_deref(), b.as_deref()),
    };
    match plan {
        Plan::Nothing => Ok(outcome(slug, "skip", None)),
        Plan::Same => {
            s.with(|c| {
                set_base(c, deck, slug, lh.as_deref())?;
                set_conflict(c, slug, None)
            })?;
            Ok(outcome(slug, "same", None))
        }
        Plan::Push => {
            let l = local.expect("push has local saves");
            let h = session.put(slug, rh.as_deref(), &dir, &l.files)?;
            s.with(|c| {
                set_base(c, deck, slug, Some(&h))?;
                set_conflict(c, slug, None)
            })?;
            Ok(outcome(slug, "sent", None))
        }
        Plan::Pull => {
            let tmp = data.join("saves-incoming").join(slug);
            let _ = std::fs::remove_dir_all(&tmp);
            let h = session.get(slug, &tmp)?;
            // Still the same saves here? (the game may have been opened meanwhile)
            if saves::is_running(data, slug) || saves::snapshot(&dir)?.map(|x| x.hash) != lh {
                let _ = std::fs::remove_dir_all(&tmp);
                return Ok(outcome(slug, "skip", Some("changed".into())));
            }
            let backup = saves::replace(&dir, &tmp, &saves::backups_dir(data, slug), "pc")?;
            s.with(|c| {
                set_base(c, deck, slug, Some(&h))?;
                set_conflict(c, slug, None)
            })?;
            Ok(outcome(slug, "received", backup.map(|b| b.to_string_lossy().to_string())))
        }
        Plan::Conflict => {
            s.with(|c| {
                set_conflict(
                    c,
                    slug,
                    Some(json!({"pcModified": local.as_ref().map(|l| l.modified), "deckModified": remote.modified, "at": native_hub_core::time::now_iso()})),
                )
            })?;
            Ok(outcome(slug, "conflict", None))
        }
    }
}

/// Background loop (PC): syncs every minute while a linked Deck is on the network.
pub fn start(app: AppHandle) {
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(INTERVAL);
            let s = app.state::<AppState>();
            let go = s.with(|c| Ok(enabled(c) && !crate::deck::linked_decks(c).is_empty())).unwrap_or(false);
            if go && let Err(e) = sync(&app, None, None) {
                log::debug!("save sync: {e}");
            }
        }
    });
}

/// Before a game opens on the PC: brings newer saves from the Deck. A conflict stops the
/// launch (the user chooses first); an unreachable Deck does not.
pub fn before_launch(app: &AppHandle, slug: &str) -> Result<()> {
    let s = app.state::<AppState>();
    let go = s.with(|c| Ok(enabled(c) && !crate::deck::linked_decks(c).is_empty() && save_dir_of(c, &data_dir(&s.db_path), slug)?.is_some()))?;
    if !go {
        return Ok(());
    }
    match sync(app, Some(slug), None) {
        Ok(Some(rep)) if rep["games"].as_array().is_some_and(|g| g.iter().any(|x| x["result"] == "conflict")) => {
            Err(Error::Invalid("SAVES_CONFLICT: the saves changed on both computers".into()))
        }
        Ok(_) => Ok(()),
        Err(e) => {
            log::warn!("saves before launching {slug}: {e}");
            Ok(())
        }
    }
}

/// After a game closes on the PC: sends its saves.
pub fn after_close(app: &AppHandle, slug: &str) {
    let go = app.state::<AppState>().with(|c| Ok(enabled(c) && !crate::deck::linked_decks(c).is_empty())).unwrap_or(false);
    if go && let Err(e) = sync(app, Some(slug), None) {
        log::warn!("saves after closing {slug}: {e}");
    }
}

// ---------- Commands ----------

/// Saves of one installation: folder, whether there are any, last sync, conflict.
#[tauri::command]
pub fn saves_info(s: State<AppState>, installation: i64) -> Result<Value> {
    let data = data_dir(&s.db_path);
    s.with(|c| {
        let slug: String = c.query_row("SELECT project FROM installations WHERE id = ?1", [installation], |r| r.get(0))?;
        let dir = save_dir_of(c, &data, &slug)?;
        let snap = dir.as_ref().map(|(d, _)| saves::snapshot(d));
        let (hash, modified, error) = match snap {
            Some(Ok(Some(x))) => (Some(x.hash), Some(x.modified), None),
            Some(Err(e)) => (None, None, Some(e.to_string())),
            _ => (None, None, None),
        };
        let bases = json_setting(c, "save_base");
        let last = bases.as_object().and_then(|o| o.iter().filter(|(k, _)| k.ends_with(&format!(":{slug}"))).filter_map(|(_, v)| v["at"].as_str()).max().map(str::to_owned));
        Ok(json!({
            "project": slug,
            "path": dir.as_ref().map(|(d, _)| d.to_string_lossy()),
            "source": dir.as_ref().map(|(_, s)| *s),
            "hasSaves": hash.is_some(),
            "modified": modified,
            "error": error,
            "lastSync": last,
            "conflict": json_setting(c, "save_conflicts").get(&slug).cloned(),
            "backups": saves::backups_dir(&data, &slug).to_string_lossy(),
        }))
    })
}

#[tauri::command]
pub fn saves_settings(s: State<AppState>) -> Result<Value> {
    s.with(|c| Ok(json!({"enabled": enabled(c), "last": setting(c, "save_last").and_then(|v| serde_json::from_str::<Value>(&v).ok()), "conflicts": json_setting(c, "save_conflicts")})))
}

#[tauri::command]
pub fn saves_set_enabled(s: State<AppState>, enabled: bool) -> Result<Value> {
    s.with(|c| {
        c.execute("INSERT INTO settings (key, value) VALUES ('save_sync', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value", [if enabled { "on" } else { "off" }])?;
        Ok(())
    })?;
    saves_settings(s)
}

/// Syncs now (all games, or one). `keep` resolves a conflict: "pc" or "deck".
#[tauri::command]
pub async fn saves_sync_now(app: AppHandle, project: Option<String>, keep: Option<String>) -> Result<Value> {
    tauri::async_runtime::spawn_blocking(move || {
        let force = match keep.as_deref() {
            Some("pc") => Some(Force::Pc),
            Some("deck") => Some(Force::Deck),
            _ => None,
        };
        match sync(&app, project.as_deref(), force)? {
            Some(r) => Ok(r),
            None => Err(Error::Invalid(native_hub_core::i18n::tr(
                "no se encuentra la Steam Deck en la red: enciéndela y abre NATIVE HUB con «Recibir juegos» activado",
                "the Steam Deck cannot be found on the network: turn it on and open NATIVE HUB with \"Receive games\" on",
            ).into())),
        }
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))?
}

/// A save folder chosen by the user for a game the adapter does not cover (None: back to the
/// adapter's).
#[tauri::command]
pub fn installation_set_saves_path(s: State<AppState>, id: i64, path: Option<String>) -> Result<Value> {
    s.with(|c| {
        let config: Option<String> = c.query_row("SELECT config FROM installations WHERE id = ?1", [id], |r| r.get(0))?;
        let mut config: Value = config.and_then(|c| serde_json::from_str(&c).ok()).unwrap_or_else(|| json!({}));
        match path.filter(|p| !p.trim().is_empty()) {
            Some(p) if Path::new(&p).is_absolute() => config["savesPath"] = json!(p),
            Some(_) => return Err(Error::Invalid(native_hub_core::i18n::tr("elige una carpeta completa", "choose a full folder path").into())),
            None => {
                if let Some(o) = config.as_object_mut() {
                    o.remove("savesPath");
                }
            }
        }
        c.execute("UPDATE installations SET config = ?2 WHERE id = ?1", rusqlite::params![id, config.to_string()])?;
        Ok(())
    })?;
    saves_info(s, id)
}

#[tauri::command]
pub fn saves_open_folder(s: State<AppState>, installation: i64, backups: bool) -> Result<()> {
    let info = saves_info(s, installation)?;
    let p = if backups { info["backups"].as_str() } else { info["path"].as_str() }.ok_or_else(|| Error::NotFound("saves".into()))?;
    let p = PathBuf::from(p);
    std::fs::create_dir_all(&p).map_err(|e| Error::Invalid(e.to_string()))?;
    tauri_plugin_opener::open_path(&p, None::<&str>).map_err(|e| Error::Invalid(e.to_string()))
}
