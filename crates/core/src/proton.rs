//! Windows games on Linux / Steam Deck: they open with Proton, the compatibility layer Steam
//! already installs, outside of Steam.
//!
//! - Proton builds are found where Steam keeps them: `steamapps/common/Proton*` in every Steam
//!   library (the microSD card included) and `compatibilitytools.d` (GE-Proton and others).
//! - Each game gets its own prefix (`<data>/prefixes/<slug>`), so saves and settings of one
//!   game never mix with another.
//! - The game is started with umu-launcher when it is installed (it runs Proton the same way
//!   Steam does, inside the Steam Runtime); otherwise with Proton's own `proton run`; and if
//!   there is no Proton at all, with Wine.
//!
//! NATIVE HUB never downloads Proton, umu-launcher or Wine: it only uses what is installed.

use std::cmp::Ordering;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use regex::Regex;
use serde::Serialize;

use crate::launch;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProtonBuild {
    /// Folder that holds the `proton` script. Also its id in the settings.
    pub path: PathBuf,
    /// Folder name: "Proton - Experimental", "Proton 9.0 (Beta)", "GE-Proton10-4"...
    pub name: String,
    /// "valve" (installed by Steam as a tool) or "custom" (compatibilitytools.d).
    pub kind: &'static str,
}

/// Steam folders of this user (native Steam and the Flatpak one), without duplicates.
pub fn steam_roots(home: &Path) -> Vec<PathBuf> {
    let candidates = [
        home.join(".steam/root"),
        home.join(".steam/steam"),
        home.join(".local/share/Steam"),
        home.join(".var/app/com.valvesoftware.Steam/data/Steam"),
        home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
    ];
    let mut out: Vec<PathBuf> = Vec::new();
    for c in candidates {
        if let Ok(real) = c.canonicalize()
            && real.join("steamapps").is_dir()
            && !out.contains(&real)
        {
            out.push(real);
        }
    }
    out
}

/// Steam library folders listed in `steamapps/libraryfolders.vdf` (other disks, microSD card).
pub fn library_folders(steam_root: &Path) -> Vec<PathBuf> {
    let Ok(text) = fs::read_to_string(steam_root.join("steamapps/libraryfolders.vdf")) else { return vec![] };
    let re = Regex::new(r#""path"\s+"([^"]+)""#).expect("regex");
    re.captures_iter(&text).map(|c| PathBuf::from(c[1].replace("\\\\", "\\"))).collect()
}

fn proton_in(dir: &Path, kind: &'static str, out: &mut Vec<ProtonBuild>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.join("proton").is_file() {
            let path = p.canonicalize().unwrap_or(p.clone());
            if out.iter().any(|b| b.path == path) {
                continue;
            }
            let name = e.file_name().to_string_lossy().to_string();
            out.push(ProtonBuild { path, name, kind });
        }
    }
}

/// Every Proton build installed for this user, the recommended one first.
pub fn find_protons(home: &Path) -> Vec<ProtonBuild> {
    let mut out = Vec::new();
    for root in steam_roots(home) {
        proton_in(&root.join("compatibilitytools.d"), "custom", &mut out);
        // Compared once canonical: libraryfolders.vdf lists the main library too, spelled
        // differently (a symlink on Linux, a `\\?\` prefix on Windows).
        let mut libs = vec![root.clone()];
        for l in library_folders(&root) {
            let l = l.canonicalize().unwrap_or(l);
            if !libs.contains(&l) {
                libs.push(l);
            }
        }
        for lib in libs {
            let common = lib.join("steamapps/common");
            let Ok(rd) = fs::read_dir(&common) else { continue };
            // Only Proton folders, not every game of the library.
            if rd.flatten().any(|e| e.file_name().to_string_lossy().starts_with("Proton")) {
                let mut found = Vec::new();
                proton_in(&common, "valve", &mut found);
                for b in found.into_iter().filter(|b| b.name.starts_with("Proton")) {
                    if !out.iter().any(|o| o.path == b.path) {
                        out.push(b);
                    }
                }
            }
        }
    }
    for sys in ["/usr/share/steam/compatibilitytools.d", "/usr/local/share/steam/compatibilitytools.d"] {
        proton_in(Path::new(sys), "custom", &mut out);
    }
    out.sort_by(compare);
    out
}

/// Numbers in a name, to sort versions naturally ("GE-Proton10-4" > "GE-Proton9-27").
fn numbers(name: &str) -> Vec<u64> {
    Regex::new(r"\d+").expect("regex").find_iter(name).filter_map(|m| m.as_str().parse().ok()).collect()
}

/// Preference: newest GE-Proton (it carries the most game fixes), then Proton Experimental,
/// then the newest numbered Proton, then anything else (Hotfix, other custom builds).
fn rank(b: &ProtonBuild) -> u8 {
    let n = b.name.to_lowercase();
    if n.starts_with("ge-proton") || n.starts_with("proton-ge") {
        0
    } else if n.contains("experimental") {
        1
    } else if b.kind == "valve" && !n.contains("hotfix") && !numbers(&n).is_empty() {
        2
    } else {
        3
    }
}

fn compare(a: &ProtonBuild, b: &ProtonBuild) -> Ordering {
    rank(a).cmp(&rank(b)).then_with(|| numbers(&b.name).cmp(&numbers(&a.name))).then_with(|| a.name.cmp(&b.name))
}

