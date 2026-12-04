//! Installation Manager y Game File Validator (fase 5).
//!
//! Cada proyecto se instala con un **plan** que se enseña antes de hacer nada. El plan sale
//! del tipo de archivo descargado y, si existe, del **adaptador revisado** del proyecto
//! (`catalog/adapters/*.json`): un JSON declarativo con un vocabulario cerrado. Ningún
//! adaptador ejecuta scripts ni comandos.
//!
//! - ZIP: se extrae dentro de la carpeta del juego, sin rutas que se salgan de ella.
//! - EXE portable: se copia tal cual.
//! - Instalador (.exe/.msi con setup/installer en el nombre): se abre SOLO si el usuario lo
//!   pide, y después elige él el ejecutable instalado.
//! - 7z / RAR: no se extraen aquí; se abre la carpeta para hacerlo a mano.
//!
//! Nada se ejecuta al instalar. Ejecutar el juego es una acción explícita del usuario.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

use regex::Regex;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{Error, Result, download, time};

const MAX_UNPACKED: u64 = 64 * 1024 * 1024 * 1024;
const MAX_ENTRIES: usize = 200_000;

// ---------- Adaptadores ----------

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UserFileRule {
    pub key: String,
    pub label: String,
    pub extensions: Vec<String>,
    /// Primeros bytes aceptados, en hexadecimal (p. ej. las tres ordenaciones de una ROM de N64).
    pub magic: Vec<String>,
    pub min_size: Option<u64>,
    pub max_size: Option<u64>,
    /// SHA-1 aceptados, solo si el proyecto los publica.
    pub sha1: Vec<String>,
    /// "first_launch": el propio juego lo pide al abrirlo; NATIVE HUB solo ayuda a comprobarlo.
    pub when: String,
    pub help: Option<String>,
    /// English texts (optional; Spanish is used when missing).
    pub label_en: Option<String>,
    pub help_en: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Adapter {
    pub id: String,
    pub version: u32,
    pub reviewed_at: Option<String>,
    /// Expresión regular para elegir el ejecutable dentro de lo extraído (solo si se conoce).
    pub exe_hint: Option<String>,
    /// The same for the native Linux build (an AppImage, a binary or a launcher script).
    pub exe_hint_linux: Option<String>,
    /// The same for the macOS build (matched against the app's main program or a binary).
    pub exe_hint_macos: Option<String>,
    pub first_run: Option<String>,
    pub user_files: Vec<UserFileRule>,
    /// Rutas que una actualización no debe tocar (fase 6).
    pub preserve: Vec<String>,
    /// Where the game keeps its saves, per build (synced between the PC and the Steam Deck).
    pub saves: Vec<crate::saves::SaveRule>,
    pub notes: Vec<String>,
    pub first_run_en: Option<String>,
    pub notes_en: Vec<String>,
}

impl Adapter {
    /// Puts the texts of the interface language in the main fields.
    pub fn localized(mut self) -> Self {
        if crate::i18n::en() {
            if self.first_run_en.is_some() {
                self.first_run = self.first_run_en.clone();
            }
            if !self.notes_en.is_empty() {
                self.notes = self.notes_en.clone();
            }
            for f in &mut self.user_files {
                if let Some(l) = &f.label_en {
                    f.label = l.clone();
                }
                if f.help_en.is_some() {
                    f.help = f.help_en.clone();
                }
            }
        }
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    ExtractZip,
    /// tar.gz, tar.xz, tar.zst or plain tar (Linux builds).
    ExtractTar,
    CopyExe,
    /// A Linux AppImage: copied and made executable.
    CopyAppImage,
    /// A macOS disk image (.dmg): mounted read-only, its apps copied, and unmounted.
    MountDmg,
    Installer,
    Manual,
}

pub fn method_for(asset_name: &str) -> Method {
    let n = asset_name.to_lowercase();
    if n.ends_with(".zip") {
        Method::ExtractZip
    } else if tar_kind(&n).is_some() {
        Method::ExtractTar
    } else if n.ends_with(".appimage") {
        Method::CopyAppImage
    } else if n.ends_with(".dmg") {
        Method::MountDmg
    } else if n.ends_with(".msi") || (n.ends_with(".exe") && Regex::new(r"(setup|install)").expect("regex").is_match(&n)) {
        Method::Installer
    } else if n.ends_with(".exe") {
        Method::CopyExe
    } else {
        Method::Manual
    }
}

impl Method {
    /// The file is unpacked into the game folder (and can be deleted afterwards).
    pub fn is_archive(self) -> bool {
        matches!(self, Method::ExtractZip | Method::ExtractTar | Method::MountDmg)
    }
    /// The file is copied as it is into the game folder.
    pub fn is_copy(self) -> bool {
        matches!(self, Method::CopyExe | Method::CopyAppImage)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TarKind {
    Plain,
    Gzip,
    Xz,
    Zstd,
}

fn tar_kind(lower_name: &str) -> Option<TarKind> {
    let n = lower_name;
    if n.ends_with(".tar.gz") || n.ends_with(".tgz") {
        Some(TarKind::Gzip)
    } else if n.ends_with(".tar.xz") || n.ends_with(".txz") {
        Some(TarKind::Xz)
    } else if n.ends_with(".tar.zst") || n.ends_with(".tzst") {
        Some(TarKind::Zstd)
    } else if n.ends_with(".tar") {
        Some(TarKind::Plain)
    } else {
        None
    }
}

/// Unpacks a ZIP or tar archive, or a macOS disk image (`asset_name` says which) into `dest`.
/// On a Mac the quarantine mark is then removed from what was unpacked (see
/// [`clear_quarantine`]).
pub fn unpack(file: &Path, asset_name: &str, dest: &Path) -> Result<usize> {
    let n = match method_for(asset_name) {
        Method::ExtractZip => extract_zip(file, dest),
        Method::ExtractTar => extract_tar(file, tar_kind(&asset_name.to_lowercase()).unwrap_or(TarKind::Plain), dest),
        Method::MountDmg => extract_dmg(file, dest),
        _ => Err(Error::Invalid(crate::i18n::tr("ese archivo no es un ZIP ni un tar", "that file is not a ZIP or a tar").into())),
    }?;
    clear_quarantine(dest);
    Ok(n)
}

/// Copies the contents of a macOS disk image into `dest`: it is mounted read-only and hidden
/// (`hdiutil attach -nobrowse -readonly`), everything but the usual shortcuts (the link to
/// /Applications, hidden files) is copied with `ditto` (which keeps the app's signature,
/// links and attributes), and the image is unmounted. Nothing inside it is run. A licence
/// shown by the image is accepted only to mount it; the game's own terms still apply.
#[cfg(target_os = "macos")]
fn extract_dmg(file: &Path, dest: &Path) -> Result<usize> {
    use std::process::{Command, Stdio};
    let mount = std::env::temp_dir().join(format!("native-hub-dmg-{}-{}", std::process::id(), time::now_unix()));
    fs::create_dir_all(&mount).map_err(|e| Error::Invalid(e.to_string()))?;
    let mut child = Command::new("/usr/bin/hdiutil")
        .args(["attach", "-nobrowse", "-readonly", "-noautoopen", "-mountpoint"])
        .arg(&mount)
        .arg(file)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| Error::Invalid(crate::t!("no se puede abrir la imagen de disco: {e}", "cannot open the disk image: {e}")))?;
    if let Some(mut stdin) = child.stdin.take() {
        // Images with a licence ask for "Y" before mounting.
        let _ = stdin.write_all(b"Y\n");
    }
    let out = child.wait_with_output().map_err(|e| Error::Invalid(e.to_string()))?;
    if !out.status.success() {
        let _ = fs::remove_dir(&mount);
        return Err(Error::Invalid(crate::t!(
            "no se puede montar la imagen de disco: {}",
            "cannot mount the disk image: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    let copy = || -> Result<usize> {
        fs::create_dir_all(dest).map_err(|e| Error::Invalid(crate::t!("no se puede crear la carpeta: {e}", "cannot create the folder: {e}")))?;
        let mut n = 0;
        for e in fs::read_dir(&mount).map_err(|e| Error::Invalid(e.to_string()))?.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            // Hidden files (.background, .DS_Store…) and the shortcut to /Applications.
            if name.starts_with('.') || e.file_type().is_ok_and(|t| t.is_symlink()) {
                continue;
            }
            let st = Command::new("/usr/bin/ditto")
                .arg(e.path())
                .arg(dest.join(&name))
                .status()
                .map_err(|e| Error::Invalid(e.to_string()))?;
            if !st.success() {
                return Err(Error::Invalid(crate::t!("no se pudo copiar {name} de la imagen de disco", "could not copy {name} from the disk image")));
            }
            n += 1;
        }
        Ok(n)
    };
    let result = copy();
    let _ = Command::new("/usr/bin/hdiutil").args(["detach", "-quiet"]).arg(&mount).status();
    let _ = Command::new("/usr/bin/hdiutil").args(["detach", "-quiet", "-force"]).arg(&mount).status();
    let _ = fs::remove_dir(&mount);
    result
}

#[cfg(not(target_os = "macos"))]
fn extract_dmg(_: &Path, _: &Path) -> Result<usize> {
    Err(Error::Invalid(crate::i18n::tr("las imágenes de disco .dmg solo se pueden abrir en un Mac", ".dmg disk images can only be opened on a Mac").into()))
}

/// macOS: removes the quarantine mark from a game NATIVE HUB has just installed from the
/// project's official release (checked against its SHA-256 when the project publishes one),
/// so Gatekeeper does not refuse to open an unsigned build. Files NATIVE HUB downloads do
/// not normally carry the mark; this covers archives that keep it inside. Does nothing
/// elsewhere.
pub fn clear_quarantine(path: &Path) {
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("/usr/bin/xattr")
            .args(["-dr", "com.apple.quarantine"])
            .arg(path)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
    #[cfg(not(target_os = "macos"))]
    let _ = path;
}

/// Copies a portable file (.exe or AppImage) into `dir`, executable. Returns its new path.
pub fn copy_portable(file: &Path, asset_name: &str, dir: &Path) -> Result<PathBuf> {
    let name = download::safe_file_name(asset_name).ok_or_else(|| Error::Invalid(crate::i18n::tr("nombre de archivo no válido", "invalid file name").into()))?;
    let to = dir.join(name);
    fs::copy(file, &to).map_err(|e| Error::Invalid(crate::t!("no se puede copiar: {e}", "cannot copy: {e}")))?;
    make_executable(&to);
    Ok(to)
}

/// Sets the executable bits (Linux); does nothing on Windows.
pub fn make_executable(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(m) = fs::metadata(path) {
            let mode = m.permissions().mode();
            if mode & 0o111 != 0o111 {
                let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode | 0o755));
            }
        }
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// Carpeta de un juego dentro de la carpeta raíz de instalación.
pub fn install_dir_for(root: &Path, slug: &str) -> PathBuf {
    root.join(slug)
}

struct ProjectInfo {
    data: Value,
    adapter: Option<Adapter>,
}

fn project(conn: &Connection, slug: &str) -> Result<ProjectInfo> {
    let data: String = conn
        .query_row("SELECT data FROM projects WHERE slug = ?1", params![slug], |r| r.get(0))
        .optional()?
        .ok_or_else(|| Error::NotFound(crate::t!("proyecto {slug}", "project {slug}")))?;
    let data: Value = serde_json::from_str(&data)?;
    let adapter = data.get("adapter").filter(|a| a.is_object()).and_then(|a| serde_json::from_value::<Adapter>(a.clone()).ok()).map(Adapter::localized);
    Ok(ProjectInfo { data, adapter })
}

/// Descarga terminada que se usará para instalar: la más reciente del proyecto, sea el archivo
/// recomendado o uno elegido en el selector de releases (`_url` se conserva por compatibilidad).
/// Devuelve (id, ruta, versión, nombre del archivo).
fn finished_download(conn: &Connection, slug: &str, _url: &str) -> Result<Option<(i64, String, Option<String>, String)>> {
    Ok(conn
        .query_row(
            "SELECT id, dest_path, release_tag, COALESCE(asset_name, '') FROM downloads
             WHERE project = ?1 AND state = 'done' ORDER BY finished_at DESC, id DESC LIMIT 1",
            params![slug],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?)
}

/// Plan de instalación que se enseña al usuario antes de hacer nada.
pub fn plan(conn: &Connection, slug: &str, root: &Path) -> Result<Value> {
    let p = project(conn, slug)?;
    let dl = finished_download(conn, slug, "")?;
    if dl.is_none() && !crate::platform::installable_here(&p.data) {
        return Err(Error::Invalid(crate::platform::not_installable_text().into()));
    }
    let asset_name = match &dl {
        Some((_, _, _, n)) if !n.is_empty() => n.clone(),
        _ => crate::platform::preferred_asset(&p.data, None).and_then(|(a, _)| a["name"].as_str().map(str::to_owned)).unwrap_or_default(),
    };
    let method = method_for(&asset_name);
    let dir = install_dir_for(root, slug);
    let existing: Option<i64> =
        conn.query_row("SELECT id FROM installations WHERE project = ?1", params![slug], |r| r.get(0)).optional()?;

    let mut steps: Vec<Value> = Vec::new();
    steps.push(json!({"kind": "download", "text": crate::t!("Usar el archivo descargado de la release oficial: {asset_name}", "Use the file downloaded from the official release: {asset_name}"), "done": dl.is_some()}));
    match method {
        Method::ExtractZip => steps.push(json!({"kind": "extract", "text": crate::t!("Extraer el ZIP en {} y después borrar el ZIP", "Extract the ZIP into {} and then delete the ZIP", dir.display())})),
        Method::ExtractTar => steps.push(json!({"kind": "extract", "text": crate::t!("Extraer el archivo en {} y después borrarlo", "Extract the archive into {} and then delete it", dir.display())})),
        Method::CopyAppImage => steps.push(json!({"kind": "copy", "text": crate::t!("Copiar el AppImage a {} y marcarlo como ejecutable", "Copy the AppImage to {} and mark it executable", dir.display())})),
        Method::MountDmg => steps.push(json!({"kind": "extract", "text": crate::t!("Abrir la imagen de disco sin ejecutar nada, copiar la app a {} y después borrar la imagen", "Open the disk image without running anything, copy the app into {} and then delete the image", dir.display())})),
        Method::CopyExe => steps.push(json!({"kind": "copy", "text": crate::t!("Copiar el ejecutable portable a {}", "Copy the portable executable to {}", dir.display())})),
        Method::Installer => steps.push(json!({"kind": "installer", "text": crate::i18n::tr("Es un instalador: NATIVE HUB lo abrirá solo cuando tú lo pidas, y después eliges el ejecutable que haya instalado.", "It is an installer: NATIVE HUB will only run it when you ask, and then you choose the executable it installed.")})),
        Method::Manual => steps.push(json!({"kind": "manual", "text": crate::i18n::tr("Este formato (7z, RAR u otro) no se extrae automáticamente: se abrirá la carpeta para que lo hagas tú y después eliges el ejecutable.", "This format (7z, RAR or other) is not extracted automatically: the folder will open so you can do it, and then you choose the executable.")})),
    }
    if method.is_archive() || method == Method::CopyExe {
        steps.push(json!({"kind": "exe", "text": crate::i18n::tr("Buscar el ejecutable del juego. Si hay varios, te pediré que elijas.", "Find the game executable. If there are several, you will be asked to choose.")}));
    }
    if let Some(a) = &p.adapter {
        for f in &a.user_files {
            let when = match f.when.as_str() {
                "first_launch" => crate::i18n::tr("El juego te lo pedirá al abrirlo por primera vez; aquí puedes comprobar antes que es el correcto.", "The game will ask for it the first time you open it; here you can check beforehand that it is the right one."),
                // The game does not ask: the user copies it (NATIVE HUB never copies game files).
                "manual" => crate::i18n::tr("Tienes que copiarlo tú donde indica el proyecto; aquí puedes comprobar antes que es el correcto.", "You copy it yourself where the project says; here you can check beforehand that it is the right one."),
                _ => crate::i18n::tr("Te lo pediré durante la instalación.", "You will be asked for it during installation."),
            };
            steps.push(json!({"kind": "user_file", "text": format!("{}. {when}", f.label)}));
        }
        if let Some(fr) = &a.first_run {
            steps.push(json!({"kind": "first_run", "text": fr}));
        }
    } else if let Some(req) = (if crate::i18n::en() { p.data["requirementsTextEn"].as_str() } else { None }).or(p.data["requirementsText"].as_str()) {
        steps.push(json!({"kind": "requirements", "text": crate::t!("Requisitos según el proyecto: {req}", "Requirements according to the project: {req}")}));
    }
    let os = crate::platform::asset_os(&asset_name);
    if crate::platform::is_linux() && os == "windows" {
        steps.push(json!({"kind": "proton", "text": crate::i18n::tr("Es la versión de Windows: en Linux se abrirá con Proton.", "It is the Windows build: on Linux it opens with Proton.")}));
    }
    if crate::platform::is_macos() && os == "windows" && !method.is_archive() {
        return Err(Error::Invalid(windows_on_mac().into()));
    }
    steps.push(json!({"kind": "nothing_runs", "text": crate::i18n::tr("Nada se ejecuta durante la instalación. El juego solo se abre cuando pulses «Ejecutar».", "Nothing runs during installation. The game only opens when you press \"Launch\".")}));

    Ok(json!({
        "project": slug,
        "name": p.data["name"],
        "gameTitle": p.data["gameTitle"],
        "assetName": asset_name,
        "assetOs": os,
        "method": method,
        "installDir": dir.to_string_lossy(),
        "dirExists": dir.exists() && fs::read_dir(&dir).map(|mut d| d.next().is_some()).unwrap_or(false),
        "downloaded": dl.is_some(),
        "releaseTag": p.data.pointer("/release/tag"),
        "adapter": p.adapter.as_ref().map(|a| json!({"id": a.id, "version": a.version, "reviewedAt": a.reviewed_at, "userFiles": a.user_files})),
        "reviewed": p.adapter.as_ref().and_then(|a| a.reviewed_at.as_ref()).is_some(),
        "alreadyInstalled": existing,
        "steps": steps,
    }))
}

// ---------- Extracción segura ----------

/// Whether every entry hangs from one root folder, which is then removed. A macOS app
/// (Name.app) is never removed: it is the game itself, not a wrapper folder.
fn strip_common_root(names: &[(PathBuf, bool)]) -> bool {
    let first = |p: &PathBuf| p.components().next().map(|c| c.as_os_str().to_owned());
    let root = names.first().and_then(|(p, _)| first(p));
    let is_app = root.as_ref().is_some_and(|r| r.to_string_lossy().to_lowercase().ends_with(".app"));
    !is_app && root.as_ref().is_some_and(|r| names.iter().all(|(n, dir)| first(n).as_ref() == Some(r) && (n.components().count() > 1 || *dir)))
        && names.iter().any(|(n, _)| n.components().count() > 1)
}

/// Relative path inside an archive, or `None` if it is absolute or leaves the folder.
fn clean_rel(p: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::Normal(x) => out.push(x),
            Component::CurDir => {}
            _ => return None,
        }
    }
    Some(out)
}

/// Creates a symbolic link from an archive (Linux builds use them for their libraries) only
/// when its target is relative and stays inside the game folder. Elsewhere it is skipped.
fn safe_symlink(dest: &Path, rel: &Path, target: &Path) -> bool {
    let Some(parent) = rel.parent() else { return false };
    let mut depth: i64 = parent.components().count() as i64;
    for c in target.components() {
        match c {
            Component::Normal(_) => depth += 1,
            Component::CurDir => {}
            Component::ParentDir => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            _ => return false,
        }
    }
    #[cfg(unix)]
    {
        let out = dest.join(rel);
        if let Some(p) = out.parent() {
            let _ = fs::create_dir_all(p);
        }
        let _ = fs::remove_file(&out);
        std::os::unix::fs::symlink(target, &out).is_ok()
    }
    #[cfg(not(unix))]
    {
        let _ = dest;
        false
    }
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: Option<u32>) {
    use std::os::unix::fs::PermissionsExt;
    if let Some(m) = mode.map(|m| m & 0o777).filter(|m| *m != 0) {
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(m | 0o600));
    }
}
#[cfg(not(unix))]
fn set_mode(_: &Path, _: Option<u32>) {}

fn write_stream(r: &mut dyn Read, out: &Path) -> Result<()> {
    if let Some(parent) = out.parent() {
        fs::create_dir_all(parent).map_err(|e| Error::Invalid(e.to_string()))?;
    }
    let mut w = File::create(out).map_err(|e| av_or(e, &crate::t!("no se puede escribir {}", "cannot write {}", out.display())))?;
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = r.read(&mut buf).map_err(|err| Error::Invalid(crate::t!("archivo dañado: {err}", "damaged archive: {err}")))?;
        if n == 0 {
            break;
        }
        w.write_all(&buf[..n]).map_err(|err| av_or(err, crate::i18n::tr("no se puede escribir", "cannot write")))?;
    }
    Ok(())
}

/// Extrae un ZIP dentro de `dest`. Rechaza rutas absolutas o con `..` y tamaños
/// desproporcionados. Si todo cuelga de una sola carpeta raíz, la quita. En Linux conserva los
/// permisos (ejecutables) y los enlaces simbólicos que no salen de la carpeta.
pub fn extract_zip(zip_path: &Path, dest: &Path) -> Result<usize> {
    let f = File::open(zip_path).map_err(|e| Error::Invalid(crate::t!("no se puede abrir el ZIP: {e}", "cannot open the ZIP: {e}")))?;
    let mut zip = zip::ZipArchive::new(f).map_err(|e| Error::Invalid(crate::t!("ZIP no válido: {e}", "invalid ZIP: {e}")))?;
    if zip.len() > MAX_ENTRIES {
        return Err(Error::Invalid(crate::i18n::tr("el ZIP tiene demasiados archivos", "the ZIP has too many files").into()));
    }
    // ¿Raíz común?
    let mut names = Vec::with_capacity(zip.len());
    let mut total: u64 = 0;
    for i in 0..zip.len() {
        let e = zip.by_index(i).map_err(|e| Error::Invalid(e.to_string()))?;
        let Some(p) = e.enclosed_name() else {
            return Err(Error::Invalid(crate::t!("ruta no permitida dentro del ZIP: {}", "path not allowed inside the ZIP: {}", e.name().map(|c| c.to_string()).unwrap_or_default())));
        };
        if is_resource_fork(&p) {
            continue;
        }
        total = total.saturating_add(e.size());
        // A single top-level name counts as a folder (old behaviour, kept).
        let dir = e.is_dir() || p.components().count() == 1;
        names.push((p, dir));
    }
    if total > MAX_UNPACKED {
        return Err(Error::Invalid(crate::i18n::tr("el ZIP descomprimido ocupa demasiado", "the unpacked ZIP is too large").into()));
    }
    let strip = strip_common_root(&names);

    fs::create_dir_all(dest).map_err(|e| Error::Invalid(crate::t!("no se puede crear la carpeta: {e}", "cannot create the folder: {e}")))?;
    let mut written = 0;
    for i in 0..zip.len() {
        let mut e = zip.by_index(i).map_err(|e| Error::Invalid(e.to_string()))?;
        let rel = e.enclosed_name().expect("comprobado antes");
        if is_resource_fork(&rel) {
            continue;
        }
        let rel: PathBuf = if strip { rel.components().skip(1).collect() } else { rel };
        if rel.as_os_str().is_empty() {
            continue;
        }
        if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
            return Err(Error::Invalid(crate::t!("ruta no permitida dentro del ZIP: {}", "path not allowed inside the ZIP: {}", rel.display())));
        }
        if e.is_symlink() {
            let mut target = String::new();
            if e.read_to_string(&mut target).is_ok() && safe_symlink(dest, &rel, Path::new(target.trim())) {
                written += 1;
            }
            continue;
        }
        let out = dest.join(&rel);
        if e.is_dir() {
            fs::create_dir_all(&out).map_err(|e| Error::Invalid(e.to_string()))?;
            continue;
        }
        let mode = e.unix_mode();
        write_stream(&mut e, &out)?;
        set_mode(&out, mode);
        written += 1;
    }
    Ok(written)
}

