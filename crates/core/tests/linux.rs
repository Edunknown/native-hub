//! Linux / Steam Deck: picking the Linux build, unpacking tar archives and AppImages, and
//! finding native executables.
// Windows and Linux builds: a Mac never installs .exe files (see tests/macos.rs).
#![cfg(not(target_os = "macos"))]

use std::fs;
use std::io::Write;
use std::path::Path;

use native_hub_core::install::{self, Method};
use native_hub_core::releases::{self, AssetInfo};
use native_hub_core::{catalog, db, platform};
use rusqlite::params;
use serde_json::json;

fn a(n: &str) -> AssetInfo {
    AssetInfo { name: n.into(), url: format!("https://github.com/x/y/releases/download/v1/{n}"), size: None, sha256: None }
}

fn pick(names: &[&str]) -> Option<String> {
    let assets: Vec<_> = names.iter().map(|n| a(n)).collect();
    releases::pick_linux_asset(&assets, None).map(|a| a.name.clone())
}

#[test]
fn elige_la_build_de_linux() {
    // Real names from the catalog.
    assert_eq!(pick(&["2Ship-Battler-Bravo-Linux.zip", "2Ship-Battler-Bravo-Mac.zip", "2Ship-Battler-Bravo-Win64.zip"]).as_deref(), Some("2Ship-Battler-Bravo-Linux.zip"));
    assert_eq!(pick(&["Melee-aarch64.AppImage", "melee-linux-aarch64.tar.gz", "melee-linux-x86_64.tar.gz", "Melee-x86_64.AppImage"]).as_deref(), Some("Melee-x86_64.AppImage"));
    assert_eq!(pick(&["BanjoRecompiled-v1.0.2-Linux-ARM64.tar.gz", "BanjoRecompiled-v1.0.2-Linux-Flatpak-X64.zip", "BanjoRecompiled-v1.0.2-Linux-X64.tar.gz"]).as_deref(), Some("BanjoRecompiled-v1.0.2-Linux-X64.tar.gz"));
    assert_eq!(pick(&["BigRedReport-Linux-ARM64.tar.gz", "BigRedReport-Linux.tar.gz", "BigRedReport-SteamDeck.tar.gz"]).as_deref(), Some("BigRedReport-SteamDeck.tar.gz"));
    assert_eq!(pick(&["fallout-ce-linux-x64.tar.gz", "fallout-ce-linux-x86.tar.gz"]).as_deref(), Some("fallout-ce-linux-x64.tar.gz"));
    assert_eq!(pick(&["opentesarena-0.18.0-linux_rpi5.tar.gz", "opentesarena-0.18.0-linux_x86-64.tar.gz"]).as_deref(), Some("opentesarena-0.18.0-linux_x86-64.tar.gz"));
    assert_eq!(pick(&["arx-libertatis-1.2.1-linux-debug.tar.xz", "arx-libertatis-1.2.1-linux.tar.xz", "arx-libertatis-1.2.1-linux.tar.xz.sig"]).as_deref(), Some("arx-libertatis-1.2.1-linux.tar.xz"));
    assert_eq!(pick(&["knack-x86_64.AppImage", "knack-x86_64.AppImage.sha256"]).as_deref(), Some("knack-x86_64.AppImage"));
    assert_eq!(pick(&["Sims1-linux-x64.tar.zst", "Sims1-win64.zip"]).as_deref(), Some("Sims1-linux-x64.tar.zst"));
    // Not installable on Linux by NATIVE HUB: Flatpak bundles, 32-bit, other systems.
    assert_eq!(pick(&["AlephOne-20260930.flatpak", "AlephOne-20260930-Win.zip"]), None);
    assert_eq!(pick(&["cvx-port-1.1.0-linux-i686.tar.gz"]), None);
    assert_eq!(pick(&["game-windows-x64.zip", "game-macos.zip"]), None);
    // "farm" and "studios" are not ARM or iOS builds.
    assert_eq!(pick(&["farm-sim-linux-x64.tar.gz"]).as_deref(), Some("farm-sim-linux-x64.tar.gz"));
    // A per-project pattern wins.
    let assets = vec![a("game-0.3.tar.gz"), a("game-linux-x64.tar.gz")];
    assert_eq!(releases::pick_linux_asset(&assets, Some(r"^game-0\.3\.tar\.gz$")).unwrap().name, "game-0.3.tar.gz");
    assert!(releases::is_steam_deck_build("Game-SteamDeck.zip"));
}