fn in_path(name: &str, home: &Path) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    dirs.push(home.join(".local/bin"));
    dirs.push(PathBuf::from("/usr/bin"));
    dirs.into_iter().map(|d| d.join(name)).find(|p| p.is_file())
}

/// umu-launcher (`umu-run`), if installed.
pub fn find_umu(home: &Path) -> Option<PathBuf> {
    in_path("umu-run", home)
}

/// Wine, if installed (the last option, without Proton).
pub fn find_wine(home: &Path) -> Option<PathBuf> {
    in_path("wine", home).or_else(|| in_path("wine64", home))
}

/// How a Windows game will be started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Runner {
    /// umu-launcher with this Proton build.
    Umu { umu: PathBuf, proton: ProtonBuild },
    /// Proton's own script: `proton run game.exe`.
    Proton { proton: ProtonBuild, steam_root: PathBuf },
    Wine { wine: PathBuf },
}

impl Runner {
    pub fn label(&self) -> String {
        match self {
            Runner::Umu { proton, .. } => format!("{} · umu-launcher", proton.name),
            Runner::Proton { proton, .. } => proton.name.clone(),
            Runner::Wine { .. } => "Wine".into(),
        }
    }
    pub fn kind(&self) -> &'static str {
        match self {
            Runner::Umu { .. } => "umu",
            Runner::Proton { .. } => "proton",
            Runner::Wine { .. } => "wine",
        }
    }
}

/// What is installed on this computer to open Windows games.
#[derive(Debug, Clone, Default)]
pub struct Tools {
    pub protons: Vec<ProtonBuild>,
    pub umu: Option<PathBuf>,
    pub wine: Option<PathBuf>,
    pub steam_root: Option<PathBuf>,
}

impl Tools {
    pub fn detect(home: &Path) -> Tools {
        Tools {
            protons: find_protons(home),
            umu: find_umu(home),
            wine: find_wine(home),
            steam_root: steam_roots(home).into_iter().next(),
        }
    }

    /// The Proton build to use: `wanted` (a path from the settings) if it is still installed,
    /// otherwise the recommended one.
    pub fn proton(&self, wanted: Option<&str>) -> Option<&ProtonBuild> {
        wanted
            .filter(|w| !w.is_empty() && *w != "auto")
            .and_then(|w| self.protons.iter().find(|b| b.path == Path::new(w) || b.name == w))
            .or(self.protons.first())
    }

    /// Runner for a game: umu-launcher + Proton, Proton alone, or Wine. `None` if nothing is
    /// installed.
    pub fn runner(&self, wanted: Option<&str>) -> Option<Runner> {
        if wanted == Some("wine")
            && let Some(wine) = &self.wine
        {
            return Some(Runner::Wine { wine: wine.clone() });
        }
        match (self.proton(wanted), &self.umu, &self.steam_root) {
            (Some(p), Some(umu), _) => Some(Runner::Umu { umu: umu.clone(), proton: p.clone() }),
            (Some(p), None, Some(root)) => Some(Runner::Proton { proton: p.clone(), steam_root: root.clone() }),
            _ => self.wine.clone().map(|wine| Runner::Wine { wine }),
        }
    }
}

/// Prefix (the game's own "Windows" folder) of a game: `<data>/prefixes/<slug>`. Proton keeps
/// the actual prefix in its `pfx` subfolder.
pub fn prefix_dir(data_dir: &Path, slug: &str) -> PathBuf {
    let safe: String = slug.chars().map(|c| if c.is_ascii_alphanumeric() || "-_.".contains(c) { c } else { '_' }).collect();
    data_dir.join("prefixes").join(safe)
}

/// Command that opens `exe` (a Windows program) with `runner`, in the game's own prefix. Its
/// output goes to `<prefix>/last-run.log`, which helps when a game does not start.
pub fn command(runner: &Runner, exe: &Path, wd: &Path, prefix: &Path) -> std::io::Result<Command> {
    fs::create_dir_all(prefix)?;
    let mut cmd = match runner {
        Runner::Umu { umu, proton } => {
            let mut c = Command::new(umu);
            c.arg(exe);
            c.env("WINEPREFIX", prefix.join("pfx"));
            c.env("PROTONPATH", &proton.path);
            // No id in the umu database: the generic one (no per-game fixes).
            c.env("GAMEID", "umu-default");
            c
        }
        Runner::Proton { proton, steam_root } => {
            let mut c = Command::new(proton.path.join("proton"));
            c.arg("run").arg(exe);
            c.env("STEAM_COMPAT_DATA_PATH", prefix);
            c.env("STEAM_COMPAT_CLIENT_INSTALL_PATH", steam_root);
            c
        }
        Runner::Wine { wine } => {
            let mut c = Command::new(wine);
            c.arg(exe);
            c.env("WINEPREFIX", prefix.join("pfx"));
            c
        }
    };
    cmd.current_dir(wd);
    launch::apply_env(&mut cmd, launch::clean_env(std::env::vars()));
    let log = fs::File::create(prefix.join("last-run.log"))?;
    let err = log.try_clone()?;
    cmd.stdout(Stdio::from(log)).stderr(Stdio::from(err)).stdin(Stdio::null());
    Ok(cmd)
}
