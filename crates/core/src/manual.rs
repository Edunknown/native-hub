//! Añadir a mano un repositorio de GitHub que no está en el catálogo.
//!
//! El usuario escribe `usuario/proyecto` o la dirección del repositorio. NATIVE HUB consulta
//! la API oficial de GitHub, enseña lo que ha comprobado (que el repositorio existe, su última
//! release, el archivo para este sistema, si GitHub publica su SHA-256, el espacio libre…) y,
//! solo si el usuario lo confirma, crea el proyecto y pone el archivo en la cola de descargas.
//!
//! Lo que no se puede comprobar se dice: nadie ha revisado el proyecto, así que NATIVE HUB no
//! sabe si funciona, qué archivos del juego necesita ni si la copia del usuario sirve. El
//! proyecto queda marcado con `"source": "manual"` para que la interfaz lo avise siempre.
//! Nada se ejecuta: la descarga se instala como cualquier otra (un instalador solo se registra).

use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::download::{self, ChosenAsset};
use crate::http::{self, Fetcher};
use crate::releases::{self, AssetInfo, Forge, Latest, ReleaseInfo};
use crate::{Error, Result, text::fold};

/// Valor de `source` de los proyectos añadidos a mano.
pub const SOURCE: &str = "manual";

/// Margen de espacio libre que se pide además del archivo (y de lo que ocupe descomprimido).
const DISK_MARGIN: u64 = 512 * 1024 * 1024;

/// Lee `usuario/proyecto`, `github.com/usuario/proyecto` o cualquier dirección dentro del
/// repositorio (por ejemplo la de una release) y devuelve el dueño y el nombre.
pub fn parse_input(input: &str) -> Result<(String, String)> {
    let bad = || Error::Invalid(crate::i18n::tr("escribe usuario/proyecto o la dirección del repositorio en GitHub", "type user/project or the repository's GitHub address").into());
    let mut s = input.trim();
    for p in ["https://", "http://"] {
        if let Some(r) = s.strip_prefix(p) {
            s = r;
        }
    }
    s = s.strip_prefix("www.").unwrap_or(s);
    let s = s.split(['?', '#']).next().unwrap_or_default();
    let path = match s.split_once('/') {
        Some((host, rest)) if host.contains('.') => {
            if !host.eq_ignore_ascii_case("github.com") {
                return Err(Error::Invalid(crate::i18n::tr("por ahora solo se pueden añadir repositorios de GitHub", "only GitHub repositories can be added for now").into()));
            }
            rest
        }
        _ => s,
    };
    let mut parts = path.split('/').filter(|p| !p.is_empty());
    let (Some(owner), Some(name)) = (parts.next(), parts.next()) else { return Err(bad()) };
    let name = name.strip_suffix(".git").unwrap_or(name);
    let url = format!("https://github.com/{owner}/{name}");
    match Forge::from_repo_url(&url) {
        Some(Forge::GitHub { owner, name }) => Ok((owner, name)),
        _ => Err(bad()),
    }
}

fn s(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(Value::as_str).map(str::to_owned)
}

struct Repo {
    owner: String,
    name: String,
    url: String,
    meta: Value,
}

fn fetch_repo(conn: &Connection, f: &dyn Fetcher, input: &str) -> Result<Repo> {
    let (owner, name) = parse_input(input)?;
    let api = format!("https://api.github.com/repos/{owner}/{name}");
    let r = http::cached_get(conn, f, &api)?;
    releases::check_response(&r, &api)?;
    if r.status == 404 {
        return Err(Error::NotFound(crate::t!("GitHub no tiene ningún repositorio público {owner}/{name}", "GitHub has no public repository {owner}/{name}")));
    }
    let meta: Value = serde_json::from_str(&r.body)?;
    // El nombre canónico (mayúsculas incluidas) es el que usan las URLs de descarga.
    let full = s(&meta, "full_name").unwrap_or_else(|| format!("{owner}/{name}"));
    let (owner, name) = full.split_once('/').map(|(o, n)| (o.to_owned(), n.to_owned())).unwrap_or((owner, name));
    let url = format!("https://github.com/{owner}/{name}");
    Ok(Repo { owner, name, url, meta })
}

