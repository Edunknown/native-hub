//! Importar a la biblioteca un recomp o port que ya estaba instalado en otra carpeta.
//!
//! 1. `preview`: mira la carpeta (sin tocarla), cuenta lo que hay, busca ejecutables y propone
//!    los proyectos del catálogo que mejor encajan, con el motivo de cada propuesta. Nunca elige
//!    por su cuenta: el usuario confirma el proyecto.
//! 2. `import`: con el proyecto confirmado, lleva la carpeta a la carpeta de juegos de NATIVE HUB
//!    y la registra en la biblioteca.
//!    - `move`: en el mismo disco es un renombrado (instantáneo, no copia nada). Entre discos se
//!      copia a una carpeta temporal, se comprueba que está todo (mismos archivos, mismos tamaños)
//!      y solo entonces se borra el original.
//!    - `copy`: igual, pero el original se queda donde estaba.
//!    - `in_place`: se registra sin mover nada (para lo instalado con un instalador propio).
//!
//! Si algo falla antes de terminar, el original queda intacto y no se registra nada.
//! Nada se ejecuta: la versión instalada no se adivina; se marca como desconocida.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use regex::Regex;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::install::{self, find_executables, install_dir_for};
use crate::{Error, Result, time};

/// A partir de aquí la carpeta es «grande»: solo se acepta si tiene un ejecutable en su raíz.
/// Hay recomps reales que pasan de esta cifra (p. ej. fefw-recomp: volcado del juego,
/// caché de shaders y un compilador incluidos), pero una carpeta con varios juegos
/// dentro no suele tener un .exe arriba del todo.
const BIG_FILES: usize = 250_000;
/// Tope absoluto: más que esto no es la carpeta de un juego (y recorrerla tardaría demasiado).
const MAX_FILES: usize = 2_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Move,
    Copy,
    InPlace,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub source: String,
    pub project: String,
    pub mode: Mode,
    /// Ejecutable elegido, relativo a la carpeta de origen.
    pub executable: Option<String>,
}

// ---------- Comprobaciones de la carpeta ----------

fn canon(p: &Path) -> Option<PathBuf> {
    p.canonicalize().ok()
}

/// Carpetas que nunca se mueven enteras: la del usuario, sus carpetas conocidas y las del sistema.
fn is_protected(src: &Path) -> bool {
    let Some(src) = canon(src) else { return true };
    if src.parent().is_none() {
        return true; // raíz de una unidad
    }
    let name = src.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).and_then(|h| canon(&h));
    if let Some(h) = &home {
        if &src == h || h.starts_with(&src) {
            return true;
        }
        const KNOWN: &[&str] = &["desktop", "documents", "downloads", "music", "pictures", "videos", "onedrive", "appdata", "games", "saved games", "escritorio", "documentos", "descargas"];
        if src.parent() == Some(h.as_path()) && KNOWN.contains(&name.as_str()) {
            return true;
        }
    }
    const SYSTEM: &[&str] = &["windows", "program files", "program files (x86)", "programdata", "users"];
    let parent_is_drive = src.parent().is_some_and(|p| p.parent().is_none());
    let steam_common = name == "common" && src.parent().is_some_and(|p| p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("steamapps")));
    (parent_is_drive && SYSTEM.contains(&name.as_str())) || name == "steamapps" || steam_common
}

/// Instalado con su propio instalador (Program Files): moverlo puede romper su desinstalador.
fn under_program_files(src: &Path) -> bool {
    canon(src).is_some_and(|p| p.components().any(|c| c.as_os_str().to_string_lossy().to_lowercase().starts_with("program files")))
}

struct Scan {
    files: usize,
    bytes: u64,
    links: usize,
    too_many: bool,
}

