// NATIVE HUB · arranque de la aplicación de escritorio.
//
// Fase 2: base de datos SQLite en la carpeta de datos de la app y catálogo incluido en el
// ejecutable, que se importa cuando cambia de versión.
// Fase 3: comprobación de releases en vivo, escáner de repositorios con cola de revisión y
// token de GitHub opcional guardado en el Administrador de credenciales de Windows.

mod deck;
mod savesync;
#[cfg(target_os = "linux")]
mod gamepad;
mod presence;
mod token;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use native_hub_core::http::UreqFetcher;
use native_hub_core::cover::{self, UreqImages};
use native_hub_core::{Error, Result, catalog, db, download, import, install, manual, mods, proton, query, releases, remote, scanner, sync, update};
use rusqlite::Connection;
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, State};

/// Catálogo generado por scripts/build-catalog.mjs, incluido al compilar.
const CATALOG_JSON: &str = include_str!("../../catalog/catalog.json");
const LOG_FILE: &str = "native-hub";
/// How much of the log "Copy details" includes (the end of the file).
const LOG_TAIL_BYTES: u64 = 64 * 1024;
const FEATURED_GAME: &str = "the-legend-of-zelda-majoras-mask";
/// Al arrancar se comprueban en segundo plano unos pocos proyectos, para no gastar la cuota.
const STARTUP_REFRESH: i64 = 20;

struct AppState {
    /// Conexión para las consultas de la interfaz.
    db: Mutex<Connection>,
    /// Los trabajos largos abren su propia conexión (SQLite en modo WAL) para no bloquear la interfaz.
    db_path: PathBuf,
    fetcher: RwLock<Arc<UreqFetcher>>,
    busy: AtomicBool,
    cancel: Arc<AtomicBool>,
    /// Carpeta donde se guardan las descargas (fase 5 permitirá elegir la de instalación).
    downloads_dir: PathBuf,
    /// Control de pausa/cancelación de la descarga en curso.
    dl_controls: Mutex<HashMap<i64, Arc<AtomicU8>>>,
    dl_worker: AtomicBool,
    /// Carpeta de juegos por defecto (Documentos\NATIVE HUB); se puede cambiar en Ajustes.
    default_install_root: PathBuf,
    /// Caché de portadas (images.igdb.com), servida a la interfaz por el protocolo cover://.
    covers_dir: PathBuf,
    images: Arc<UreqImages>,
    /// Folder of the log file (`native-hub.log`, plus up to two rotated files).
    log_dir: PathBuf,
    /// Discord Rich Presence for the games launched from here.
    presence: presence::Presence,
}

impl AppState {
    fn with<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let conn = self.db.lock().expect("base de datos bloqueada");
        f(&conn)
    }
    fn with_mut<T>(&self, f: impl FnOnce(&mut Connection) -> Result<T>) -> Result<T> {
        let mut conn = self.db.lock().expect("base de datos bloqueada");
        f(&mut conn)
    }
    fn fetcher(&self) -> Arc<UreqFetcher> {
        self.fetcher.read().expect("fetcher").clone()
    }
    fn job_conn(&self) -> Result<Connection> {
        db::open(&self.db_path)
    }
    fn install_root(&self) -> Result<PathBuf> {
        let custom: Option<String> = self.with(|c| {
            Ok(c.query_row("SELECT value FROM settings WHERE key = 'install_root'", [], |r| r.get(0)).ok())
        })?;
        Ok(custom.map(PathBuf::from).unwrap_or_else(|| self.default_install_root.clone()))
    }
}

// ---------- Catálogo (fase 2) ----------

#[tauri::command]
fn catalog_summary(s: State<AppState>) -> Result<Value> {
    s.with(query::summary)
}

#[tauri::command]
fn catalog_platforms(s: State<AppState>) -> Result<Vec<Value>> {
    s.with(query::platforms)
}

#[tauri::command]
fn catalog_platform_projects(s: State<AppState>, platform: String) -> Result<Vec<Value>> {
    s.with(|c| query::platform_projects(c, &platform))
}

#[tauri::command]
fn catalog_game(s: State<AppState>, slug: String) -> Result<Value> {
    s.with(|c| query::game(c, &slug))
}

#[tauri::command]
fn catalog_search(s: State<AppState>, q: String, limit: Option<i64>) -> Result<Vec<Value>> {
    s.with(|c| query::search(c, &q, limit.unwrap_or(100)))
}

#[tauri::command]
fn catalog_discover(s: State<AppState>, filter: query::DiscoverFilter) -> Result<Value> {
    s.with(|c| query::discover(c, &filter))
}

#[tauri::command]
fn catalog_home(s: State<AppState>) -> Result<Value> {
    s.with(|c| query::home(c, FEATURED_GAME))
}

#[tauri::command]
fn catalog_games_lookup(s: State<AppState>, q: String) -> Result<Vec<Value>> {
    // Para el formulario de aprobación: juegos cuyo título coincide.
    s.with(|c| {
        let mut st = c.prepare("SELECT slug, title, platform FROM games WHERE search LIKE ?1 ORDER BY title LIMIT 20")?;
        let like = format!("%{}%", native_hub_core::text::fold(&q));
        let rows = st.query_map([like], |r| {
            Ok(json!({"slug": r.get::<_, String>(0)?, "title": r.get::<_, String>(1)?, "platform": r.get::<_, String>(2)?}))
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    })
}

// ---------- Portadas ----------

/// Responde a `cover://localhost/<tamaño>/<image_id>`: la portada desde la caché, o
/// descargada de images.igdb.com la primera vez. Sin conexión y sin caché, 404 y la
/// interfaz muestra la portada tipográfica.
fn serve_cover(app: &AppHandle, path: &str) -> tauri::http::Response<Vec<u8>> {
    let not_found = || tauri::http::Response::builder().status(404).body(Vec::new()).expect("respuesta");
    let Some((size, id)) = cover::parse_request_path(path) else { return not_found() };
    let s = app.state::<AppState>();
    match cover::get(&s.covers_dir, s.images.as_ref(), size, &id) {
        Ok(bytes) => tauri::http::Response::builder()
            .header("Content-Type", "image/jpeg")
            .header("Cache-Control", "max-age=31536000, immutable")
            .body(bytes)
            .expect("respuesta"),
        Err(e) => {
            log::warn!("portada {size}/{id}: {e}");
            not_found()
        }
    }
}

#[tauri::command]
fn covers_cache_size(s: State<AppState>) -> u64 {
    cover::cache_size(&s.covers_dir)
}

#[tauri::command]
fn covers_clear_cache(s: State<AppState>) -> Result<()> {
    cover::clear_cache(&s.covers_dir)
}

/// Pone como portada de un juego una imagen del equipo (JPEG, PNG o WebP). Se copia,
/// reducida, a la carpeta de portadas; el archivo original no se toca.
#[tauri::command]
async fn game_cover_set(app: AppHandle, slug: String, path: String) -> Result<Value> {
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<AppState>();
        let file = PathBuf::from(&path);
        let len = std::fs::metadata(&file).map_err(|e| Error::Invalid(e.to_string()))?.len();
        if len > cover::CUSTOM_MAX_FILE {
            return Err(Error::Invalid(native_hub_core::i18n::tr("la imagen pesa demasiado (máximo 40 MB)", "the image is too large (40 MB at most)").into()));
        }
        let bytes = std::fs::read(&file).map_err(|e| Error::Invalid(e.to_string()))?;
        let id = cover::save_custom(&s.covers_dir, &bytes)?;
        match s.with(|c| query::set_custom_cover(c, &slug, Some(&id))) {
            Ok(old) => {
                if let Some(old) = old {
                    let _ = cover::remove_custom(&s.covers_dir, &old);
                }
            }
            Err(e) => {
                let _ = cover::remove_custom(&s.covers_dir, &id);
                return Err(e);
            }
        }
        s.with(|c| query::game(c, &slug))
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))?
}

/// Quita la portada propia de un juego: vuelve la de IGDB, o la tipográfica si no hay.
#[tauri::command]
fn game_cover_reset(s: State<AppState>, slug: String) -> Result<Value> {
    if let Some(old) = s.with(|c| query::set_custom_cover(c, &slug, None))? {
        let _ = cover::remove_custom(&s.covers_dir, &old);
    }
    s.with(|c| query::game(c, &slug))
}

// ---------- Releases en vivo (fase 3) ----------

#[tauri::command]
fn releases_status(s: State<AppState>) -> Result<Value> {
    let mut v = s.with(releases::status)?;
    v["busy"] = json!(s.busy.load(Ordering::Relaxed));
    v["tokenConfigured"] = json!(token::get().is_some());
    Ok(v)
}

#[tauri::command]
async fn refresh_project(app: AppHandle, slug: String) -> Result<Value> {
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<AppState>();
        let conn = s.job_conn()?;
        let out = releases::refresh_project(&conn, s.fetcher().as_ref(), &slug)?;
        let game = s.with(|c| query::game(c, &conn.query_row("SELECT game FROM projects WHERE slug = ?1", [&slug], |r| r.get::<_, String>(0))?))?;
        Ok(json!({ "outcome": out, "detail": game }))
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))?
}

fn start_job(app: &AppHandle, name: &'static str, job: impl FnOnce(&AppHandle, &AppState, &Connection) -> Value + Send + 'static) -> Result<bool> {
    let s = app.state::<AppState>();
    if s.busy.swap(true, Ordering::SeqCst) {
        return Ok(false);
    }
    s.cancel.store(false, Ordering::SeqCst);
    let app = app.clone();
    std::thread::spawn(move || {
        let s = app.state::<AppState>();
        let result = match s.job_conn() {
            Ok(conn) => job(&app, &s, &conn),
            Err(e) => json!({ "error": e.to_string() }),
        };
        s.busy.store(false, Ordering::SeqCst);
        let _ = app.emit("job-finished", json!({ "job": name, "result": result }));
    });
    Ok(true)
}