fn latest_release(conn: &Connection, f: &dyn Fetcher, repo: &Repo) -> Result<Option<ReleaseInfo>> {
    let forge = Forge::GitHub { owner: repo.owner.clone(), name: repo.name.clone() };
    Ok(match releases::fetch_latest(conn, f, &forge)? {
        Latest::Release(r) => Some(r),
        Latest::NoRelease | Latest::RepoMissing => None,
    })
}

/// Archivo recomendado para este ordenador: la build nativa de Linux o macOS si la hay; si no,
/// la de Windows (en un Mac no hay alternativa: no puede abrirla).
fn recommended(assets: &[AssetInfo]) -> (Option<&AssetInfo>, bool) {
    if let Some(a) = releases::pick_native_asset(assets, None, None) {
        return (Some(a), false);
    }
    if crate::platform::is_macos() {
        return (None, false);
    }
    let pick = releases::pick_windows_asset(assets, None);
    (pick.asset, pick.ambiguous)
}

/// Proyecto del catálogo (o añadido antes) que ya usa este repositorio.
fn existing(conn: &Connection, repo_url: &str) -> Result<Option<Value>> {
    Ok(conn
        .query_row(
            "SELECT p.slug, p.game, p.name, p.data FROM projects p WHERE LOWER(p.repo_url) = LOWER(?1) LIMIT 1",
            params![repo_url],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?)),
        )
        .optional()?
        .map(|(slug, game, name, data)| {
            let manual = serde_json::from_str::<Value>(&data).ok().and_then(|d| s(&d, "source")).as_deref() == Some(SOURCE);
            json!({ "slug": slug, "game": game, "name": name, "manual": manual })
        }))
}

/// Título de juego razonable a partir del nombre del repositorio: `SuperMario64Recomp` → `Super Mario 64`.
pub fn suggested_title(repo_name: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = repo_name.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if c == '-' || c == '_' || c == '.' {
            out.push(' ');
            continue;
        }
        if i > 0 {
            let p = chars[i - 1];
            let next_lower = chars.get(i + 1).is_some_and(|n| n.is_lowercase());
            let boundary = (c.is_uppercase() && (p.is_lowercase() || p.is_ascii_digit() || (p.is_uppercase() && next_lower)))
                || (c.is_ascii_digit() && p.is_alphabetic())
                || (c.is_alphabetic() && p.is_ascii_digit() && c.is_uppercase());
            if boundary && !out.ends_with(' ') {
                out.push(' ');
            }
        }
        out.push(c);
    }
    let noise = ["recomp", "recompiled", "recompilation", "port", "pc", "decomp", "native", "windows", "win64"];
    let words: Vec<&str> = out.split_whitespace().collect();
    let kept: Vec<&str> = words.iter().copied().filter(|w| !noise.contains(&w.to_lowercase().as_str())).collect();
    let t = if kept.is_empty() { words.join(" ") } else { kept.join(" ") };
    if t.is_empty() { repo_name.to_owned() } else { t }
}

fn asset_json(a: &AssetInfo, rec: Option<&AssetInfo>) -> Value {
    json!({
        "name": a.name, "url": a.url, "size": a.size, "sha256": a.sha256,
        "os": releases::os_guess(&a.name),
        "recommended": rec.is_some_and(|r| r.url == a.url),
        "spaceNeeded": a.size.map(|n| space_needed(&a.name, n.max(0) as u64)),
    })
}

/// Espacio que hace falta para descargar (y, si es un archivo comprimido, descomprimir) un archivo.
/// Lo descomprimido no se sabe hasta abrirlo: se cuenta al menos el doble del archivo.
pub fn space_needed(name: &str, size: u64) -> u64 {
    let factor = if crate::install::method_for(name).is_archive() { 3 } else { 1 };
    size.saturating_mul(factor).saturating_add(DISK_MARGIN)
}

