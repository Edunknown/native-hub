//! Importar a la biblioteca algo que ya estaba instalado en otra carpeta.
// Windows builds (.exe): a Mac never installs or recognises them (see tests/macos.rs).
#![cfg(not(target_os = "macos"))]

use std::fs;
use std::path::Path;

use native_hub_core::import::{self, Mode, Request};
use native_hub_core::{catalog, db, install};
use rusqlite::Connection;

fn setup() -> (Connection, tempfile::TempDir) {
    let json = r#"{"generatedAt":"2026-11-01T00:00:00Z","sources":[],"families":["Nintendo"],
        "platforms":[{"slug":"n64","name":"Nintendo 64","short":"N64","family":"Nintendo"}],
        "games":[{"slug":"g","title":"Juego","platform":"n64"},{"slug":"h","title":"Otro","platform":"n64"}],
        "projects":[
          {"slug":"zelda64recomp","game":"g","games":["g"],"platform":"n64","name":"Zelda64Recomp","kind":"static_recomp",
           "listing":"library","takedown":false,"repoUrl":"https://github.com/Zelda64Recomp/Zelda64Recomp",
           "repo":{"host":"github","owner":"Zelda64Recomp","name":"Zelda64Recomp"},
           "release":{"tag":"v1.2.0","assets":[{"name":"Zelda64Recompiled-v1.2.0-Windows.zip"}]},
           "windowsAsset":{"name":"Zelda64Recompiled-v1.2.0-Windows.zip","url":"https://github.com/Zelda64Recomp/Zelda64Recomp/releases/download/v1.2.0/z.zip","size":1}},
          {"slug":"shipwright","game":"h","games":["h"],"platform":"n64","name":"Shipwright","kind":"decomp_port",
           "listing":"library","takedown":false,"repoUrl":"https://github.com/HarbourMasters/Shipwright",
           "repo":{"host":"github","owner":"HarbourMasters","name":"Shipwright"},
           "release":{"tag":"9.0.0","assets":[{"name":"SoH-Blair-Win64.zip"}]},
           "windowsAsset":{"name":"SoH-Blair-Win64.zip","url":"https://github.com/HarbourMasters/Shipwright/releases/download/9.0.0/SoH-Blair-Win64.zip","size":1}}
        ]}"#;
    let mut conn = db::open_in_memory().unwrap();
    catalog::import(&mut conn, &catalog::parse(json).unwrap()).unwrap();
    (conn, tempfile::tempdir().unwrap())
}

fn game_folder(base: &Path, name: &str, exe: &str) -> std::path::PathBuf {
    let d = base.join("Viejos").join(name);
    fs::create_dir_all(d.join("saves")).unwrap();
    fs::write(d.join(exe), b"MZ").unwrap();
    fs::write(d.join("saves").join("slot1.sav"), b"partida").unwrap();
    fs::write(d.join("config.json"), b"{}").unwrap();
    d
}

fn req(src: &Path, project: &str, mode: Mode) -> Request {
    Request { source: src.to_string_lossy().into(), project: project.into(), mode, executable: None }
}

#[test]
fn identifica_el_proyecto_por_el_ejecutable() {
    let (conn, tmp) = setup();
    let root = tmp.path().join("Juegos");
    fs::create_dir_all(&root).unwrap();

    let z = game_folder(tmp.path(), "MiZelda", "Zelda64Recompiled.exe");
    let p = import::preview(&conn, &z, &root).unwrap();
    assert_eq!(p["candidates"][0]["slug"], "zelda64recomp", "{p}");
    assert_eq!(p["files"], 3);
    assert_eq!(p["executables"][0], "Zelda64Recompiled.exe");
    assert!(p["candidates"][0]["targetDir"].as_str().unwrap().ends_with("zelda64recomp"));

    // «soh.exe» coincide con el nombre de los archivos de su release («SoH-…zip»).
    let s = game_folder(tmp.path(), "Ocarina", "soh.exe");
    let p = import::preview(&conn, &s, &root).unwrap();
    assert_eq!(p["candidates"][0]["slug"], "shipwright", "{p}");

    // Nada que ver con el catálogo: sin propuestas (el usuario busca a mano).
    let x = game_folder(tmp.path(), "Cosas", "foo.exe");
    assert_eq!(import::preview(&conn, &x, &root).unwrap()["candidates"].as_array().unwrap().len(), 0);
}