/// Finder's ZIP files keep resource forks and attributes in a "__MACOSX" folder: not needed to
/// play, and they would stop the common root folder from being removed.
fn is_resource_fork(p: &Path) -> bool {
    p.components().next().is_some_and(|c| c.as_os_str() == "__MACOSX")
}

fn open_tar(path: &Path, kind: TarKind) -> Result<tar::Archive<Box<dyn Read>>> {
    let f = File::open(path).map_err(|e| Error::Invalid(crate::t!("no se puede abrir el archivo: {e}", "cannot open the archive: {e}")))?;
    let f = std::io::BufReader::new(f);
    let r: Box<dyn Read> = match kind {
        TarKind::Plain => Box::new(f),
        TarKind::Gzip => Box::new(flate2::read::GzDecoder::new(f)),
        TarKind::Xz => Box::new(xz2::read::XzDecoder::new_multi_decoder(f)),
        TarKind::Zstd => Box::new(ruzstd::decoding::StreamingDecoder::new(f).map_err(|e| Error::Invalid(crate::t!("archivo zstd no válido: {e}", "invalid zstd archive: {e}")))?),
    };
    Ok(tar::Archive::new(r))
}

/// Extracts a tar archive (plain, gzip, xz or zstd) into `dest`, with the same rules as
/// `extract_zip`: no paths outside the folder, size and entry limits, common root removed,
/// permissions and inside-the-folder symbolic links kept. Devices, FIFOs and hard links that
/// leave the folder are skipped.
fn extract_tar(path: &Path, kind: TarKind, dest: &Path) -> Result<usize> {
    let bad = |p: &Path| Error::Invalid(crate::t!("ruta no permitida dentro del archivo: {}", "path not allowed inside the archive: {}", p.display()));
    // First pass: names and sizes.
    let mut names = Vec::new();
    let mut total: u64 = 0;
    {
        let mut ar = open_tar(path, kind)?;
        for e in ar.entries().map_err(|e| Error::Invalid(crate::t!("archivo no válido: {e}", "invalid archive: {e}")))? {
            let e = e.map_err(|e| Error::Invalid(crate::t!("archivo dañado: {e}", "damaged archive: {e}")))?;
            let raw = e.path().map_err(|e| Error::Invalid(e.to_string()))?.into_owned();
            let rel = clean_rel(&raw).ok_or_else(|| bad(&raw))?;
            if rel.as_os_str().is_empty() {
                continue;
            }
            total = total.saturating_add(e.header().size().unwrap_or(0));
            names.push((rel, e.header().entry_type().is_dir()));
            if names.len() > MAX_ENTRIES {
                return Err(Error::Invalid(crate::i18n::tr("el archivo tiene demasiados archivos", "the archive has too many files").into()));
            }
        }
    }
    if total > MAX_UNPACKED {
        return Err(Error::Invalid(crate::i18n::tr("el archivo descomprimido ocupa demasiado", "the unpacked archive is too large").into()));
    }
    let strip = strip_common_root(&names);
    fs::create_dir_all(dest).map_err(|e| Error::Invalid(crate::t!("no se puede crear la carpeta: {e}", "cannot create the folder: {e}")))?;
    let mut written = 0;
    let mut ar = open_tar(path, kind)?;
    for e in ar.entries().map_err(|e| Error::Invalid(e.to_string()))? {
        let mut e = e.map_err(|e| Error::Invalid(crate::t!("archivo dañado: {e}", "damaged archive: {e}")))?;
        let raw = e.path().map_err(|e| Error::Invalid(e.to_string()))?.into_owned();
        let rel = clean_rel(&raw).ok_or_else(|| bad(&raw))?;
        let rel: PathBuf = if strip { rel.components().skip(1).collect() } else { rel };
        if rel.as_os_str().is_empty() {
            continue;
        }
        let out = dest.join(&rel);
        let t = e.header().entry_type();
        if t.is_dir() {
            fs::create_dir_all(&out).map_err(|e| Error::Invalid(e.to_string()))?;
        } else if t.is_symlink() {
            if let Ok(Some(target)) = e.link_name()
                && safe_symlink(dest, &rel, &target)
            {
                written += 1;
            }
        } else if t.is_hard_link() {
            // Copy of a file already extracted, only if it is inside the folder.
            if let Ok(Some(target)) = e.link_name()
                && let Some(t) = clean_rel(&target)
            {
                let t: PathBuf = if strip { t.components().skip(1).collect() } else { t };
                if dest.join(&t).is_file() && fs::copy(dest.join(&t), &out).is_ok() {
                    written += 1;
                }
            }
        } else if t.is_file() || t == tar::EntryType::Continuous || t == tar::EntryType::GNUSparse {
            let mode = e.header().mode().ok();
            write_stream(&mut e, &out)?;
            set_mode(&out, mode);
            written += 1;
        }
    }
    Ok(written)
}