#[tauri::command]
fn refresh_stale(app: AppHandle, max_age_hours: Option<i64>, limit: Option<i64>) -> Result<bool> {
    let max_age = max_age_hours.unwrap_or(24);
    let limit = limit.unwrap_or(200);
    start_job(&app, "refresh", move |app, s, conn| {
        let items = match releases::stale_projects(conn, max_age, limit) {
            Ok(i) => i,
            Err(e) => return json!({ "error": e.to_string() }),
        };
        let sum = releases::refresh_batch(conn, s.fetcher().as_ref(), &items, &s.cancel, |done, total, slug| {
            let _ = app.emit("job-progress", json!({ "job": "refresh", "done": done, "total": total, "current": slug }));
        });
        serde_json::to_value(sum).unwrap_or(Value::Null)
    })
}

/// Downloads the catalog published on GitHub and imports it if it is newer. The interface
/// reloads its data when it receives `catalog-updated`.
#[tauri::command]
fn catalog_remote_check(app: AppHandle) -> Result<bool> {
    start_job(&app, "catalog", |app, s, _| {
        let _ = app.emit("job-progress", json!({ "job": "catalog", "done": 0, "total": 1, "current": "GitHub" }));
        let result = s.job_conn().and_then(|mut conn| remote::check(&mut conn, s.fetcher().as_ref(), remote::CATALOG_URL));
        match result {
            Ok(out) => {
                log::info!("remote catalog: {out:?}");
                if matches!(out, remote::Outcome::Updated { .. }) {
                    let _ = app.emit("catalog-updated", &out);
                }
                json!({ "catalog": out })
            }
            Err(e) => {
                log::warn!("remote catalog: {e}");
                json!({ "error": e.to_string() })
            }
        }
    })
}

#[tauri::command]
fn cancel_job(s: State<AppState>) {
    s.cancel.store(true, Ordering::SeqCst);
}

#[tauri::command]
fn update_events(s: State<AppState>, limit: Option<i64>) -> Result<Vec<Value>> {
    s.with(|c| releases::update_events(c, limit.unwrap_or(100)))
}

#[tauri::command]
fn mark_events_seen(s: State<AppState>) -> Result<usize> {
    s.with(releases::mark_events_seen)
}

// ---------- Escáner y cola de revisión (fase 3) ----------

#[tauri::command]
fn scan_repositories(app: AppHandle) -> Result<bool> {
    start_job(&app, "scan", |app, s, conn| {
        let fetcher = s.fetcher();
        let _ = app.emit("job-progress", json!({ "job": "scan", "done": 0, "total": 2, "current": native_hub_core::i18n::tr("búsqueda", "search") }));
        let sum = scanner::scan(conn, fetcher.as_ref(), &scanner::default_queries(native_hub_core::time::now_unix()));
        let _ = app.emit("job-progress", json!({ "job": "scan", "done": 1, "total": 3, "current": "GitLab" }));
        let gl = sync::scan_gitlab(conn, fetcher.as_ref());
        let _ = app.emit("job-progress", json!({ "job": "scan", "done": 2, "total": 3, "current": native_hub_core::i18n::tr("releases de los candidatos", "candidate releases") }));
        let probed = scanner::probe_candidates(conn, fetcher.as_ref(), 30).unwrap_or(0);
        let _ = conn.execute("INSERT INTO settings (key, value) VALUES ('last_scan', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value", [native_hub_core::time::now_iso()]);
        json!({ "scan": sum, "gitlab": gl, "probed": probed })
    })
}

#[tauri::command]
fn candidates(s: State<AppState>, status: Option<String>, source: Option<String>, limit: Option<i64>) -> Result<Value> {
    s.with(|c| {
        Ok(json!({
            "items": scanner::list_candidates_from(c, status.as_deref().unwrap_or("new"), source.as_deref(), limit.unwrap_or(200))?,
            "counts": scanner::candidate_counts(c)?,
            "bySource": sync::counts_by_source(c)?,
        }))
    })
}

#[tauri::command]
fn sync_recompendium(app: AppHandle) -> Result<bool> {
    start_job(&app, "sync", |app, s, conn| {
        let _ = app.emit("job-progress", json!({ "job": "sync", "done": 0, "total": 1, "current": "Recompendium" }));
        // A mano se vuelve a preguntar por el catálogo aunque sea de hoy (con ETag, cuesta poco).
        let sum = sync::sync_recompendium_with(conn, s.fetcher().as_ref(), 300, true);
        json!({ "sync": sum })
    })
}

#[tauri::command]
async fn approve_suggested(app: AppHandle, id: i64) -> Result<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<AppState>();
        let slug = s.with_mut(|c| sync::approve_suggested(c, id))?;
        if let Ok(conn) = s.job_conn() {
            let _ = releases::refresh_project(&conn, s.fetcher().as_ref(), &slug);
        }
        Ok(slug)
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))?
}

/// Aprueba en bloque los candidatos con datos sugeridos y después comprueba sus releases.
#[tauri::command]
fn approve_all_suggested(app: AppHandle, source: String) -> Result<usize> {
    let s = app.state::<AppState>();
    let slugs = s.with_mut(|c| sync::approve_all_suggested(c, &source))?;
    let n = slugs.len();
    let _ = start_job(&app, "refresh", move |app, s, conn| {
        let items: Vec<(String, String)> = slugs
            .iter()
            .filter_map(|sl| conn.query_row("SELECT slug, repo_url FROM projects WHERE slug = ?1", [sl], |r| Ok((r.get(0)?, r.get(1)?))).ok())
            .collect();
        let sum = releases::refresh_batch(conn, s.fetcher().as_ref(), &items, &s.cancel, |done, total, slug| {
            let _ = app.emit("job-progress", json!({ "job": "refresh", "done": done, "total": total, "current": slug }));
        });
        serde_json::to_value(sum).unwrap_or(Value::Null)
    });
    Ok(n)
}

// ---------- Automatización (fase 7) ----------

fn setting(c: &Connection, key: &str) -> Option<String> {
    c.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).ok()
}

fn hours_of(mode: &str) -> Option<i64> {
    match mode {
        "6h" => Some(6),
        "24h" => Some(24),
        _ => None,
    }
}

#[tauri::command]
fn automation_get(s: State<AppState>) -> Result<Value> {
    s.with(|c| {
        Ok(json!({
            "releases": setting(c, "auto_releases").unwrap_or_else(|| "24h".into()),
            "discover": setting(c, "auto_discover").unwrap_or_else(|| "24h".into()),
            "catalog": setting(c, "auto_catalog").unwrap_or_else(|| "24h".into()),
            "catalogStatus": remote::status(c)?,
            "lastScan": setting(c, "last_scan"),
            "lastSync": setting(c, "last_recompendium_sync"),
            "lastAutoRefresh": setting(c, "last_auto_refresh"),
        }))
    })
}

#[tauri::command]
fn automation_set(s: State<AppState>, releases: String, discover: String, catalog: Option<String>) -> Result<Value> {
    let catalog = catalog.unwrap_or_else(|| "24h".into());
    for v in [&releases, &discover, &catalog] {
        if !["off", "6h", "24h"].contains(&v.as_str()) {
            return Err(Error::Invalid(native_hub_core::t!("valor no válido: {v}", "invalid value: {v}")));
        }
    }
    s.with(|c| {
        for (k, v) in [("auto_releases", &releases), ("auto_discover", &discover), ("auto_catalog", &catalog)] {
            c.execute("INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value", [k, v.as_str()])?;
        }
        Ok(())
    })?;
    automation_get(s)
}

/// Cada 15 minutos mira si toca comprobar releases o buscar proyectos nuevos.
fn start_scheduler(app: AppHandle) {
    std::thread::spawn(move || {
        // Primera vuelta al cabo de un minuto, para no competir con el arranque.
        std::thread::sleep(std::time::Duration::from_secs(60));
        loop {
            let s = app.state::<AppState>();
            let now = native_hub_core::time::now_unix();
            let due = |key: &str, mode: &str| -> bool {
                let Some(h) = hours_of(mode) else { return false };
                let last = s.with(|c| Ok(setting(c, key))).ok().flatten().and_then(|v| native_hub_core::time::parse_iso(&v)).unwrap_or(0);
                now - last >= h * 3600
            };
            let (rel_mode, disc_mode) = s
                .with(|c| Ok((setting(c, "auto_releases").unwrap_or_else(|| "24h".into()), setting(c, "auto_discover").unwrap_or_else(|| "24h".into()))))
                .unwrap_or_else(|_| ("off".into(), "off".into()));
            let cat_mode = s.with(|c| Ok(setting(c, "auto_catalog"))).ok().flatten().unwrap_or_else(|| "24h".into());
            if !s.busy.load(Ordering::Relaxed) {
                if due("remote_catalog_checked_at", &cat_mode) {
                    let _ = catalog_remote_check(app.clone());
                } else if disc_mode != "off" && due("last_recompendium_sync", "24h") {
                    // Al arrancar (primera vuelta) y luego como mucho una vez al día: el catálogo
                    // público de Recompendium, con su caché local y petición condicional.
                    let _ = start_job(&app, "sync", |app, s, conn| {
                        let _ = app.emit("job-progress", json!({ "job": "sync", "done": 0, "total": 1, "current": "Recompendium" }));
                        let sum = sync::sync_recompendium(conn, s.fetcher().as_ref(), 300);
                        json!({ "sync": sum, "automatic": true })
                    });
                } else if due("last_auto_refresh", &rel_mode) {
                    let _ = s.with(|c| {
                        c.execute("INSERT INTO settings (key, value) VALUES ('last_auto_refresh', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value", [native_hub_core::time::now_iso()])?;
                        Ok(())
                    });
                    // Con token hay cuota de sobra; sin él, un lote prudente.
                    let limit = if token::get().is_some() { 1500 } else { 50 };
                    let _ = refresh_stale(app.clone(), Some(hours_of(&rel_mode).unwrap_or(24)), Some(limit));
                } else if due("last_scan", &disc_mode) {
                    let _ = start_job(&app, "scan", |app, s, conn| {
                        let f = s.fetcher();
                        let _ = app.emit("job-progress", json!({ "job": "scan", "done": 0, "total": 3, "current": native_hub_core::i18n::tr("búsqueda automática", "automatic search") }));
                        let gh = scanner::scan(conn, f.as_ref(), &scanner::default_queries(native_hub_core::time::now_unix()));
                        let _ = app.emit("job-progress", json!({ "job": "scan", "done": 1, "total": 3, "current": "GitLab" }));
                        let gl = sync::scan_gitlab(conn, f.as_ref());
                        let _ = app.emit("job-progress", json!({ "job": "scan", "done": 2, "total": 3, "current": "Recompendium" }));
                        let rc = sync::sync_recompendium(conn, f.as_ref(), 300);
                        let _ = conn.execute("INSERT INTO settings (key, value) VALUES ('last_scan', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value", [native_hub_core::time::now_iso()]);
                        json!({ "scan": gh, "gitlab": gl, "sync": rc, "automatic": true })
                    });
                }
            }
            std::thread::sleep(std::time::Duration::from_secs(15 * 60));
        }
    });
}