#[test]
fn mover_conserva_todo_y_registra_sin_version() {
    let (conn, tmp) = setup();
    let root = tmp.path().join("Juegos");
    fs::create_dir_all(&root).unwrap();
    let src = game_folder(tmp.path(), "MiZelda", "Zelda64Recompiled.exe");

    let inst = import::import(&conn, &req(&src, "zelda64recomp", Mode::Move), &root).unwrap();
    let dst = root.join("zelda64recomp");
    assert!(!src.exists(), "el original se ha movido");
    assert_eq!(fs::read(dst.join("saves/slot1.sav")).unwrap(), b"partida");
    assert_eq!(inst["state"], "ready");
    assert!(inst["executablePath"].as_str().unwrap().ends_with("Zelda64Recompiled.exe"));
    assert_eq!(inst["installDir"], dst.to_string_lossy().as_ref());
    assert_eq!(inst["versionUnknown"], true);
    assert_eq!(inst["updateAvailable"], false);
    assert_eq!(inst["config"]["method"], "imported");
    assert_eq!(inst["config"]["imported"]["mode"], "move");

    // Ya está: no se importa dos veces, ni la propia carpeta de la biblioteca.
    let again = game_folder(tmp.path(), "Otra", "Zelda64Recompiled.exe");
    assert!(import::import(&conn, &req(&again, "zelda64recomp", Mode::Move), &root).is_err());
    assert!(import::preview(&conn, &dst, &root).is_err());

    // Se ejecuta y desinstala como cualquier otra instalación.
    let id = inst["id"].as_i64().unwrap();
    assert!(install::launch_target(&conn, id).is_ok());
    install::uninstall(&conn, id, &root, true).unwrap();
    assert!(!dst.exists());
}

#[test]
fn copiar_deja_el_original() {
    let (conn, tmp) = setup();
    let root = tmp.path().join("Juegos");
    let src = game_folder(tmp.path(), "Ocarina", "soh.exe");
    let inst = import::import(&conn, &req(&src, "shipwright", Mode::Copy), &root).unwrap();
    assert!(src.join("soh.exe").is_file());
    assert!(root.join("shipwright/soh.exe").is_file());
    assert!(root.join("shipwright/saves/slot1.sav").is_file());
    assert_eq!(inst["state"], "ready");
    // La carpeta temporal de la copia no se queda.
    assert_eq!(fs::read_dir(root.join(".native-hub/import")).unwrap().count(), 0);
}

#[test]
fn registrar_sin_mover() {
    let (conn, tmp) = setup();
    let root = tmp.path().join("Juegos");
    let src = game_folder(tmp.path(), "Ocarina", "soh.exe");
    let inst = import::import(&conn, &req(&src, "shipwright", Mode::InPlace), &root).unwrap();
    assert_eq!(inst["installDir"], src.to_string_lossy().as_ref());
    assert!(src.join("soh.exe").is_file());
    // Fuera de la carpeta de juegos, desinstalar con borrado no la toca.
    let id = inst["id"].as_i64().unwrap();
    assert!(install::uninstall(&conn, id, &root, true).is_err());
    assert!(src.join("soh.exe").is_file());
}