/// El antivirus de Windows puede bloquear un ejecutable al extraerlo (error 225/226).
fn av_or(e: std::io::Error, context: &str) -> Error {
    match e.raw_os_error() {
        Some(225) | Some(226) if cfg!(windows) => Error::Invalid(crate::t!(
            "{}Windows ha bloqueado un archivo del ZIP porque su antivirus lo considera peligroso. La instalación se ha cancelado.",
            "{}Windows blocked a file in the ZIP because its antivirus considers it dangerous. The installation was cancelled.",
            download::AV_PREFIX
        )),
        _ => Error::Invalid(format!("{context}: {e}")),
    }
}

/// Kind of launchable file, best first: a macOS app (its main program), native Linux files
/// (AppImage, launcher script, ELF binary) or a loose macOS binary, and then Windows .exe
/// files. On Windows only .exe files are looked for; on a Mac, apps, Mach-O binaries and
/// launcher scripts, never .exe files (a Mac cannot open them).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum ExeKind {
    MacApp,
    AppImage,
    Script,
    Elf,
    Exe,
}

/// Mach-O executables: 64-bit, 32-bit and universal ("fat") binaries.
fn is_mach_o(head: &[u8]) -> bool {
    matches!(head, [0xcf, 0xfa, 0xed, 0xfe] | [0xce, 0xfa, 0xed, 0xfe] | [0xca, 0xfe, 0xba, 0xbe] | [0xbe, 0xba, 0xfe, 0xca])
}