fn scan(dir: &Path) -> Scan {
    let mut s = Scan { files: 0, bytes: 0, links: 0, too_many: false };
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            match e.file_type() {
                Ok(t) if t.is_symlink() => s.links += 1,
                Ok(t) if t.is_dir() => stack.push(e.path()),
                Ok(t) if t.is_file() => {
                    s.files += 1;
                    s.bytes += e.metadata().map(|m| m.len()).unwrap_or(0);
                    if s.files > MAX_FILES {
                        s.too_many = true;
                        return s;
                    }
                }
                _ => {}
            }
        }
    }
    s
}

/// ¿Hay un ejecutable directamente en la raíz de la carpeta (no en subcarpetas)?
fn exe_at_top(dir: &Path, exes: &[PathBuf]) -> bool {
    exes.iter().any(|p| p.strip_prefix(dir).is_ok_and(|r| r.components().count() == 1))
}

/// Motivo para rechazar la carpeta por tamaño, si lo hay.
fn size_problem(files: usize, too_many: bool, top_exe: bool) -> Option<String> {
    if too_many || files > MAX_FILES {
        return Some(crate::i18n::tr(
            "la carpeta tiene más de 2 millones de archivos: no parece la de un juego",
            "the folder has more than 2 million files: it does not look like a game's folder",
        ).into());
    }
    if files > BIG_FILES && !top_exe {
        return Some(crate::i18n::tr(
            "la carpeta tiene muchísimos archivos y ningún ejecutable en su raíz: parece que contiene varios juegos u otras cosas. Elige la carpeta concreta del juego",
            "the folder has a huge number of files and no executable at its top level: it seems to hold several games or other things. Choose the game's own folder",
        ).into());
    }
    None
}

/// ¿Origen y destino en la misma unidad? Entonces mover es un renombrado.
fn same_volume(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let dev = |p: &Path| p.ancestors().find_map(|x| fs::metadata(x).ok()).map(|m| m.dev());
        dev(a).is_some() && dev(a) == dev(b)
    }
    #[cfg(not(unix))]
    {
        let prefix = |p: &Path| p.ancestors().find_map(canon).and_then(|c| c.components().next().map(|c| c.as_os_str().to_string_lossy().to_lowercase()));
        prefix(a).is_some() && prefix(a) == prefix(b)
    }
}

/// Errores que impiden usar la carpeta como origen.
fn check_source(conn: &Connection, src: &Path, root: &Path) -> Result<()> {
    if !src.is_dir() {
        return Err(Error::Invalid(crate::i18n::tr("elige una carpeta que exista", "choose a folder that exists").into()));
    }
    if is_protected(src) {
        return Err(Error::Invalid(crate::i18n::tr(
            "esa carpeta es del sistema o de tu usuario; elige la carpeta concreta del juego",
            "that is a system or user folder; choose the game's own folder",
        ).into()));
    }
    let s = canon(src).ok_or_else(|| Error::Invalid(crate::i18n::tr("no se puede leer la carpeta", "cannot read the folder").into()))?;
    let r = canon(root);
    if let Some(r) = &r {
        if &s == r || r.starts_with(&s) {
            return Err(Error::Invalid(crate::i18n::tr(
                "esa carpeta contiene la carpeta de juegos de NATIVE HUB; elige la carpeta concreta del juego",
                "that folder contains the NATIVE HUB games folder; choose the game's own folder",
            ).into()));
        }
        if s.starts_with(r.join(".native-hub")) {
            return Err(Error::Invalid(crate::i18n::tr("esa carpeta es interna de NATIVE HUB", "that folder is internal to NATIVE HUB").into()));
        }
    }
    // Ni la carpeta de algo que ya está en la biblioteca, ni una que la contenga.
    let mut st = conn.prepare("SELECT project, install_dir FROM installations")?;
    let dirs: Vec<(String, String)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    for (project, dir) in dirs {
        if let Some(d) = canon(Path::new(&dir)) {
            if d == s || d.starts_with(&s) || s.starts_with(&d) {
                return Err(Error::Invalid(crate::t!("esa carpeta ya pertenece a {project}, que está en la biblioteca", "that folder already belongs to {project}, which is in the library")));
            }
        }
    }
    Ok(())
}