#[test]
fn varios_ejecutables_o_uno_elegido() {
    let (conn, tmp) = setup();
    let root = tmp.path().join("Juegos");
    let src = game_folder(tmp.path(), "Ocarina", "soh.exe");
    fs::write(src.join("other.exe"), b"MZ").unwrap();
    let inst = import::import(&conn, &req(&src, "shipwright", Mode::Move), &root).unwrap();
    assert_eq!(inst["state"], "needs_files");
    assert_eq!(inst["config"]["pending"], "choose_exe");
    assert!(inst["config"]["candidates"][0].as_str().unwrap().starts_with(root.to_string_lossy().as_ref()));

    let src2 = game_folder(tmp.path(), "MiZelda", "a.exe");
    fs::write(src2.join("b.exe"), b"MZ").unwrap();
    let mut r = req(&src2, "zelda64recomp", Mode::Move);
    r.executable = Some("b.exe".into());
    let inst = import::import(&conn, &r, &root).unwrap();
    assert_eq!(inst["state"], "ready");
    assert!(inst["executablePath"].as_str().unwrap().ends_with("b.exe"));

    // Un ejecutable fuera de la carpeta no vale, y entonces no se mueve nada.
    let src3 = game_folder(tmp.path(), "Tres", "c.exe");
    let mut r = req(&src3, "zelda64recomp", Mode::Move);
    r.executable = Some("../MiZelda/b.exe".into());
    assert!(import::import(&conn, &r, &root).is_err());
    assert!(src3.join("c.exe").is_file());
}

#[test]
fn no_mueve_carpetas_peligrosas_ni_pisa_nada() {
    let (conn, tmp) = setup();
    let root = tmp.path().join("Viejos").join("Juegos");
    fs::create_dir_all(&root).unwrap();
    let src = game_folder(tmp.path(), "MiZelda", "Zelda64Recompiled.exe");

    // La carpeta que contiene la de juegos.
    assert!(import::preview(&conn, &tmp.path().join("Viejos"), &root).is_err());
    // La propia carpeta de juegos.
    assert!(import::preview(&conn, &root, &root).is_err());
    // Una carpeta vacía.
    let empty = tmp.path().join("vacia");
    fs::create_dir_all(&empty).unwrap();
    assert!(import::preview(&conn, &empty, &root).is_err());

    // El destino ya existe con archivos: no se mueve ni se registra.
    fs::create_dir_all(root.join("zelda64recomp")).unwrap();
    fs::write(root.join("zelda64recomp/algo.txt"), b"x").unwrap();
    assert!(import::import(&conn, &req(&src, "zelda64recomp", Mode::Move), &root).is_err());
    assert!(src.join("Zelda64Recompiled.exe").is_file());
    assert_eq!(install::list(&conn).unwrap().len(), 0);
}

#[test]
fn buscar_juegos_en_la_carpeta_de_juegos() {
    let (conn, tmp) = setup();
    let root = tmp.path().join("Juegos");
    // Instalado por NATIVE HUB (se llama como el proyecto) pero fuera de la biblioteca.
    let z = root.join("zelda64recomp");
    fs::create_dir_all(&z).unwrap();
    fs::write(z.join("Zelda64Recompiled.exe"), b"MZ").unwrap();
    // Otra carpeta que no se llama como ningún proyecto: solo se propone.
    let o = root.join("Ship of Harkinian");
    fs::create_dir_all(&o).unwrap();
    fs::write(o.join("soh.exe"), b"MZ").unwrap();
    // Carpetas internas y vacías: se ignoran.
    fs::create_dir_all(root.join(".native-hub").join("staging")).unwrap();
    fs::create_dir_all(root.join("vacia")).unwrap();

    let r = import::rescan(&conn, &root).unwrap();
    assert_eq!(r["added"].as_array().unwrap().len(), 1, "{r}");
    assert_eq!(r["added"][0]["project"], "zelda64recomp");
    assert_eq!(r["added"][0]["state"], "ready");
    assert_eq!(r["unknown"].as_array().unwrap().len(), 1, "{r}");
    assert_eq!(r["unknown"][0]["name"], "Ship of Harkinian");
    assert!(r["failed"].as_array().unwrap().is_empty());
    // Nada se ha movido.
    assert!(z.join("Zelda64Recompiled.exe").is_file() && o.join("soh.exe").is_file());
    let list = install::list(&conn).unwrap();
    assert_eq!(list.len(), 1);

    // La segunda vez no hay nada nuevo.
    let r = import::rescan(&conn, &root).unwrap();
    assert!(r["added"].as_array().unwrap().is_empty());
    assert_eq!(r["unknown"].as_array().unwrap().len(), 1);
}