fn exe_kind(p: &Path) -> Option<ExeKind> {
    let name = p.file_name()?.to_string_lossy().to_lowercase();
    if crate::platform::is_macos() {
        return mac_exe_kind(p, &name);
    }
    if name.ends_with(".exe") {
        return Some(ExeKind::Exe);
    }
    if !crate::platform::is_linux() {
        return None;
    }
    if name.ends_with(".appimage") {
        return Some(ExeKind::AppImage);
    }
    // Libraries and objects are ELF files too, and often carry the executable bit.
    if Regex::new(r"\.(so|o|a|ko|dll|pdb|debug|dbg)(\.|$)").expect("regex").is_match(&name) {
        return None;
    }
    let mut head = [0u8; 4];
    let n = File::open(p).and_then(|mut f| f.read(&mut head)).unwrap_or(0);
    if n == 4 && head == [0x7f, b'E', b'L', b'F'] {
        // A binary: executable bit, or no extension (ZIPs often lose the bit).
        return (is_executable(p) || !name.contains('.') || name.ends_with(".x86_64") || name.ends_with(".bin")).then_some(ExeKind::Elf);
    }
    (n >= 2 && head[..2] == *b"#!" && name.ends_with(".sh")).then_some(ExeKind::Script)
}

/// macOS: the main program of an app bundle, a loose Mach-O binary or a launcher script
/// (.sh / .command).
fn mac_exe_kind(p: &Path, name: &str) -> Option<ExeKind> {
    if Regex::new(r"\.(dylib|so|o|a|bundle|plugin|framework|dll|exe|pdb|dsym)(\.|$)").expect("regex").is_match(name) {
        return None;
    }
    let mut head = [0u8; 4];
    let n = File::open(p).and_then(|mut f| f.read(&mut head)).unwrap_or(0);
    if n == 4 && is_mach_o(&head) {
        let in_app = p.parent().and_then(|d| d.parent()).and_then(|d| d.parent()).is_some_and(|b| is_app_bundle(b) && app_executable(b).as_deref() == Some(p));
        if in_app {
            return Some(ExeKind::MacApp);
        }
        return (is_executable(p) || !name.contains('.')).then_some(ExeKind::Elf);
    }
    (n >= 2 && head[..2] == *b"#!" && (name.ends_with(".sh") || name.ends_with(".command"))).then_some(ExeKind::Script)
}