// ---------- Identificar el proyecto ----------

fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Palabras demasiado genéricas para identificar nada.
const GENERIC: &[&str] = &["game", "games", "launcher", "main", "app", "client", "release", "win", "win64", "win32", "windows", "x64", "x86", "bin", "port", "recomp", "recompiled", "build", "portable", "setup"];

fn useful(k: &str, min: usize) -> bool {
    k.chars().count() >= min && !GENERIC.contains(&k)
}

/// Primera palabra del nombre de un archivo de release («SoH-Ackbar-Win64.zip» → «soh»).
fn asset_prefix(name: &str) -> Option<String> {
    let first = name.split(['-', '_', '.', ' ']).next().map(norm)?;
    useful(&first, 3).then_some(first)
}

struct Signals {
    folder: String,
    exes: Vec<String>, // nombres de archivo
}

fn score(data: &Value, sig: &Signals) -> (i64, Vec<String>) {
    let mut reasons = Vec::new();
    let mut total = 0;
    let exe_stems: Vec<String> = sig.exes.iter().map(|n| norm(n.trim_end_matches(".exe").trim_end_matches(".EXE"))).collect();

    // 1. El adaptador revisado dice cómo se llama el ejecutable.
    if let Some(h) = data.pointer("/adapter/exeHint").and_then(Value::as_str).and_then(|h| Regex::new(h).ok()) {
        if let Some(n) = sig.exes.iter().find(|n| h.is_match(n)) {
            total += 100;
            reasons.push(crate::t!("su ejecutable se llama {n}", "its executable is called {n}"));
        }
    }
    // 2. Nombre del proyecto, del repositorio y del adaptador.
    let mut keys: Vec<String> = ["/name", "/repo/name", "/adapter/id"]
        .iter()
        .filter_map(|p| data.pointer(p).and_then(Value::as_str))
        .map(norm)
        .filter(|k| useful(k, 4))
        .collect();
    keys.dedup();
    let near = |a: &str, b: &str| a == b || (a.len() >= 5 && b.len() >= 5 && (a.contains(b) || b.contains(a)));
    if let Some((e, _)) = sig.exes.iter().zip(&exe_stems).find(|(_, s)| useful(s, 4) && keys.iter().any(|k| near(s, k))) {
        let exact = keys.iter().any(|k| k == &norm(e.trim_end_matches(".exe")));
        total += if exact { 60 } else { 35 };
        reasons.push(crate::t!("el ejecutable {e} coincide con el nombre del proyecto", "the executable {e} matches the project name"));
    }
    if useful(&sig.folder, 4) && keys.iter().any(|k| near(&sig.folder, k)) {
        total += if keys.contains(&sig.folder) { 50 } else { 25 };
        reasons.push(crate::i18n::tr("el nombre de la carpeta coincide con el del proyecto", "the folder name matches the project name").into());
    }
    // 3. Los archivos de su release empiezan por el nombre del ejecutable («SoH-…zip» y «soh.exe»).
    let mut prefixes: Vec<String> = data
        .pointer("/release/assets")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .chain(data.get("windowsAsset"))
        .filter_map(|a| a["name"].as_str())
        .filter_map(asset_prefix)
        .collect();
    prefixes.sort();
    prefixes.dedup();
    if let Some(e) = sig.exes.iter().zip(&exe_stems).find(|(_, s)| prefixes.contains(s)).map(|(e, _)| e) {
        total += 30;
        reasons.push(crate::t!("los archivos de su release se llaman como {e}", "its release files are named like {e}"));
    } else if prefixes.contains(&sig.folder) {
        total += 20;
        reasons.push(crate::i18n::tr("los archivos de su release se llaman como la carpeta", "its release files are named like the folder").into());
    }
    (total, reasons)
}

