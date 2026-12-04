//! How a game is started on each system.
//!
//! Windows: the .exe runs as it is. macOS: the main program of the app (inside
//! Name.app/Contents/MacOS) or a loose binary runs directly, so NATIVE HUB knows when it
//! closes. Linux: a native build (AppImage, binary or launcher
//! script) runs directly, with the environment NATIVE HUB itself received from its AppImage
//! cleaned up, so the game does not load NATIVE HUB's own bundled libraries.

use std::ffi::OsString;
use std::path::Path;
use std::process::Command;

/// Variables set by NATIVE HUB's own AppImage that must not reach a game.
const APPIMAGE_VARS: &[&str] = &["APPDIR", "APPIMAGE", "ARGV0", "OWD"];

/// Environment changes for a game started by NATIVE HUB: `(name, None)` removes a variable,
/// `(name, Some(v))` sets it. When NATIVE HUB runs from an AppImage (`APPDIR` set), every
/// entry pointing inside it is dropped from path lists (PATH, LD_LIBRARY_PATH, XDG_DATA_DIRS,
/// GTK and GStreamer variables...) and variables that only point there are removed.
pub fn clean_env(vars: impl IntoIterator<Item = (String, String)>) -> Vec<(String, Option<String>)> {
    let vars: Vec<(String, String)> = vars.into_iter().collect();
    let Some(appdir) = vars.iter().find(|(k, _)| k == "APPDIR").map(|(_, v)| v.trim_end_matches('/').to_owned()).filter(|v| !v.is_empty()) else {
        return vec![];
    };
    let inside = |p: &str| p == appdir || p.starts_with(&format!("{appdir}/"));
    let mut out = Vec::new();
    for (k, v) in &vars {
        if APPIMAGE_VARS.contains(&k.as_str()) {
            out.push((k.clone(), None));
        } else if v.contains(&appdir) {
            let kept: Vec<&str> = v.split(':').filter(|p| !p.is_empty() && !inside(p)).collect();
            out.push((k.clone(), (!kept.is_empty()).then(|| kept.join(":"))));
        }
    }
    out
}

/// Whether AppImages can mount themselves here (FUSE). If not, they are asked to extract
/// themselves instead (`APPIMAGE_EXTRACT_AND_RUN=1`), which works without FUSE.
pub fn fuse_available() -> bool {
    Path::new("/dev/fuse").exists()
        && ["/usr/bin/fusermount", "/usr/bin/fusermount3", "/bin/fusermount", "/bin/fusermount3"].iter().any(|p| Path::new(p).exists())
}

/// Command that starts a native game (`exe` already validated by `install::launch_target`).
pub fn native_command(exe: &Path, wd: &Path) -> Command {
    let lower = exe.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mut cmd = if cfg!(unix) && (lower.ends_with(".sh") || lower.ends_with(".command")) {
        // Launcher scripts: run with sh so they work even without the executable bit.
        let mut c = Command::new("/bin/sh");
        c.arg(exe);
        c
    } else {
        crate::install::make_executable(exe);
        Command::new(exe)
    };
    cmd.current_dir(wd);
    apply_env(&mut cmd, clean_env(std::env::vars()));
    if lower.ends_with(".appimage") && !fuse_available() {
        cmd.env("APPIMAGE_EXTRACT_AND_RUN", "1");
    }
    cmd
}

pub fn apply_env(cmd: &mut Command, changes: Vec<(String, Option<String>)>) {
    for (k, v) in changes {
        match v {
            Some(v) => cmd.env(k, OsString::from(v)),
            None => cmd.env_remove(k),
        };
    }
}

/// Whether `exe` is a Windows program (it then needs Proton or Wine on Linux).
pub fn is_windows_exe(exe: &Path) -> bool {
    exe.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe"))
}