/// Whether `p` is a macOS app bundle (a folder named *.app with Contents/MacOS inside).
pub fn is_app_bundle(p: &Path) -> bool {
    p.extension().is_some_and(|x| x.eq_ignore_ascii_case("app")) && p.join("Contents").join("MacOS").is_dir()
}

/// Main program of a macOS app bundle: `CFBundleExecutable` from its Info.plist (XML, or
/// binary through PlistBuddy), or else the program in Contents/MacOS named like the app, or
/// the only one there.
pub fn app_executable(bundle: &Path) -> Option<PathBuf> {
    let macos = bundle.join("Contents").join("MacOS");
    let plist = bundle.join("Contents").join("Info.plist");
    #[cfg_attr(not(target_os = "macos"), allow(unused_mut))]
    let mut name: Option<String> = fs::read(&plist).ok().and_then(|b| {
        let text = String::from_utf8_lossy(&b);
        Regex::new(r"<key>CFBundleExecutable</key>\s*<string>([^<]+)</string>").expect("regex").captures(&text).map(|c| c[1].trim().to_owned())
    });
    #[cfg(target_os = "macos")]
    if name.is_none() && plist.is_file() {
        name = std::process::Command::new("/usr/libexec/PlistBuddy")
            .args(["-c", "Print :CFBundleExecutable"])
            .arg(&plist)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
            .filter(|s| !s.is_empty());
    }
    if let Some(n) = name.filter(|n| !n.contains('/') && n != ".." && n != ".") {
        let p = macos.join(n);
        if p.is_file() {
            return Some(p);
        }
    }
    let stem = bundle.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let files: Vec<PathBuf> = fs::read_dir(&macos).ok()?.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
    files.iter().find(|p| p.file_name().is_some_and(|n| n.to_string_lossy() == stem)).cloned().or_else(|| (files.len() == 1).then(|| files[0].clone()))
}

/// Whether a folder (up to three levels down) holds a Windows .exe: used on a Mac to say that
/// a downloaded archive is the Windows build.
fn has_windows_exe(dir: &Path, depth: usize) -> bool {
    let Ok(rd) = fs::read_dir(dir) else { return false };
    rd.flatten().any(|e| {
        let p = e.path();
        match e.file_type() {
            Ok(t) if t.is_dir() => depth < 3 && has_windows_exe(&p, depth + 1),
            Ok(t) if t.is_file() => p.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")),
            _ => false,
        }
    })
}

/// Error shown on a Mac for a Windows build.
fn windows_on_mac() -> &'static str {
    crate::i18n::tr(
        "es la versión de Windows y un Mac no puede abrirla: elige en sus releases un archivo para macOS, si el proyecto lo publica",
        "it is the Windows build and a Mac cannot open it: choose a macOS file from its releases, if the project publishes one",
    )
}

fn is_executable(p: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(p).is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        let _ = p;
        false
    }
}

/// Ejecutables candidatos dentro de la instalación, el más probable primero: en Linux, los
/// nativos (AppImage, script de arranque, binario) antes que los .exe de Windows.
pub fn find_executables(dir: &Path, hint: Option<&str>) -> Vec<PathBuf> {
    ranked_executables(dir, hint).into_iter().map(|(_, p)| p).collect()
}

/// Same as `find_executables`, with the sort key (kind, depth) of each candidate.
fn ranked_executables(dir: &Path, hint: Option<&str>) -> Vec<((ExeKind, usize), PathBuf)> {
    let skip = Regex::new(r"(?i)(unins|setup|install|crash|report|vc_?redist|dxsetup|updater|update|helper|elevate|uninstall|7z|python|zig)").expect("regex");
    let hint = hint.and_then(|h| Regex::new(h).ok());
    let mut found = Vec::new();
    fn walk(d: &Path, depth: usize, out: &mut Vec<(usize, ExeKind, PathBuf)>) {
        if depth > 3 {
            return;
        }
        let Ok(rd) = fs::read_dir(d) else { return };
        for e in rd.flatten() {
            let p = e.path();
            match e.file_type() {
                // A macOS app counts once, by its main program (not its helpers and frameworks).
                Ok(t) if t.is_dir() && crate::platform::is_macos() && is_app_bundle(&p) => {
                    if let Some(exe) = app_executable(&p) {
                        out.push((depth, ExeKind::MacApp, exe));
                    }
                }
                // macOS archives made by Finder carry resource forks there.
                Ok(t) if t.is_dir() && e.file_name() == "__MACOSX" => {}
                Ok(t) if t.is_dir() => walk(&p, depth + 1, out),
                Ok(t) if t.is_file() => {
                    if let Some(k) = exe_kind(&p) {
                        out.push((depth, k, p))
                    }
                }
                _ => {}
            }
        }
    }
    walk(dir, 0, &mut found);
    let name = |p: &PathBuf| p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    if let Some(h) = &hint {
        let hinted: Vec<_> = found.iter().filter(|(_, _, p)| h.is_match(&name(p))).map(|(d, k, p)| ((*k, *d), p.clone())).collect();
        if !hinted.is_empty() {
            return hinted;
        }
    }
    let mut good: Vec<_> = found.into_iter().filter(|(_, _, p)| !skip.is_match(&name(p))).collect();
    good.sort_by_key(|(d, k, p)| (*k, *d, name(p).len()));
    good.into_iter().map(|(d, k, p)| ((k, d), p)).collect()
}

/// The executable to use without asking: the best candidate, if no other one is as good.
pub fn best_executable(dir: &Path, hint: Option<&str>) -> (Option<PathBuf>, Vec<PathBuf>) {
    let c = ranked_executables(dir, hint);
    let best = c.first().map(|(k, _)| *k);
    let tied = c.iter().filter(|(k, _)| Some(*k) == best).count();
    let exe = (tied == 1).then(|| c[0].1.clone());
    (exe, c.into_iter().map(|(_, p)| p).collect())
}