fn candidates(conn: &Connection, sig: &Signals, root: &Path) -> Result<Vec<Value>> {
    let installed: Vec<String> = conn.prepare("SELECT project FROM installations")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    let mut st = conn.prepare("SELECT slug, data, listing, COALESCE(stars, 0) FROM projects WHERE listing <> 'hidden'")?;
    let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?)))?;
    let mut out: Vec<(i64, i64, i64, Value)> = Vec::new();
    for row in rows {
        let (slug, data, listing, stars) = row?;
        let Ok(data) = serde_json::from_str::<Value>(&data) else { continue };
        let (s, reasons) = score(&data, sig);
        if s < 25 {
            continue;
        }
        out.push((s, i64::from(listing == "library"), stars, project_json(&slug, &data, root, &installed, reasons, s)));
    }
    out.sort_by(|a, b| (b.0, b.1, b.2).cmp(&(a.0, a.1, a.2)));
    Ok(out.into_iter().take(6).map(|x| x.3).collect())
}

fn project_json(slug: &str, data: &Value, root: &Path, installed: &[String], reasons: Vec<String>, score: i64) -> Value {
    json!({
        "slug": slug,
        "name": data["name"],
        "gameTitle": data["gameTitle"],
        "platform": data["platform"],
        "cover": data["cover"],
        "latestTag": data.pointer("/release/tag"),
        "listing": data["listing"],
        "installed": installed.iter().any(|i| i == slug),
        "targetDir": install_dir_for(root, slug).to_string_lossy(),
        "reasons": reasons,
        "score": score,
    })
}

// ---------- Vista previa ----------

/// Lo que se haría al importar la carpeta. No toca nada.
pub fn preview(conn: &Connection, source: &Path, root: &Path) -> Result<Value> {
    check_source(conn, source, root)?;
    let sc = scan(source);
    if sc.files == 0 {
        return Err(Error::Invalid(crate::i18n::tr("la carpeta está vacía", "the folder is empty").into()));
    }
    let exes = find_executables(source, None);
    let rel = |p: &PathBuf| p.strip_prefix(source).unwrap_or(p).to_string_lossy().replace('\\', "/");
    let sig = Signals {
        folder: norm(&source.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()),
        exes: exes.iter().filter_map(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).collect(),
    };
    let mut warnings: Vec<String> = Vec::new();
    let size = size_problem(sc.files, sc.too_many, exe_at_top(source, &exes));
    if let Some(w) = &size {
        warnings.push(w.clone());
    } else if sc.files > BIG_FILES {
        warnings.push(crate::i18n::tr(
            "tiene muchísimos archivos: si la mueves a otra unidad o la copias, tardará un buen rato",
            "it has a huge number of files: moving it to another drive or copying it will take a while",
        ).into());
    }
    if sc.links > 0 {
        warnings.push(crate::i18n::tr("contiene accesos directos o enlaces simbólicos: solo se puede mover si está en la misma unidad", "it contains symbolic links: it can only be moved within the same drive").into());
    }
    if exes.is_empty() {
        warnings.push(crate::i18n::tr("no he encontrado ningún .exe; después de importarlo tendrás que elegir el ejecutable", "no .exe was found; after importing it you will have to choose the executable").into());
    }
    let program_files = under_program_files(source);
    if program_files {
        warnings.push(crate::i18n::tr(
            "está en Archivos de programa, así que seguramente se instaló con su propio instalador. Moverlo puede romper su desinstalador: mejor regístralo sin moverlo.",
            "it is in Program Files, so it was probably installed with its own installer. Moving it can break its uninstaller: better register it without moving.",
        ).into());
    }
    Ok(json!({
        "source": source.to_string_lossy(),
        "folderName": source.file_name().map(|n| n.to_string_lossy().to_string()),
        "files": sc.files,
        "bytes": sc.bytes,
        "tooMany": size.is_some(),
        "links": sc.links,
        "executables": exes.iter().take(20).map(rel).collect::<Vec<_>>(),
        "sameVolume": same_volume(source, root),
        "programFiles": program_files,
        "installRoot": root.to_string_lossy(),
        "candidates": candidates(conn, &sig, root)?,
        "warnings": warnings,
    }))
}

