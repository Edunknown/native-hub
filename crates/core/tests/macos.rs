//! macOS: picking the Mac build for each processor, disk images, Finder ZIP files and app
//! bundles. The parts that need a Mac (mounting a .dmg, finding Mach-O programs, installing)
//! only run there.

use std::fs;
use std::io::Write;
use std::path::Path;

use native_hub_core::install::{self, Method};
use native_hub_core::releases::{self, AssetInfo};
use native_hub_core::platform;
use serde_json::json;
use zip::write::SimpleFileOptions;

fn a(n: &str) -> AssetInfo {
    AssetInfo { name: n.into(), url: format!("https://github.com/x/y/releases/download/v1/{n}"), size: None, sha256: None }
}

fn pick(names: &[&str], host: &str) -> Option<String> {
    let assets: Vec<_> = names.iter().map(|n| a(n)).collect();
    releases::pick_macos_asset(&assets, None, host).map(|a| a.name.clone())
}

#[test]
fn elige_la_build_de_mac_segun_el_procesador() {
    // Real names from the catalog.
    let medievil = ["medievil-recomp-0.1.6-linux-x64.tar.gz", "medievil-recomp-0.1.6-macos-arm64.zip", "medievil-recomp-0.1.6-macos-x64.zip", "medievil-recomp-0.1.6-windows-x64.zip"];
    assert_eq!(pick(&medievil, "arm64").as_deref(), Some("medievil-recomp-0.1.6-macos-arm64.zip"));
    assert_eq!(pick(&medievil, "x86_64").as_deref(), Some("medievil-recomp-0.1.6-macos-x64.zip"));
    let sm64 = ["sm64coopdx_macOS_ARM.zip", "sm64coopdx_macOS_Intel.zip", "sm64coopdx_Windows_OpenGL.zip"];
    assert_eq!(pick(&sm64, "arm64").as_deref(), Some("sm64coopdx_macOS_ARM.zip"));
    assert_eq!(pick(&sm64, "x86_64").as_deref(), Some("sm64coopdx_macOS_Intel.zip"));
    // Universal builds suit both; a disk image with no "mac" in its name is still a Mac build.
    assert_eq!(pick(&["devilutionx-macOS-10.4-tiger-ppc.dmg", "devilutionx-macOS-intel-x86.dmg", "devilutionx-macOS-universal.dmg"], "arm64").as_deref(), Some("devilutionx-macOS-universal.dmg"));
    assert_eq!(pick(&["CorsixTH-0.70.3.dmg", "CorsixTH-0.70.3-x64.zip"], "arm64").as_deref(), Some("CorsixTH-0.70.3.dmg"));
    // Apple Silicon only: never offered to an Intel Mac. Intel only: Rosetta 2 on Apple Silicon.
    assert_eq!(pick(&["FZeroRecomp-v0.6.0-macOS-arm64.zip", "FZeroRecomp-v0.6.0-macOS-arm64.zip.sha256"], "x86_64"), None);
    assert_eq!(pick(&["rigelengine_mac_x64.dmg"], "arm64").as_deref(), Some("rigelengine_mac_x64.dmg"));
    // A ZIP wins over the same build as a disk image.
    assert_eq!(pick(&["Civ64-1.3.4-macOS.dmg", "Civ64-1.3.4-macOS.zip", "Civ64-1.3.4-macOS.zip.sha256"], "arm64").as_deref(), Some("Civ64-1.3.4-macOS.zip"));
    // Not the game, or not for macOS: tools, symbols, sources, iOS, Apple TV, .pkg, Linux.
    assert_eq!(pick(&["sprite-editor-macos-universal.zip"], "arm64"), None);
    assert_eq!(pick(&["Parasite-Eve-0.15-macos-arm64.zip", "Parasite-Eve-Translator-0.15-macos-x86_64.zip"], "x86_64"), None);
    assert_eq!(pick(&["lba2cc-0.13.2-macos-universal-symbols.tar.xz"], "arm64"), None);
    assert_eq!(pick(&["RCRness-macOS-arm64-source.zip", "RCRness-Setup-macOS-arm64.zip"], "arm64").as_deref(), Some("RCRness-Setup-macOS-arm64.zip"));
    assert_eq!(pick(&["opentyrian2000-AppleTV.zip", "opentyrian2000-macOS.zip"], "arm64").as_deref(), Some("opentyrian2000-macOS.zip"));
    assert_eq!(pick(&["open-annihilation-v0.9.2-macos-universal.pkg"], "arm64"), None);
    assert_eq!(pick(&["glsmac-ubuntu64-v0.3.tar.gz", "glsmac-win64-v0.3.zip"], "arm64"), None);
    assert_eq!(pick(&["game-windows-x64.zip", "game-linux.tar.gz"], "arm64"), None);
}

