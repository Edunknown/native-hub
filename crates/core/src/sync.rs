//! Expansión del catálogo (fase 7).
//!
//! - **Recompendium**: la fuente principal son sus datos abiertos
//!   (recompendium.com/datos/catalogo.json, CC BY-SA 4.0, documentados en
//!   recompendium.com/es/datos/), con recompilaciones, ports, decompilaciones, mods y
//!   herramientas; a la cola van las tres primeras. Se pide como mucho una vez al día, de forma
//!   condicional (ETag y Last-Modified), y si falla se usa la última copia guardada. Las fichas
//!   YAML de su repositorio de datos (github.com/Nio03/unricopie) solo se usan de respaldo si
//!   nunca se ha podido leer el catálogo. Cada ficha nueva entra
//!   en la **cola de revisión** con juego, consola y tipo ya sugeridos: no pasa al catálogo
//!   hasta que alguien la aprueba (en un clic o en bloque).
//! - **GitLab**: búsquedas en la API oficial de GitLab que también van a la cola.

use std::collections::{HashMap, HashSet};

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde_json::{Value, json};

use crate::http::{self, Fetcher};
use crate::{Error, Result, text::fold, time};

const RECOMPENDIUM_TREE: &str = "https://api.github.com/repos/Nio03/unricopie/git/trees/main?recursive=1";
const RECOMPENDIUM_RAW: &str = "https://raw.githubusercontent.com/Nio03/unricopie/main/";
/// Datos abiertos de Recompendium (https://recompendium.com/es/datos/).
pub const RECOMPENDIUM_CATALOG: &str = "https://recompendium.com/datos/catalogo.json";
/// Como mucho una petición al día al catálogo (la web se regenera con cada actualización).
pub const RECOMPENDIUM_CATALOG_MAX_AGE: i64 = 24 * 3600;
/// Formato del catálogo que entiende esta versión (`formato`). Uno mayor se lee igual, con aviso.
pub const RECOMPENDIUM_FORMAT: i64 = 1;

#[derive(Debug, Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncSummary {
    pub entries: usize,
    pub already_known: usize,
    pub fetched: usize,
    pub new_candidates: usize,
    pub remaining: usize,
    pub errors: Vec<String>,
    /// De dónde salió el catálogo JSON (`network`, `not_modified`, `cache`, `stale_cache`), o
    /// `None` si no se pudo leer y se usaron solo las fichas YAML.
    pub catalog_origin: Option<crate::http::Origin>,
    /// `generado` del catálogo leído.
    pub catalog_generated: Option<String>,
    pub catalog_format: Option<i64>,
}

fn es(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Object(o) => o.get("es").or_else(|| o.get("en")).and_then(Value::as_str).map(str::to_owned),
        _ => None,
    }
}

fn en(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Object(o) => o.get("en").or_else(|| o.get("es")).and_then(Value::as_str).map(str::to_owned),
        _ => None,
    }
}

fn kind_for(folder: &str, category: Option<&str>) -> &'static str {
    match (folder, category) {
        ("recomps", _) => "static_recomp",
        ("decomps", _) => "decompilation",
        (_, Some("decomp-port")) => "decomp_port",
        (_, Some("fan-remake")) => "fan_remake",
        (_, Some("game-engine")) => "engine_reimpl",
        (_, Some("native-layer")) => "native_layer",
        (_, Some("source-port")) => "source_port",
        _ => "other",
    }
}

fn status_for(s: Option<&str>) -> &'static str {
    match s {
        Some("fully") => "complete",
        Some("playable") | Some("usable") => "playable",
        Some("experimental") => "experimental",
        Some("stable") => "stable",
        Some("beta") => "beta",
        _ => "unknown",
    }
}

