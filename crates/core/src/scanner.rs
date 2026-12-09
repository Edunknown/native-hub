//! Repository Scanner: busca en GitHub proyectos de recompilación y ports que todavía no
//! están en el catálogo y los deja en una cola de revisión.
//!
//! Nada entra solo en el catálogo: un candidato solo pasa a ser proyecto cuando alguien lo
//! aprueba y le asigna juego, plataforma y tipo.

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::http::{self, Fetcher};
use crate::releases::{self, Forge, Latest};
use crate::{Error, Result, text::fold, time};

/// Búsquedas que hace el escáner. Son a propósito concretas: mejor pocos candidatos buenos.
///
/// No llevan fecha: `scan` añade a cada una la ventana `pushed:` que le toca (ver
/// [`ScanState`]), así que una búsqueda nunca se queda en la primera página de resultados.
pub fn default_queries(_now_unix: i64) -> Vec<(String, &'static str)> {
    vec![
        ("topic:static-recompilation".into(), "tema static-recompilation"),
        ("topic:recompilation".into(), "tema recompilation"),
        ("topic:n64-recomp".into(), "tema n64-recomp"),
        ("topic:xenon-recomp".into(), "tema xenon-recomp"),
        ("recomp in:name".into(), crate::i18n::tr("«recomp» en el nombre", "\"recomp\" in the name")),
        ("recomp in:description".into(), crate::i18n::tr("«recomp» en la descripción", "\"recomp\" in the description")),
        ("\"pc port\" in:description".into(), crate::i18n::tr("«pc port» en la descripción", "\"pc port\" in the description")),
        ("\"native pc port\" in:description".into(), crate::i18n::tr("«native pc port» en la descripción", "\"native pc port\" in the description")),
        ("\"static recompilation\" in:description".into(), crate::i18n::tr("«static recompilation» en la descripción", "\"static recompilation\" in the description")),
        ("\"decompilation\" \"pc port\" in:description".into(), crate::i18n::tr("decompilación y port a PC", "decompilation and PC port")),
    ]
}

#[derive(Debug, Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanSummary {
    pub queries: usize,
    /// Páginas de resultados leídas.
    pub pages: usize,
    pub seen: usize,
    pub already_known: usize,
    pub new_candidates: usize,
    /// Búsquedas que quedan a medias y siguen en la próxima pasada (cuota agotada).
    pub pending: usize,
    pub errors: Vec<String>,
}

/// Resultados por página (el máximo de GitHub).
const PER_PAGE: usize = 100;
/// GitHub no devuelve más de 1000 resultados por búsqueda: 10 páginas de 100.
const MAX_PAGES: u32 = 10;
/// Primera pasada de las búsquedas de texto: proyectos con actividad en los últimos 120 días.
/// Las de temas (`topic:`) son pequeñas y la primera vez se leen enteras.
const FIRST_WINDOW_DAYS: i64 = 120;
/// Margen al continuar desde la última pasada completa: GitHub tarda en indexar los cambios.
const OVERLAP_DAYS: i64 = 3;
/// Primer día con repositorios en GitHub (2008-01-01), para las búsquedas sin ventana.
pub const GITHUB_EPOCH_DAY: i64 = 13_879;

/// Un tramo de fechas (`pushed:desde..hasta`, en días Unix) y la página por la que va.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Window {
    from: i64,
    to: i64,
    page: u32,
}

/// Estado de una búsqueda entre pasadas, guardado en `settings` (`scan_state`).
///
/// Antes el escáner leía solo la primera página (50 resultados ordenados por actividad) de
/// búsquedas con miles de resultados, así que casi todo quedaba fuera. Ahora cada búsqueda
/// recorre todas sus páginas; si pasa de 1000 resultados (el límite de GitHub) parte su
/// tramo de fechas en dos y lee cada mitad; y si se agota la cuota, sigue donde lo dejó en
/// la pasada siguiente. Cuando termina, la próxima pasada solo mira lo que cambió desde
/// entonces.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct QueryState {
    /// Día en que empezó la última pasada completa.
    done_day: Option<i64>,
    /// Día en que empezó la pasada en curso.
    run_day: Option<i64>,
    /// Tramos que faltan; se lee el último.
    todo: Vec<Window>,
}

type ScanState = std::collections::HashMap<String, QueryState>;