#[test]
fn procesador_de_cada_build() {
    assert_eq!(releases::mac_arch("Melee-macOS-arm64.zip"), "arm64");
    assert_eq!(releases::mac_arch("Severed_Chains_MacOS_M1.tar.gz"), "arm64");
    assert_eq!(releases::mac_arch("Burnout2-macOS-AppleSilicon.dmg"), "arm64");
    assert_eq!(releases::mac_arch("spaghetti-mac-intel-x64.zip"), "x86_64");
    assert_eq!(releases::mac_arch("chocolate-doom-3.1.1-x86.dmg"), "x86_64");
    assert_eq!(releases::mac_arch("dethrace-v0.11.0-macos-arm64-x64.dmg"), "universal");
    assert_eq!(releases::mac_arch("dsda-doom-0.30.1-mac-uni.zip"), "universal");
    assert_eq!(releases::mac_arch("iortcw-1.51c-mac-ub.zip"), "universal");
    assert_eq!(releases::mac_arch("Zelda64Recompiled-v1.2.2-macOS.zip"), "unknown");
}

#[test]
fn build_de_mac_desde_el_catalogo_o_la_release() {
    let data = json!({
        "listing": "library",
        "windowsAsset": {"name": "g-win64.zip", "url": "https://w"},
        "release": {"tag": "v1", "assets": [
            {"name": "g-win64.zip", "url": "https://w"},
            {"name": "g-macos-arm64.zip", "url": "https://arm"},
            {"name": "g-macos-x64.zip", "url": "https://intel"}
        ]}
    });
    // Catalogs made before the macOS fields: worked out from the release files.
    assert_eq!(platform::macos_asset_for(&data, "arm64").unwrap()["url"], "https://arm");
    assert_eq!(platform::macos_asset_for(&data, "x86_64").unwrap()["url"], "https://intel");
    // With the fields, they are used as they are (null means "no Mac build").
    let mut with = data.clone();
    releases::set_macos_assets(&mut with, &["g-macos-arm64.zip"].map(a));
    assert_eq!(with["macosAsset"]["arch"], "arm64");
    assert!(with["macosIntelAsset"].is_null());
    assert!(platform::macos_asset_for(&with, "x86_64").is_none());
    // An installed Mac build keeps being updated with the Mac build.
    assert_eq!(platform::asset_os("g-macos-arm64.zip"), "macos");
    assert_eq!(platform::asset_os("Game.dmg"), "macos");
    if platform::is_macos() {
        // A Mac never falls back to the Windows build.
        let only_windows = json!({"listing": "library", "windowsAsset": {"name": "g-win64.zip", "url": "https://w"}, "macosAsset": null, "macosIntelAsset": null});
        assert!(platform::preferred_asset(&only_windows, None).is_none());
        assert!(!platform::installable_here(&only_windows));
        assert_eq!(platform::preferred_asset(&data, None).unwrap().1, "macos");
    }
}

#[test]
fn metodo_para_archivos_de_mac() {
    assert_eq!(install::method_for("Bugdom-1.3.4-mac.dmg"), Method::MountDmg);
    assert!(Method::MountDmg.is_archive());
    assert_eq!(install::method_for("g-macos-arm64.zip"), Method::ExtractZip);
    assert_eq!(install::method_for("eidos-macos.app.tar.gz"), Method::ExtractTar);
}

fn make_zip(path: &Path, files: &[(&str, &[u8])]) {
    let mut z = zip::ZipWriter::new(fs::File::create(path).unwrap());
    for (name, data) in files {
        z.start_file(*name, SimpleFileOptions::default().unix_permissions(0o755)).unwrap();
        z.write_all(data).unwrap();
    }
    z.finish().unwrap();
}

/// Mach-O 64-bit header (little endian), enough for NATIVE HUB to recognise a program.
const MACH_O: &[u8] = b"\xcf\xfa\xed\xfe\x0c\x00\x00\x01";

const PLIST: &[u8] = br#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>Game</string>
  <key>CFBundleExecutable</key>
  <string>game-bin</string>
</dict></plist>"#;