#[tauri::command]
async fn approve_candidate(app: AppHandle, approval: scanner::Approval) -> Result<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<AppState>();
        let slug = s.with_mut(|c| scanner::approve(c, &approval))?;
        // Comprobar enseguida su release para saber si es instalable.
        if let Ok(conn) = s.job_conn() {
            let _ = releases::refresh_project(&conn, s.fetcher().as_ref(), &slug);
        }
        Ok(slug)
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))?
}

#[tauri::command]
fn reject_candidate(s: State<AppState>, id: i64) -> Result<()> {
    s.with(|c| scanner::reject(c, id))
}

// ---------- Descargas (fase 4) ----------

/// Procesa la cola de descargas de una en una, en su propio hilo.
fn ensure_download_worker(app: &AppHandle) {
    let s = app.state::<AppState>();
    if s.dl_worker.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let s = app.state::<AppState>();
        let transport = download::UreqTransport::default();
        if let Ok(conn) = s.job_conn() {
            while let Ok(Some(id)) = download::next_queued(&conn) {
                let control = Arc::new(AtomicU8::new(download::RUN));
                s.dl_controls.lock().expect("controles").insert(id, control.clone());
                let _ = app.emit("download-progress", json!({ "id": id, "done": 0, "total": null, "bytesPerSec": 0 }));
                let state = download::run(&conn, &transport, id, &control, |p| {
                    let _ = app.emit("download-progress", &p);
                })
                .unwrap_or_else(|e| {
                    log::error!("download {id}: {e}");
                    "failed".into()
                });
                let error: Option<String> = conn.query_row("SELECT error FROM downloads WHERE id = ?1", [id], |r| r.get(0)).ok().flatten();
                match &error {
                    Some(e) => log::warn!("download {id}: {state}: {e}"),
                    None => log::info!("download {id}: {state}"),
                }
                s.dl_controls.lock().expect("controles").remove(&id);
                let follow = after_download(&app, &conn, id, &state);
                let _ = app.emit("download-finished", json!({ "id": id, "state": state }));
                if let AfterDownload::Install(slug) = follow {
                    let r = install_with_cleanup(&s, &conn, &slug);
                    let _ = app.emit(
                        "auto-install",
                        match &r {
                            Ok(v) => json!({ "slug": slug, "phase": "done", "state": v["state"], "zipRemoved": v["zipRemoved"] }),
                            Err(e) => json!({ "slug": slug, "phase": "failed", "error": e.to_string() }),
                        },
                    );
                }
            }
        }
        s.dl_worker.store(false, Ordering::SeqCst);
        // Si entró algo en la cola justo al terminar, volver a arrancar.
        if let Ok(conn) = s.job_conn() {
            if matches!(download::next_queued(&conn), Ok(Some(_))) {
                ensure_download_worker(&app);
            }
        }
    });
}

enum AfterDownload {
    Nothing,
    /// A file finished for a project that is not installed yet: install it now.
    Install(String),
}

/// What to do when a download ends. A finished file is installed straight away (a ZIP is
/// deleted once it is extracted). When an .exe, installer or other non-ZIP file fails (antivirus,
/// browser-style blocks, broken link), the Windows ZIP of the same official release is
/// queued instead, if the release has one.
fn after_download(app: &AppHandle, conn: &rusqlite::Connection, id: i64, state: &str) -> AfterDownload {
    let row: Option<(String, String, String)> = conn
        .query_row(
            "SELECT project, COALESCE(asset_name, ''), COALESCE(release_tag, '') FROM downloads WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .ok();
    let Some((slug, name, tag)) = row else { return AfterDownload::Nothing };
    // Los mods se quedan en la carpeta de descargas: cada uno se coloca a su manera.
    if slug.starts_with(native_hub_core::mods::DOWNLOAD_PREFIX) {
        return AfterDownload::Nothing;
    }
    let installed = conn.query_row("SELECT 1 FROM installations WHERE project = ?1", [&slug], |_| Ok(())).is_ok();
    if installed {
        return AfterDownload::Nothing;
    }
    let is_zip = name.to_lowercase().ends_with(".zip");
    match state {
        // Every finished file goes to the Library: a ZIP or tar is extracted, a portable .exe
        // or AppImage is copied into its folder, and an installer is registered (never run)
        // so the Library can offer to open it.
        "done" => {
            let archive = install::method_for(&name).is_archive();
            let _ = app.emit("auto-install", json!({ "slug": slug, "phase": "started", "archive": archive }));
            AfterDownload::Install(slug)
        }
        "failed" if !is_zip && !tag.is_empty() => {
            let s = app.state::<AppState>();
            let found = releases::zip_fallback(conn, s.fetcher().as_ref(), &slug, &tag);
            match found {
                Ok(Some((rel, zip))) => {
                    let zip_name = zip.name.clone();
                    let chosen = download::ChosenAsset { url: zip.url, name: zip.name, size: zip.size, sha256: zip.sha256, tag: rel.tag };
                    match download::enqueue_asset(conn, &s.downloads_dir, &slug, Some(chosen)) {
                        Ok(new_id) => {
                            log::info!("download {id} failed; trying the release ZIP instead: {zip_name} (download {new_id})");
                            let _ = app.emit("download-fallback", json!({ "slug": slug, "from": id, "to": new_id, "name": zip_name }));
                        }
                        Err(e) => log::warn!("download {id}: cannot queue the ZIP fallback: {e}"),
                    }
                }
                Ok(None) => log::info!("download {id} failed and release {tag} has no Windows ZIP"),
                Err(e) => log::warn!("download {id}: cannot look for a ZIP fallback: {e}"),
            }
            AfterDownload::Nothing
        }
        _ => AfterDownload::Nothing,
    }
}

/// Installs a downloaded project into the games folder; a ZIP is deleted once extracted.
fn install_with_cleanup(s: &AppState, conn: &rusqlite::Connection, slug: &str) -> Result<Value> {
    let root = s.install_root()?;
    std::fs::create_dir_all(&root).map_err(|e| Error::Invalid(native_hub_core::t!("no se puede crear la carpeta de juegos: {e}", "cannot create the games folder: {e}")))?;
    log::info!("install {slug} into {}", root.display());
    let r = install::install_and_clean(conn, slug, &root, &s.downloads_dir);
    match &r {
        Ok(v) if v["zipRemoved"] == true => log::info!("install {slug}: ZIP extracted and deleted"),
        Ok(_) => {}
        Err(e) => log::error!("install {slug}: {e}"),
    }
    r
}

#[tauri::command]
fn download_start(app: AppHandle, slug: String) -> Result<i64> {
    let s = app.state::<AppState>();
    let id = s.with(|c| download::enqueue(c, &s.downloads_dir, &slug))?;
    log::info!("download {id} queued for {slug}");
    ensure_download_worker(&app);
    Ok(id)
}

#[tauri::command]
async fn project_releases(app: AppHandle, slug: String) -> Result<Value> {
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<AppState>();
        let conn = s.job_conn()?;
        releases::project_releases(&conn, s.fetcher().as_ref(), &slug, 10)
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))?
}

/// Descarga un archivo elegido en el selector. La URL se comprueba contra las releases del
/// propio repositorio antes de ponerla en cola.
#[tauri::command]
async fn download_asset(app: AppHandle, slug: String, url: String) -> Result<i64> {
    let app2 = app.clone();
    let id = tauri::async_runtime::spawn_blocking(move || {
        let s = app2.state::<AppState>();
        let conn = s.job_conn()?;
        let (rel, asset) = releases::find_release_asset(&conn, s.fetcher().as_ref(), &slug, &url)?;
        download::enqueue_asset(
            &conn,
            &s.downloads_dir,
            &slug,
            Some(download::ChosenAsset { url: asset.url, name: asset.name, size: asset.size, sha256: asset.sha256, tag: rel.tag }),
        )
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))??;
    ensure_download_worker(&app);
    Ok(id)
}

// ---------- Añadir un repositorio de GitHub a mano ----------