fn load_state(conn: &Connection) -> ScanState {
    conn.query_row("SELECT value FROM settings WHERE key = 'scan_state'", [], |r| r.get::<_, String>(0))
        .optional()
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_state(conn: &Connection, state: &ScanState) -> Result<()> {
    conn.execute(
        "INSERT INTO settings (key, value) VALUES ('scan_state', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![serde_json::to_string(state)?],
    )?;
    Ok(())
}

fn day(d: i64) -> String {
    time::iso(d * 86_400)[..10].to_owned()
}

/// URL de una página de búsqueda con su tramo de fechas.
pub fn search_url(q: &str, from: i64, to: i64, page: u32) -> String {
    let full = format!("{q} pushed:{}..{}", day(from), day(to));
    format!(
        "https://api.github.com/search/repositories?q={}&sort=updated&order=desc&per_page={PER_PAGE}&page={page}",
        urlencoding::encode(&full)
    )
}

fn known(conn: &Connection, repo_url: &str) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM projects WHERE LOWER(repo_url) = LOWER(?1)
             UNION ALL SELECT 1 FROM scan_candidates WHERE LOWER(repo_url) = LOWER(?1) LIMIT 1",
            params![repo_url],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// Guarda un resultado de búsqueda como candidato si no se conoce ya.
fn record(conn: &Connection, item: &Value, reason: &str, sum: &mut ScanSummary) {
    sum.seen += 1;
    let Some(repo_url) = item["html_url"].as_str() else { return };
    match known(conn, repo_url) {
        Ok(true) => {
            sum.already_known += 1;
            return;
        }
        Ok(false) => {}
        Err(e) => {
            sum.errors.push(e.to_string());
            return;
        }
    }
    let topics = item["topics"].as_array().map(|t| t.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(","));
    let ins = conn.execute(
        "INSERT OR IGNORE INTO scan_candidates
           (repo_url, host, full_name, description, stars, language, topics, created_at, pushed_at, is_fork, archived, reason)
         VALUES (?1, 'github', ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            repo_url,
            item["full_name"].as_str(),
            item["description"].as_str(),
            item["stargazers_count"].as_i64(),
            item["language"].as_str(),
            topics,
            item["created_at"].as_str(),
            item["pushed_at"].as_str(),
            item["fork"].as_bool(),
            item["archived"].as_bool(),
            reason,
        ],
    );
    match ins {
        Ok(n) => sum.new_candidates += n,
        Err(e) => sum.errors.push(e.to_string()),
    }
}

/// Ejecuta las búsquedas y guarda los candidatos nuevos.
pub fn scan(conn: &Connection, f: &dyn Fetcher, queries: &[(String, &str)]) -> ScanSummary {
    scan_at(conn, f, queries, time::now_unix())
}

/// `scan` con la fecha actual como parámetro (para las pruebas).
pub fn scan_at(conn: &Connection, f: &dyn Fetcher, queries: &[(String, &str)], now_unix: i64) -> ScanSummary {
    let mut sum = ScanSummary::default();
    let mut state = load_state(conn);
    let today = now_unix.div_euclid(86_400);
    let mut quota_out = false;
    for (q, reason) in queries {
        sum.queries += 1;
        let st = state.entry(q.clone()).or_default();
        if quota_out {
            if !st.todo.is_empty() {
                sum.pending += 1;
            }
            continue;
        }
        if st.todo.is_empty() {
            let from = match st.done_day {
                Some(d) => d - OVERLAP_DAYS,
                None if q.starts_with("topic:") => GITHUB_EPOCH_DAY,
                None => today - FIRST_WINDOW_DAYS,
            };
            st.run_day = Some(today);
            st.todo.push(Window { from, to: today, page: 1 });
        }
        while let Some(w) = st.todo.last().cloned() {
            let resp = match f.get(&search_url(q, w.from, w.to, w.page), None) {
                Ok(r) if r.status == 200 => r,
                Ok(r) => {
                    if r.status == 403 || r.status == 429 {
                        // Cuota de búsqueda agotada: no insistir; se sigue en la próxima pasada.
                        quota_out = true;
                        sum.errors.push(crate::t!(
                            "{reason}: cuota de búsqueda de GitHub agotada; se sigue en la próxima búsqueda",
                            "{reason}: GitHub search quota used up; it continues on the next search"
                        ));
                    } else {
                        sum.errors.push(format!("{reason}: HTTP {}", r.status));
                    }
                    break;
                }
                Err(e) => {
                    sum.errors.push(format!("{reason}: {e}"));
                    break;
                }
            };
            sum.pages += 1;
            let body: Value = match serde_json::from_str(&resp.body) {
                Ok(v) => v,
                Err(e) => {
                    sum.errors.push(format!("{reason}: {e}"));
                    break;
                }
            };
            // Más de 1000 resultados: GitHub no deja llegar al final. Se parte el tramo en dos
            // (primero el reciente) y se vuelve a empezar por la página 1.
            let total = body["total_count"].as_u64().unwrap_or(0);
            if w.page == 1 && total > u64::from(MAX_PAGES) * PER_PAGE as u64 && w.to > w.from {
                let mid = w.from + (w.to - w.from) / 2;
                st.todo.pop();
                st.todo.push(Window { from: w.from, to: mid, page: 1 });
                st.todo.push(Window { from: mid + 1, to: w.to, page: 1 });
                continue;
            }
            let items = body["items"].as_array().cloned().unwrap_or_default();
            for item in &items {
                record(conn, item, reason, &mut sum);
            }
            let last = st.todo.last_mut().expect("tramo actual");
            if items.len() < PER_PAGE || w.page >= MAX_PAGES {
                st.todo.pop();
            } else {
                last.page += 1;
            }
        }
        if st.todo.is_empty() {
            st.done_day = st.run_day.take();
        } else {
            sum.pending += 1;
        }
    }
    if let Err(e) = save_state(conn, &state) {
        sum.errors.push(e.to_string());
    }
    let _ = conn.execute(
        "INSERT INTO audit_log (action, subject, detail) VALUES ('scan', NULL, ?1)",
        params![serde_json::to_string(&sum).unwrap_or_default()],
    );
    sum
}

/// Comprueba si los candidatos pendientes tienen release con ejecutable Windows.
pub fn probe_candidates(conn: &Connection, f: &dyn Fetcher, limit: i64) -> Result<usize> {
    let rows: Vec<(i64, String)> = {
        let mut st = conn.prepare(
            "SELECT id, repo_url FROM scan_candidates WHERE status = 'new' AND release_checked_at IS NULL
             ORDER BY COALESCE(stars, 0) DESC LIMIT ?1",
        )?;
        st.query_map(params![limit], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?
    };
    let mut n = 0;
    for (id, url) in rows {
        if !http::github_quota_ok(conn, time::now_unix(), 10)? {
            break;
        }
        let Some(forge) = Forge::from_repo_url(&url) else { continue };
        let (tag, win) = match releases::fetch_latest(conn, f, &forge)? {
            Latest::Release(r) => {
                let w = releases::pick_windows_asset(&r.assets, None).asset.map(|a| a.name.clone());
                (Some(r.tag), w)
            }
            _ => (None, None),
        };
        conn.execute(
            "UPDATE scan_candidates SET release_tag = ?2, windows_asset = ?3, release_checked_at = ?4 WHERE id = ?1",
            params![id, tag, win, time::now_iso()],
        )?;
        n += 1;
    }
    Ok(n)
}

pub fn list_candidates(conn: &Connection, status: &str, limit: i64) -> Result<Vec<Value>> {
    list_candidates_from(conn, status, None, limit)
}

/// Candidatos de una fuente concreta (`github-search`, `gitlab-search`, `recompendium`) o de todas.
pub fn list_candidates_from(conn: &Connection, status: &str, source: Option<&str>, limit: i64) -> Result<Vec<Value>> {
    let mut st = conn.prepare(
        "SELECT id, repo_url, full_name, description, stars, language, topics, created_at, pushed_at,
                is_fork, archived, reason, release_tag, windows_asset, release_checked_at, status, detected_at, project_slug,
                (SELECT game FROM projects WHERE slug = project_slug), source, suggestion
         FROM scan_candidates WHERE status = ?1 AND (?3 IS NULL OR source = ?3) AND repo_url NOT LIKE '%#%'
         ORDER BY windows_asset IS NULL, COALESCE(stars, 0) DESC, id LIMIT ?2",
    )?;
    let abandoned_before = time::iso(time::now_unix() - 365 * 86_400);
    let rows = st.query_map(params![status, limit, source], |r| {
        let pushed: Option<String> = r.get(8)?;
        Ok(json!({
            "id": r.get::<_, i64>(0)?,
            "repoUrl": r.get::<_, String>(1)?,
            "fullName": r.get::<_, String>(2)?,
            "description": r.get::<_, Option<String>>(3)?,
            "stars": r.get::<_, Option<i64>>(4)?,
            "language": r.get::<_, Option<String>>(5)?,
            "topics": r.get::<_, Option<String>>(6)?.map(|t| t.split(',').map(str::to_owned).collect::<Vec<_>>()).unwrap_or_default(),
            "createdAt": r.get::<_, Option<String>>(7)?,
            "abandoned": pushed.as_deref().is_some_and(|p| p < abandoned_before.as_str()),
            "pushedAt": pushed,
            "isFork": r.get::<_, Option<bool>>(9)?.unwrap_or(false),
            "archived": r.get::<_, Option<bool>>(10)?.unwrap_or(false),
            "reason": r.get::<_, String>(11)?,
            "releaseTag": r.get::<_, Option<String>>(12)?,
            "windowsAsset": r.get::<_, Option<String>>(13)?,
            "releaseChecked": r.get::<_, Option<String>>(14)?.is_some(),
            "status": r.get::<_, String>(15)?,
            "detectedAt": r.get::<_, String>(16)?,
            "projectSlug": r.get::<_, Option<String>>(17)?,
            "projectGame": r.get::<_, Option<String>>(18)?,
            "source": r.get::<_, String>(19)?,
            "suggestion": r.get::<_, Option<String>>(20)?.and_then(|s| serde_json::from_str::<Value>(&s).ok()),
        }))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn candidate_counts(conn: &Connection) -> Result<Value> {
    let mut st = conn.prepare("SELECT status, COUNT(*) FROM scan_candidates WHERE repo_url NOT LIKE '%#%' GROUP BY status")?;
    let mut out = json!({"new": 0, "approved": 0, "rejected": 0});
    for row in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
        let (k, v) = row?;
        out[k] = json!(v);
    }
    Ok(out)
}

pub fn reject(conn: &Connection, id: i64) -> Result<()> {
    let n = conn.execute(
        "UPDATE scan_candidates SET status = 'rejected', reviewed_at = datetime('now') WHERE id = ?1 AND status = 'new'",
        params![id],
    )?;
    if n == 0 {
        return Err(Error::NotFound(format!("candidato {id} pendiente")));
    }
    conn.execute("INSERT INTO audit_log (action, subject) VALUES ('candidate_reject', ?1)", params![id.to_string()])?;
    Ok(())
}

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Approval {
    pub candidate_id: i64,
    /// Juego existente…
    pub game: Option<String>,
    /// …o uno nuevo con este título.
    pub new_game_title: Option<String>,
    pub platform: String,
    pub kind: String,
    pub name: Option<String>,
}

const KINDS: &[&str] = &["static_recomp", "decomp_port", "engine_reimpl", "source_port", "native_layer", "fan_remake", "decompilation", "other"];

pub(crate) fn slugify(s: &str) -> String {
    fold(s).replace(' ', "-")
}

/// Aprueba un candidato: crea (si hace falta) el juego y el proyecto, ambos de origen local.
/// El proyecto queda como «en desarrollo» hasta que se compruebe su release.
pub fn approve(conn: &mut Connection, a: &Approval) -> Result<String> {
    if !KINDS.contains(&a.kind.as_str()) {
        return Err(Error::Invalid(format!("tipo desconocido: {}", a.kind)));
    }
    let tx = conn.transaction()?;
    let platform_ok = tx.query_row("SELECT 1 FROM platforms WHERE slug = ?1", params![a.platform], |_| Ok(())).optional()?.is_some();
    if !platform_ok {
        return Err(Error::Invalid(format!("plataforma desconocida: {}", a.platform)));
    }
    let (repo_url, full_name, description, stars, created, pushed, is_fork): (String, String, Option<String>, Option<i64>, Option<String>, Option<String>, Option<bool>) = tx
        .query_row(
            "SELECT repo_url, full_name, description, stars, created_at, pushed_at, is_fork FROM scan_candidates WHERE id = ?1 AND status = 'new'",
            params![a.candidate_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
        )
        .optional()?
        .ok_or_else(|| Error::NotFound(format!("candidato {} pendiente", a.candidate_id)))?;

    let (game_slug, game_title) = match (&a.game, &a.new_game_title) {
        (Some(g), _) => {
            let title: String = tx
                .query_row("SELECT title FROM games WHERE slug = ?1", params![g], |r| r.get(0))
                .optional()?
                .ok_or_else(|| Error::NotFound(crate::t!("juego {g}", "game {g}")))?;
            (g.clone(), title)
        }
        (None, Some(t)) if !t.trim().is_empty() => {
            let base = slugify(t);
            let mut slug = base.clone();
            let mut n = 2;
            while tx.query_row("SELECT 1 FROM games WHERE slug = ?1", params![slug], |_| Ok(())).optional()?.is_some() {
                slug = format!("{base}-{n}");
                n += 1;
            }
            tx.execute(
                "INSERT INTO games (slug, title, platform, year, igdb, search, origin) VALUES (?1, ?2, ?3, NULL, NULL, ?4, 'local')",
                params![slug, t.trim(), a.platform, fold(t)],
            )?;
            (slug, t.trim().to_owned())
        }
        _ => return Err(Error::Invalid(crate::i18n::tr("falta el juego", "the game is missing").into())),
    };

    let (owner, repo) = full_name.split_once('/').unwrap_or((&full_name, &full_name));
    let name = a.name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| repo.to_owned());
    let slug = {
        let base = slugify(&full_name.replace('/', " "));
        let mut s = base.clone();
        let mut n = 2;
        while tx.query_row("SELECT 1 FROM projects WHERE slug = ?1", params![s], |_| Ok(())).optional()?.is_some() {
            s = format!("{base}-{n}");
            n += 1;
        }
        s
    };
    let data = json!({
        "slug": slug, "game": game_slug, "gameTitle": game_title, "games": [game_slug], "platform": a.platform,
        "name": name, "developers": owner, "kind": a.kind, "devStatus": "unknown",
        "abandoned": false, "takedown": false, "forkOf": if is_fork == Some(true) { json!("(fork según GitHub)") } else { Value::Null },
        "toolchain": null,
        "repo": {"host": if repo_url.starts_with("https://gitlab.com/") { "gitlab" } else { "github" }, "owner": owner, "name": repo}, "repoUrl": repo_url, "repoMovedFrom": null, "homepage": null,
        "repoExists": true, "release": null, "windowsAsset": null, "hasWindowsExecutable": null, "listing": "in_development",
        "summary": description, "requirementsText": null, "requirements": null, "tags": [],
        "stars": stars, "createdAt": created, "pushedAt": pushed, "license": null,
        "source": "escáner (aprobado)", "checkedAt": null,
    });
    tx.execute(
        "INSERT INTO projects (slug, game, platform, name, developers, kind, dev_status, listing, has_windows_exe,
            takedown, abandoned, repo_url, created_at, stars, search, data, origin)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'unknown', 'in_development', NULL, 0, 0, ?7, ?8, ?9, ?10, ?11, 'local')",
        params![slug, game_slug, a.platform, name, owner, a.kind, repo_url, created, stars, fold(&format!("{name} {owner} {repo}")), serde_json::to_string(&data)?],
    )?;
    tx.execute("INSERT INTO project_games (project, game) VALUES (?1, ?2)", params![slug, game_slug])?;
    tx.execute(
        "UPDATE scan_candidates SET status = 'approved', reviewed_at = datetime('now'), project_slug = ?2 WHERE id = ?1",
        params![a.candidate_id, slug],
    )?;
    tx.execute("INSERT INTO audit_log (action, subject, detail) VALUES ('candidate_approve', ?1, ?2)", params![slug, repo_url])?;
    tx.commit()?;
    Ok(slug)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Mutex;

    use super::*;
    use crate::db;
    use crate::http::Response;

    /// Doble de red: responde por URL y apunta las que se piden.
    #[derive(Default)]
    struct Fake {
        routes: Mutex<HashMap<String, (u16, String)>>,
        asked: Mutex<Vec<String>>,
    }
    impl Fake {
        fn route(&self, url: String, status: u16, body: String) {
            self.routes.lock().unwrap().insert(url, (status, body));
        }
    }
    impl Fetcher for Fake {
        fn get(&self, url: &str, _etag: Option<&str>) -> Result<Response> {
            self.asked.lock().unwrap().push(url.to_owned());
            let (status, body) = self.routes.lock().unwrap().get(url).cloned().unwrap_or((404, "{}".into()));
            Ok(Response { status, etag: None, body, rate: None, last_modified: None })
        }
    }

    fn page(total: usize, names: impl IntoIterator<Item = String>) -> String {
        let items: Vec<Value> = names
            .into_iter()
            .map(|n| json!({ "html_url": format!("https://github.com/{n}"), "full_name": n, "stargazers_count": 4 }))
            .collect();
        json!({ "total_count": total, "items": items }).to_string()
    }
    fn filler(prefix: &str, n: usize) -> Vec<String> {
        (0..n).map(|i| format!("{prefix}/repo{i}")).collect()
    }

    // 29 nov 2026, 12:00 UTC
    const NOW: i64 = 1_795_953_600;
    const TODAY: i64 = NOW / 86_400;

    fn q() -> Vec<(String, &'static str)> {
        vec![("recomp in:name".into(), "recomp")]
    }

    #[test]
    fn reads_every_page_not_only_the_first() {
        let conn = db::open_in_memory().unwrap();
        let f = Fake::default();
        let from = TODAY - FIRST_WINDOW_DAYS;
        // Antes solo se leía la primera página: el proyecto de la segunda no llegaba nunca.
        f.route(search_url("recomp in:name", from, TODAY, 1), 200, page(101, filler("a", 100)));
        f.route(search_url("recomp in:name", from, TODAY, 2), 200, page(101, ["kirakazeshin/DragonQuest8Recomp-3DS".to_owned()]));
        let sum = scan_at(&conn, &f, &q(), NOW);
        assert_eq!((sum.pages, sum.new_candidates, sum.pending), (2, 101, 0), "{sum:?}");
        assert!(known(&conn, "https://github.com/kirakazeshin/DragonQuest8Recomp-3DS").unwrap());
        let st = load_state(&conn);
        assert_eq!(st["recomp in:name"].done_day, Some(TODAY));
        assert!(st["recomp in:name"].todo.is_empty());
    }

    #[test]
    fn splits_the_dates_when_there_are_more_than_1000_results() {
        let conn = db::open_in_memory().unwrap();
        let f = Fake::default();
        let from = TODAY - FIRST_WINDOW_DAYS;
        let mid = from + (TODAY - from) / 2;
        f.route(search_url("recomp in:name", from, TODAY, 1), 200, page(1500, filler("x", 100)));
        f.route(search_url("recomp in:name", mid + 1, TODAY, 1), 200, page(2, filler("new", 2)));
        f.route(search_url("recomp in:name", from, mid, 1), 200, page(1, filler("old", 1)));
        let sum = scan_at(&conn, &f, &q(), NOW);
        // La página que se partió no cuenta como vista: se vuelve a leer por mitades.
        assert_eq!((sum.pages, sum.seen, sum.new_candidates), (3, 3, 3), "{sum:?}");
        let asked = f.asked.lock().unwrap().clone();
        assert_eq!(asked[1], search_url("recomp in:name", mid + 1, TODAY, 1), "primero el tramo reciente");
    }

    #[test]
    fn resumes_where_it_stopped_after_the_quota_runs_out() {
        let conn = db::open_in_memory().unwrap();
        let f = Fake::default();
        let from = TODAY - FIRST_WINDOW_DAYS;
        f.route(search_url("recomp in:name", from, TODAY, 1), 200, page(150, filler("a", 100)));
        f.route(search_url("recomp in:name", from, TODAY, 2), 403, "{}".into());
        let two = vec![("recomp in:name".into(), "recomp"), ("topic:recompilation".into(), "tema")];
        let sum = scan_at(&conn, &f, &two, NOW);
        assert_eq!((sum.new_candidates, sum.pending), (100, 1), "{sum:?}");
        assert_eq!(f.asked.lock().unwrap().len(), 2, "con la cuota agotada no se lanzan más búsquedas");

        // Siguiente pasada, al día siguiente: sigue por la página 2 del mismo tramo.
        f.route(search_url("recomp in:name", from, TODAY, 2), 200, page(150, filler("b", 50)));
        f.route(search_url("topic:recompilation", GITHUB_EPOCH_DAY, TODAY + 1, 1), 200, page(0, []));
        let sum = scan_at(&conn, &f, &two, NOW + 86_400);
        assert_eq!((sum.new_candidates, sum.pending), (50, 0), "{sum:?}");
        assert_eq!(load_state(&conn)["recomp in:name"].done_day, Some(TODAY), "cuenta desde que empezó la pasada");

        // Y la siguiente solo mira lo que cambió desde entonces (con margen).
        f.route(search_url("recomp in:name", TODAY - OVERLAP_DAYS, TODAY + 7, 1), 200, page(1, filler("c", 1)));
        f.route(search_url("topic:recompilation", TODAY + 1 - OVERLAP_DAYS, TODAY + 7, 1), 200, page(0, []));
        let sum = scan_at(&conn, &f, &two, NOW + 7 * 86_400);
        assert_eq!((sum.new_candidates, sum.pending, sum.errors.len()), (1, 0, 0), "{sum:?}");
    }
}
