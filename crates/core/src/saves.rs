//! Save games: where each game keeps them, a fingerprint to compare two computers, and
//! replacing them safely (the previous saves are always kept as a backup).
//!
//! Locations come from the reviewed adapter (`saves`, checked against each project's own
//! documentation or source) or from a folder the user chose for that installation. Tokens:
//! `{game}` (the installation folder), `{appdata}` (Roaming), `{localappdata}`, `{documents}`,
//! `{home}`, `{xdg_config}` (~/.config), `{xdg_data}` (~/.local/share).
//!
//! A Windows build on Linux runs inside its own Proton prefix, so its Windows folders are
//! looked up there (`drive_c/users/steamuser/AppData/...`).

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::link::{self, FileEntry};
use crate::{Error, Result};

/// Saves bigger than this are not synced (something is wrong with the location).
pub const MAX_SAVES_BYTES: u64 = 512 * 1024 * 1024;
/// Backups kept per game.
const KEEP_BACKUPS: usize = 10;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct SaveRule {
    /// "windows", "linux" or "any": which build of the game uses this folder.
    pub os: String,
    pub path: String,
    /// The rule applies only when this file exists in the game folder (portable mode, e.g.
    /// "portable.txt"). Such rules win over the others.
    pub when: Option<String>,
}

/// What is needed to turn a rule into a folder on this computer.
#[derive(Debug, Clone, Default)]
pub struct Env {
    pub game: PathBuf,
    /// "windows" or "linux": the build installed.
    pub asset_os: String,
    /// This computer's OS: "windows" or "linux".
    pub host_os: String,
    pub home: PathBuf,
    /// Windows only: %APPDATA%, %LOCALAPPDATA%, Documents.
    pub appdata: Option<PathBuf>,
    pub localappdata: Option<PathBuf>,
    pub documents: Option<PathBuf>,
    /// Linux: XDG_CONFIG_HOME / XDG_DATA_HOME when set.
    pub xdg_config: Option<PathBuf>,
    pub xdg_data: Option<PathBuf>,
    /// Linux running a Windows build: the game's Proton prefix (`<data>/prefixes/<slug>`).
    pub prefix: Option<PathBuf>,
}

impl Env {
    /// This computer, for a game installed in `game`.
    pub fn here(game: &Path, asset_os: &str, prefix: Option<PathBuf>) -> Env {
        let var = |k: &str| std::env::var_os(k).map(PathBuf::from).filter(|p| p.is_absolute());
        let home = var("HOME").or_else(|| var("USERPROFILE")).unwrap_or_default();
        Env {
            game: game.to_path_buf(),
            asset_os: asset_os.into(),
            host_os: crate::platform::native_os().into(),
            appdata: var("APPDATA"),
            localappdata: var("LOCALAPPDATA"),
            documents: if cfg!(windows) { var("USERPROFILE").map(|p| p.join("Documents")) } else { None },
            xdg_config: var("XDG_CONFIG_HOME"),
            xdg_data: var("XDG_DATA_HOME"),
            home,
            prefix,
        }
    }

    /// Windows user folder inside the Proton prefix ("steamuser" with Proton, the Linux user
    /// name with plain Wine).
    fn prefix_user(&self) -> Option<PathBuf> {
        let users = self.prefix.as_ref()?.join("pfx/drive_c/users");
        let steam = users.join("steamuser");
        if steam.is_dir() {
            return Some(steam);
        }
        if let Ok(rd) = fs::read_dir(&users) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_lowercase();
                if n != "public" && e.path().is_dir() {
                    return Some(e.path());
                }
            }
        }
        // Not created yet (the game never ran): where Proton will put it.
        Some(steam)
    }

    fn token(&self, name: &str) -> Option<PathBuf> {
        let in_prefix = self.asset_os == "windows" && self.host_os != "windows";
        Some(match name {
            "game" => self.game.clone(),
            "appdata" if in_prefix => self.prefix_user()?.join("AppData/Roaming"),
            "localappdata" if in_prefix => self.prefix_user()?.join("AppData/Local"),
            "documents" if in_prefix => self.prefix_user()?.join("Documents"),
            "home" if in_prefix => self.prefix_user()?,
            "appdata" => self.appdata.clone()?,
            "localappdata" => self.localappdata.clone()?,
            "documents" => self.documents.clone()?,
            "home" => self.home.clone(),
            "xdg_config" => self.xdg_config.clone().unwrap_or_else(|| self.home.join(".config")),
            "xdg_data" => self.xdg_data.clone().unwrap_or_else(|| self.home.join(".local/share")),
            _ => return None,
        })
    }

    /// Expands `{token}/rest/of/path`. None if a token is unknown or unavailable here.
    pub fn expand(&self, pattern: &str) -> Option<PathBuf> {
        let rest = pattern.strip_prefix('{')?;
        let (tok, tail) = rest.split_once('}')?;
        let mut p = self.token(tok)?;
        for part in tail.split(['/', '\\']).filter(|s| !s.is_empty()) {
            if part == ".." || part == "." {
                return None;
            }
            p.push(part);
        }
        Some(p)
    }
}