/// Espacio libre en la unidad donde se guardan las descargas (la de punto de montaje más largo
/// que contiene la carpeta). `None` si el sistema no lo dice.
fn free_space(dir: &std::path::Path) -> Option<u64> {
    let dir = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let disks = sysinfo::Disks::new_with_refreshed_list();
    disks
        .list()
        .iter()
        .filter(|d| dir.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map(|d| d.available_space())
}

#[tauri::command]
async fn repo_preview(app: AppHandle, input: String) -> Result<Value> {
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<AppState>();
        let conn = s.job_conn()?;
        manual::preview(&conn, s.fetcher().as_ref(), &input, free_space(&s.downloads_dir))
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))?
}

/// Crea el proyecto y pone en la cola el archivo elegido. No se ejecuta nada: al terminar, la
/// descarga se instala como cualquier otra (un instalador solo se registra).
#[tauri::command]
async fn repo_add(app: AppHandle, request: manual::AddRequest) -> Result<Value> {
    let app2 = app.clone();
    let out = tauri::async_runtime::spawn_blocking(move || {
        let s = app2.state::<AppState>();
        let free = free_space(&s.downloads_dir);
        let added = s.with_mut(|c| manual::add(c, s.fetcher().as_ref(), &request, free))?;
        let id = s.with(|c| download::enqueue_asset(c, &s.downloads_dir, &added.slug, Some(added.chosen)))?;
        log::info!("manual add: {} (download {id})", added.slug);
        Ok::<_, Error>(json!({ "slug": added.slug, "game": added.game, "downloadId": id }))
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))??;
    ensure_download_worker(&app);
    Ok(out)
}

#[tauri::command]
fn repo_remove(s: State<AppState>, slug: String) -> Result<()> {
    s.with_mut(|c| manual::remove(c, &slug))
}

// ---------- Mods (Recompendium) ----------

#[tauri::command]
fn mods_list(s: State<AppState>, q: Option<String>) -> Result<Vec<Value>> {
    s.with(|c| mods::list(c, q.as_deref()))
}

#[tauri::command]
fn mod_get(s: State<AppState>, slug: String) -> Result<Value> {
    s.with(|c| mods::get(c, &slug))
}

#[tauri::command]
fn mods_for_game(s: State<AppState>, game: String) -> Result<Vec<Value>> {
    s.with(|c| mods::for_game(c, &game))
}

#[tauri::command]
fn mods_count_by_game(s: State<AppState>) -> Result<Value> {
    s.with(mods::count_by_game)
}

#[tauri::command]
async fn mod_releases(app: AppHandle, slug: String) -> Result<Value> {
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<AppState>();
        let conn = s.job_conn()?;
        mods::releases(&conn, s.fetcher().as_ref(), &slug, 10)
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))?
}

/// Descarga un archivo de una release oficial del mod (comprobado contra sus releases). Si
/// el mod necesita una recompilación que no está instalada, no descarga nada.
#[tauri::command]
async fn mod_download(app: AppHandle, slug: String, url: String) -> Result<i64> {
    let app2 = app.clone();
    let id = tauri::async_runtime::spawn_blocking(move || {
        let s = app2.state::<AppState>();
        let conn = s.job_conn()?;
        mods::enqueue(&conn, s.fetcher().as_ref(), &s.downloads_dir, &slug, &url)
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))??;
    log::info!("download {id} queued for a mod");
    ensure_download_worker(&app);
    Ok(id)
}

#[tauri::command]
fn downloads_list(s: State<AppState>) -> Result<Vec<Value>> {
    s.with(download::list)
}

fn signal(s: &AppState, id: i64, value: u8) -> bool {
    match s.dl_controls.lock().expect("controles").get(&id) {
        Some(c) => {
            c.store(value, Ordering::SeqCst);
            true
        }
        None => false,
    }
}

#[tauri::command]
fn download_pause(s: State<AppState>, id: i64) -> Result<()> {
    if !signal(&s, id, download::PAUSE) {
        s.with(|c| {
            c.execute("UPDATE downloads SET state = 'paused' WHERE id = ?1 AND state = 'queued'", [id])?;
            Ok(())
        })?;
    }
    Ok(())
}

#[tauri::command]
fn download_resume(app: AppHandle, id: i64) -> Result<()> {
    app.state::<AppState>().with(|c| download::resume(c, id))?;
    ensure_download_worker(&app);
    Ok(())
}

#[tauri::command]
fn download_cancel(s: State<AppState>, id: i64) -> Result<()> {
    if !signal(&s, id, download::CANCEL) {
        s.with(|c| download::cancel_idle(c, id))?;
    }
    Ok(())
}

#[tauri::command]
fn download_remove(s: State<AppState>, id: i64, delete_file: bool) -> Result<()> {
    s.with(|c| download::remove(c, &s.downloads_dir, id, delete_file))
}

#[tauri::command]
fn download_reveal(s: State<AppState>, id: i64) -> Result<()> {
    let path: String = s.with(|c| Ok(c.query_row("SELECT dest_path FROM downloads WHERE id = ?1 AND state = 'done'", [id], |r| r.get(0))?))?;
    tauri_plugin_opener::reveal_item_in_dir(&path).map_err(|e| Error::Invalid(e.to_string()))
}

// ---------- Instalación y biblioteca (fase 5) ----------

#[tauri::command]
fn install_root_get(s: State<AppState>) -> Result<Value> {
    let root = s.install_root()?;
    Ok(json!({ "path": root.to_string_lossy(), "default": root == s.default_install_root }))
}

#[tauri::command]
fn install_root_set(s: State<AppState>, path: Option<String>) -> Result<Value> {
    match path.filter(|p| !p.trim().is_empty()) {
        Some(p) => {
            let pb = PathBuf::from(&p);
            if !pb.is_absolute() {
                return Err(Error::Invalid(native_hub_core::i18n::tr("elige una carpeta completa", "choose a full folder path").into()));
            }
            std::fs::create_dir_all(&pb).map_err(|e| Error::Invalid(native_hub_core::t!("no se puede usar esa carpeta: {e}", "cannot use that folder: {e}")))?;
            s.with(|c| {
                c.execute("INSERT INTO settings (key, value) VALUES ('install_root', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value", [&p])?;
                Ok(())
            })?;
        }
        None => s.with(|c| {
            c.execute("DELETE FROM settings WHERE key = 'install_root'", [])?;
            Ok(())
        })?,
    }
    install_root_get(s)
}

#[tauri::command]
fn install_plan(s: State<AppState>, slug: String) -> Result<Value> {
    let root = s.install_root()?;
    s.with(|c| install::plan(c, &slug, &root))
}

#[tauri::command]
async fn install_project(app: AppHandle, slug: String) -> Result<Value> {
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<AppState>();
        let conn = s.job_conn()?;
        install_with_cleanup(&s, &conn, &slug)
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))?
}

#[tauri::command]
fn installations_list(s: State<AppState>) -> Result<Vec<Value>> {
    s.with(install::list)
}

#[tauri::command]
fn installation_set_exe(s: State<AppState>, id: i64, path: String) -> Result<Value> {
    s.with(|c| install::set_executable(c, id, std::path::Path::new(&path)))
}

/// Opens a game. With a linked Steam Deck, newer saves are brought from it first and the
/// game's saves are sent to it when the game closes.
#[tauri::command]
async fn installation_launch(app: AppHandle, id: i64) -> Result<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<AppState>();
        let slug: String = s.with(|c| Ok(c.query_row("SELECT project FROM installations WHERE id = ?1", [id], |r| r.get(0))?))?;
        savesync::before_launch(&app, &slug)?;
        let (exe, wd) = s.with(|c| install::launch_target(c, id))?;
        log::info!("launch installation {id}: {}", exe.display());
        let mut cmd = if native_hub_core::platform::is_linux() && native_hub_core::launch::is_windows_exe(&exe) {
            proton_command(&s, id, &exe, &wd)?
        } else {
            native_hub_core::launch::native_command(&exe, &wd)
        };
        let mut child = cmd
            .spawn()
            .map_err(|e| Error::Invalid(native_hub_core::t!("no se pudo abrir {}: {e}", "could not open {}: {e}", exe.display())))?;
        match s.with(|c| presence_games(c, Some(id))).map(|g| g.into_iter().next()) {
            Ok(Some(game)) => s.presence.launched(presence::Launch { game, pid: child.id() }),
            Ok(None) => log::warn!("discord presence: no data for installation {id}"),
            Err(e) => log::warn!("discord presence: no data for installation {id}: {e}"),
        }
        let data = savesync::data_dir(&s.db_path);
        native_hub_core::saves::mark_running(&data, &slug, child.id());
        let app2 = app.clone();
        std::thread::spawn(move || {
            let _ = child.wait();
            native_hub_core::saves::mark_closed(&data, &slug);
            savesync::after_close(&app2, &slug);
        });
        Ok(())
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))?
}

// ---------- «Add to Steam» (Linux / Steam Deck) ----------

/// Data folder without Tauri (for `--launch`): the same one Tauri uses for this identifier.
fn data_dir_headless() -> Option<PathBuf> {
    if let Some(root) = portable_root() {
        return Some(root.join("data"));
    }
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
    }?;
    Some(base.join(APP_IDENTIFIER))
}

const APP_IDENTIFIER: &str = "dev.nativehub.app";