/// Datos de un proyecto elegido a mano (buscado en el catálogo) para la vista previa.
pub fn target(conn: &Connection, slug: &str, root: &Path) -> Result<Value> {
    let data: String = conn
        .query_row("SELECT data FROM projects WHERE slug = ?1", params![slug], |r| r.get(0))
        .optional()?
        .ok_or_else(|| Error::NotFound(crate::t!("proyecto {slug}", "project {slug}")))?;
    let installed: Vec<String> = conn.prepare("SELECT project FROM installations")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    Ok(project_json(slug, &serde_json::from_str(&data)?, root, &installed, vec![], 0))
}

// ---------- Mover o copiar sin perder nada ----------

fn copy_tree(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for e in fs::read_dir(src)? {
        let e = e?;
        let t = e.file_type()?;
        let to = dst.join(e.file_name());
        if t.is_symlink() {
            return Err(std::io::Error::other(crate::t!("{} es un enlace simbólico", "{} is a symbolic link", e.path().display())));
        } else if t.is_dir() {
            copy_tree(&e.path(), &to)?;
        } else {
            fs::copy(e.path(), &to)?;
        }
    }
    Ok(())
}

/// Ruta relativa → tamaño de cada archivo, para comprobar la copia.
fn manifest(dir: &Path) -> BTreeMap<String, u64> {
    let mut m = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push(p),
                Ok(t) if t.is_file() => {
                    let rel = p.strip_prefix(dir).unwrap_or(&p).to_string_lossy().replace('\\', "/");
                    m.insert(rel, e.metadata().map(|x| x.len()).unwrap_or(0));
                }
                _ => {}
            }
        }
    }
    m
}

fn is_cross_device(e: &std::io::Error) -> bool {
    if e.kind() == ErrorKind::CrossesDevices {
        return true;
    }
    #[cfg(windows)]
    if e.raw_os_error() == Some(17) {
        return true; // ERROR_NOT_SAME_DEVICE
    }
    false
}

fn in_use(e: &std::io::Error) -> Error {
    let hint = match e.kind() {
        ErrorKind::PermissionDenied => crate::i18n::tr(
            " Cierra el juego y cualquier ventana del Explorador abierta en esa carpeta y vuelve a intentarlo.",
            " Close the game and any Explorer window open on that folder, then try again.",
        ),
        _ => "",
    };
    Error::Invalid(crate::t!("no se pudo mover la carpeta: {e}.{hint} No se ha cambiado nada.", "could not move the folder: {e}.{hint} Nothing was changed."))
}

/// Resultado de llevar la carpeta a su sitio.
struct Placed {
    /// Si el original no se pudo borrar del todo después de copiarlo, aquí está el aviso.
    leftover: Option<String>,
    renamed: bool,
}

/// Copia `src` a `dst` pasando por una carpeta temporal y comprueba la copia. Si algo falla,
/// borra la temporal y deja `src` como estaba.
fn copy_verified(src: &Path, dst: &Path, root: &Path, slug: &str) -> Result<()> {
    let tmp = root.join(".native-hub").join("import").join(format!("{slug}-{}", time::now_unix()));
    let fail = |e: String| {
        let _ = fs::remove_dir_all(&tmp);
        Error::Invalid(crate::t!("no se pudo copiar la carpeta: {e}. El original sigue intacto.", "could not copy the folder: {e}. The original is untouched."))
    };
    copy_tree(src, &tmp).map_err(|e| fail(e.to_string()))?;
    let (a, b) = (manifest(src), manifest(&tmp));
    if a != b {
        let missing = a.keys().find(|k| b.get(*k) != a.get(*k)).cloned().unwrap_or_default();
        return Err(fail(crate::t!("la copia no coincide con el original ({missing})", "the copy does not match the original ({missing})")));
    }
    fs::rename(&tmp, dst).map_err(|e| fail(e.to_string()))?;
    Ok(())
}

