//! Mods: mods, editores y gestores de mods de Recompendium (src/data/mods).
//!
//! Llegan en el catálogo (`mods`) y se guardan aparte de los proyectos: no son juegos que se
//! instalen en la Biblioteca. Muchos funcionan sobre un port o una recompilación concreta
//! (`baseProject`); en ese caso no se descarga nada hasta que esa recompilación está
//! instalada. Los archivos salen solo de las releases del repositorio oficial del mod y se
//! guardan en la carpeta de descargas: NATIVE HUB no los coloca dentro del juego (cada mod
//! se instala a su manera y aún no hay adaptadores de mods).

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde_json::{Value, json};

use crate::download::{self, ChosenAsset};
use crate::http::Fetcher;
use crate::releases::{Forge, list_releases, os_guess, pick_windows_asset};
use crate::{Error, Result, text::fold};

/// Prefijo de la columna `downloads.project` en las descargas de mods. Los proyectos nunca
/// llevan «:» en el slug, así que no se confunden.
pub const DOWNLOAD_PREFIX: &str = "mod:";

/// Prefijo del error que devuelve `enqueue` si falta la recompilación. La interfaz lo reconoce.
pub const NEEDS_BASE: &str = "NEEDS_BASE: ";

fn s<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(Value::as_str)
}

/// Reemplaza los mods con los del catálogo (dentro de la transacción de `catalog::import`).
pub fn import(conn: &Connection, mods: &[Value]) -> Result<()> {
    conn.execute("DELETE FROM mods", [])?;
    let mut st = conn.prepare(
        "INSERT OR REPLACE INTO mods (slug, name, platform, base_project, games, search, data)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )?;
    for m in mods {
        let Some(slug) = s(m, "slug") else { continue };
        let Some(name) = s(m, "name") else { continue };
        // Los slugs acaban en rutas de la carpeta de descargas.
        if !slug.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            continue;
        }
        let games: Vec<&str> = m.get("games").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
        // Título del juego tal como está en el catálogo cargado (se importa antes que los mods).
        let title: Option<String> = match s(m, "game") {
            Some(g) => conn.query_row("SELECT title FROM games WHERE slug = ?1", params![g], |r| r.get(0)).optional()?,
            None => None,
        };
        let search = fold(&format!(
            "{} {} {} {} {}",
            name,
            title.as_deref().or(s(m, "gameTitle")).unwrap_or_default(),
            s(m, "gameLabel").unwrap_or_default(),
            s(m, "developers").unwrap_or_default(),
            s(m, "baseName").unwrap_or_default(),
        ));
        st.execute(params![slug, name, s(m, "platform"), s(m, "baseProject"), serde_json::to_string(&games)?, search, serde_json::to_string(m)?])?;
    }
    Ok(())
}

/// Ficha de un mod con lo que depende del usuario: la portada que ve, y si la recompilación
/// que necesita existe en el catálogo y está instalada.
const SELECT: &str = "SELECT m.data,
    (SELECT COALESCE((SELECT image FROM custom_covers cc WHERE cc.game = g.slug), g.cover)
       FROM games g WHERE g.slug = json_extract(m.data, '$.game')) AS cover,
    (SELECT p.name FROM projects p WHERE p.slug = m.base_project) AS base_name,
    (SELECT p.game FROM projects p WHERE p.slug = m.base_project) AS base_game,
    EXISTS (SELECT 1 FROM installations i WHERE i.project = m.base_project) AS base_installed
    FROM mods m";

fn mod_json(row: &Row) -> rusqlite::Result<Value> {
    let data: String = row.get("data")?;
    let mut v: Value = serde_json::from_str(&data).unwrap_or(Value::Null);
    if let Value::Object(m) = &mut v {
        let cover: Option<String> = row.get("cover")?;
        if cover.is_some() {
            m.insert("cover".into(), json!(cover));
        }
        let base_name: Option<String> = row.get("base_name")?;
        let has_base = m.get("baseProject").is_some_and(|b| !b.is_null());
        // La recompilación base puede haber desaparecido del catálogo cargado.
        if has_base && base_name.is_none() {
            m.insert("baseProject".into(), Value::Null);
        }
        if let Some(n) = base_name {
            m.insert("baseName".into(), json!(n));
            m.insert("baseGame".into(), json!(row.get::<_, Option<String>>("base_game")?));
        }
        let installed: bool = row.get("base_installed")?;
        m.insert("baseInstalled".into(), json!(has_base && installed));
    }
    Ok(v)
}