#[test]
fn build_preferida_segun_el_sistema() {
    let data = json!({
        "listing": "library",
        "windowsAsset": {"name": "g-win64.zip", "url": "https://w"},
        "release": {"tag": "v1", "assets": [
            {"name": "g-win64.zip", "url": "https://w"},
            {"name": "g-linux-x64.tar.gz", "url": "https://l", "size": 3}
        ]}
    });
    // Worked out from the release files when the catalog has no linuxAsset yet.
    assert_eq!(platform::linux_asset(&data).unwrap()["name"], "g-linux-x64.tar.gz");
    assert_eq!(platform::preferred_asset(&data, Some("windows")).unwrap().1, "windows");
    assert_eq!(platform::preferred_asset(&data, Some("linux")).unwrap().0["url"], "https://l");
    let (asset, os) = platform::preferred_asset(&data, None).unwrap();
    if platform::is_linux() {
        assert_eq!((asset["url"].as_str(), os), (Some("https://l"), "linux"));
    } else {
        assert_eq!((asset["url"].as_str(), os), (Some("https://w"), "windows"));
    }
    assert_eq!(platform::asset_os("g-linux-x64.tar.gz"), "linux");
    assert_eq!(platform::asset_os("Game-x86_64.AppImage"), "linux");
    assert_eq!(platform::asset_os("g-win64.zip"), "windows");
    assert_eq!(platform::asset_os("g.zip"), "windows");
}

#[test]
fn metodo_para_archivos_de_linux() {
    assert_eq!(install::method_for("g-linux.tar.gz"), Method::ExtractTar);
    assert_eq!(install::method_for("g-linux.tgz"), Method::ExtractTar);
    assert_eq!(install::method_for("g-linux.tar.xz"), Method::ExtractTar);
    assert_eq!(install::method_for("g-linux.tar.zst"), Method::ExtractTar);
    assert_eq!(install::method_for("Game-x86_64.AppImage"), Method::CopyAppImage);
    assert_eq!(install::method_for("g-linux.tar.bz2"), Method::Manual);
}

/// tar.gz with a root folder, a binary, a library, a relative symlink and an escaping one.
fn make_tar_gz(path: &Path) {
    let f = fs::File::create(path).unwrap();
    let gz = flate2::write::GzEncoder::new(f, flate2::Compression::fast());
    let mut t = tar::Builder::new(gz);
    let mut add = |name: &str, data: &[u8], mode: u32| {
        let mut h = tar::Header::new_gnu();
        h.set_size(data.len() as u64);
        h.set_mode(mode);
        h.set_entry_type(tar::EntryType::Regular);
        t.append_data(&mut h, name, data).unwrap();
    };
    add("./Game/game", b"\x7fELF\x02\x01\x01", 0o755);
    add("./Game/lib/libfoo.so.1", b"\x7fELF\x02\x01\x01", 0o755);
    add("./Game/data/x.bin", b"1", 0o644);
    let mut link = |name: &str, target: &str| {
        let mut h = tar::Header::new_gnu();
        h.set_size(0);
        h.set_entry_type(tar::EntryType::Symlink);
        h.set_mode(0o777);
        t.append_link(&mut h, name, target).unwrap();
    };
    link("./Game/lib/libfoo.so", "libfoo.so.1");
    link("./Game/evil", "../../../etc/passwd");
    t.into_inner().unwrap().finish().unwrap();
}

#[test]
fn extrae_tar_gz_con_permisos_y_enlaces_seguros() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("g-linux-x64.tar.gz");
    make_tar_gz(&file);
    let dest = tmp.path().join("out");
    install::unpack(&file, "g-linux-x64.tar.gz", &dest).unwrap();
    assert!(dest.join("game").is_file(), "root folder removed");
    assert!(dest.join("data/x.bin").is_file());
    assert!(!dest.join("evil").exists() && fs::symlink_metadata(dest.join("evil")).is_err(), "escaping link skipped");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(dest.join("game")).unwrap().permissions().mode() & 0o111, 0o111);
        assert_eq!(fs::read_link(dest.join("lib/libfoo.so")).unwrap(), Path::new("libfoo.so.1"));
        // The binary is the game; the library is not a candidate.
        let (best, all) = install::best_executable(&dest, None);
        assert!(best.unwrap().ends_with("game"));
        assert_eq!(all.len(), 1);
    }
}

#[test]
fn extrae_tar_xz_y_zst() {
    let tmp = tempfile::tempdir().unwrap();
    let mut raw = Vec::new();
    {
        let mut t = tar::Builder::new(&mut raw);
        let mut h = tar::Header::new_gnu();
        h.set_size(2);
        h.set_mode(0o644);
        t.append_data(&mut h, "readme.txt", &b"hi"[..]).unwrap();
        t.finish().unwrap();
    }
    let xz = tmp.path().join("g.tar.xz");
    let mut w = xz2::write::XzEncoder::new(fs::File::create(&xz).unwrap(), 1);
    w.write_all(&raw).unwrap();
    w.finish().unwrap();
    install::unpack(&xz, "g.tar.xz", &tmp.path().join("x")).unwrap();
    assert_eq!(fs::read(tmp.path().join("x/readme.txt")).unwrap(), b"hi");

    let zst = tmp.path().join("g.tar.zst");
    fs::write(&zst, ruzstd::encoding::compress_to_vec(&raw[..], ruzstd::encoding::CompressionLevel::Fastest)).unwrap();
    install::unpack(&zst, "g.tar.zst", &tmp.path().join("z")).unwrap();
    assert_eq!(fs::read(tmp.path().join("z/readme.txt")).unwrap(), b"hi");
}

