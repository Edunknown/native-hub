//! Importa el catálogo real (catalog/catalog.json) en una base de datos en memoria.

use native_hub_core::{catalog, db, query};

#[test]
fn importa_el_catalogo_real() {
    let json = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../catalog/catalog.json"))
        .expect("falta catalog/catalog.json: ejecuta npm run catalog:build");
    let cat = catalog::parse(&json).unwrap();
    let mut conn = db::open_in_memory().unwrap();
    catalog::import(&mut conn, &cat).unwrap();

    let s = query::summary(&conn).unwrap();
    assert_eq!(s["projectCount"].as_u64().unwrap() as usize, cat.projects.len());
    assert!(s["installableCount"].as_u64().unwrap() > 0);

    // Ningún proyecto instalable sin archivo Windows identificado.
    for p in &cat.projects {
        if p["listing"] == "library" {
            assert!(p["windowsAsset"].is_object(), "{} es instalable sin archivo Windows", p["slug"]);
            assert_ne!(p["takedown"], true);
        }
    }

    // scripts/linux-asset.mjs and releases::pick_linux_asset pick the same Linux build.
    for p in &cat.projects {
        let assets: Vec<native_hub_core::releases::AssetInfo> = p
            .pointer("/release/assets")
            .and_then(|a| a.as_array())
            .map(|a| {
                a.iter()
                    .map(|v| native_hub_core::releases::AssetInfo { name: v["name"].as_str().unwrap_or_default().into(), url: v["url"].as_str().unwrap_or_default().into(), size: None, sha256: None })
                    .collect()
            })
            .unwrap_or_default();
        let rust = native_hub_core::releases::pick_linux_asset(&assets, p["linuxAssetPattern"].as_str()).map(|a| a.name.clone());
        let js = p.pointer("/linuxAsset/name").and_then(|v| v.as_str()).map(str::to_owned);
        assert_eq!(rust, js, "{}: Linux build differs between Rust and scripts/linux-asset.mjs", p["slug"]);
        // scripts/macos-asset.mjs and releases::pick_macos_asset too, for both processors.
        for (host, field) in [("arm64", "/macosAsset"), ("x86_64", "/macosIntelAsset")] {
            let rust = native_hub_core::releases::pick_macos_asset(&assets, p["macosAssetPattern"].as_str(), host).map(|a| a.name.clone());
            let js = p.pointer(&format!("{field}/name")).and_then(|v| v.as_str()).map(str::to_owned);
            assert_eq!(rust, js, "{}: macOS build ({host}) differs between Rust and scripts/macos-asset.mjs", p["slug"]);
            if let Some(name) = &rust {
                assert_eq!(p.pointer(&format!("{field}/arch")).and_then(|v| v.as_str()), Some(native_hub_core::releases::mac_arch(name)), "{}", p["slug"]);
            }
        }
    }

    // Mods de Recompendium: todos se importan y los que van sobre una recompilación del
    // catálogo apuntan a un proyecto que existe.
    let mods = native_hub_core::mods::list(&conn, None).unwrap();
    assert_eq!(mods.len(), cat.mods.len());
    for m in &mods {
        if let Some(base) = m["baseProject"].as_str() {
            assert!(cat.projects.iter().any(|p| p["slug"] == base), "{}: base {base} no está en el catálogo", m["slug"]);
        }
    }

    assert!(!query::search(&conn, "pokopia", 50).unwrap().is_empty());
    let switch2 = query::platform_projects(&conn, "switch2").unwrap();
    assert!(switch2.iter().any(|p| p["gameTitle"] == "Fire Emblem: Fortune’s Weave"));
}

/// The import guesses the right project for the usual folders of the reviewed adapters (Windows
/// folders, with .exe files: a Mac does not recognise them).
#[cfg(not(target_os = "macos"))]
#[test]
fn importar_reconoce_los_proyectos_conocidos() {
    let json = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../catalog/catalog.json")).unwrap();
    let mut conn = db::open_in_memory().unwrap();
    catalog::import(&mut conn, &catalog::parse(&json).unwrap()).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("Juegos");
    for (folder, exe, slug) in [
        ("Zelda64Recompiled", "Zelda64Recompiled.exe", "zelda64recomp-zelda64recomp"),
        ("SoH", "soh.exe", "harbourmasters-shipwright"),
        ("2Ship", "2ship.exe", "2ship2harkinian-2ship2harkinian"),
        ("UnleashedRecomp", "UnleashedRecomp.exe", "hedge-dev-unleashedrecomp"),
        ("sm64coopdx", "sm64coopdx.exe", "coop-deluxe-sm64coopdx"),
        ("devilutionx", "devilutionx.exe", "diasurgical-devilutionx"),
        ("Starship", "Starship.exe", "harbourmasters-starship"),
        ("gen1recomp", "gen1recomp.exe", "bryanthaboi-gen1recomp"),
    ] {
        let d = tmp.path().join("old").join(folder);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(exe), b"MZ").unwrap();
        let p = native_hub_core::import::preview(&conn, &d, &root).unwrap();
        assert_eq!(p["candidates"][0]["slug"], slug, "{folder}: {}", p["candidates"]);
    }
}
