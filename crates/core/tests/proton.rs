//! Proton on Linux / Steam Deck: finding the builds Steam installed, choosing one, the
//! per-game prefix and the command.

use std::fs;
use std::path::Path;

use native_hub_core::proton::{self, Runner, Tools};

fn tool(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join("proton"), "#!/usr/bin/env python3\n").unwrap();
}

/// A home folder like the Steam Deck's: Steam in ~/.local/share/Steam (with ~/.steam/root
/// pointing to it), a second library on the microSD card and GE-Proton.
fn deck_home() -> (tempfile::TempDir, std::path::PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let steam = home.join(".local/share/Steam");
    let sd = tmp.path().join("run/media/mmcblk0p1");
    fs::create_dir_all(steam.join("steamapps/common/Some Game")).unwrap();
    tool(&steam.join("steamapps/common/Proton 8.0"));
    tool(&steam.join("steamapps/common/Proton - Experimental"));
    tool(&steam.join("compatibilitytools.d/GE-Proton9-27"));
    tool(&steam.join("compatibilitytools.d/GE-Proton10-4"));
    tool(&sd.join("steamapps/common/Proton 9.0 (Beta)"));
    fs::create_dir_all(sd.join("steamapps/common/Hades")).unwrap();
    fs::write(
        steam.join("steamapps/libraryfolders.vdf"),
        format!("\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n}}\n", steam.display(), sd.display()),
    )
    .unwrap();
    #[cfg(unix)]
    {
        fs::create_dir_all(home.join(".steam")).unwrap();
        std::os::unix::fs::symlink(&steam, home.join(".steam/root")).unwrap();
    }
    (tmp, home)
}

#[test]
fn encuentra_los_proton_de_steam_y_ordena_el_recomendado() {
    let (_tmp, home) = deck_home();
    assert_eq!(proton::steam_roots(&home).len(), 1, "~/.steam/root and ~/.local/share/Steam are the same Steam");
    let names: Vec<String> = proton::find_protons(&home).into_iter().map(|b| b.name).collect();
    assert_eq!(names, ["GE-Proton10-4", "GE-Proton9-27", "Proton - Experimental", "Proton 9.0 (Beta)", "Proton 8.0"]);
}

#[test]
fn elige_umu_proton_o_wine() {
    let (_tmp, home) = deck_home();
    let mut tools = Tools { protons: proton::find_protons(&home), umu: None, wine: None, steam_root: proton::steam_roots(&home).into_iter().next() };
    // Without umu-launcher: Proton's own script, with the recommended build.
    match tools.runner(None).unwrap() {
        Runner::Proton { proton, .. } => assert_eq!(proton.name, "GE-Proton10-4"),
        r => panic!("{r:?}"),
    }
    // A build chosen in Settings (by path) wins while it is installed.
    let exp = tools.protons.iter().find(|b| b.name == "Proton - Experimental").unwrap().path.to_string_lossy().to_string();
    assert_eq!(tools.proton(Some(&exp)).unwrap().name, "Proton - Experimental");
    assert_eq!(tools.proton(Some("/gone/Proton 7.0")).unwrap().name, "GE-Proton10-4");
    // With umu-launcher.
    tools.umu = Some("/usr/bin/umu-run".into());
    assert_eq!(tools.runner(None).unwrap().kind(), "umu");
    // Wine only when asked for or when there is no Proton.
    tools.wine = Some("/usr/bin/wine".into());
    assert_eq!(tools.runner(Some("wine")).unwrap().kind(), "wine");
    tools.protons.clear();
    assert_eq!(tools.runner(None).unwrap().kind(), "wine");
    tools.wine = None;
    assert!(tools.runner(None).is_none());
}

#[test]
fn prefijo_por_juego_y_comando() {
    let tmp = tempfile::tempdir().unwrap();
    let a = proton::prefix_dir(tmp.path(), "harbourmasters-shipwright");
    let b = proton::prefix_dir(tmp.path(), "zelda64recomp");
    assert_ne!(a, b);
    assert!(a.starts_with(tmp.path().join("prefixes")));
    assert_eq!(proton::prefix_dir(tmp.path(), "../x").file_name().unwrap(), ".._x");

    let p = native_hub_core::proton::ProtonBuild { path: "/steam/compatibilitytools.d/GE-Proton10-4".into(), name: "GE-Proton10-4".into(), kind: "custom" };
    let runner = Runner::Proton { proton: p.clone(), steam_root: "/steam".into() };
    let cmd = proton::command(&runner, Path::new("/games/g/game.exe"), Path::new("/games/g"), &a).unwrap();
    assert_eq!(cmd.get_program(), Path::new("/steam/compatibilitytools.d/GE-Proton10-4/proton"));
    let args: Vec<_> = cmd.get_args().collect();
    assert_eq!(args, ["run", "/games/g/game.exe"]);
    let env = |k: &str| cmd.get_envs().find(|(n, _)| *n == k).and_then(|(_, v)| v).map(|v| v.to_os_string());
    assert_eq!(env("STEAM_COMPAT_DATA_PATH"), Some(a.clone().into_os_string()));
    assert_eq!(env("STEAM_COMPAT_CLIENT_INSTALL_PATH"), Some("/steam".into()));
    assert!(a.join("last-run.log").is_file());

    let umu = Runner::Umu { umu: "/usr/bin/umu-run".into(), proton: p };
    let cmd = proton::command(&umu, Path::new("/games/g/game.exe"), Path::new("/games/g"), &b).unwrap();
    let env = |k: &str| cmd.get_envs().find(|(n, _)| *n == k).and_then(|(_, v)| v).map(|v| v.to_os_string());
    assert_eq!(env("WINEPREFIX"), Some(b.join("pfx").into_os_string()));
    assert_eq!(env("PROTONPATH"), Some("/steam/compatibilitytools.d/GE-Proton10-4".into()));
    assert_eq!(env("GAMEID"), Some("umu-default".into()));
}
