//! «Add to Steam»: binary shortcuts.vdf, the Steam user and the artwork.

use std::fs;
use std::path::PathBuf;

use native_hub_core::steam::{self, Shortcut, Vdf};

fn sc(name: &str, opts: &str) -> Shortcut {
    Shortcut {
        name: name.into(),
        exe: PathBuf::from("/home/deck/Applications/NATIVE-HUB.AppImage"),
        start_dir: PathBuf::from("/home/deck/Applications"),
        launch_options: opts.into(),
        icon: None,
    }
}

/// A shortcuts.vdf as Steam writes it, with one game the user added by hand.
fn existing() -> Vec<u8> {
    steam::write_vdf(&[(
        "shortcuts".into(),
        Vdf::Map(vec![(
            "0".into(),
            Vdf::Map(vec![
                ("appid".into(), Vdf::Int(3_000_000_001)),
                ("AppName".into(), Vdf::Str("Mi juego".into())),
                ("Exe".into(), Vdf::Str("\"/usr/bin/juego\"".into())),
                ("LastPlayTime".into(), Vdf::Int(1_700_000_000)),
                ("tags".into(), Vdf::Map(vec![("0".into(), Vdf::Str("favorite".into()))])),
            ]),
        )]),
    )])
}

#[test]
fn lee_y_escribe_vdf_binario_igual() {
    let b = existing();
    assert_eq!(b[0], 0x00);
    assert_eq!(*b.last().unwrap(), 0x08);
    let parsed = steam::parse_vdf(&b).unwrap();
    assert_eq!(steam::write_vdf(&parsed), b);
    assert!(steam::parse_vdf(b"\x05garbage").is_err());
}

#[test]
fn anade_sin_tocar_los_demas_y_sin_duplicar() {
    let one = steam::upsert_shortcut(Some(&existing()), &sc("Zelda 64: Recompiled", "--launch zelda64recomp")).unwrap();
    let root = steam::parse_vdf(&one).unwrap();
    let Vdf::Map(list) = &root[0].1 else { panic!() };
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].1.str("AppName"), Some("Mi juego"), "the user's own shortcut stays");
    let mine = &list[1].1;
    assert_eq!(list[1].0, "1");
    assert_eq!(mine.str("Exe"), Some("\"/home/deck/Applications/NATIVE-HUB.AppImage\""));
    assert_eq!(mine.str("LaunchOptions"), Some("--launch zelda64recomp"));
    assert_eq!(mine.int("appid"), Some(sc("Zelda 64: Recompiled", "").id()));
    assert!(mine.int("appid").unwrap() & 0x8000_0000 != 0);

    // Adding it again (even under another name) replaces it.
    let two = steam::upsert_shortcut(Some(&one), &sc("Zelda 64 Recompiled", "--launch zelda64recomp")).unwrap();
    let root = steam::parse_vdf(&two).unwrap();
    let Vdf::Map(list) = &root[0].1 else { panic!() };
    assert_eq!(list.len(), 2);
    assert_eq!(list[1].1.str("AppName"), Some("Zelda 64 Recompiled"));

    // No file yet.
    let fresh = steam::upsert_shortcut(None, &sc("NATIVE HUB", "")).unwrap();
    let root = steam::parse_vdf(&fresh).unwrap();
    assert_eq!(root[0].0, "shortcuts");
}

#[test]
fn usuario_mas_reciente_de_steam() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    for id in ["0", "1111", "22222222"] {
        fs::create_dir_all(root.join("userdata").join(id).join("config")).unwrap();
    }
    // No loginusers.vdf: every real user.
    let mut all = steam::user_dirs(root);
    all.sort();
    assert_eq!(all.len(), 2);
    // 76561197960265728 + 22222222
    fs::create_dir_all(root.join("config")).unwrap();
    fs::write(
        root.join("config/loginusers.vdf"),
        "\"users\"\n{\n\t\"76561197960266839\"\n\t{\n\t\t\"AccountName\"\t\t\"a\"\n\t\t\"MostRecent\"\t\t\"0\"\n\t}\n\t\"76561197982487950\"\n\t{\n\t\t\"AccountName\"\t\t\"deck\"\n\t\t\"MostRecent\"\t\t\"1\"\n\t}\n}\n",
    )
    .unwrap();
    assert_eq!(steam::user_dirs(root), vec![root.join("userdata/22222222")]);
}

#[test]
fn portadas_y_acceso_directo() {
    // A small "cover" (portrait JPEG) and the app icon (PNG).
    let mut cover = Vec::new();
    image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(264, 374, image::Rgb([200, 40, 40])))
        .write_to(&mut std::io::Cursor::new(&mut cover), image::ImageFormat::Jpeg)
        .unwrap();
    let art = steam::artwork_from_cover(&cover).unwrap();
    assert_eq!((art.portrait.width(), art.portrait.height()), (600, 900));
    assert_eq!((art.wide.width(), art.wide.height()), (920, 430));
    assert_eq!((art.hero.width(), art.hero.height()), (1920, 620));
    assert_eq!((art.icon.width(), art.icon.height()), (256, 256));

    let tmp = tempfile::tempdir().unwrap();
    let user = tmp.path().join("userdata/22222222");
    fs::create_dir_all(user.join("config/grid")).unwrap();
    // Old artwork with the other extension is replaced.
    let s = sc("Zelda 64: Recompiled", "--launch zelda64recomp");
    let id = s.id();
    fs::write(user.join(format!("config/grid/{id}p.png")), b"old").unwrap();
    assert_eq!(steam::add(std::slice::from_ref(&user), &s, &art).unwrap(), id);
    for f in [format!("{id}p.jpg"), format!("{id}.jpg"), format!("{id}_hero.jpg"), format!("{id}_icon.png")] {
        assert!(user.join("config/grid").join(&f).is_file(), "{f}");
    }
    assert!(!user.join(format!("config/grid/{id}p.png")).exists());
    let vdf = steam::parse_vdf(&fs::read(user.join("config/shortcuts.vdf")).unwrap()).unwrap();
    let Vdf::Map(list) = &vdf[0].1 else { panic!() };
    assert!(list[0].1.str("icon").unwrap().ends_with("_icon.png"));
    assert!(steam::add(&[], &s, &art).is_err());

    let icon = fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../src-tauri/icons/icon.png")).unwrap();
    let app = steam::artwork_from_icon(&icon).unwrap();
    assert!(app.logo.is_some());
    assert_eq!((app.portrait.width(), app.portrait.height()), (600, 900));
}