/// The save folder of a game: the rule for the installed build (a portable-mode rule first).
pub fn resolve(rules: &[SaveRule], env: &Env) -> Option<PathBuf> {
    let fits = |r: &&SaveRule| r.os == "any" || r.os == env.asset_os;
    let portable = rules.iter().filter(fits).find(|r| r.when.as_ref().is_some_and(|w| !w.contains(['/', '\\']) && env.game.join(w).exists()));
    let plain = rules.iter().filter(fits).find(|r| r.when.is_none());
    portable.or(plain).and_then(|r| env.expand(&r.path))
}

/// Saves as they are now: their files and a fingerprint of the content.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    /// SHA-256 over every file's path and content: equal on two computers = same saves.
    pub hash: String,
    pub files: Vec<FileEntry>,
    pub bytes: u64,
    /// Newest file change (seconds since 1970).
    pub modified: i64,
}

/// Fingerprint of a save folder. None when there are no saves (missing or empty folder).
pub fn snapshot(dir: &Path) -> Result<Option<Snapshot>> {
    if !dir.is_dir() {
        return Ok(None);
    }
    let files = link::list_files(dir)?;
    if files.is_empty() {
        return Ok(None);
    }
    let bytes: u64 = files.iter().map(|f| f.size).sum();
    if bytes > MAX_SAVES_BYTES {
        return Err(Error::Invalid(crate::t!(
            "la carpeta de partidas ocupa demasiado ({} MB): revisa que sea la correcta",
            "the saves folder is too big ({} MB): check it is the right one",
            bytes >> 20
        )));
    }
    let mut all = Sha256::new();
    let mut modified = 0i64;
    for f in &files {
        let p = dir.join(&f.path);
        let data = fs::read(&p).map_err(|e| Error::Invalid(crate::t!("no se puede leer {}: {e}", "cannot read {}: {e}", p.display())))?;
        all.update(f.path.as_bytes());
        all.update([0]);
        all.update(Sha256::digest(&data));
        if let Ok(m) = fs::metadata(&p).and_then(|m| m.modified())
            && let Ok(d) = m.duration_since(std::time::UNIX_EPOCH)
        {
            modified = modified.max(d.as_secs() as i64);
        }
    }
    let hash: String = all.finalize().iter().map(|b| format!("{b:02x}")).collect();
    Ok(Some(Snapshot { hash, files, bytes, modified }))
}

/// Folder where the backups of one game's saves are kept.
pub fn backups_dir(data_dir: &Path, slug: &str) -> PathBuf {
    let safe: String = slug.chars().map(|c| if c.is_ascii_alphanumeric() || "-_.".contains(c) { c } else { '_' }).collect();
    data_dir.join("save-backups").join(safe)
}