fn is_inside(path: &Path, dir: &Path) -> bool {
    match (path.canonicalize(), dir.canonicalize()) {
        (Ok(p), Ok(d)) => p.starts_with(d),
        _ => false,
    }
}

// ---------- Instalar ----------

/// Instala un proyecto ya descargado. Devuelve la fila de la instalación.
pub fn install(conn: &Connection, slug: &str, root: &Path) -> Result<Value> {
    let p = project(conn, slug)?;
    if p.data["takedown"].as_bool() == Some(true) {
        return Err(Error::Invalid(crate::i18n::tr("el proyecto está retirado por DMCA", "the project was taken down by DMCA").into()));
    }
    if conn.query_row("SELECT 1 FROM installations WHERE project = ?1", params![slug], |_| Ok(())).optional()?.is_some() {
        return Err(Error::Invalid(crate::i18n::tr("ya está instalado", "already installed").into()));
    }
    let (_, file, tag, dl_name) = finished_download(conn, slug, "")?.ok_or_else(|| Error::Invalid(crate::i18n::tr("primero descarga el archivo", "download the file first").into()))?;
    let asset_name = if dl_name.is_empty() {
        crate::platform::preferred_asset(&p.data, None).and_then(|(a, _)| a["name"].as_str().map(str::to_owned)).unwrap_or_default()
    } else {
        dl_name
    };
    let file = PathBuf::from(file);
    if !file.exists() {
        return Err(Error::Invalid(crate::i18n::tr("el archivo descargado ya no está en disco; vuelve a descargarlo", "the downloaded file is no longer on disk; download it again").into()));
    }
    let dir = install_dir_for(root, slug);
    if dir.exists() && fs::read_dir(&dir).map(|mut d| d.next().is_some()).unwrap_or(false) {
        return Err(Error::Invalid(crate::t!("la carpeta {} ya existe y no está vacía", "the folder {} already exists and is not empty", dir.display())));
    }
    fs::create_dir_all(&dir).map_err(|e| Error::Invalid(crate::t!("no se puede crear la carpeta: {e}", "cannot create the folder: {e}")))?;

    let method = method_for(&asset_name);
    let os = crate::platform::asset_os(&asset_name);
    let hint = p.adapter.as_ref().and_then(|a| match os {
        "linux" => a.exe_hint_linux.clone(),
        "macos" => a.exe_hint_macos.clone(),
        _ => a.exe_hint.clone(),
    });
    // A Mac cannot open Windows programs (there is no Proton there).
    if crate::platform::is_macos() && matches!(method, Method::CopyExe | Method::Installer) && os == "windows" {
        let _ = fs::remove_dir(&dir);
        return Err(Error::Invalid(windows_on_mac().into()));
    }
    let (exe, candidates, pending) = match method {
        Method::ExtractZip | Method::ExtractTar | Method::MountDmg => {
            if let Err(e) = unpack(&file, &asset_name, &dir) {
                let _ = fs::remove_dir_all(&dir);
                return Err(e);
            }
            // Si un candidato es claramente el mejor, ese es el juego; si no, el usuario elige.
            let (exe, c) = best_executable(&dir, hint.as_deref());
            if crate::platform::is_macos() && c.is_empty() && has_windows_exe(&dir, 0) {
                let _ = fs::remove_dir_all(&dir);
                return Err(Error::Invalid(windows_on_mac().into()));
            }
            match (&exe, c.len()) {
                (_, 0) => (None, c, Some("no_exe")),
                (Some(_), _) => (exe, c, None),
                _ => (None, c, Some("choose_exe")),
            }
        }
        Method::CopyExe | Method::CopyAppImage => {
            let to = copy_portable(&file, &asset_name, &dir)?;
            clear_quarantine(&to);
            (Some(to.clone()), vec![to], None)
        }
        Method::Installer => (None, vec![], Some("run_installer")),
        Method::Manual => {
            let name = download::safe_file_name(&asset_name).unwrap_or_else(|| "archivo".into());
            let _ = fs::copy(&file, dir.join(name));
            (None, vec![], Some("manual_extract"))
        }
    };
    let state = if exe.is_some() { "ready" } else { "needs_files" };
    let config = json!({
        "method": method,
        // "linux" or "macos" (native builds) or "windows" (opened with Proton on Linux).
        // Updates keep it.
        "assetOs": os,
        "pending": pending,
        "candidates": candidates.iter().map(|c| c.to_string_lossy()).collect::<Vec<_>>(),
        "installerPath": if method == Method::Installer { Some(file.to_string_lossy().to_string()) } else { None },
        "adapter": p.adapter.as_ref().map(|a| json!({"id": a.id, "version": a.version})),
        "userFiles": {},
    });
    conn.execute(
        "INSERT INTO installations (project, release_tag, install_dir, executable_path, state, installed_at, config)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![slug, tag, dir.to_string_lossy(), exe.as_ref().map(|e| e.to_string_lossy().to_string()), state, time::now_iso(), config.to_string()],
    )?;
    let id = conn.last_insert_rowid();
    conn.execute("INSERT INTO audit_log (action, subject, detail) VALUES ('install', ?1, ?2)", params![slug, dir.to_string_lossy()])?;
    get(conn, id)
}

/// Registers a game that arrived from another computer («Send to Steam Deck»): it is already
/// complete in `dir` (inside the games folder). Replaces an earlier installation of the same
/// project. `asset_os` "windows" makes it open with Proton on Linux.
pub fn register_received(conn: &Connection, slug: &str, tag: Option<&str>, dir: &Path, exe: &Path, asset_os: &str, from: &str) -> Result<Value> {
    if !is_inside(exe, dir) || !exe.is_file() {
        return Err(Error::Invalid(crate::i18n::tr("el ejecutable no ha llegado", "the executable did not arrive").into()));
    }
    let config = json!({
        "method": "received",
        "assetOs": match asset_os { "linux" => "linux", "macos" => "macos", _ => "windows" },
        "pending": null,
        "candidates": [exe.to_string_lossy()],
        "receivedFrom": from,
        "userFiles": {},
    });
    let existing: Option<i64> = conn.query_row("SELECT id FROM installations WHERE project = ?1", params![slug], |r| r.get(0)).optional()?;
    let id = match existing {
        Some(id) => {
            conn.execute(
                "UPDATE installations SET release_tag = ?2, install_dir = ?3, executable_path = ?4, state = 'ready', updated_at = ?5, config = ?6 WHERE id = ?1",
                params![id, tag, dir.to_string_lossy(), exe.to_string_lossy(), time::now_iso(), config.to_string()],
            )?;
            id
        }
        None => {
            conn.execute(
                "INSERT INTO installations (project, release_tag, install_dir, executable_path, state, installed_at, config) VALUES (?1, ?2, ?3, ?4, 'ready', ?5, ?6)",
                params![slug, tag, dir.to_string_lossy(), exe.to_string_lossy(), time::now_iso(), config.to_string()],
            )?;
            conn.last_insert_rowid()
        }
    };
    conn.execute("INSERT INTO audit_log (action, subject, detail) VALUES ('receive', ?1, ?2)", params![slug, from])?;
    get(conn, id)
}