/// Convierte una ficha YAML de Recompendium en la sugerencia que guarda la cola de revisión.
pub fn suggestion_from_yaml(source_id: &str, yaml: &Value, games: &Value) -> Option<Value> {
    let folder = source_id.split('/').next().unwrap_or_default();
    let repo = yaml["repo"].as_str();
    let repo_url = match (repo, yaml["repoUrl"].as_str()) {
        (Some(r), _) => format!("https://github.com/{r}"),
        (None, Some(u)) if u.starts_with("https://") => u.trim_end_matches('/').to_owned(),
        _ => return None,
    };
    let game = yaml["games"].get(0).and_then(Value::as_str)?.to_owned();
    let g = &games[&game];
    let title = g["name"].as_str().unwrap_or(&game).to_owned();
    let platform = yaml["console"]
        .as_str()
        .or_else(|| g["platforms"].get(0).and_then(Value::as_str))
        .unwrap_or("other")
        .to_owned();
    let raw_name = yaml["name"].as_str().unwrap_or_default();
    let base_title = title.trim_end_matches(|c: char| c == ')' || c.is_ascii_digit() || c == '(' || c == ' ');
    let repo_name = repo_url.rsplit('/').next().unwrap_or_default().to_owned();
    let name = if raw_name.starts_with(&title) || raw_name.starts_with(base_title) { repo_name.clone() } else { raw_name.to_owned() };
    let owner = repo.and_then(|r| r.split('/').next()).map(str::to_owned);
    Some(json!({
        "sourceId": source_id,
        "repoUrl": repo_url,
        "game": game,
        "gameTitle": title,
        "gameYear": g["year"].as_i64(),
        "platform": platform,
        "kind": kind_for(folder, yaml["category"].as_str()),
        "name": name,
        "developers": yaml["author"].as_str().map(str::to_owned).or(owner),
        "devStatus": status_for(yaml["status"].as_str()),
        "abandoned": yaml["abandoned"].as_bool().unwrap_or(false),
        "takedown": yaml["takedown"].as_bool().unwrap_or(false),
        "forkOf": yaml["forkOf"]["label"].as_str(),
        "toolchain": yaml["toolchain"].as_str(),
        "homepage": yaml["homepage"].as_str(),
        "summary": es(&yaml["desc"]),
        "summaryEn": en(&yaml["desc"]),
        "requirementsText": es(&yaml["requirements"]),
        "requirementsTextEn": en(&yaml["requirements"]),
        "tags": yaml["tags"].clone(),
    }))
}

/// Primer campo de texto no vacío entre varios nombres (el catálogo puede ir ganando campos,
/// p. ej. en inglés, y estos se aceptan junto a los actuales).
fn text<'a>(e: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter().filter_map(|k| e.get(*k).and_then(Value::as_str)).map(str::trim).find(|s| !s.is_empty())
}

fn flag(e: &Value, keys: &[&str]) -> bool {
    keys.iter().any(|k| e.get(*k).and_then(Value::as_bool).unwrap_or(false))
}

/// Una imagen del catálogo solo vale si está en el propio Recompendium y por https.
fn recompendium_image(v: &Value) -> Option<String> {
    v.as_str().filter(|u| u.starts_with("https://recompendium.com/")).map(str::to_owned)
}

/// Comprueba que un texto es el catálogo de Recompendium antes de guardarlo.
pub fn validate_catalog(body: &str) -> std::result::Result<(), String> {
    let v: Value = serde_json::from_str(body).map_err(|e| crate::t!("catálogo de Recompendium no válido: {e}", "invalid Recompendium catalog: {e}"))?;
    match v.get("entradas").or_else(|| v.get("entries")).and_then(Value::as_array) {
        Some(a) if !a.is_empty() => Ok(()),
        _ => Err(crate::i18n::tr("el catálogo de Recompendium no trae fichas", "the Recompendium catalog has no entries").into()),
    }
}

/// Id estable de una entrada («recomps/zelda-majoras-mask»); `entry` en el formato anterior.
pub fn entry_id(e: &Value) -> Option<&str> {
    text(e, &["id", "entry"])
}

/// Tipo de una entrada: recomp, port, decomp, mod o tool (por la carpeta del id si no lo trae).
pub fn entry_type(e: &Value) -> Option<&str> {
    text(e, &["tipo"]).or_else(|| match entry_id(e)?.split('/').next()? {
        "recomps" => Some("recomp"),
        "ports" => Some("port"),
        "decomps" => Some("decomp"),
        "mods" => Some("mod"),
        "tools" => Some("tool"),
        _ => None,
    })
}