/// Replaces the saves in `dir` with the complete folder `incoming` (on the same disk or not).
/// The previous saves are moved to a dated backup first, so nothing is ever lost. Returns
/// the backup folder, if there was anything to keep.
pub fn replace(dir: &Path, incoming: &Path, backups: &Path, label: &str) -> Result<Option<PathBuf>> {
    let io = |e: std::io::Error| Error::Invalid(e.to_string());
    let backup = if dir.is_dir() && fs::read_dir(dir).map(|mut d| d.next().is_some()).unwrap_or(false) {
        fs::create_dir_all(backups).map_err(io)?;
        let stamp = crate::time::now_iso().replace([':', '-'], "").replace('T', "-");
        let to = backups.join(format!("{}-{label}", &stamp[..stamp.len().min(15)]));
        let _ = fs::remove_dir_all(&to);
        copy_dir(dir, &to)?;
        prune(backups);
        Some(to)
    } else {
        None
    };
    // Same files as `incoming`, nothing else: what the other computer had.
    if dir.exists() {
        fs::remove_dir_all(dir).map_err(io)?;
    }
    if fs::rename(incoming, dir).is_err() {
        copy_dir(incoming, dir)?;
        let _ = fs::remove_dir_all(incoming);
    }
    Ok(backup)
}

pub fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    let io = |e: std::io::Error| Error::Invalid(e.to_string());
    fs::create_dir_all(to).map_err(io)?;
    for f in link::list_files(from)? {
        let dest = to.join(&f.path);
        if let Some(p) = dest.parent() {
            fs::create_dir_all(p).map_err(io)?;
        }
        fs::copy(from.join(&f.path), &dest).map_err(io)?;
    }
    Ok(())
}

fn prune(backups: &Path) {
    let Ok(rd) = fs::read_dir(backups) else { return };
    let mut all: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    all.sort();
    while all.len() > KEEP_BACKUPS {
        let _ = fs::remove_dir_all(all.remove(0));
    }
}

/// What to do with one game's saves on two computers, given the fingerprint each one had
/// the last time they were synced (`base`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Plan {
    Same,
    /// Only this computer changed: send them.
    Push,
    /// Only the other one changed: bring them.
    Pull,
    /// Both changed (or they were never synced and differ): ask.
    Conflict,
    Nothing,
}

pub fn plan(local: Option<&str>, remote: Option<&str>, base: Option<&str>) -> Plan {
    match (local, remote) {
        (None, None) => Plan::Nothing,
        (l, r) if l == r => Plan::Same,
        (Some(_), None) => Plan::Push,
        (None, Some(_)) => Plan::Pull,
        (l, r) => {
            let l_changed = l != base;
            let r_changed = r != base;
            match (l_changed, r_changed) {
                (true, false) => Plan::Push,
                (false, true) => Plan::Pull,
                _ => Plan::Conflict,
            }
        }
    }
}

// ---------- Games running ----------

/// Marks a game as running (`<data>/running/<slug>` with the process id) so its saves are not
/// touched until it closes. Works across processes (Steam opens games with `--launch`).
pub fn mark_running(data_dir: &Path, slug: &str, pid: u32) {
    let d = data_dir.join("running");
    let _ = fs::create_dir_all(&d);
    let _ = fs::write(d.join(slug), pid.to_string());
}

pub fn mark_closed(data_dir: &Path, slug: &str) {
    let _ = fs::remove_file(data_dir.join("running").join(slug));
}

pub fn is_running(data_dir: &Path, slug: &str) -> bool {
    let f = data_dir.join("running").join(slug);
    let Ok(pid) = fs::read_to_string(&f) else { return false };
    if cfg!(target_os = "linux") {
        let alive = Path::new("/proc").join(pid.trim()).exists();
        if !alive {
            let _ = fs::remove_file(&f);
        }
        alive
    } else {
        true
    }
}

/// On startup: games marked running by an earlier session of this process are not running
/// any more (Windows cannot check a process id cheaply).
pub fn clear_stale(data_dir: &Path) {
    if let Ok(rd) = fs::read_dir(data_dir.join("running")) {
        for e in rd.flatten() {
            let slug = e.file_name().to_string_lossy().to_string();
            if !cfg!(target_os = "linux") || !is_running(data_dir, &slug) {
                let _ = fs::remove_file(e.path());
            }
        }
    }
}

/// Save rules of a project from its catalog data (`adapter.saves`).
pub fn rules_of(data: &serde_json::Value) -> Vec<SaveRule> {
    data.pointer("/adapter/saves").and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default()
}