fn place(src: &Path, dst: &Path, root: &Path, slug: &str, mode: Mode) -> Result<Placed> {
    if mode == Mode::InPlace {
        return Ok(Placed { leftover: None, renamed: false });
    }
    if dst.exists() {
        // Solo vale una carpeta vacía (se quita para que el renombrado funcione).
        fs::remove_dir(dst).map_err(|_| Error::Invalid(crate::t!("la carpeta {} ya existe y no está vacía", "the folder {} already exists and is not empty", dst.display())))?;
    }
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).map_err(|e| Error::Invalid(crate::t!("no se puede crear la carpeta: {e}", "cannot create the folder: {e}")))?;
    }
    if mode == Mode::Move {
        match fs::rename(src, dst) {
            Ok(()) => return Ok(Placed { leftover: None, renamed: true }),
            Err(e) if is_cross_device(&e) => {}
            Err(e) => return Err(in_use(&e)),
        }
    }
    copy_verified(src, dst, root, slug)?;
    let leftover = if mode == Mode::Move {
        fs::remove_dir_all(src).err().map(|e| {
            crate::t!(
                "El juego ya está en su sitio, pero no se pudo borrar del todo la carpeta original ({e}). Puedes borrarla a mano: {}",
                "The game is in place, but the original folder could not be fully deleted ({e}). You can delete it by hand: {}",
                src.display()
            )
        })
    } else {
        None
    };
    Ok(Placed { leftover, renamed: false })
}

/// Deshace `place` si el registro en la base de datos falla.
fn unplace(src: &Path, dst: &Path, placed: &Placed, mode: Mode) {
    match (mode, placed.renamed) {
        (Mode::InPlace, _) => {}
        (Mode::Move, true) => {
            let _ = fs::rename(dst, src);
        }
        // Copia: el original sigue (en «copy» siempre; en «move» si no se pudo borrar).
        _ if src.is_dir() => {
            let _ = fs::remove_dir_all(dst);
        }
        _ => {}
    }
}

// ---------- Importar ----------