fn query(conn: &Connection, where_sql: &str, p: impl rusqlite::Params) -> Result<Vec<Value>> {
    let mut st = conn.prepare(&format!("{SELECT} {where_sql}"))?;
    let rows = st.query_map(p, mod_json)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Todos los mods, o los que coinciden con la búsqueda, por nombre.
pub fn list(conn: &Connection, q: Option<&str>) -> Result<Vec<Value>> {
    match q.map(fold).filter(|q| !q.trim().is_empty()) {
        Some(q) => {
            let like = format!("%{}%", q.trim().replace('%', "").replace('_', ""));
            query(conn, "WHERE m.search LIKE ?1 ORDER BY m.name COLLATE NOCASE", params![like])
        }
        None => query(conn, "ORDER BY m.name COLLATE NOCASE", []),
    }
}

/// Mods de un juego (para la ficha del juego).
pub fn for_game(conn: &Connection, game: &str) -> Result<Vec<Value>> {
    query(
        conn,
        "WHERE EXISTS (SELECT 1 FROM json_each(m.games) j WHERE j.value = ?1) ORDER BY m.name COLLATE NOCASE",
        params![game],
    )
}

pub fn get(conn: &Connection, slug: &str) -> Result<Value> {
    query(conn, "WHERE m.slug = ?1", params![slug])?
        .into_iter()
        .next()
        .ok_or_else(|| Error::NotFound(crate::t!("mod {slug}", "mod {slug}")))
}

/// Número de mods de cada juego, para la etiqueta «N mods» de las portadas.
pub fn count_by_game(conn: &Connection) -> Result<Value> {
    let mut st = conn.prepare("SELECT j.value, COUNT(*) FROM mods m, json_each(m.games) j GROUP BY j.value")?;
    let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
    let mut out = serde_json::Map::new();
    for r in rows {
        let (g, n) = r?;
        out.insert(g, json!(n));
    }
    Ok(Value::Object(out))
}

fn repo_of(m: &Value) -> Result<(String, Forge)> {
    let repo_url = s(m, "repoUrl").ok_or_else(|| Error::Invalid(crate::i18n::tr("el mod no tiene repositorio", "the mod has no repository").into()))?;
    let forge = Forge::from_repo_url(repo_url).ok_or_else(|| Error::Invalid(crate::t!("forja no soportada: {repo_url}", "unsupported forge: {repo_url}")))?;
    Ok((repo_url.to_owned(), forge))
}

fn data(conn: &Connection, slug: &str) -> Result<Value> {
    let d: String = conn
        .query_row("SELECT data FROM mods WHERE slug = ?1", params![slug], |r| r.get(0))
        .optional()?
        .ok_or_else(|| Error::NotFound(crate::t!("mod {slug}", "mod {slug}")))?;
    Ok(serde_json::from_str(&d)?)
}

/// Últimas releases del repositorio oficial del mod, con el archivo para Windows marcado.
pub fn releases(conn: &Connection, f: &dyn Fetcher, slug: &str, limit: u32) -> Result<Value> {
    let m = data(conn, slug)?;
    let (repo_url, forge) = repo_of(&m)?;
    let list = list_releases(conn, f, &forge, limit)?;
    Ok(json!({
        "mod": slug,
        "repoUrl": repo_url,
        "releases": list.iter().map(|r| {
            let rec = pick_windows_asset(&r.assets, None).asset.map(|a| a.url.clone());
            json!({
                "tag": r.tag, "url": r.url, "publishedAt": r.published_at, "prerelease": r.prerelease,
                "assets": r.assets.iter().map(|a| json!({
                    "name": a.name, "url": a.url, "size": a.size, "sha256": a.sha256,
                    "os": os_guess(&a.name), "recommended": rec.as_deref() == Some(a.url.as_str()),
                })).collect::<Vec<_>>(),
            })
        }).collect::<Vec<_>>(),
    }))
}

/// Pone en cola un archivo de una release oficial del mod. Si el mod funciona sobre una
/// recompilación del catálogo y no está instalada, no descarga nada y devuelve un error que
/// empieza por `NEEDS_BASE`.
pub fn enqueue(conn: &Connection, f: &dyn Fetcher, downloads_dir: &Path, slug: &str, url: &str) -> Result<i64> {
    let m = get(conn, slug)?;
    if m["takedown"].as_bool() == Some(true) {
        return Err(Error::Invalid(crate::i18n::tr("el mod está retirado por DMCA", "the mod was taken down by DMCA").into()));
    }
    if !m["baseProject"].is_null() && m["baseInstalled"] != json!(true) {
        let base = m["baseName"].as_str().unwrap_or_default();
        return Err(Error::Invalid(crate::t!(
            "{NEEDS_BASE}Antes hay que instalar {base}, la recompilación sobre la que funciona este mod.",
            "{NEEDS_BASE}You need to install {base} first: this mod runs on top of it."
        )));
    }
    let (repo_url, forge) = repo_of(&m)?;
    for r in list_releases(conn, f, &forge, 30)? {
        if let Some(a) = r.assets.iter().find(|a| a.url == url) {
            let chosen = ChosenAsset { url: a.url.clone(), name: a.name.clone(), size: a.size, sha256: a.sha256.clone(), tag: r.tag.clone() };
            let dir = downloads_dir.join("mods").join(slug);
            return download::queue_file(conn, &dir, &format!("{DOWNLOAD_PREFIX}{slug}"), &repo_url, chosen);
        }
    }
    Err(Error::Invalid(crate::i18n::tr("ese archivo no está en las releases del mod", "that file is not in the mod's releases").into()))
}