/// Installs and, when the file was a ZIP that extracted fine, deletes the ZIP and its entry in
/// Downloads: the game folder now holds everything. Other formats (portable .exe, installer,
/// 7z) keep their file. Returns the installation, with `zipRemoved` set when it was deleted.
pub fn install_and_clean(conn: &Connection, slug: &str, root: &Path, downloads_dir: &Path) -> Result<Value> {
    let dl = finished_download(conn, slug, "")?;
    let mut v = install(conn, slug, root)?;
    let extracted = matches!(v.pointer("/config/method").and_then(Value::as_str), Some("extract_zip") | Some("extract_tar") | Some("mount_dmg"));
    if let (true, Some((id, path, _, _))) = (extracted, dl) {
        match download::remove(conn, downloads_dir, id, true) {
            Ok(()) => {
                let gone = !Path::new(&path).exists();
                v["zipRemoved"] = json!(gone);
            }
            Err(e) => v["zipRemoveError"] = json!(e.to_string()),
        }
    }
    Ok(v)
}

/// Projects with a finished download that never reached the Library: not installed, the file
/// is still on disk, and the user has not removed the game from the Library since it was
/// downloaded (so «Quitar de la biblioteca» is respected). Most recent first.
pub fn downloaded_not_installed(conn: &Connection) -> Result<Vec<String>> {
    let mut st = conn.prepare(
        "SELECT d.project, d.dest_path, COALESCE(d.finished_at, '') FROM downloads d
         WHERE d.state = 'done'
           AND d.id = (SELECT d2.id FROM downloads d2 WHERE d2.project = d.project AND d2.state = 'done'
                       ORDER BY d2.finished_at DESC, d2.id DESC LIMIT 1)
           AND NOT EXISTS (SELECT 1 FROM installations i WHERE i.project = d.project)
           AND EXISTS (SELECT 1 FROM projects p WHERE p.slug = d.project)
         ORDER BY d.finished_at DESC, d.id DESC",
    )?;
    let rows: Vec<(String, String, String)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<_>>()?;
    let mut out = Vec::new();
    for (slug, path, finished) in rows {
        if !Path::new(&path).is_file() {
            continue;
        }
        // audit_log.at is «YYYY-MM-DD HH:MM:SS» (UTC); finished_at is ISO with T and Z.
        let since = finished.replace('T', " ").trim_end_matches('Z').chars().take(19).collect::<String>();
        let removed = conn
            .query_row("SELECT 1 FROM audit_log WHERE action = 'uninstall' AND subject = ?1 AND at >= ?2", params![slug, since], |_| Ok(()))
            .optional()?
            .is_some();
        if !removed {
            out.push(slug);
        }
    }
    Ok(out)
}

pub fn get(conn: &Connection, id: i64) -> Result<Value> {
    list_where(conn, "WHERE i.id = ?1", params![id])?.into_iter().next().ok_or_else(|| Error::NotFound(crate::t!("instalación {id}", "installation {id}")))
}

pub fn list(conn: &Connection) -> Result<Vec<Value>> {
    list_where(conn, "", [])
}

fn list_where(conn: &Connection, w: &str, p: impl rusqlite::Params) -> Result<Vec<Value>> {
    let sql = format!(
        "SELECT i.id, i.project, i.release_tag, i.install_dir, i.executable_path, i.state, i.installed_at, i.updated_at, i.config, p.data, {}
         FROM installations i LEFT JOIN projects p ON p.slug = i.project LEFT JOIN games g ON g.slug = p.game {w} ORDER BY i.installed_at DESC",
        crate::query::EFFECTIVE_COVER
    );
    let mut st = conn.prepare(&sql)?;
    let rows = st.query_map(p, |r| {
        let config: Option<String> = r.get(8)?;
        let data: Option<String> = r.get(9)?;
        let mut data: Value = data.and_then(|d| serde_json::from_str(&d).ok()).unwrap_or(Value::Null);
        // The game's cover, the user's own if they set one (same as the catalog queries).
        if let (Value::Object(m), Some(cover)) = (&mut data, r.get::<_, Option<String>>(10)?) {
            m.insert("cover".into(), json!(cover));
        }
        let tag: Option<String> = r.get(2)?;
        let latest = data.pointer("/release/tag").and_then(Value::as_str).map(str::to_owned);
        Ok(json!({
            "id": r.get::<_, i64>(0)?,
            "project": r.get::<_, String>(1)?,
            "releaseTag": tag,
            "latestTag": latest,
            "updateAvailable": matches!((&tag, &latest), (Some(a), Some(b)) if a != b),
            // Imported from another folder: the installed version is not known.
            "versionUnknown": tag.is_none(),
            "installDir": r.get::<_, String>(3)?,
            "executablePath": r.get::<_, Option<String>>(4)?,
            "state": r.get::<_, String>(5)?,
            "installedAt": r.get::<_, String>(6)?,
            "lastPlayedAt": r.get::<_, Option<String>>(7)?,
            "config": config.and_then(|c| serde_json::from_str::<Value>(&c).ok()).unwrap_or(json!({})),
            "projectData": data,
        }))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn row(conn: &Connection, id: i64) -> Result<(String, String, Option<String>, Value)> {
    conn.query_row(
        "SELECT project, install_dir, executable_path, config FROM installations WHERE id = ?1",
        params![id],
        |r| {
            let c: Option<String> = r.get(3)?;
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, c.and_then(|c| serde_json::from_str(&c).ok()).unwrap_or(json!({}))))
        },
    )
    .optional()?
    .ok_or_else(|| Error::NotFound(crate::t!("instalación {id}", "installation {id}")))
}

/// Fija el ejecutable que se abrirá con «Ejecutar». Debe estar dentro de la carpeta del juego,
/// salvo en los instalados con un instalador externo, donde lo elige el usuario.
pub fn set_executable(conn: &Connection, id: i64, exe: &Path) -> Result<Value> {
    let (_, dir, _, mut config) = row(conn, id)?;
    // On a Mac an app can be chosen: its main program is what opens.
    let resolved = (crate::platform::is_macos() && is_app_bundle(exe)).then(|| app_executable(exe)).flatten();
    let exe = resolved.as_deref().unwrap_or(exe);
    if !exe.is_file() || exe_kind(exe).is_none() {
        return Err(Error::Invalid(if crate::platform::is_macos() {
            crate::i18n::tr("elige una app, un binario o un script .sh o .command que exista", "choose an existing app, binary or .sh or .command script")
        } else if crate::platform::is_linux() {
            crate::i18n::tr("elige un AppImage, un binario, un script .sh o un .exe que exista", "choose an existing AppImage, binary, .sh script or .exe")
        } else {
            crate::i18n::tr("elige un archivo .exe que exista", "choose an existing .exe file")
        }.into()));
    }
    let external = matches!(config["method"].as_str(), Some("installer") | Some("manual"));
    if !external && !is_inside(exe, Path::new(&dir)) {
        return Err(Error::Invalid(crate::i18n::tr("el ejecutable tiene que estar dentro de la carpeta del juego", "the executable must be inside the game folder").into()));
    }
    config["pending"] = Value::Null;
    conn.execute(
        "UPDATE installations SET executable_path = ?2, state = 'ready', config = ?3 WHERE id = ?1",
        params![id, exe.to_string_lossy(), config.to_string()],
    )?;
    get(conn, id)
}

/// Lo que hay que lanzar para «Ejecutar»: ejecutable y carpeta de trabajo, ya validados.
pub fn launch_target(conn: &Connection, id: i64) -> Result<(PathBuf, PathBuf)> {
    let (_, dir, exe, config) = row(conn, id)?;
    let exe = PathBuf::from(exe.ok_or_else(|| Error::Invalid(crate::i18n::tr("todavía no hay ejecutable elegido", "no executable chosen yet").into()))?);
    if !exe.is_file() {
        return Err(Error::Invalid(crate::t!("no se encuentra {}", "cannot find {}", exe.display())));
    }
    if crate::platform::is_macos() && crate::launch::is_windows_exe(&exe) {
        return Err(Error::Invalid(windows_on_mac().into()));
    }
    let external = matches!(config["method"].as_str(), Some("installer") | Some("manual"));
    if !external && !is_inside(&exe, Path::new(&dir)) {
        return Err(Error::Invalid(crate::i18n::tr("el ejecutable está fuera de la carpeta del juego", "the executable is outside the game folder").into()));
    }
    let wd = exe.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from(&dir));
    conn.execute("UPDATE installations SET updated_at = ?2 WHERE id = ?1", params![id, time::now_iso()])?;
    conn.execute("INSERT INTO audit_log (action, subject, detail) VALUES ('launch', ?1, ?2)", params![id.to_string(), exe.to_string_lossy()])?;
    Ok((exe, wd))
}