/// Importa la carpeta como instalación del proyecto elegido. Devuelve la instalación.
pub fn import(conn: &Connection, req: &Request, root: &Path) -> Result<Value> {
    let src = PathBuf::from(&req.source);
    check_source(conn, &src, root)?;
    let data: String = conn
        .query_row("SELECT data FROM projects WHERE slug = ?1", params![req.project], |r| r.get(0))
        .optional()?
        .ok_or_else(|| Error::NotFound(crate::t!("proyecto {}", "project {}", req.project)))?;
    let data: Value = serde_json::from_str(&data)?;
    if conn.query_row("SELECT 1 FROM installations WHERE project = ?1", params![req.project], |_| Ok(())).optional()?.is_some() {
        return Err(Error::Invalid(crate::i18n::tr("ese proyecto ya está en la biblioteca", "that project is already in the library").into()));
    }
    let sc = scan(&src);
    if sc.files == 0 {
        return Err(Error::Invalid(crate::i18n::tr("la carpeta está vacía", "the folder is empty").into()));
    }
    if let Some(why) = size_problem(sc.files, sc.too_many, exe_at_top(&src, &find_executables(&src, None))) {
        return Err(Error::Invalid(why));
    }

    let target = install_dir_for(root, &req.project);
    // Ya está justo donde tocaría: solo se registra.
    let already_there = canon(&src).is_some() && canon(&src) == canon(&target);
    let mode = if already_there { Mode::InPlace } else { req.mode };
    let dst = if mode == Mode::InPlace { src.clone() } else { target };
    if mode != Mode::InPlace && dst.exists() && fs::read_dir(&dst).map(|mut d| d.next().is_some()).unwrap_or(true) {
        return Err(Error::Invalid(crate::t!("la carpeta {} ya existe y no está vacía", "the folder {} already exists and is not empty", dst.display())));
    }
    if mode != Mode::InPlace && sc.links > 0 && !same_volume(&src, root) {
        return Err(Error::Invalid(crate::i18n::tr(
            "la carpeta contiene enlaces simbólicos y está en otra unidad: no se puede copiar sin perderlos. Regístrala sin moverla.",
            "the folder contains symbolic links and is on another drive: it cannot be copied without losing them. Register it without moving.",
        ).into()));
    }

    // Ejecutable: el elegido o el que se encuentre, calculado antes de mover (rutas relativas).
    let hint = data.pointer("/adapter/exeHint").and_then(Value::as_str).map(str::to_owned);
    let rel_of = |p: &Path| p.strip_prefix(&src).ok().map(Path::to_path_buf);
    let (exe_rel, candidates, pending): (Option<PathBuf>, Vec<PathBuf>, Option<&str>) = match &req.executable {
        Some(e) => {
            let rel = PathBuf::from(e.replace('\\', "/"));
            if rel.is_absolute() || rel.components().any(|c| !matches!(c, std::path::Component::Normal(_))) || !src.join(&rel).is_file() {
                return Err(Error::Invalid(crate::i18n::tr("el ejecutable tiene que estar dentro de la carpeta", "the executable must be inside the folder").into()));
            }
            (Some(rel.clone()), vec![rel], None)
        }
        None => {
            let c = find_executables(&src, hint.as_deref());
            let rels: Vec<PathBuf> = c.iter().filter_map(|p| rel_of(p)).collect();
            let top = rels.iter().map(|p| p.components().count()).min().unwrap_or(0);
            let at_top: Vec<_> = rels.iter().filter(|p| p.components().count() == top).cloned().collect();
            match (rels.len(), at_top.len()) {
                (0, _) => (None, rels, Some("no_exe")),
                (_, 1) => (Some(at_top[0].clone()), rels, None),
                _ => (None, rels, Some("choose_exe")),
            }
        }
    };

    let placed = place(&src, &dst, root, &req.project, mode)?;
    let exe = exe_rel.map(|r| dst.join(r));
    let state = if exe.is_some() { "ready" } else { "needs_files" };
    let adapter = data.get("adapter").filter(|a| a.is_object()).map(|a| json!({"id": a["id"], "version": a["version"]}));
    let config = json!({
        "method": "imported",
        "pending": pending,
        "candidates": candidates.iter().map(|c| dst.join(c).to_string_lossy().to_string()).collect::<Vec<_>>(),
        "adapter": adapter,
        "userFiles": {},
        "imported": {"from": src.to_string_lossy(), "mode": mode_name(mode), "at": time::now_iso(), "leftover": placed.leftover},
    });
    let res = (|| -> Result<i64> {
        let tx = conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO installations (project, release_tag, install_dir, executable_path, state, installed_at, config)
             VALUES (?1, NULL, ?2, ?3, ?4, ?5, ?6)",
            params![req.project, dst.to_string_lossy(), exe.as_ref().map(|e| e.to_string_lossy().to_string()), state, time::now_iso(), config.to_string()],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO audit_log (action, subject, detail) VALUES ('import', ?1, ?2)",
            params![req.project, format!("{} -> {} ({})", src.display(), dst.display(), mode_name(mode))],
        )?;
        tx.commit()?;
        Ok(id)
    })();
    match res {
        Ok(id) => {
            let mut v = install::get(conn, id)?;
            v["leftover"] = json!(placed.leftover);
            Ok(v)
        }
        Err(e) => {
            unplace(&src, &dst, &placed, mode);
            Err(e)
        }
    }
}

