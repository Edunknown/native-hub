//! The system NATIVE HUB runs on, and which build of a project suits it.
//!
//! On Windows nothing changes: the Windows build is used. On Linux (Steam Deck included) the
//! native Linux build is preferred when the release has one; otherwise the Windows build is
//! used and opened with Proton (see `proton`).

use serde_json::Value;

use crate::releases::{self, AssetInfo};

pub fn is_linux() -> bool {
    cfg!(target_os = "linux")
}

/// The build family NATIVE HUB installs natively here: "linux" on Linux, "windows" elsewhere.
pub fn native_os() -> &'static str {
    if is_linux() { "linux" } else { "windows" }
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

/// File to download for a project, and the system it is built for ("linux" or "windows").
///
/// `os` forces one build (an update keeps the build that is installed). Without it, Linux
/// prefers its native build and falls back to the Windows one.
pub fn preferred_asset(data: &Value, os: Option<&str>) -> Option<(Value, &'static str)> {
    let windows = data["windowsAsset"].is_object().then(|| (data["windowsAsset"].clone(), "windows"));
    match os {
        Some("windows") => windows,
        Some("linux") => linux_asset(data).map(|a| (a, "linux")),
        _ if is_linux() => linux_asset(data).map(|a| (a, "linux")).or(windows),
        _ => windows,
    }
}

/// System a downloaded file is built for, by its name: "linux" only for files that look like
/// a Linux build, so anything unclear is treated as Windows (the previous behaviour).
pub fn asset_os(name: &str) -> &'static str {
    match releases::os_guess(name) {
        "linux" => "linux",
        _ if name.to_lowercase().ends_with(".appimage") => "linux",
        _ => "windows",
    }
}

/// Whether the project has a recommended build for this computer: the reviewed Windows build
/// (listing "library"), or on Linux also a native Linux build.
pub fn installable_here(data: &Value) -> bool {
    if data["takedown"].as_bool() == Some(true) {
        return false;
    }
    data["listing"].as_str() == Some("library") || (is_linux() && linux_asset(data).is_some())
}