#[test]
fn rechaza_rutas_fuera_en_tar() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("bad.tar");
    {
        let mut t = tar::Builder::new(fs::File::create(&file).unwrap());
        let mut h = tar::Header::new_gnu();
        h.set_size(1);
        h.set_mode(0o644);
        // set_path refuses "..", so write the name by hand.
        let name = b"../escape.txt";
        h.as_old_mut().name[..name.len()].copy_from_slice(name);
        h.set_cksum();
        t.append(&h, &b"x"[..]).unwrap();
        t.finish().unwrap();
    }
    assert!(install::unpack(&file, "bad.tar", &tmp.path().join("out")).is_err());
    assert!(!tmp.path().join("escape.txt").exists());
}

#[test]
fn instala_un_appimage_y_recuerda_que_es_linux() {
    let json = r#"{"generatedAt":"2026-11-01T00:00:00Z","sources":[],"families":["Nintendo"],
        "platforms":[{"slug":"n64","name":"Nintendo 64","short":"N64","family":"Nintendo"}],
        "games":[{"slug":"g","title":"Juego","platform":"n64"}],
        "projects":[{"slug":"p","game":"g","games":["g"],"platform":"n64","name":"game-recomp","kind":"static_recomp",
          "listing":"library","takedown":false,"repoUrl":"https://github.com/someone/game-recomp",
          "release":{"tag":"v1"},"windowsAsset":{"name":"g-win64.zip","url":"https://github.com/someone/game-recomp/releases/download/v1/g-win64.zip","size":1}}]}"#;
    let mut conn = db::open_in_memory().unwrap();
    catalog::import(&mut conn, &catalog::parse(json).unwrap()).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("Game-x86_64.AppImage");
    fs::write(&file, b"\x7fELF\x02\x01\x01AI\x02").unwrap();
    conn.execute(
        "INSERT INTO downloads (project, url, dest_path, bytes_done, state, release_tag, asset_name) VALUES ('p', 'https://github.com/someone/game-recomp/releases/download/v1/Game-x86_64.AppImage', ?1, 1, 'done', 'v1', 'Game-x86_64.AppImage')",
        params![file.to_string_lossy()],
    )
    .unwrap();
    let root = tmp.path().join("games");
    let v = install::install(&conn, "p", &root).unwrap();
    assert_eq!(v["config"]["assetOs"], "linux");
    assert_eq!(v["config"]["method"], "copy_app_image");
    assert_eq!(v["state"], "ready");
    let exe = v["executablePath"].as_str().unwrap();
    assert!(exe.ends_with("Game-x86_64.AppImage"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(exe).unwrap().permissions().mode() & 0o111, 0o111);
    }
}

#[test]
fn limpia_el_entorno_del_appimage_de_native_hub() {
    use native_hub_core::launch::clean_env;
    let v = |k: &str, val: &str| (k.to_owned(), val.to_owned());
    // Not inside an AppImage: nothing changes.
    assert!(clean_env(vec![v("PATH", "/usr/bin"), v("HOME", "/home/deck")]).is_empty());
    let changes = clean_env(vec![
        v("APPDIR", "/tmp/.mount_NATIVEab12/"),
        v("APPIMAGE", "/home/deck/Apps/NATIVE-HUB.AppImage"),
        v("PATH", "/tmp/.mount_NATIVEab12/usr/bin:/usr/bin:/bin"),
        v("LD_LIBRARY_PATH", "/tmp/.mount_NATIVEab12/usr/lib"),
        v("XDG_DATA_DIRS", "/tmp/.mount_NATIVEab12/usr/share:/usr/share"),
        v("HOME", "/home/deck"),
        v("LD_PRELOAD", "/home/deck/.steam/gameoverlayrenderer.so"),
    ]);
    let get = |k: &str| changes.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
    assert_eq!(get("APPDIR"), Some(None));
    assert_eq!(get("APPIMAGE"), Some(None));
    assert_eq!(get("PATH"), Some(Some("/usr/bin:/bin".into())));
    assert_eq!(get("LD_LIBRARY_PATH"), Some(None));
    assert_eq!(get("XDG_DATA_DIRS"), Some(Some("/usr/share".into())));
    // Steam's overlay and everything else stay as they are.
    assert_eq!(get("HOME"), None);
    assert_eq!(get("LD_PRELOAD"), None);
}