fn mode_name(m: Mode) -> &'static str {
    match m {
        Mode::Move => "move",
        Mode::Copy => "copy",
        Mode::InPlace => "in_place",
    }
}

// ---------- Buscar juegos en la carpeta de juegos ----------

/// Revisa las subcarpetas de la carpeta de juegos y añade a la biblioteca las que faltan.
///
/// Solo se añaden solas las que se llaman exactamente como un proyecto del catálogo: así es
/// como NATIVE HUB nombra lo que instala (`<carpeta de juegos>/<proyecto>`), así que no hay
/// nada que adivinar y se registran sin moverlas. Las demás se devuelven en `unknown` para
/// que el usuario elija el proyecto con la importación normal. No se mueve ni se borra nada.
pub fn rescan(conn: &Connection, root: &Path) -> Result<Value> {
    let mut added = Vec::new();
    let mut unknown = Vec::new();
    let mut failed = Vec::new();
    let Ok(rd) = fs::read_dir(root) else {
        return Ok(json!({"added": added, "unknown": unknown, "failed": failed}));
    };
    let registered: Vec<PathBuf> = conn
        .prepare("SELECT install_dir FROM installations")?
        .query_map([], |r| r.get::<_, String>(0))?
        .filter_map(|d| d.ok().and_then(|d| canon(Path::new(&d))))
        .collect();
    let mut dirs: Vec<PathBuf> = rd
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| e.path())
        .collect();
    dirs.sort();
    for dir in dirs {
        let Some(c) = canon(&dir) else { continue };
        if registered.iter().any(|r| r == &c || r.starts_with(&c) || c.starts_with(r)) {
            continue;
        }
        if fs::read_dir(&dir).map(|mut d| d.next().is_none()).unwrap_or(true) {
            continue; // vacía
        }
        let name = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let known: Option<String> = conn
            .query_row("SELECT data FROM projects WHERE slug = ?1", params![name], |r| r.get(0))
            .optional()?;
        let path = dir.to_string_lossy().to_string();
        let installed = conn.query_row("SELECT 1 FROM installations WHERE project = ?1", params![name], |_| Ok(())).optional()?.is_some();
        match known {
            // Ese proyecto ya está en la biblioteca desde otra carpeta: esta sobra, no se toca.
            Some(_) if installed => {}
            Some(data) => {
                let req = Request { source: path.clone(), project: name.clone(), mode: Mode::InPlace, executable: None };
                match import(conn, &req, root) {
                    Ok(inst) => {
                        let title = serde_json::from_str::<Value>(&data).ok().and_then(|d| d["gameTitle"].as_str().map(str::to_owned)).unwrap_or_else(|| name.clone());
                        added.push(json!({"project": name, "title": title, "path": path, "state": inst["state"]}));
                    }
                    Err(e) => failed.push(json!({"path": path, "error": e.to_string()})),
                }
            }
            None => unknown.push(json!({"path": path, "name": name})),
        }
    }
    Ok(json!({"added": added, "unknown": unknown, "failed": failed}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tamano_de_la_carpeta() {
        // Normal: sin problema, tenga o no ejecutable arriba.
        assert!(size_problem(5_000, false, false).is_none());
        // Recomp grande (fefw-recomp: volcado + caché de shaders + compilador) con su .exe en la raíz.
        assert!(size_problem(400_000, false, true).is_none());
        // Igual de grande pero sin .exe arriba: parece una carpeta con varios juegos.
        assert!(size_problem(400_000, false, false).is_some());
        // Por encima del tope, nunca.
        assert!(size_problem(MAX_FILES + 1, true, true).is_some());
    }

    #[test]
    fn ejecutable_en_la_raiz() {
        let d = Path::new("/juegos/fefw");
        assert!(exe_at_top(d, &[d.join("fefw.exe")]));
        assert!(!exe_at_top(d, &[d.join("bin").join("fefw.exe")]));
        assert!(!exe_at_top(d, &[]));
    }
}