/// Instalador descargado de una instalación de tipo «installer».
pub fn installer_path(conn: &Connection, id: i64) -> Result<PathBuf> {
    let (_, _, _, config) = row(conn, id)?;
    let p = config["installerPath"].as_str().ok_or_else(|| Error::Invalid(crate::i18n::tr("esta instalación no usa instalador", "this installation does not use an installer").into()))?;
    Ok(PathBuf::from(p))
}

/// The file was detected as an installer (by its name) but the user says it is the game itself:
/// copy it into the game folder and use it as the executable. Nothing is run.
pub fn installer_is_game(conn: &Connection, id: i64) -> Result<Value> {
    let (_, dir, _, mut config) = row(conn, id)?;
    let from = installer_path(conn, id)?;
    if !from.is_file() {
        return Err(Error::Invalid(crate::i18n::tr("el archivo descargado ya no está en disco; vuelve a descargarlo", "the downloaded file is no longer on disk; download it again").into()));
    }
    let name = from.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let dir = PathBuf::from(dir);
    fs::create_dir_all(&dir).map_err(|e| Error::Invalid(crate::t!("no se puede crear la carpeta: {e}", "cannot create the folder: {e}")))?;
    let exe = copy_portable(&from, &name, &dir)?;
    config["method"] = json!(Method::CopyExe);
    config["pending"] = Value::Null;
    config["installerPath"] = Value::Null;
    config["candidates"] = json!([exe.to_string_lossy()]);
    conn.execute(
        "UPDATE installations SET executable_path = ?2, state = 'ready', config = ?3 WHERE id = ?1",
        params![id, exe.to_string_lossy(), config.to_string()],
    )?;
    get(conn, id)
}

/// Desinstala: borra la carpeta del juego (solo si está dentro de `root`) y la fila.
/// Los programas instalados con su propio instalador se desinstalan desde Windows.
pub fn uninstall(conn: &Connection, id: i64, root: &Path, delete_files: bool) -> Result<()> {
    let (slug, dir, _, _) = row(conn, id)?;
    if delete_files {
        let d = PathBuf::from(&dir);
        if d.exists() {
            if !is_inside(&d, root) || d.canonicalize().ok() == root.canonicalize().ok() {
                return Err(Error::Invalid(crate::i18n::tr("la carpeta no está dentro de la carpeta de juegos de NATIVE HUB; bórrala a mano", "the folder is not inside the NATIVE HUB games folder; delete it by hand").into()));
            }
            fs::remove_dir_all(&d).map_err(|e| Error::Invalid(crate::t!("no se pudo borrar la carpeta: {e}", "could not delete the folder: {e}")))?;
        }
    }
    conn.execute("DELETE FROM installations WHERE id = ?1", params![id])?;
    conn.execute("INSERT INTO audit_log (action, subject, detail) VALUES ('uninstall', ?1, ?2)", params![slug, dir])?;
    Ok(())
}

// ---------- Game File Validator ----------

/// Comprueba un archivo del usuario contra las reglas del adaptador. No lo copia ni lo modifica.
pub fn validate_user_file(path: &Path, rule: &UserFileRule) -> Result<Value> {
    let meta = fs::metadata(path).map_err(|e| Error::Invalid(crate::t!("no se puede leer el archivo: {e}", "cannot read the file: {e}")))?;
    if !meta.is_file() {
        return Err(Error::Invalid(crate::i18n::tr("eso no es un archivo", "that is not a file").into()));
    }
    let size = meta.len();
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mut head = [0u8; 16];
    let n = File::open(path).and_then(|mut f| f.read(&mut head)).unwrap_or(0);
    let head_hex: String = head[..n].iter().map(|b| format!("{b:02x}")).collect();

    let mut checks = Vec::new();
    let ext_ok = rule.extensions.is_empty() || rule.extensions.iter().any(|e| e.trim_start_matches('.').eq_ignore_ascii_case(&ext));
    checks.push(json!({"check": "extension", "ok": ext_ok, "text": crate::t!("Extensión .{ext}", "Extension .{ext}")}));
    let magic_ok = rule.magic.is_empty() || rule.magic.iter().any(|m| head_hex.starts_with(&m.to_lowercase()));
    if !rule.magic.is_empty() {
        checks.push(json!({"check": "header", "ok": magic_ok, "text": if magic_ok { crate::i18n::tr("La cabecera corresponde al tipo de archivo esperado", "The header matches the expected file type") } else { crate::i18n::tr("La cabecera no es la esperada", "The header is not the expected one") }}));
    }
    let size_ok = rule.min_size.is_none_or(|m| size >= m) && rule.max_size.is_none_or(|m| size <= m);
    if rule.min_size.is_some() || rule.max_size.is_some() {
        checks.push(json!({"check": "size", "ok": size_ok, "text": crate::t!("Tamaño: {size} bytes", "Size: {size} bytes")}));
    }
    let mut sha1_ok = true;
    if !rule.sha1.is_empty() {
        // SHA-1 solo cuando el proyecto publica los valores aceptados.
        use sha1::Digest;
        let mut h = sha1::Sha1::new();
        let mut f = File::open(path).map_err(|e| Error::Invalid(e.to_string()))?;
        let mut buf = vec![0u8; 1 << 16];
        loop {
            let n = f.read(&mut buf).map_err(|e| Error::Invalid(e.to_string()))?;
            if n == 0 {
                break;
            }
            h.update(&buf[..n]);
        }
        let got: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
        sha1_ok = rule.sha1.iter().any(|s| s.eq_ignore_ascii_case(&got));
        checks.push(json!({"check": "sha1", "ok": sha1_ok, "text": format!("SHA-1 {got}")}));
    }
    let ok = ext_ok && magic_ok && size_ok && sha1_ok;
    Ok(json!({"ok": ok, "size": size, "checks": checks}))
}

/// Guarda en la instalación el archivo del usuario validado (solo la ruta, nada se copia).
pub fn record_user_file(conn: &Connection, id: i64, key: &str, path: &Path, valid: bool) -> Result<()> {
    conn.execute("DELETE FROM user_files WHERE installation = ?1 AND requirement_key = ?2", params![id, key])?;
    conn.execute(
        "INSERT INTO user_files (installation, requirement_key, path, size, validated_at, valid) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![id, key, path.to_string_lossy(), fs::metadata(path).map(|m| m.len() as i64).ok(), time::now_iso(), valid],
    )?;
    Ok(())
}

pub fn user_files(conn: &Connection, id: i64) -> Result<Vec<Value>> {
    let mut st = conn.prepare("SELECT requirement_key, path, size, validated_at, valid FROM user_files WHERE installation = ?1")?;
    let rows = st.query_map(params![id], |r| {
        Ok(json!({"key": r.get::<_, String>(0)?, "path": r.get::<_, String>(1)?, "size": r.get::<_, Option<i64>>(2)?,
                  "validatedAt": r.get::<_, Option<String>>(3)?, "valid": r.get::<_, Option<bool>>(4)?}))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn adapter_rule(conn: &Connection, slug: &str, key: &str) -> Result<UserFileRule> {
    let p = project(conn, slug)?;
    p.adapter
        .and_then(|a| a.user_files.into_iter().find(|f| f.key == key))
        .ok_or_else(|| Error::NotFound(crate::t!("requisito {key}", "requirement {key}")))
}