/// Comprueba un repositorio sin tocar nada. `free_bytes` es el espacio libre en la unidad de
/// descargas (lo calcula la app; las pruebas lo pasan a mano).
pub fn preview(conn: &Connection, f: &dyn Fetcher, input: &str, free_bytes: Option<u64>) -> Result<Value> {
    let repo = fetch_repo(conn, f, input)?;
    let m = &repo.meta;
    let release = latest_release(conn, f, &repo)?;
    let (rec, ambiguous) = release.as_ref().map(|r| recommended(&r.assets)).unwrap_or((None, false));
    let assets: Vec<Value> = release
        .as_ref()
        .map(|r| r.assets.iter().filter(|a| !matches!(releases::os_guess(&a.name), "metadata" | "debug")).map(|a| asset_json(a, rec)).collect())
        .unwrap_or_default();
    Ok(json!({
        "repo": {
            "owner": repo.owner, "name": repo.name, "fullName": format!("{}/{}", repo.owner, repo.name), "url": repo.url,
            "description": s(m, "description"), "stars": m["stargazers_count"].as_i64(),
            "archived": m["archived"].as_bool().unwrap_or(false), "fork": m["fork"].as_bool().unwrap_or(false),
            "parent": m.pointer("/parent/full_name").and_then(Value::as_str),
            "license": m.pointer("/license/spdx_id").and_then(Value::as_str).filter(|l| *l != "NOASSERTION"),
            "pushedAt": s(m, "pushed_at"), "createdAt": s(m, "created_at"),
        },
        "existing": existing(conn, &repo.url)?,
        "release": release.as_ref().map(|r| json!({ "tag": r.tag, "url": r.url, "publishedAt": r.published_at, "prerelease": r.prerelease })),
        "assets": assets,
        "ambiguous": ambiguous,
        "freeBytes": free_bytes,
        "suggestedTitle": suggested_title(&repo.name),
    }))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddRequest {
    pub input: String,
    /// URL del archivo elegido: tiene que estar en la última release del repositorio.
    pub asset_url: String,
    pub game_title: String,
    pub platform: String,
}

/// Resultado de añadir: el proyecto creado y el archivo que hay que poner en la cola.
pub struct Added {
    pub slug: String,
    pub game: String,
    pub chosen: ChosenAsset,
}

/// Patrón para reconocer el mismo archivo en versiones futuras: el nombre con los números cambiados por `\d+`.
fn name_pattern(name: &str) -> String {
    let mut out = String::from("^");
    let mut in_digits = false;
    for c in name.chars() {
        if c.is_ascii_digit() {
            if !in_digits {
                out.push_str(r"\d+");
                in_digits = true;
            }
            continue;
        }
        in_digits = false;
        out.push_str(&regex::escape(&c.to_string()));
    }
    out.push('$');
    out
}

/// Crea el proyecto (y el juego si hace falta) a partir de la última release del repositorio.
/// Vuelve a consultar GitHub: la interfaz nunca puede colar una URL que no sea de esa release.
pub fn add(conn: &mut Connection, f: &dyn Fetcher, req: &AddRequest, free_bytes: Option<u64>) -> Result<Added> {
    let repo = fetch_repo(conn, f, &req.input)?;
    if let Some(e) = existing(conn, &repo.url)? {
        return Err(Error::Invalid(crate::t!(
            "ese repositorio ya está en NATIVE HUB ({})",
            "that repository is already in NATIVE HUB ({})",
            e["name"].as_str().unwrap_or_default()
        )));
    }
    let release = latest_release(conn, f, &repo)?
        .ok_or_else(|| Error::Invalid(crate::i18n::tr("el repositorio no ha publicado ninguna release", "the repository has not published any release").into()))?;
    let asset = release
        .assets
        .iter()
        .find(|a| a.url == req.asset_url)
        .cloned()
        .ok_or_else(|| Error::Invalid(crate::i18n::tr("ese archivo no está en la última release del repositorio", "that file is not in the repository's latest release").into()))?;
    if !asset.url.starts_with("https://") || !download::host_allowed(&asset.url) || !download::url_belongs_to_repo(&asset.url, &repo.url) {
        return Err(Error::Invalid(crate::t!("origen no permitido para la descarga: {}", "download origin not allowed: {}", asset.url)));
    }
    if download::safe_file_name(&asset.name).is_none() {
        return Err(Error::Invalid(crate::i18n::tr("nombre de archivo no válido", "invalid file name").into()));
    }
    if let (Some(free), Some(size)) = (free_bytes, asset.size)
        && free < (size.max(0) as u64).saturating_add(DISK_MARGIN)
    {
        return Err(Error::Invalid(crate::i18n::tr("no hay espacio libre suficiente en el disco para descargarlo", "there is not enough free disk space to download it").into()));
    }
    let title = req.game_title.trim();
    if title.is_empty() || title.chars().count() > 120 {
        return Err(Error::Invalid(crate::i18n::tr("falta el nombre del juego", "the game name is missing").into()));
    }

    let tx = conn.transaction()?;
    let platform_ok = tx.query_row("SELECT 1 FROM platforms WHERE slug = ?1", params![req.platform], |_| Ok(())).optional()?.is_some();
    if !platform_ok {
        return Err(Error::Invalid(format!("plataforma desconocida: {}", req.platform)));
    }
    // Si ya hay un juego con ese título en esa consola, el proyecto se cuelga de él.
    let game_slug = match tx
        .query_row("SELECT slug FROM games WHERE search = ?1 AND platform = ?2 LIMIT 1", params![fold(title), req.platform], |r| r.get::<_, String>(0))
        .optional()?
    {
        Some(g) => g,
        None => {
            let base = crate::scanner::slugify(title);
            let mut slug = base.clone();
            let mut n = 2;
            while tx.query_row("SELECT 1 FROM games WHERE slug = ?1", params![slug], |_| Ok(())).optional()?.is_some() {
                slug = format!("{base}-{n}");
                n += 1;
            }
            tx.execute(
                "INSERT INTO games (slug, title, platform, year, igdb, search, origin) VALUES (?1, ?2, ?3, NULL, NULL, ?4, 'local')",
                params![slug, title, req.platform, fold(title)],
            )?;
            slug
        }
    };
    let game_title: String = tx.query_row("SELECT title FROM games WHERE slug = ?1", params![game_slug], |r| r.get(0))?;
    let slug = {
        let base = crate::scanner::slugify(&format!("{} {}", repo.owner, repo.name));
        let mut s = base.clone();
        let mut n = 2;
        while tx.query_row("SELECT 1 FROM projects WHERE slug = ?1", params![s], |_| Ok(())).optional()?.is_some() {
            s = format!("{base}-{n}");
            n += 1;
        }
        s
    };
    let m = &repo.meta;
    let os = crate::platform::asset_os(&asset.name);
    let (default_pick, _) = recommended(&release.assets);
    let pattern = (default_pick.map(|a| a.url.as_str()) != Some(asset.url.as_str())).then(|| name_pattern(&asset.name));
    let stars = m["stargazers_count"].as_i64();
    let (created, pushed) = (s(m, "created_at"), s(m, "pushed_at"));
    let data = json!({
        "slug": slug, "game": game_slug, "gameTitle": game_title, "games": [game_slug], "platform": req.platform,
        "name": repo.name, "developers": repo.owner, "kind": "other", "devStatus": "unknown",
        "abandoned": false, "takedown": false,
        "forkOf": m.pointer("/parent/full_name").and_then(Value::as_str),
        "toolchain": null,
        "repo": {"host": "github", "owner": repo.owner, "name": repo.name}, "repoUrl": repo.url, "repoMovedFrom": null, "homepage": s(m, "homepage").filter(|h| h.starts_with("https://")),
        "repoExists": true, "release": null, "windowsAsset": null, "hasWindowsExecutable": null, "listing": "in_development",
        "windowsAssetPattern": if os == "windows" { pattern.clone() } else { None },
        "linuxAssetPattern": if os == "linux" { pattern.clone() } else { None },
        "macosAssetPattern": if os == "macos" { pattern } else { None },
        "summary": s(m, "description"), "requirementsText": null, "requirements": null, "tags": [],
        "stars": stars, "createdAt": created, "pushedAt": pushed,
        "license": m.pointer("/license/spdx_id").and_then(Value::as_str).filter(|l| *l != "NOASSERTION"),
        "source": SOURCE, "checkedAt": null,
    });
    tx.execute(
        "INSERT INTO projects (slug, game, platform, name, developers, kind, dev_status, listing, has_windows_exe,
            takedown, abandoned, repo_url, created_at, stars, search, data, origin)
         VALUES (?1, ?2, ?3, ?4, ?5, 'other', 'unknown', 'in_development', NULL, 0, 0, ?6, ?7, ?8, ?9, ?10, 'local')",
        params![
            slug, game_slug, req.platform, repo.name, repo.owner, repo.url, created, stars,
            fold(&format!("{} {} {}", repo.name, repo.owner, game_title)), serde_json::to_string(&data)?
        ],
    )?;
    tx.execute("INSERT INTO project_games (project, game) VALUES (?1, ?2)", params![slug, game_slug])?;
    tx.execute("INSERT INTO audit_log (action, subject, detail) VALUES ('manual_add', ?1, ?2)", params![slug, repo.url])?;
    tx.commit()?;
    // Guarda la release, el archivo y el listado como en cualquier comprobación en vivo.
    releases::refresh_project(conn, f, &slug)?;
    Ok(Added {
        slug,
        game: game_slug,
        chosen: ChosenAsset { url: asset.url, name: asset.name, size: asset.size, sha256: asset.sha256, tag: release.tag },
    })
}

