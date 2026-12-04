//! The system NATIVE HUB runs on, and which build of a project suits it.
//!
//! On Windows nothing changes: the Windows build is used. On Linux (Steam Deck included) the
//! native Linux build is preferred when the release has one; otherwise the Windows build is
//! used and opened with Proton (see `proton`). On a Mac only native macOS builds are used:
//! there is no Proton there, so a project without a macOS build cannot be installed.

use serde_json::Value;

use crate::releases::{self, AssetInfo};

pub fn is_linux() -> bool {
    cfg!(target_os = "linux")
}

pub fn is_macos() -> bool {
    cfg!(target_os = "macos")
}

/// Processor of this Mac: "arm64" (Apple Silicon) or "x86_64" (Intel). A copy built for Intel
/// running under Rosetta 2 on Apple Silicon still reports "arm64", because native Apple Silicon
/// games run there.
pub fn mac_host_arch() -> &'static str {
    if cfg!(target_arch = "aarch64") || rosetta() { "arm64" } else { "x86_64" }
}

/// Whether this process is an Intel build translated by Rosetta 2 (`sysctl.proc_translated`).
fn rosetta() -> bool {
    if !is_macos() {
        return false;
    }
    std::process::Command::new("/usr/sbin/sysctl")
        .args(["-n", "sysctl.proc_translated"])
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "1")
}

/// The build family NATIVE HUB installs natively here: "linux", "macos" or "windows".
pub fn native_os() -> &'static str {
    if is_linux() {
        "linux"
    } else if is_macos() {
        "macos"
    } else {
        "windows"
    }
}

/// Whether this computer is a Steam Deck (LCD "Jupiter" or OLED "Galileo"), read from the DMI
/// data the kernel exposes. Always false outside Linux.
pub fn is_steam_deck() -> bool {
    if !is_linux() {
        return false;
    }
    let read = |f: &str| std::fs::read_to_string(format!("/sys/devices/virtual/dmi/id/{f}")).map(|s| s.trim().to_owned()).unwrap_or_default();
    read("sys_vendor") == "Valve" && matches!(read("product_name").as_str(), "Jupiter" | "Galileo")
}

fn assets_of(data: &Value) -> Vec<AssetInfo> {
    data.pointer("/release/assets")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|v| {
                    Some(AssetInfo {
                        name: v["name"].as_str()?.to_owned(),
                        url: v["url"].as_str()?.to_owned(),
                        size: v["size"].as_i64(),
                        sha256: v["sha256"].as_str().map(str::to_owned),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Native Linux build of a project's latest release: `linuxAsset` from the catalog or the live
/// check, or worked out from the release files for catalogs made before that field existed.
pub fn linux_asset(data: &Value) -> Option<Value> {
    if data["linuxAsset"].is_object() {
        return Some(data["linuxAsset"].clone());
    }
    let assets = assets_of(data);
    let a = releases::pick_linux_asset(&assets, data["linuxAssetPattern"].as_str())?;
    Some(serde_json::json!({"name": a.name, "url": a.url, "size": a.size, "sizeApprox": false, "sha256": a.sha256}))
}

/// Native macOS build of a project's latest release for this Mac's processor: `macosAsset`
/// (Apple Silicon) or `macosIntelAsset` (Intel) from the catalog or the live check, or worked
/// out from the release files for catalogs made before those fields existed.
pub fn macos_asset(data: &Value) -> Option<Value> {
    macos_asset_for(data, mac_host_arch())
}

/// [`macos_asset`] for a given processor ("arm64" or "x86_64").
pub fn macos_asset_for(data: &Value, arch: &str) -> Option<Value> {
    let field = if arch == "x86_64" { "macosIntelAsset" } else { "macosAsset" };
    if data.get(field).is_some() {
        return data[field].is_object().then(|| data[field].clone());
    }
    let assets = assets_of(data);
    let a = releases::pick_macos_asset(&assets, data["macosAssetPattern"].as_str(), arch)?;
    Some(serde_json::json!({"name": a.name, "url": a.url, "size": a.size, "sizeApprox": false, "sha256": a.sha256, "arch": releases::mac_arch(&a.name)}))
}

/// File to download for a project, and the system it is built for ("linux", "macos" or
/// "windows").
///
/// `os` forces one build (an update keeps the build that is installed). Without it, Linux
/// prefers its native build and falls back to the Windows one; a Mac only takes its native
/// build (it cannot open Windows games).
pub fn preferred_asset(data: &Value, os: Option<&str>) -> Option<(Value, &'static str)> {
    let windows = data["windowsAsset"].is_object().then(|| (data["windowsAsset"].clone(), "windows"));
    match os {
        Some("windows") => windows,
        Some("linux") => linux_asset(data).map(|a| (a, "linux")),
        Some("macos") => macos_asset(data).map(|a| (a, "macos")),
        _ if is_linux() => linux_asset(data).map(|a| (a, "linux")).or(windows),
        _ if is_macos() => macos_asset(data).map(|a| (a, "macos")),
        _ => windows,
    }
}

/// System a downloaded file is built for, by its name: "linux" or "macos" only for files that
/// look like one of those builds, so anything unclear is treated as Windows (the previous
/// behaviour).
pub fn asset_os(name: &str) -> &'static str {
    match releases::os_guess(name) {
        "linux" => "linux",
        "macos" => "macos",
        _ if name.to_lowercase().ends_with(".appimage") => "linux",
        _ => "windows",
    }
}

/// Whether the project has a recommended build for this computer: the reviewed Windows build
/// (listing "library"), on Linux also a native Linux build, and on a Mac only a native macOS
/// build for its processor.
pub fn installable_here(data: &Value) -> bool {
    if data["takedown"].as_bool() == Some(true) {
        return false;
    }
    if is_macos() {
        return macos_asset(data).is_some();
    }
    data["listing"].as_str() == Some("library") || (is_linux() && linux_asset(data).is_some())
}

/// SQL condition (over the `projects` table, columns prefixed with `t`, such as "pr.") that is
/// true for the projects that can be played on this computer, the same rule as
/// [`installable_here`] for catalogs that have the `macosAsset` fields. Windows and Linux keep
/// the reviewed listing ("library"); a Mac needs a macOS build for its processor.
pub fn playable_sql(t: &str) -> String {
    if is_macos() {
        let field = if mac_host_arch() == "x86_64" { "macosIntelAsset" } else { "macosAsset" };
        format!("({t}takedown = 0 AND json_type({t}data, '$.{field}') = 'object')")
    } else {
        format!("({t}listing = 'library')")
    }
}

/// Why a project cannot be installed here without choosing a file from its releases.
pub fn not_installable_text() -> &'static str {
    if is_macos() {
        crate::i18n::tr(
            "el proyecto no publica una versión para macOS que funcione en este Mac; si crees que sí, elige el archivo en sus releases",
            "the project does not publish a macOS build that runs on this Mac; if you think it does, choose the file from its releases",
        )
    } else {
        crate::i18n::tr("el proyecto no tiene un ejecutable Windows comprobado; elige un archivo de sus releases", "the project has no verified Windows executable; choose a file from its releases")
    }
}