#[test]
fn zip_de_finder_sin_macosx_y_app_con_su_programa() {
    let tmp = tempfile::tempdir().unwrap();
    let z = tmp.path().join("Game-macOS.zip");
    make_zip(&z, &[
        ("Game.app/Contents/Info.plist", PLIST),
        ("Game.app/Contents/MacOS/game-bin", MACH_O),
        ("Game.app/Contents/MacOS/crashpad_handler", MACH_O),
        ("Game.app/Contents/Frameworks/libSDL2.dylib", MACH_O),
        ("__MACOSX/Game.app/Contents/._Info.plist", b"x"),
    ]);
    let dest = tmp.path().join("out");
    install::extract_zip(&z, &dest).unwrap();
    // "__MACOSX" is left out, and the app is kept whole (it is not a wrapper folder).
    assert!(!dest.join("__MACOSX").exists());
    let app = dest.join("Game.app");
    let main = app.join("Contents/MacOS/game-bin");
    assert!(main.is_file());
    assert!(install::is_app_bundle(&app));
    assert_eq!(install::app_executable(&app).as_deref(), Some(main.as_path()));
}

#[test]
fn programa_de_una_app_sin_info_plist() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path().join("Bugdom.app");
    fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
    fs::write(app.join("Contents/MacOS/Bugdom"), MACH_O).unwrap();
    fs::write(app.join("Contents/MacOS/helper"), MACH_O).unwrap();
    // Named like the app.
    assert!(install::app_executable(&app).unwrap().ends_with("Contents/MacOS/Bugdom"));
    assert!(!install::is_app_bundle(tmp.path()));
}

/// On a Mac: an app counts once, by its main program; .exe files and libraries are not
/// candidates; a Windows archive is refused with a clear message.
#[cfg(target_os = "macos")]
#[test]
fn en_un_mac_encuentra_la_app_y_rechaza_windows() {
    use native_hub_core::{catalog, db};
    use rusqlite::params;

    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("g");
    fs::create_dir_all(dir.join("Game.app/Contents/MacOS")).unwrap();
    fs::create_dir_all(dir.join("Game.app/Contents/Frameworks")).unwrap();
    fs::write(dir.join("Game.app/Contents/Info.plist"), PLIST).unwrap();
    fs::write(dir.join("Game.app/Contents/MacOS/game-bin"), MACH_O).unwrap();
    fs::write(dir.join("Game.app/Contents/MacOS/crashpad_handler"), MACH_O).unwrap();
    fs::write(dir.join("Game.app/Contents/Frameworks/libSDL2.dylib"), MACH_O).unwrap();
    fs::write(dir.join("tool.exe"), b"MZ").unwrap();
    let (best, all) = install::best_executable(&dir, None);
    assert_eq!(all.len(), 1, "{all:?}");
    assert!(best.unwrap().ends_with("Game.app/Contents/MacOS/game-bin"));

    let json = r#"{"generatedAt":"2026-11-01T00:00:00Z","sources":[],"families":["Nintendo"],
        "platforms":[{"slug":"n64","name":"Nintendo 64","short":"N64","family":"Nintendo"}],
        "games":[{"slug":"g","title":"Juego","platform":"n64"}],
        "projects":[{"slug":"p","game":"g","games":["g"],"platform":"n64","name":"game-recomp","kind":"static_recomp",
          "listing":"library","takedown":false,"repoUrl":"https://github.com/someone/game-recomp",
          "release":{"tag":"v1"},"windowsAsset":{"name":"g-win64.zip","url":"https://github.com/someone/game-recomp/releases/download/v1/g-win64.zip","size":1},
          "macosAsset":null,"macosIntelAsset":null}]}"#;
    let mut conn = db::open_in_memory().unwrap();
    catalog::import(&mut conn, &catalog::parse(json).unwrap()).unwrap();
    // Not playable on a Mac: no macOS build.
    assert_eq!(native_hub_core::query::summary(&conn).unwrap()["installableCount"], 0);
    let z = tmp.path().join("g-win64.zip");
    make_zip(&z, &[("game.exe", b"MZ")]);
    conn.execute(
        "INSERT INTO downloads (project, url, dest_path, bytes_done, state, release_tag, asset_name) VALUES ('p', 'https://github.com/someone/game-recomp/releases/download/v1/g-win64.zip', ?1, 1, 'done', 'v1', 'g-win64.zip')",
        params![z.to_string_lossy()],
    )
    .unwrap();
    let root = tmp.path().join("games");
    let err = install::install(&conn, "p", &root).unwrap_err().to_string();
    assert!(err.contains("Windows"), "{err}");
    assert!(!root.join("p").exists(), "nothing is left behind");
}