/// Quita un proyecto añadido a mano que no esté instalado (y su juego, si se quedó vacío).
pub fn remove(conn: &mut Connection, slug: &str) -> Result<()> {
    let tx = conn.transaction()?;
    let row: Option<(String, String)> = tx
        .query_row("SELECT game, data FROM projects WHERE slug = ?1 AND origin = 'local'", params![slug], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    let Some((game, data)) = row else { return Err(Error::NotFound(crate::t!("proyecto {slug}", "project {slug}"))) };
    if serde_json::from_str::<Value>(&data).ok().and_then(|d| s(&d, "source")).as_deref() != Some(SOURCE) {
        return Err(Error::Invalid(crate::i18n::tr("solo se pueden quitar los proyectos añadidos a mano", "only projects added by hand can be removed").into()));
    }
    if tx.query_row("SELECT 1 FROM installations WHERE project = ?1", params![slug], |_| Ok(())).optional()?.is_some() {
        return Err(Error::Invalid(crate::i18n::tr("desinstálalo primero desde la biblioteca", "uninstall it from the library first").into()));
    }
    if tx
        .query_row("SELECT 1 FROM downloads WHERE project = ?1 AND state IN ('queued', 'running', 'paused')", params![slug], |_| Ok(()))
        .optional()?
        .is_some()
    {
        return Err(Error::Invalid(crate::i18n::tr("cancela antes su descarga", "cancel its download first").into()));
    }
    tx.execute("DELETE FROM project_games WHERE project = ?1", params![slug])?;
    tx.execute("DELETE FROM update_events WHERE project = ?1", params![slug])?;
    tx.execute("DELETE FROM projects WHERE slug = ?1", params![slug])?;
    let used = tx.query_row("SELECT 1 FROM projects WHERE game = ?1 UNION SELECT 1 FROM project_games WHERE game = ?1", params![game], |_| Ok(())).optional()?.is_some();
    if !used {
        tx.execute("DELETE FROM games WHERE slug = ?1 AND origin = 'local'", params![game])?;
    }
    tx.execute("INSERT INTO audit_log (action, subject) VALUES ('manual_remove', ?1)", params![slug])?;
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Mutex;

    use super::*;
    use crate::db;
    use crate::http::Response;

    #[derive(Default)]
    struct Fake {
        routes: Mutex<HashMap<String, (u16, String)>>,
    }
    impl Fake {
        fn route(&self, url: &str, status: u16, body: Value) {
            self.routes.lock().unwrap().insert(url.to_owned(), (status, body.to_string()));
        }
    }
    impl Fetcher for Fake {
        fn get(&self, url: &str, _etag: Option<&str>) -> Result<Response> {
            let (status, body) = self.routes.lock().unwrap().get(url).cloned().unwrap_or((404, "{}".into()));
            Ok(Response { status, etag: None, body, rate: None, last_modified: None })
        }
    }

    const API: &str = "https://api.github.com/repos/SomeDev/CoolGameRecomp";
    const DL: &str = "https://github.com/SomeDev/CoolGameRecomp/releases/download/v1.2.0/";

    fn fake() -> Fake {
        let f = Fake::default();
        f.route(API, 200, json!({
            "full_name": "SomeDev/CoolGameRecomp", "description": "A recomp", "stargazers_count": 12,
            "archived": false, "fork": false, "license": {"spdx_id": "MIT"}, "pushed_at": "2026-11-20T10:00:00Z",
        }));
        f.route(&format!("{API}/releases/latest"), 200, json!({
            "tag_name": "v1.2.0", "html_url": "https://github.com/SomeDev/CoolGameRecomp/releases/tag/v1.2.0",
            "published_at": "2026-11-20T10:00:00Z", "prerelease": false,
            "assets": [
                {"name": "CoolGame-1.2.0-windows-x64.zip", "browser_download_url": format!("{DL}CoolGame-1.2.0-windows-x64.zip"), "size": 1000, "digest": "sha256:abc"},
                {"name": "CoolGame-1.2.0-linux.AppImage", "browser_download_url": format!("{DL}CoolGame-1.2.0-linux.AppImage"), "size": 900},
                {"name": "CoolGame-1.2.0-macos-universal.zip", "browser_download_url": format!("{DL}CoolGame-1.2.0-macos-universal.zip"), "size": 800},
                {"name": "checksums.txt", "browser_download_url": format!("{DL}checksums.txt"), "size": 10},
            ],
        }));
        f
    }

    #[test]
    fn reads_every_way_of_writing_a_repo() {
        for i in [
            "SomeDev/CoolGameRecomp",
            " github.com/SomeDev/CoolGameRecomp ",
            "https://github.com/SomeDev/CoolGameRecomp.git",
            "https://www.github.com/SomeDev/CoolGameRecomp/releases/tag/v1.2.0",
            "http://github.com/SomeDev/CoolGameRecomp?tab=readme",
        ] {
            assert_eq!(parse_input(i).unwrap(), ("SomeDev".into(), "CoolGameRecomp".into()), "{i}");
        }
        for i in ["", "CoolGameRecomp", "https://gitlab.com/a/b", "a b/c", "../x/y"] {
            assert!(parse_input(i).is_err(), "{i}");
        }
    }

    #[test]
    fn suggests_a_game_title_from_the_repo_name() {
        assert_eq!(suggested_title("CoolGameRecomp"), "Cool Game");
        assert_eq!(suggested_title("Zelda64Recomp"), "Zelda 64");
        assert_eq!(suggested_title("sm64-port"), "sm 64");
        assert_eq!(suggested_title("Recomp"), "Recomp");
    }

    #[test]
    fn previews_without_changing_anything() {
        let conn = db::open_in_memory().unwrap();
        let p = preview(&conn, &fake(), "SomeDev/CoolGameRecomp", Some(10_000_000_000)).unwrap();
        assert_eq!(p["repo"]["fullName"], "SomeDev/CoolGameRecomp");
        assert_eq!(p["release"]["tag"], "v1.2.0");
        assert_eq!(p["existing"], Value::Null);
        // El archivo de sumas no se ofrece para descargar.
        assert_eq!(p["assets"].as_array().unwrap().len(), 3);
        let rec: Vec<&Value> = p["assets"].as_array().unwrap().iter().filter(|a| a["recommended"] == true).collect();
        assert_eq!(rec.len(), 1);
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM projects", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn a_missing_repo_is_a_clear_error() {
        let conn = db::open_in_memory().unwrap();
        let e = preview(&conn, &fake(), "nobody/nothing", None).unwrap_err();
        assert!(e.to_string().contains("nobody/nothing"), "{e}");
    }

    fn platform(conn: &Connection) -> String {
        conn.query_row("SELECT slug FROM platforms LIMIT 1", [], |r| r.get(0)).unwrap_or_else(|_| {
            conn.execute("INSERT INTO platforms (slug, name, family, sort) VALUES ('n64', 'Nintendo 64', 'nintendo', 1)", []).unwrap();
            "n64".into()
        })
    }

    #[test]
    fn adds_the_project_marked_as_manual_and_returns_the_file() {
        let mut conn = db::open_in_memory().unwrap();
        let plat = platform(&conn);
        let f = fake();
        let req = AddRequest {
            input: "https://github.com/SomeDev/CoolGameRecomp".into(),
            asset_url: format!("{DL}CoolGame-1.2.0-windows-x64.zip"),
            game_title: "Cool Game".into(),
            platform: plat,
        };
        let added = add(&mut conn, &f, &req, Some(10_000_000_000)).unwrap();
        assert_eq!(added.chosen.sha256.as_deref(), Some("abc"));
        assert_eq!(added.chosen.tag, "v1.2.0");
        let data: String = conn.query_row("SELECT data FROM projects WHERE slug = ?1", params![added.slug], |r| r.get(0)).unwrap();
        let data: Value = serde_json::from_str(&data).unwrap();
        assert_eq!(data["source"], SOURCE);
        assert_eq!(data["release"]["tag"], "v1.2.0");
        assert_eq!(data["repoUrl"], "https://github.com/SomeDev/CoolGameRecomp");
        // La segunda vez dice que ya está.
        assert!(add(&mut conn, &f, &req, None).is_err());
        let p = preview(&conn, &f, "SomeDev/CoolGameRecomp", None).unwrap();
        assert_eq!(p["existing"]["manual"], true);
        // Y se puede quitar, con su juego.
        remove(&mut conn, &added.slug).unwrap();
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM games WHERE slug = ?1", params![added.game], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn refuses_files_from_outside_the_latest_release_or_without_space() {
        let mut conn = db::open_in_memory().unwrap();
        let plat = platform(&conn);
        let f = fake();
        let mut req = AddRequest {
            input: "SomeDev/CoolGameRecomp".into(),
            asset_url: "https://evil.example/CoolGame.zip".into(),
            game_title: "Cool Game".into(),
            platform: plat,
        };
        assert!(add(&mut conn, &f, &req, None).is_err());
        req.asset_url = format!("{DL}CoolGame-1.2.0-windows-x64.zip");
        assert!(add(&mut conn, &f, &req, Some(10)).is_err());
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM projects", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn the_name_pattern_follows_new_versions() {
        let re = regex::Regex::new(&name_pattern("CoolGame-1.2.0-x64.zip")).unwrap();
        assert!(re.is_match("CoolGame-1.10.3-x64.zip"));
        assert!(!re.is_match("CoolGame-1.10.3-arm64.zip"));
    }
}