/// Opens the installed game of `project` (as «Launch» does) and waits for it to close, so Steam
/// sees it running. Returns the exit code.
fn headless_launch(project: &str) -> i32 {
    let run = || -> Result<i32> {
        let dir = data_dir_headless().ok_or_else(|| Error::Invalid("no data folder".into()))?;
        let conn = db::open(&dir.join("native-hub.db"))?;
        let id: i64 = conn
            .query_row("SELECT id FROM installations WHERE project = ?1", [project], |r| r.get(0))
            .map_err(|_| Error::NotFound(native_hub_core::t!("{project} no está instalado en NATIVE HUB", "{project} is not installed in NATIVE HUB")))?;
        let (exe, wd) = install::launch_target(&conn, id)?;
        let mut cmd = if native_hub_core::platform::is_linux() && native_hub_core::launch::is_windows_exe(&exe) {
            proton_command_in(&conn, &dir, id, &exe, &wd)?
        } else {
            native_hub_core::launch::native_command(&exe, &wd)
        };
        drop(conn);
        let mut child = cmd.spawn().map_err(|e| Error::Invalid(native_hub_core::t!("no se pudo abrir {}: {e}", "could not open {}: {e}", exe.display())))?;
        // Its saves are not synced while it runs.
        native_hub_core::saves::mark_running(&dir, project, child.id());
        let status = child.wait();
        native_hub_core::saves::mark_closed(&dir, project);
        let status = status.map_err(|e| Error::Invalid(e.to_string()))?;
        Ok(status.code().unwrap_or(0))
    };
    match run() {
        Ok(code) => code,
        Err(e) => {
            eprintln!("NATIVE HUB: {e}");
            1
        }
    }
}

/// The program a Steam shortcut opens: the .AppImage when running from one.
fn own_executable() -> Result<PathBuf> {
    std::env::var_os("APPIMAGE").map(PathBuf::from).or_else(|| std::env::current_exe().ok()).ok_or_else(|| Error::Invalid("no executable".into()))
}

fn game_mode() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|v| v.eq_ignore_ascii_case("gamescope")) || std::env::var_os("SteamGamepadUI").is_some()
}

#[tauri::command]
fn steam_status() -> Value {
    let roots = native_hub_core::steam::steam_roots(&home());
    let users: usize = roots.iter().map(|r| native_hub_core::steam::user_dirs(r).len()).sum();
    json!({
        "supported": cfg!(any(windows, target_os = "linux")),
        "steamFound": !roots.is_empty(),
        "users": users,
        "running": native_hub_core::steam::steam_running(),
        "gameMode": game_mode(),
        "appImage": std::env::var_os("APPIMAGE").is_some(),
    })
}