/// Juegos de la entrada, en orden: (id, nombre).
fn entry_games(e: &Value) -> Vec<(String, String)> {
    if let Some(list) = e.get("juegos").and_then(Value::as_array) {
        return list
            .iter()
            .filter_map(|g| {
                let id = text(g, &["id"])?;
                Some((id.to_owned(), text(g, &["nombre"]).unwrap_or(id).to_owned()))
            })
            .collect();
    }
    match text(e, &["juego", "game"]) {
        Some(g) => vec![(g.to_owned(), text(e, &["nombre", "game_name"]).unwrap_or(g).to_owned())],
        None => Vec::new(),
    }
}

/// Datos propios de Recompendium que se guardan con el proyecto: id, última edición de la
/// ficha, sistemas en los que la instala Unricopie y la ficha en la web.
fn recompendium_extra(e: &Value) -> Value {
    let mut extra = serde_json::Map::new();
    if let Some(id) = entry_id(e) {
        extra.insert("id".into(), id.into());
    }
    if let Some(u) = text(e, &["actualizado", "updated_at"]) {
        extra.insert("updatedAt".into(), u.into());
    }
    let systems: Vec<&str> = e
        .get("sistemas")
        .or_else(|| e.get("plataformas"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|s| matches!(*s, "windows" | "linux" | "macos"))
        .collect();
    if !systems.is_empty() {
        extra.insert("systems".into(), json!(systems));
    }
    let page = |k: &str| recompendium_image(&e["url"][k]);
    if let (Some(es), Some(en)) = (page("es").or_else(|| page("en")), page("en").or_else(|| page("es"))) {
        extra.insert("url".into(), json!({ "es": es, "en": en }));
    }
    Value::Object(extra)
}

/// Convierte una entrada de catalogo.json (recomp, port o decomp) en la sugerencia que guarda la
/// cola de revisión. Mods y herramientas no van a la cola: devuelven `None`.
///
/// Formato 1 (https://recompendium.com/es/datos/): id, tipo, nombre, juegos [{id, nombre}],
/// consolas, repo («owner/repo»), forja («github» o vacía si está en otra dirección), autor,
/// estado, retirado (aviso legal, DMCA), abandonado, sin_enlace, categoria, desc y requisitos
/// ({es, en}), version, fecha_version, estrellas, actualizado, sistemas, url y portada. También
/// se aceptan los nombres del formato anterior (entry, juego, consola, metodo, fecha, arte).
pub fn suggestion_from_entry(e: &Value) -> Option<Value> {
    let source_id = entry_id(e)?.to_owned();
    let kind = match entry_type(e)? {
        "recomp" => "static_recomp",
        "decomp" => "decompilation",
        "port" => kind_for("ports", text(e, &["categoria", "metodo", "category"])),
        _ => return None,
    };
    // Con `forja` vacía el repositorio está fuera de GitHub y el JSON no da su dirección.
    let on_github = e.get("forja").is_none() || text(e, &["forja"]) == Some("github");
    let repo = text(e, &["repo"]).filter(|r| on_github && r.split('/').count() == 2 && !r.contains(' '));
    let repo_url = match (text(e, &["repo_url", "repoUrl"]), repo) {
        (Some(u), _) if u.starts_with("https://") => u.trim_end_matches('/').trim_end_matches(".git").to_owned(),
        (_, Some(r)) => format!("https://github.com/{r}"),
        _ => return None,
    };
    let games = entry_games(e);
    let (game, title) = games.first()?.clone();
    let platform = e
        .get("consolas")
        .and_then(Value::as_array)
        .and_then(|c| c.iter().filter_map(Value::as_str).find(|s| !s.is_empty()))
        .or_else(|| text(e, &["consola", "console"]))
        .unwrap_or("other")
        .to_owned();
    let raw_name = if e.get("tipo").is_some() { text(e, &["nombre"]) } else { text(e, &["proyecto", "project", "name"]) }.unwrap_or_default();
    let base_title = title.trim_end_matches(|c: char| c == ')' || c.is_ascii_digit() || c == '(' || c == ' ');
    let repo_name = repo_url.rsplit('/').next().unwrap_or_default().to_owned();
    // Muchas fichas se llaman como el juego: para el selector de recompilador se usa el nombre
    // del repositorio, que es lo que distingue a cada proyecto (como con las fichas YAML).
    let name = if raw_name.is_empty() || raw_name.starts_with(&title) || raw_name.starts_with(base_title) { repo_name } else { raw_name.to_owned() };
    let owner = repo_url.splitn(5, '/').nth(3).map(str::to_owned);
    let art = &e["arte"];
    let screenshots: Vec<String> = art["capturas"].as_array().into_iter().flatten().filter_map(recompendium_image).collect();
    let retirado = flag(e, &["retirado"]);
    Some(json!({
        "sourceId": source_id,
        "repoUrl": repo_url,
        "game": game,
        "gameTitle": title,
        "games": games.iter().map(|(id, _)| id.clone()).collect::<Vec<_>>(),
        "gameYear": e["anio"].as_i64().filter(|y| *y > 0),
        "platform": platform,
        "kind": kind,
        "name": name,
        "developers": text(e, &["autor", "author"]).map(str::to_owned).or(owner),
        "devStatus": status_for(text(e, &["estado", "status"])),
        "abandoned": flag(e, &["abandonado", "abandoned"]),
        // «retirado»: retirado por un aviso legal (DMCA). La ficha se queda; no se instala.
        "takedown": retirado || flag(e, &["takedown"]),
        "withdrawn": retirado,
        // «sin_enlace»: Recompendium no enlaza el repositorio.
        "noLink": flag(e, &["sin_enlace"]),
        "forkOf": Value::Null,
        "toolchain": text(e, &["toolchain"]),
        "homepage": text(e, &["homepage", "web"]),
        "summary": es(&e["desc"]),
        "summaryEn": en(&e["desc"]),
        "requirementsText": es(&e["requisitos"]),
        "requirementsTextEn": en(&e["requisitos"]),
        "tags": e.get("etiquetas").or_else(|| e.get("tags")).filter(|t| t.is_array()).cloned().unwrap_or_else(|| json!([])),
        "stars": e["estrellas"].as_i64(),
        "latestVersion": text(e, &["version"]),
        "latestVersionDate": text(e, &["fecha_version", "fecha"]),
        "coverUrl": recompendium_image(&e["portada"]).or_else(|| recompendium_image(&art["portada"])),
        "backgroundUrl": recompendium_image(&art["fondo"]),
        "screenshotUrls": screenshots,
        "recompendium": recompendium_extra(e),
    }))
}

/// Lee el catálogo público de Recompendium (como mucho una vez al día salvo `force`).
pub fn fetch_catalog(conn: &Connection, f: &dyn Fetcher, force: bool) -> Result<(Value, crate::http::Daily)> {
    let d = http::daily_get(conn, f, RECOMPENDIUM_CATALOG, RECOMPENDIUM_CATALOG_MAX_AGE, force, &validate_catalog)?;
    let v: Value = serde_json::from_str(&d.body)?;
    Ok((v, d))
}

fn known_source_ids(conn: &Connection) -> Result<HashSet<String>> {
    let mut set = HashSet::new();
    let mut st = conn.prepare("SELECT json_extract(data, '$.sourceId') FROM projects WHERE json_extract(data, '$.sourceId') IS NOT NULL")?;
    for r in st.query_map([], |r| r.get::<_, String>(0))? {
        set.insert(r?);
    }
    let mut st = conn.prepare("SELECT json_extract(suggestion, '$.sourceId') FROM scan_candidates WHERE suggestion IS NOT NULL")?;
    for r in st.query_map([], |r| r.get::<_, Option<String>>(0))? {
        if let Some(s) = r? {
            set.insert(s);
        }
    }
    Ok(set)
}

fn repo_known(conn: &Connection, repo_url: &str) -> Result<bool> {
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

/// Pone una sugerencia en la cola de revisión, salvo que su repositorio ya se conozca.
fn queue_suggestion(conn: &Connection, id: &str, sug: &Value, sum: &mut SyncSummary) {
    let repo_url = sug["repoUrl"].as_str().unwrap_or_default().to_owned();
    if repo_known(conn, &repo_url).unwrap_or(true) {
        // Ya está (quizá con otro nombre de ficha): recordar la ficha para no volver a pedirla.
        let _ = conn.execute(
            "INSERT OR IGNORE INTO scan_candidates (repo_url, host, full_name, reason, status, source, suggestion)
             VALUES (?1 || '#' || ?2, 'recompendium', ?2, 'Recompendium (ya en el catálogo)', 'rejected', 'recompendium', ?3)",
            params![repo_url, id, sug.to_string()],
        );
        return;
    }
    let host = if repo_url.starts_with("https://github.com/") { "github" } else if repo_url.starts_with("https://gitlab.com/") { "gitlab" } else { "other" };
    let full = repo_url.splitn(4, '/').nth(3).unwrap_or(&repo_url).to_owned();
    let ins = conn.execute(
        "INSERT OR IGNORE INTO scan_candidates (repo_url, host, full_name, description, stars, reason, source, suggestion)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'recompendium', ?7)",
        params![repo_url, host, full, sug["summary"].as_str(), sug["stars"].as_i64(), format!("Recompendium · {}", sug["gameTitle"].as_str().unwrap_or("")), sug.to_string()],
    );
    match ins {
        Ok(n) => sum.new_candidates += n,
        Err(e) => sum.errors.push(e.to_string()),
    }
}

/// Sincroniza con Recompendium sin forzar la descarga del catálogo (como mucho una al día).
pub fn sync_recompendium(conn: &Connection, f: &dyn Fetcher, max_new: usize) -> SyncSummary {
    sync_recompendium_with(conn, f, max_new, false)
}

/// Sincroniza con Recompendium: las fichas nuevas pasan a la cola de revisión.
///
/// Recompilaciones, ports y decompilaciones salen del catálogo público JSON. Si el catálogo no
/// se ha podido leer nunca, salen de las fichas YAML del repositorio de datos como antes. `max_new` limita cuántas fichas YAML se descargan en una pasada (el
/// resto queda para la siguiente); `force` pide el catálogo aunque la copia sea de hoy (la
/// petición sigue siendo condicional).
pub fn sync_recompendium_with(conn: &Connection, f: &dyn Fetcher, max_new: usize, force: bool) -> SyncSummary {
    let mut sum = SyncSummary::default();
    let mut known = match known_source_ids(conn) {
        Ok(k) => k,
        Err(e) => {
            sum.errors.push(e.to_string());
            return sum;
        }
    };

    let json_ok = match fetch_catalog(conn, f, force) {
        Ok((cat, d)) => {
            sum.catalog_origin = Some(d.origin);
            if let Some(err) = d.error {
                sum.errors.push(crate::t!(
                    "catálogo de Recompendium: {err} (se usa la copia guardada)",
                    "Recompendium catalog: {err} (using the saved copy)"
                ));
            }
            sum.catalog_generated = text(&cat, &["generado", "generated", "updated_at"]).map(str::to_owned);
            sum.catalog_format = cat.get("formato").or_else(|| cat.get("schema_version")).and_then(Value::as_i64);
            if let Some(v) = sum.catalog_format.filter(|v| *v > RECOMPENDIUM_FORMAT) {
                sum.errors.push(crate::t!(
                    "el catálogo de Recompendium tiene un formato más nuevo ({v}); se lee lo que se entiende",
                    "the Recompendium catalog has a newer format ({v}); reading what is understood"
                ));
            }
            for e in cat.get("entradas").or_else(|| cat.get("entries")).and_then(Value::as_array).into_iter().flatten() {
                // Mods y herramientas no son proyectos de la cola de revisión.
                if !matches!(entry_type(e), Some("recomp" | "port" | "decomp")) {
                    continue;
                }
                let Some(id) = entry_id(e) else { continue };
                sum.entries += 1;
                if known.contains(id) {
                    sum.already_known += 1;
                    continue;
                }
                let Some(sug) = suggestion_from_entry(e) else { continue };
                queue_suggestion(conn, id, &sug, &mut sum);
                known.insert(id.to_owned());
            }
            true
        }
        Err(e) => {
            sum.errors.push(crate::t!(
                "catálogo de Recompendium: {e}; se usan las fichas del repositorio",
                "Recompendium catalog: {e}; using the repository's entries"
            ));
            false
        }
    };

    // Con el catálogo leído (ya trae las decompilaciones) no hace falta el repositorio de datos.
    if !json_ok {
        sync_yaml(conn, f, max_new, &["recomps", "ports", "decomps"], &known, &mut sum);
    }

    let _ = conn.execute(
        "INSERT INTO settings (key, value) VALUES ('last_recompendium_sync', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![time::now_iso()],
    );
    let _ = conn.execute(
        "INSERT INTO audit_log (action, detail) VALUES ('sync_recompendium', ?1)",
        params![serde_json::to_string(&sum).unwrap_or_default()],
    );
    sum
}

/// Fichas YAML del repositorio de datos de Recompendium, de las carpetas indicadas.
fn sync_yaml(conn: &Connection, f: &dyn Fetcher, max_new: usize, folders: &[&str], known: &HashSet<String>, sum: &mut SyncSummary) {
    let tree = match http::cached_get(conn, f, RECOMPENDIUM_TREE) {
        Ok(r) if r.status == 200 => r,
        Ok(r) => {
            sum.errors.push(format!("lista de fichas: HTTP {}", r.status));
            return;
        }
        Err(e) => {
            sum.errors.push(format!("lista de fichas: {e}"));
            return;
        }
    };
    let tree: Value = serde_json::from_str(&tree.body).unwrap_or(Value::Null);
    let prefixes: Vec<String> = folders.iter().map(|d| format!("src/data/{d}/")).collect();
    let mut entries: Vec<String> = tree["tree"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| e["path"].as_str())
        .filter(|p| prefixes.iter().any(|pre| p.starts_with(pre.as_str())) && p.ends_with(".yaml") && p.matches('/').count() == 3)
        .map(str::to_owned)
        .collect();
    entries.sort();
    sum.entries += entries.len();

    let new: Vec<(String, String)> = entries
        .iter()
        .map(|p| {
            let id = p.trim_start_matches("src/data/").trim_end_matches(".yaml").to_owned();
            (p.clone(), id)
        })
        .filter(|(_, id)| !known.contains(id))
        .collect();
    sum.already_known += entries.len() - new.len();
    if new.is_empty() {
        return;
    }

    let games: Value = match http::cached_get(conn, f, &format!("{RECOMPENDIUM_RAW}src/data/games.yaml")) {
        Ok(r) if r.status == 200 => serde_yaml_ng::from_str(&r.body).unwrap_or(Value::Null),
        _ => {
            sum.errors.push(crate::i18n::tr("no se pudo leer games.yaml", "could not read games.yaml").into());
            return;
        }
    };

    for (path, id) in new.iter().take(max_new) {
        let r = match f.get(&format!("{RECOMPENDIUM_RAW}{path}"), None) {
            Ok(r) if r.status == 200 => r,
            Ok(r) => {
                sum.errors.push(format!("{id}: HTTP {}", r.status));
                continue;
            }
            Err(e) => {
                sum.errors.push(format!("{id}: {e}"));
                continue;
            }
        };
        sum.fetched += 1;
        let yaml: Value = match serde_yaml_ng::from_str(&r.body) {
            Ok(v) => v,
            Err(e) => {
                sum.errors.push(crate::t!("{id}: YAML no válido: {e}", "{id}: invalid YAML: {e}"));
                continue;
            }
        };
        let Some(sug) = suggestion_from_yaml(id, &yaml, &games) else { continue };
        queue_suggestion(conn, id, &sug, sum);
    }
    sum.remaining += new.len().saturating_sub(max_new);
}

/// Búsquedas en GitLab que también alimentan la cola de revisión.
pub fn scan_gitlab(conn: &Connection, f: &dyn Fetcher) -> crate::scanner::ScanSummary {
    let mut sum = crate::scanner::ScanSummary::default();
    let queries = [
        ("search=recomp", "GitLab · «recomp»"),
        ("topic=recompilation", "GitLab · tema recompilation"),
        ("topic=decompilation", "GitLab · tema decompilation"),
        ("search=pc%20port", "GitLab · «pc port»"),
    ];
    for (q, reason) in queries {
        sum.queries += 1;
        let url = format!("https://gitlab.com/api/v4/projects?{q}&order_by=last_activity_at&sort=desc&per_page=40&simple=true");
        let resp = match http::cached_get(conn, f, &url) {
            Ok(r) if r.status == 200 => r,
            Ok(r) => {
                sum.errors.push(format!("{reason}: HTTP {}", r.status));
                continue;
            }
            Err(e) => {
                sum.errors.push(format!("{reason}: {e}"));
                continue;
            }
        };
        let items: Value = serde_json::from_str(&resp.body).unwrap_or(Value::Null);
        for it in items.as_array().into_iter().flatten() {
            sum.seen += 1;
            let Some(url) = it["web_url"].as_str() else { continue };
            if repo_known(conn, url).unwrap_or(true) {
                sum.already_known += 1;
                continue;
            }
            let ins = conn.execute(
                "INSERT OR IGNORE INTO scan_candidates (repo_url, host, full_name, description, stars, created_at, pushed_at, is_fork, archived, reason, source)
                 VALUES (?1, 'gitlab', ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'gitlab-search')",
                params![
                    url,
                    it["path_with_namespace"].as_str(),
                    it["description"].as_str(),
                    it["star_count"].as_i64(),
                    it["created_at"].as_str(),
                    it["last_activity_at"].as_str(),
                    it.get("forked_from_project").is_some_and(|v| !v.is_null()),
                    it["archived"].as_bool(),
                    reason,
                ],
            );
            match ins {
                Ok(n) => sum.new_candidates += n,
                Err(e) => sum.errors.push(e.to_string()),
            }
        }
    }
    sum
}

/// Aprueba un candidato que trae datos sugeridos (Recompendium): crea juego y proyecto locales.
pub fn approve_suggested(conn: &mut Connection, id: i64) -> Result<String> {
    let (sug, status): (Option<String>, String) = conn
        .query_row("SELECT suggestion, status FROM scan_candidates WHERE id = ?1", params![id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?
        .ok_or_else(|| Error::NotFound(format!("candidato {id}")))?;
    if status != "new" {
        return Err(Error::Invalid(crate::i18n::tr("el candidato ya está revisado", "the candidate has already been reviewed").into()));
    }
    let s: Value = serde_json::from_str(&sug.ok_or_else(|| Error::Invalid(crate::i18n::tr("este candidato no trae datos sugeridos", "this candidate has no suggested details").into()))?)?;
    let tx = conn.transaction()?;
    let mut platform = s["platform"].as_str().unwrap_or("other").to_owned();
    if tx.query_row("SELECT 1 FROM platforms WHERE slug = ?1", params![platform], |_| Ok(())).optional()?.is_none() {
        platform = "other".into();
    }
    let game = s["game"].as_str().unwrap_or_default().to_owned();
    let title = s["gameTitle"].as_str().unwrap_or(&game).to_owned();
    if tx.query_row("SELECT 1 FROM games WHERE slug = ?1", params![game], |_| Ok(())).optional()?.is_none() {
        // Portada de Recompendium (sale de IGDB, pero el catálogo solo da la imagen ya hecha).
        let cover = s["coverUrl"].as_str().and_then(crate::cover::recompendium_id_from_url);
        tx.execute(
            "INSERT INTO games (slug, title, platform, year, igdb, search, origin, cover) VALUES (?1, ?2, ?3, ?4, NULL, ?5, 'local', ?6)",
            params![game, title, platform, s["gameYear"].as_i64(), fold(&title), cover],
        )?;
    } else if let Some(cover) = s["coverUrl"].as_str().and_then(crate::cover::recompendium_id_from_url) {
        // Un juego que ya existía sin portada se queda con la de Recompendium.
        tx.execute("UPDATE games SET cover = ?2 WHERE slug = ?1 AND cover IS NULL", params![game, cover])?;
    }
    let repo_url = s["repoUrl"].as_str().unwrap_or_default().to_owned();
    let path = repo_url.splitn(4, '/').nth(3).unwrap_or_default().to_owned();
    let (owner, repo) = path.split_once('/').map(|(a, b)| (a.to_owned(), b.to_owned())).unwrap_or((path.clone(), path.clone()));
    let host = match repo_url.split('/').nth(2) {
        Some("github.com") => "github",
        Some("gitlab.com") => "gitlab",
        Some(h) => h,
        None => "other",
    }
    .to_owned();
    let base_slug = fold(&path.replace('/', " ")).replace(' ', "-");
    let mut slug = base_slug.clone();
    let mut n = 2;
    while tx.query_row("SELECT 1 FROM projects WHERE slug = ?1", params![slug], |_| Ok(())).optional()?.is_some() {
        slug = format!("{base_slug}-{n}");
        n += 1;
    }
    let name = s["name"].as_str().unwrap_or(&repo).to_owned();
    let takedown = s["takedown"].as_bool().unwrap_or(false);
    let data = json!({
        "slug": slug, "sourceId": s["sourceId"], "game": game, "gameTitle": title, "games": [game], "platform": platform,
        "name": name, "developers": s["developers"], "kind": s["kind"], "devStatus": s["devStatus"],
        "abandoned": s["abandoned"], "takedown": takedown, "forkOf": s["forkOf"], "toolchain": s["toolchain"],
        "repo": {"host": host, "owner": owner, "name": repo}, "repoUrl": repo_url, "repoMovedFrom": null, "homepage": s["homepage"],
        "repoExists": null, "release": null, "windowsAsset": null, "hasWindowsExecutable": null, "listing": "in_development",
        "summary": s["summary"], "summaryEn": s["summaryEn"], "requirementsText": s["requirementsText"], "requirementsTextEn": s["requirementsTextEn"], "requirements": null, "tags": s["tags"],
        "adapter": null, "stars": s["stars"], "createdAt": null, "pushedAt": null, "license": null,
        "withdrawn": s["withdrawn"], "noLink": s["noLink"], "latestVersion": s["latestVersion"], "latestVersionDate": s["latestVersionDate"],
        "recompendium": s["recompendium"],
        "source": "Recompendium (sincronizado y aprobado)", "checkedAt": null,
    });
    tx.execute(
        "INSERT INTO projects (slug, game, platform, name, developers, kind, dev_status, listing, has_windows_exe,
            takedown, abandoned, repo_url, search, data, origin)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'in_development', NULL, ?8, ?9, ?10, ?11, ?12, 'local')",
        params![
            slug, game, platform, name, s["developers"].as_str(), s["kind"].as_str(), s["devStatus"].as_str(),
            takedown, s["abandoned"].as_bool().unwrap_or(false), repo_url,
            fold(&format!("{name} {} {repo}", s["developers"].as_str().unwrap_or(""))), data.to_string()
        ],
    )?;
    tx.execute("INSERT INTO project_games (project, game) VALUES (?1, ?2)", params![slug, game])?;
    tx.execute(
        "UPDATE scan_candidates SET status = 'approved', reviewed_at = datetime('now'), project_slug = ?2 WHERE id = ?1",
        params![id, slug],
    )?;
    tx.execute("INSERT INTO audit_log (action, subject, detail) VALUES ('candidate_approve', ?1, ?2)", params![slug, repo_url])?;
    tx.commit()?;
    Ok(slug)
}

/// Aprueba en bloque los candidatos pendientes con datos sugeridos de una fuente.
pub fn approve_all_suggested(conn: &mut Connection, source: &str) -> Result<Vec<String>> {
    let ids: Vec<i64> = {
        let mut st = conn.prepare("SELECT id FROM scan_candidates WHERE status = 'new' AND source = ?1 AND suggestion IS NOT NULL ORDER BY id")?;
        st.query_map(params![source], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?
    };
    let mut out = Vec::new();
    for id in ids {
        out.push(approve_suggested(conn, id)?);
    }
    Ok(out)
}

/// Recuento de candidatos por fuente y estado, para las pestañas de la cola.
pub fn counts_by_source(conn: &Connection) -> Result<Value> {
    let mut st = conn.prepare("SELECT source, status, COUNT(*) FROM scan_candidates WHERE repo_url NOT LIKE '%#%' GROUP BY source, status")?;
    let mut out: HashMap<String, HashMap<String, i64>> = HashMap::new();
    for r in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)))? {
        let (src, status, n) = r?;
        *out.entry(src).or_default().entry(status).or_default() += n;
    }
    Ok(serde_json::to_value(out)?)
}