/// Waits up to `secs` for Steam to close.
fn wait_steam_closed(secs: u64) -> bool {
    for _ in 0..secs * 2 {
        if !native_hub_core::steam::steam_running() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    !native_hub_core::steam::steam_running()
}

/// Adds NATIVE HUB (`installation` None) or an installed game to Steam, with artwork. Steam
/// must be closed: with `restart`, NATIVE HUB closes it, writes, and opens it again (desktop
/// mode only). Errors starting with "STEAM_RUNNING:" mean Steam is open.
#[tauri::command]
async fn steam_add(app: AppHandle, installation: Option<i64>, restart: bool) -> Result<Value> {
    tauri::async_runtime::spawn_blocking(move || add_to_steam(&app, installation, restart)).await.map_err(|e| Error::Invalid(e.to_string()))?
}

/// Blocking body of [`steam_add`] (also used when a game arrives from the PC).
fn add_to_steam(app: &AppHandle, installation: Option<i64>, restart: bool) -> Result<Value> {
    {
        let s = app.state::<AppState>();
        let root = native_hub_core::steam::steam_roots(&home()).into_iter().next().ok_or_else(|| Error::Invalid(native_hub_core::i18n::tr("no se ha encontrado Steam en este equipo", "Steam was not found on this computer").into()))?;
        let users = native_hub_core::steam::user_dirs(&root);
        let exe = own_executable()?;
        let start_dir = exe.parent().map(std::path::Path::to_path_buf).unwrap_or_default();
        let icon_png: &[u8] = include_bytes!("../icons/icon.png");
        let (shortcut, art) = match installation {
            None => (
                native_hub_core::steam::Shortcut { name: "NATIVE HUB".into(), exe: exe.clone(), start_dir, launch_options: String::new(), icon: None },
                native_hub_core::steam::artwork_from_icon(icon_png)?,
            ),
            Some(id) => {
                let (project, data, game_cover, screenshots): (String, Option<String>, Option<String>, Option<String>) = s.with(|c| {
                    Ok(c.query_row(
                        &format!(
                            "SELECT i.project, p.data, {}, g.screenshots FROM installations i LEFT JOIN projects p ON p.slug = i.project LEFT JOIN games g ON g.slug = p.game WHERE i.id = ?1",
                            query::EFFECTIVE_COVER
                        ),
                        [id],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                    )?)
                })?;
                let data: Value = data.and_then(|d| serde_json::from_str(&d).ok()).unwrap_or(Value::Null);
                let name = data["gameTitle"].as_str().unwrap_or(&project).to_owned();
                // The game's cover (the user's own if they set one), else the one in the catalog entry.
                let cover = game_cover.as_deref().or(data["cover"].as_str()).and_then(|c| cover::get(&s.covers_dir, s.images.as_ref(), "t_cover_big_2x", c).ok());
                // First screenshot (IGDB), for the wide capsule and the hero at the top of the game's page.
                let scene = screenshots
                    .and_then(|j| serde_json::from_str::<Vec<String>>(&j).ok())
                    .and_then(|ids| ids.into_iter().find(|i| cover::valid_image_id(i)))
                    .and_then(|i| cover::get(&s.covers_dir, s.images.as_ref(), "t_1080p", &i).ok());
                let art = match cover {
                    Some(bytes) => native_hub_core::steam::artwork_from_cover(&bytes, scene.as_deref())?,
                    None => native_hub_core::steam::artwork_from_icon(icon_png)?,
                };
                (native_hub_core::steam::Shortcut { name, exe: exe.clone(), start_dir, launch_options: format!("--launch {project}"), icon: None }, art)
            }
        };
        let was_running = native_hub_core::steam::steam_running();
        if was_running {
            if !restart {
                return Err(Error::Invalid("STEAM_RUNNING: Steam is open".into()));
            }
            if game_mode() {
                return Err(Error::Invalid(native_hub_core::i18n::tr(
                    "en el modo Juego Steam no se puede cerrar: hazlo desde el modo Escritorio",
                    "Steam cannot be closed in game mode: do it from desktop mode",
                ).into()));
            }
            log::info!("closing Steam to add a shortcut");
            let _ = native_hub_core::steam::hidden(std::process::Command::new(native_hub_core::steam::steam_program(&root)).arg("-shutdown"))
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();
            if !wait_steam_closed(40) {
                return Err(Error::Invalid(native_hub_core::i18n::tr("Steam no se ha cerrado; ciérralo tú y vuelve a probar", "Steam did not close; close it yourself and try again").into()));
            }
        }
        let id = native_hub_core::steam::add(&users, &shortcut, &art)?;
        log::info!("added to Steam: {} ({id}) for {} user(s)", shortcut.name, users.len());
        if was_running {
            let _ = std::process::Command::new(native_hub_core::steam::steam_program(&root)).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
        }
        Ok(json!({ "id": id, "name": shortcut.name, "users": users.len(), "restarted": was_running, "appImage": std::env::var_os("APPIMAGE").is_some() }))
    }
}

// ---------- Proton (Windows games on Linux / Steam Deck) ----------

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

/// Folder of the per-game Proton prefixes: next to the database.
fn prefixes_root(s: &AppState) -> PathBuf {
    s.db_path.parent().map(std::path::Path::to_path_buf).unwrap_or_default()
}

/// Proton build chosen for an installation: its own choice, or the general one from Settings.
fn proton_choice(c: &Connection, id: i64) -> Result<(String, Option<String>)> {
    let (slug, config): (String, Option<String>) = c.query_row("SELECT project, config FROM installations WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let own = config.and_then(|c| serde_json::from_str::<Value>(&c).ok()).and_then(|v| v["proton"].as_str().map(str::to_owned));
    Ok((slug, own.or_else(|| setting(c, "proton_build"))))
}

/// Command that opens a Windows program of an installation with Proton (or Wine), in the
/// game's own prefix.
fn proton_command(s: &AppState, id: i64, exe: &std::path::Path, wd: &std::path::Path) -> Result<std::process::Command> {
    let root = prefixes_root(s);
    s.with(|c| proton_command_in(c, &root, id, exe, wd))
}

fn proton_command_in(c: &Connection, data_dir: &std::path::Path, id: i64, exe: &std::path::Path, wd: &std::path::Path) -> Result<std::process::Command> {
    let (slug, wanted) = proton_choice(c, id)?;
    let tools = proton::Tools::detect(&home());
    let runner = tools.runner(wanted.as_deref()).ok_or_else(|| {
        Error::Invalid(native_hub_core::i18n::tr(
            "es un juego de Windows y no hay Proton instalado: instala Proton desde Steam (por ejemplo, Proton Experimental en la Biblioteca > Herramientas) o GE-Proton, y vuelve a probar",
            "it is a Windows game and Proton is not installed: install Proton from Steam (for example Proton Experimental in Library > Tools) or GE-Proton, and try again",
        ).into())
    })?;
    let prefix = proton::prefix_dir(data_dir, &slug);
    log::info!("launch installation {id} with {} (prefix {})", runner.label(), prefix.display());
    proton::command(&runner, exe, wd, &prefix).map_err(|e| Error::Invalid(native_hub_core::t!("no se pudo preparar Proton: {e}", "could not prepare Proton: {e}")))
}

/// What is installed to open Windows games, and what Settings has chosen.
#[tauri::command]
fn proton_status(s: State<AppState>) -> Result<Value> {
    let tools = proton::Tools::detect(&home());
    let selected = s.with(|c| Ok(setting(c, "proton_build")))?;
    let runner = tools.runner(selected.as_deref());
    Ok(json!({
        "supported": native_hub_core::platform::is_linux(),
        "protons": tools.protons,
        "recommended": tools.protons.first().map(|p| p.path.to_string_lossy().to_string()),
        "selected": selected,
        "umu": tools.umu.as_ref().map(|p| p.to_string_lossy().to_string()),
        "wine": tools.wine.as_ref().map(|p| p.to_string_lossy().to_string()),
        "steamFound": tools.steam_root.is_some(),
        "runner": runner.as_ref().map(|r| json!({"kind": r.kind(), "label": r.label()})),
        "prefixes": proton::prefix_dir(&prefixes_root(&s), "x").parent().map(|p| p.to_string_lossy().to_string()),
    }))
}

/// General Proton choice: a build path, "wine", or None for the recommended one.
#[tauri::command]
fn proton_set(s: State<AppState>, choice: Option<String>) -> Result<Value> {
    s.with(|c| {
        match choice.as_deref().filter(|v| !v.is_empty() && *v != "auto") {
            Some(v) => c.execute("INSERT INTO settings (key, value) VALUES ('proton_build', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value", [v])?,
            None => c.execute("DELETE FROM settings WHERE key = 'proton_build'", [])?,
        };
        Ok(())
    })?;
    proton_status(s)
}

/// Proton choice of one game (None: follow Settings).
#[tauri::command]
fn installation_set_proton(s: State<AppState>, id: i64, choice: Option<String>) -> Result<Value> {
    s.with(|c| {
        let config: Option<String> = c.query_row("SELECT config FROM installations WHERE id = ?1", [id], |r| r.get(0))?;
        let mut v = config.and_then(|c| serde_json::from_str::<Value>(&c).ok()).unwrap_or(json!({}));
        v["proton"] = choice.filter(|v| !v.is_empty() && v != "auto").map(Value::from).unwrap_or(Value::Null);
        c.execute("UPDATE installations SET config = ?2 WHERE id = ?1", rusqlite::params![id, v.to_string()])?;
        install::get(c, id)
    })
}

/// Opens the game's prefix folder (its "C:" drive is in pfx/drive_c).
#[tauri::command]
fn installation_open_prefix(s: State<AppState>, id: i64) -> Result<()> {
    let slug: String = s.with(|c| Ok(c.query_row("SELECT project FROM installations WHERE id = ?1", [id], |r| r.get(0))?))?;
    let dir = proton::prefix_dir(&prefixes_root(&s), &slug);
    let dir = if dir.join("pfx/drive_c").is_dir() { dir.join("pfx/drive_c") } else { dir };
    std::fs::create_dir_all(&dir).map_err(|e| Error::Invalid(e.to_string()))?;
    tauri_plugin_opener::open_path(&dir, None::<&str>).map_err(|e| Error::Invalid(e.to_string()))
}

/// What Discord shows for each installed game with an executable, and the folder its
/// processes run from.
fn presence_games(c: &Connection, only: Option<i64>) -> Result<Vec<presence::Game>> {
    let mut st = c.prepare(
        "SELECT i.id, i.project, i.install_dir, i.executable_path, p.name, g.title, COALESCE((SELECT image FROM custom_covers cc WHERE cc.game = g.slug), g.cover), COALESCE(pl.short, pl.name)
         FROM installations i
         LEFT JOIN projects p ON p.slug = i.project
         LEFT JOIN games g ON g.slug = p.game
         LEFT JOIN platforms pl ON pl.slug = g.platform
         WHERE i.executable_path IS NOT NULL AND (?1 IS NULL OR i.id = ?1)",
    )?;
    let rows = st.query_map([only], |r| {
        let (installation, project, dir, exe): (i64, String, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?);
        let (name, title, cover, platform): (Option<String>, Option<String>, Option<String>, Option<String>) = (r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?);
        let subtitle = match (name, platform) {
            (Some(n), Some(p)) => Some(format!("{n} · {p}")),
            (Some(n), None) => Some(n),
            (None, p) => p,
        };
        // Games installed with their own installer may live outside their NATIVE HUB folder:
        // then the executable's folder is what identifies the game's processes.
        let (dir, exe) = (PathBuf::from(dir), PathBuf::from(exe));
        let dir = if exe.starts_with(&dir) { dir } else { exe.parent().map(|p| p.to_path_buf()).unwrap_or(dir) };
        Ok(presence::Game { installation, title: title.unwrap_or(project), subtitle, cover, dir })
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// Installations whose game is running now.
#[tauri::command]
fn games_running(s: State<AppState>) -> Vec<i64> {
    s.presence.status().running
}

/// Installed games for the presence thread to look for among running processes.
fn presence_lister(app: AppHandle) -> presence::Lister {
    Box::new(move || {
        let Some(s) = app.try_state::<AppState>() else { return Vec::new() };
        s.with(|c| presence_games(c, None)).unwrap_or_else(|e| {
            log::warn!("discord presence: cannot list games: {e}");
            Vec::new()
        })
    })
}

/// On unless turned off in Settings: it only talks to the Discord app on this PC.
fn discord_config(c: &Connection) -> (bool, String) {
    let enabled = setting(c, "discord_presence").as_deref() != Some("off");
    let id = setting(c, "discord_app_id").filter(|v| !v.is_empty()).unwrap_or_else(|| presence::BUILT_IN_APP_ID.to_owned());
    (enabled, id)
}

#[tauri::command]
fn discord_get(s: State<AppState>) -> Result<Value> {
    let (enabled, app_id) = s.with(|c| Ok(discord_config(c)))?;
    let custom = s.with(|c| Ok(setting(c, "discord_app_id")))?;
    Ok(json!({
        "enabled": enabled,
        "builtIn": !presence::BUILT_IN_APP_ID.is_empty(),
        "appId": custom,
        "ready": !app_id.is_empty(),
        "status": s.presence.status(),
    }))
}

#[tauri::command]
fn discord_set(s: State<AppState>, enabled: bool, app_id: Option<String>) -> Result<Value> {
    let app_id = app_id.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
    if let Some(id) = &app_id
        && !presence::valid_app_id(id)
    {
        return Err(Error::Invalid(native_hub_core::i18n::tr("la Application ID de Discord son entre 17 y 20 cifras", "a Discord Application ID is 17 to 20 digits").into()));
    }
    let (enabled, id) = s.with(|c| {
        c.execute("INSERT INTO settings (key, value) VALUES ('discord_presence', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value", [if enabled { "on" } else { "off" }])?;
        match &app_id {
            Some(id) => c.execute("INSERT INTO settings (key, value) VALUES ('discord_app_id', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value", [id])?,
            None => c.execute("DELETE FROM settings WHERE key = 'discord_app_id'", [])?,
        };
        Ok(discord_config(c))
    })?;
    s.presence.configure(enabled, id);
    discord_get(s)
}

#[tauri::command]
fn installation_open_folder(s: State<AppState>, id: i64) -> Result<()> {
    let dir: String = s.with(|c| Ok(c.query_row("SELECT install_dir FROM installations WHERE id = ?1", [id], |r| r.get(0))?))?;
    tauri_plugin_opener::open_path(&dir, None::<&str>).map_err(|e| Error::Invalid(e.to_string()))
}

/// The «installer» is really the game: copy it into its folder and use it as the executable.
#[tauri::command]
fn installation_installer_is_game(s: State<AppState>, id: i64) -> Result<Value> {
    s.with(|c| install::installer_is_game(c, id))
}

#[tauri::command]
fn installation_run_installer(s: State<AppState>, id: i64) -> Result<()> {
    // Solo se llega aquí cuando el usuario lo confirma en la interfaz.
    let path = s.with(|c| install::installer_path(c, id))?;
    s.with(|c| {
        c.execute("INSERT INTO audit_log (action, subject, detail) VALUES ('run_installer', ?1, ?2)", rusqlite::params![id.to_string(), path.to_string_lossy()])?;
        Ok(())
    })?;
    if native_hub_core::platform::is_macos() && native_hub_core::launch::is_windows_exe(&path) {
        return Err(Error::Invalid(native_hub_core::i18n::tr("es un instalador de Windows y un Mac no puede abrirlo", "it is a Windows installer and a Mac cannot open it").into()));
    }
    if native_hub_core::platform::is_linux() && native_hub_core::launch::is_windows_exe(&path) {
        // On Linux a Windows installer runs with Proton, in the game's prefix; what it installs
        // ends up in that prefix (pfx/drive_c), where the executable is then chosen.
        let wd = path.parent().map(std::path::Path::to_path_buf).unwrap_or_default();
        proton_command(&s, id, &path, &wd)?.spawn().map_err(|e| Error::Invalid(native_hub_core::t!("no se pudo abrir el instalador: {e}", "could not open the installer: {e}")))?;
        return Ok(());
    }
    tauri_plugin_opener::open_path(&path, None::<&str>).map_err(|e| Error::Invalid(e.to_string()))
}

#[tauri::command]
fn installation_uninstall(s: State<AppState>, id: i64, delete_files: bool) -> Result<()> {
    let root = s.install_root()?;
    log::info!("uninstall installation {id} (delete files: {delete_files})");
    s.with(|c| install::uninstall(c, id, &root, delete_files))
}

// ---------- Importar algo que ya estaba instalado ----------

/// Mira una carpeta elegida por el usuario y propone a qué proyecto corresponde. No la toca.
#[tauri::command]
async fn installation_import_preview(app: AppHandle, path: String) -> Result<Value> {
    blocking(app, move |_, c, root| import::preview(c, std::path::Path::new(&path), root)).await
}

/// Datos de un proyecto elegido a mano en la búsqueda, para la vista previa de la importación.
#[tauri::command]
fn installation_import_target(s: State<AppState>, slug: String) -> Result<Value> {
    let root = s.install_root()?;
    s.with(|c| import::target(c, &slug, &root))
}

/// Lleva la carpeta a la de juegos y la registra. Solo se llega aquí tras confirmarlo el usuario.
#[tauri::command]
async fn installation_import(app: AppHandle, request: import::Request) -> Result<Value> {
    log::info!("import {} as {} ({:?})", request.source, request.project, request.mode);
    let r = blocking(app, move |_, c, root| import::import(c, &request, root)).await;
    if let Err(e) = &r {
        log::error!("import: {e}");
    }
    r
}

/// Busca en la carpeta de juegos lo que no está en la biblioteca y añade lo que se reconoce sin dudas.
#[tauri::command]
async fn installation_rescan(app: AppHandle) -> Result<Value> {
    let r = blocking(app, |s, c, root| {
        let mut v = import::rescan(c, root)?;
        // Files downloaded with NATIVE HUB that never reached the Library (before this,
        // only a ZIP was installed on its own; a single .exe stayed in Downloads).
        for slug in install::downloaded_not_installed(c)? {
            log::info!("rescan: installing the finished download of {slug}");
            match install_with_cleanup(s, c, &slug) {
                Ok(inst) => {
                    let d = &inst["projectData"];
                    let title = d["gameTitle"].as_str().or(d["name"].as_str()).unwrap_or(&slug).to_string();
                    if let Some(a) = v["added"].as_array_mut() {
                        a.push(json!({"project": slug, "title": title, "path": inst["installDir"], "state": inst["state"]}));
                    }
                }
                Err(e) => {
                    if let Some(a) = v["failed"].as_array_mut() {
                        a.push(json!({"path": slug, "error": e.to_string()}));
                    }
                }
            }
        }
        Ok(v)
    })
    .await;
    match &r {
        Ok(v) => log::info!("rescan: {} added, {} unknown, {} failed", v["added"].as_array().map_or(0, Vec::len), v["unknown"].as_array().map_or(0, Vec::len), v["failed"].as_array().map_or(0, Vec::len)),
        Err(e) => log::error!("rescan: {e}"),
    }
    r
}

#[tauri::command]
fn user_file_check(s: State<AppState>, slug: String, key: String, path: String, installation: Option<i64>) -> Result<Value> {
    s.with(|c| {
        let rule = install::adapter_rule(c, &slug, &key)?;
        let p = std::path::Path::new(&path);
        let res = install::validate_user_file(p, &rule)?;
        if let Some(id) = installation {
            install::record_user_file(c, id, &key, p, res["ok"].as_bool() == Some(true))?;
        }
        Ok(res)
    })
}

#[tauri::command]
fn user_files_list(s: State<AppState>, installation: i64) -> Result<Vec<Value>> {
    s.with(|c| install::user_files(c, installation))
}

// ---------- Actualizar lo instalado (fase 6) ----------

fn blocking<T: Send + 'static>(app: AppHandle, f: impl FnOnce(&AppState, &Connection, &std::path::Path) -> Result<T> + Send + 'static) -> impl std::future::Future<Output = Result<T>> {
    async move {
        tauri::async_runtime::spawn_blocking(move || {
            let s = app.state::<AppState>();
            let root = s.install_root()?;
            let conn = s.job_conn()?;
            f(&s, &conn, &root)
        })
        .await
        .map_err(|e| Error::Invalid(e.to_string()))?
    }
}

#[tauri::command]
async fn update_plan(app: AppHandle, id: i64) -> Result<Value> {
    blocking(app, move |_, c, root| update::plan(c, id, root)).await
}

#[tauri::command]
async fn update_apply(app: AppHandle, id: i64) -> Result<Value> {
    log::info!("apply update to installation {id}");
    blocking(app, move |_, c, root| update::apply(c, id, root)).await
}

#[tauri::command]
async fn update_rollback(app: AppHandle, id: i64) -> Result<Value> {
    log::info!("undo update of installation {id}");
    blocking(app, move |_, c, root| update::rollback(c, id, root)).await
}

#[tauri::command]
async fn update_discard(app: AppHandle, id: i64) -> Result<()> {
    blocking(app, move |_, c, root| update::discard(c, id, root)).await
}

// ---------- Token de GitHub ----------

#[tauri::command]
async fn set_github_token(app: AppHandle, value: String) -> Result<Value> {
    tauri::async_runtime::spawn_blocking(move || {
        let value = value.trim().to_owned();
        token::validate_format(&value)?;
        // Probar el token antes de guardarlo: /rate_limit no gasta cuota.
        let probe = UreqFetcher::new(Some(value.clone()));
        let r = native_hub_core::http::Fetcher::get(&probe, "https://api.github.com/rate_limit", None)?;
        if r.status != 200 {
            return Err(Error::Invalid(native_hub_core::t!("GitHub no acepta el token (HTTP {})", "GitHub does not accept the token (HTTP {})", r.status)));
        }
        token::set(&value)?;
        let s = app.state::<AppState>();
        *s.fetcher.write().expect("fetcher") = Arc::new(UreqFetcher::new(Some(value)));
        if let Some(rate) = r.rate {
            s.with(|c| native_hub_core::http::save_rate_limit(c, rate))?;
        }
        Ok(json!({ "ok": true, "rateLimit": r.rate }))
    })
    .await
    .map_err(|e| Error::Invalid(e.to_string()))?
}

// ---------- Log and error reports ----------

/// The interface reports every failed command here, so the log shows what the user saw.
#[tauri::command]
fn log_client_error(command: String, error: String) {
    log::warn!("{command}: {error}");
}

/// Text to paste in a bug report: versions, environment, the error (if any) and the end of
/// the log. Paths under the user's home folder are shortened to `~`.
#[tauri::command]
fn log_report(s: State<AppState>, error: Option<String>) -> Result<String> {
    use std::io::{Read, Seek, SeekFrom};
    let path = s.log_dir.join(format!("{LOG_FILE}.log"));
    let mut tail = String::new();
    if let Ok(mut f) = std::fs::File::open(&path) {
        let len = f.metadata().map(|m| m.len()).unwrap_or(0);
        let start = len.saturating_sub(LOG_TAIL_BYTES);
        if f.seek(SeekFrom::Start(start)).is_ok() {
            let mut buf = Vec::new();
            let _ = f.read_to_end(&mut buf);
            tail = String::from_utf8_lossy(&buf).into_owned();
            if start > 0 {
                // Drop the partial first line.
                tail = tail.split_once('\n').map(|(_, rest)| rest.to_owned()).unwrap_or(tail);
            }
        }
    }
    let catalog = s.with(catalog::loaded_version).ok().flatten().unwrap_or_default();
    let mut out = format!(
        "NATIVE HUB {} · {} {} · {} · catalog {}\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        if portable_root().is_some() { "portable" } else { "installed" },
        catalog,
    );
    if let Some(e) = error.filter(|e| !e.trim().is_empty()) {
        out.push_str(&format!("\nError: {e}\n"));
    }
    out.push_str("\n--- log ---\n");
    out.push_str(if tail.is_empty() { "(empty)\n" } else { &tail });
    Ok(redact_home(&out))
}

/// Replaces the user's home folder with `~` (the user name is often in it).
fn redact_home(text: &str) -> String {
    let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).unwrap_or_default();
    if home.len() < 3 {
        return text.to_owned();
    }
    let mut out = text.replace(&home, "~");
    // JSON-escaped Windows paths (C:\\Users\\name).
    let escaped = home.replace('\\', "\\\\");
    if escaped != home {
        out = out.replace(&escaped, "~");
    }
    out.replace(&home.replace('\\', "/"), "~")
}

#[tauri::command]
fn log_open_folder(s: State<AppState>) -> Result<()> {
    std::fs::create_dir_all(&s.log_dir).map_err(|e| Error::Invalid(e.to_string()))?;
    tauri_plugin_opener::open_path(&s.log_dir, None::<&str>).map_err(|e| Error::Invalid(e.to_string()))
}

// ---------- First run ----------

/// Whether the welcome guide has been completed (or skipped) in this install.
#[tauri::command]
fn onboarding_done(s: State<AppState>) -> Result<bool> {
    s.with(|c| Ok(setting(c, "onboarding_done").is_some()))
}

/// What the «What's new» window needs on startup: this version, the last version whose news
/// were shown (None before 1.4.0, when nothing was recorded), and whether this is a fresh
/// install (the welcome guide has not been completed), which never shows news.
#[tauri::command]
fn whats_new_state(app: AppHandle, s: State<AppState>) -> Result<Value> {
    let current = app.package_info().version.to_string();
    s.with(|c| {
        Ok(json!({
            "current": current,
            "lastSeen": setting(c, "whats_new_seen"),
            "fresh": setting(c, "onboarding_done").is_none(),
        }))
    })
}

/// Records that the news of `version` were shown (or that a fresh install starts there).
#[tauri::command]
fn whats_new_seen(s: State<AppState>, version: String) -> Result<()> {
    s.with(|c| {
        c.execute(
            "INSERT INTO settings (key, value) VALUES ('whats_new_seen', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [version],
        )?;
        Ok(())
    })
}

#[tauri::command]
fn onboarding_set(s: State<AppState>, done: bool) -> Result<()> {
    s.with(|c| {
        if done {
            c.execute(
                "INSERT INTO settings (key, value) VALUES ('onboarding_done', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                [native_hub_core::time::now_iso()],
            )?;
        } else {
            c.execute("DELETE FROM settings WHERE key = 'onboarding_done'", [])?;
        }
        Ok(())
    })
}

/// System this copy runs on, for the interface: "windows", "linux" or "macos", whether it is a
/// Steam Deck, and on a Mac its processor ("arm64" or "x86_64").
#[tauri::command]
fn platform_info() -> Value {
    json!({
        "os": native_hub_core::platform::native_os(),
        "arch": if native_hub_core::platform::is_macos() { Some(native_hub_core::platform::mac_host_arch()) } else { None },
        "steamDeck": native_hub_core::platform::is_steam_deck(),
        // Game mode on the Steam Deck (gamescope session): no mouse, the controller drives.
        "gameMode": std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|v| v.eq_ignore_ascii_case("gamescope")) || std::env::var_os("SteamGamepadUI").is_some(),
    })
}

/// Whether this copy runs in portable mode (it then only announces updates).
#[tauri::command]
fn is_portable() -> bool {
    portable_root().is_some()
}

/// Language of the messages returned by the backend ("en" or "es").
#[tauri::command]
fn set_language(lang: String) {
    native_hub_core::i18n::set_english(lang != "es");
}

#[tauri::command]
fn clear_github_token(s: State<AppState>) -> Result<()> {
    token::clear()?;
    *s.fetcher.write().expect("fetcher") = Arc::new(UreqFetcher::new(None));
    Ok(())
}

/// Portable mode: if a file named `portable` (or `portable.txt`) sits next to the executable,
/// everything is stored beside it: `data\` (database and downloads) and `Games\`.
/// On Linux, for the AppImage, "next to the executable" is next to the .AppImage file.
fn portable_root() -> Option<PathBuf> {
    let exe = std::env::var_os("APPIMAGE").map(PathBuf::from).or_else(|| std::env::current_exe().ok())?;
    let dir = exe.parent()?.to_path_buf();
    (dir.join("portable").exists() || dir.join("portable.txt").exists()).then_some(dir)
}

fn open_database(app: &tauri::App) -> std::result::Result<(Connection, PathBuf), Box<dyn std::error::Error>> {
    let dir = match portable_root() {
        Some(root) => root.join("data"),
        None => app.path().app_data_dir()?,
    };
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("native-hub.db");
    let mut conn = db::open(&path)?;
    let cat = catalog::parse(CATALOG_JSON)?;
    if catalog::import_if_newer(&mut conn, &cat)? {
        log::info!("catálogo {} importado ({} proyectos)", cat.generated_at, cat.projects.len());
    }
    Ok((conn, path))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // `--launch <project>`: open that game without the window (Steam shortcuts) and wait.
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--launch") {
        std::process::exit(headless_launch(args.get(i + 1).map(String::as_str).unwrap_or_default()));
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .register_asynchronous_uri_scheme_protocol("cover", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            let path = request.uri().path().to_owned();
            tauri::async_runtime::spawn_blocking(move || responder.respond(serve_cover(&app, &path)));
        })
        .setup(|app| {
            // Log file (also in release builds), so problems can be reported with
            // Settings › Log › "Copy" or the "Copy details" link next to any error.
            let log_dir = match portable_root() {
                Some(root) => root.join("data").join("logs"),
                None => app.path().app_log_dir()?,
            };
            let mut targets = vec![tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::Folder {
                path: log_dir.clone(),
                file_name: Some(LOG_FILE.into()),
            })];
            if cfg!(debug_assertions) {
                targets.push(tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::Stdout));
            }
            app.handle().plugin(
                tauri_plugin_log::Builder::new()
                    .targets(targets)
                    .level(log::LevelFilter::Info)
                    // ureq and rustls are very chatty at info level.
                    .level_for("ureq", log::LevelFilter::Warn)
                    .level_for("rustls", log::LevelFilter::Warn)
                    .max_file_size(1_000_000)
                    .rotation_strategy(tauri_plugin_log::RotationStrategy::KeepSome(2))
                    .timezone_strategy(tauri_plugin_log::TimezoneStrategy::UseLocal)
                    .build(),
            )?;
            let default_hook = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                log::error!("panic: {info}");
                default_hook(info);
            }));
            log::info!(
                "NATIVE HUB {} starting ({} {}, {})",
                env!("CARGO_PKG_VERSION"),
                std::env::consts::OS,
                std::env::consts::ARCH,
                if portable_root().is_some() { "portable" } else { "installed" }
            );
            let (conn, db_path) = open_database(app)?;
            download::recover(&conn)?;
            let portable = portable_root();
            let downloads_dir = match &portable {
                Some(root) => root.join("data").join("downloads"),
                None => app.path().app_local_data_dir()?.join("downloads"),
            };
            std::fs::create_dir_all(&downloads_dir)?;
            let covers_dir = match &portable {
                Some(root) => root.join("data").join("covers"),
                None => app.path().app_cache_dir()?.join("covers"),
            };
            let default_install_root = match &portable {
                Some(root) => root.join("Games"),
                // Linux / Steam Deck: ~/Games/NATIVE HUB (the usual place for games there; a
                // microSD card can be chosen in Settings). macOS: also ~/Games/NATIVE HUB
                // (Documents is a protected folder there and every game would ask for access).
                // Windows: Documents\NATIVE HUB.
                None if !cfg!(windows) => app.path().home_dir()?.join("Games").join("NATIVE HUB"),
                None => app.path().document_dir()?.join("NATIVE HUB"),
            };
            app.manage(deck::LinkState::default());
            app.manage(savesync::SyncState::default());
            native_hub_core::saves::clear_stale(&savesync::data_dir(&db_path));
            app.manage(AppState {
                db: Mutex::new(conn),
                db_path,
                fetcher: RwLock::new(Arc::new(UreqFetcher::new(token::get()))),
                busy: AtomicBool::new(false),
                cancel: Arc::new(AtomicBool::new(false)),
                downloads_dir,
                dl_controls: Mutex::new(HashMap::new()),
                dl_worker: AtomicBool::new(false),
                default_install_root,
                covers_dir,
                images: Arc::new(UreqImages::default()),
                log_dir,
                presence: presence::Presence::start(app.handle().clone(), presence_lister(app.handle().clone())),
            });
            {
                let s = app.state::<AppState>();
                let (enabled, id) = s.with(|c| Ok(discord_config(c)))?;
                s.presence.configure(enabled, id);
            }
            // Comprobación ligera en segundo plano de los proyectos menos recientes.
            let _ = refresh_stale(app.handle().clone(), Some(24), Some(STARTUP_REFRESH));
            start_scheduler(app.handle().clone());
            deck::init(app.handle());
            savesync::start(app.handle().clone());
            // The window is created here (not from tauri.conf.json) so that, in portable mode,
            // the WebView profile (theme, language, sound) also lives next to the executable.
            if let Some(cfg) = app.config().app.windows.iter().find(|w| w.label == "main") {
                let mut builder = tauri::WebviewWindowBuilder::from_config(app.handle(), cfg)?;
                if let Some(root) = &portable {
                    builder = builder.data_directory(root.join("data").join("webview"));
                }
                let window = builder.build()?;
                // The Steam Deck screen is 1280×800, smaller than the default window: fill it.
                if native_hub_core::platform::is_steam_deck() || game_mode() {
                    let _ = window.maximize();
                }
            }
            #[cfg(target_os = "linux")]
            gamepad::start(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            catalog_summary,
            mods_list,
            mod_get,
            mods_for_game,
            mods_count_by_game,
            mod_releases,
            mod_download,
            catalog_platforms,
            catalog_platform_projects,
            catalog_game,
            catalog_search,
            catalog_discover,
            catalog_home,
            catalog_games_lookup,
            catalog_remote_check,
            covers_cache_size,
            covers_clear_cache,
            game_cover_set,
            game_cover_reset,
            releases_status,
            refresh_project,
            refresh_stale,
            cancel_job,
            update_events,
            mark_events_seen,
            scan_repositories,
            candidates,
            approve_candidate,
            reject_candidate,
            repo_preview,
            repo_add,
            repo_remove,
            sync_recompendium,
            approve_suggested,
            approve_all_suggested,
            automation_get,
            automation_set,
            set_github_token,
            clear_github_token,
            set_language,
            is_portable,
            onboarding_done,
            onboarding_set,
            whats_new_state,
            whats_new_seen,
            log_client_error,
            log_report,
            log_open_folder,
            download_start,
            project_releases,
            download_asset,
            downloads_list,
            download_pause,
            download_resume,
            download_cancel,
            download_remove,
            download_reveal,
            install_root_get,
            install_root_set,
            install_plan,
            install_project,
            installations_list,
            installation_set_exe,
            installation_launch,
            platform_info,
            steam_status,
            steam_add,
            deck::deck_discover,
            deck::deck_pair,
            deck::decks_list,
            deck::deck_forget,
            deck::deck_send_plan,
            deck::deck_send,
            deck::receiver_status,
            deck::receiver_set,
            deck::receiver_pair_start,
            deck::receiver_pair_stop,
            deck::receiver_forget,
            savesync::saves_info,
            savesync::saves_settings,
            savesync::saves_set_enabled,
            savesync::saves_sync_now,
            savesync::installation_set_saves_path,
            savesync::saves_open_folder,
            proton_status,
            proton_set,
            installation_set_proton,
            installation_open_prefix,
            games_running,
            discord_get,
            discord_set,
            installation_open_folder,
            installation_run_installer,
            installation_installer_is_game,
            installation_uninstall,
            user_file_check,
            user_files_list,
            update_plan,
            update_apply,
            update_rollback,
            update_discard,
            installation_import_preview,
            installation_rescan,
            installation_import_target,
            installation_import,
        ])
        .run(tauri::generate_context!())
        .expect("error al iniciar NATIVE HUB");
}
