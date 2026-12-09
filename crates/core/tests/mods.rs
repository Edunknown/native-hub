//! Mods de Recompendium: importación, aviso de recompilación necesaria y descarga oficial.

use std::collections::HashMap;
use std::sync::Mutex;

use native_hub_core::http::{Fetcher, Response};
use native_hub_core::{Result, catalog, db, download, mods};
use rusqlite::{Connection, params};

#[derive(Default)]
struct Fake {
    routes: Mutex<HashMap<String, String>>,
}

impl Fetcher for Fake {
    fn get(&self, url: &str, _etag: Option<&str>) -> Result<Response> {
        let body = self.routes.lock().unwrap().get(url).cloned();
        Ok(match body {
            Some(b) => Response { status: 200, etag: None, body: b, rate: None, last_modified: None },
            None => Response { status: 404, etag: None, body: "{}".into(), rate: None, last_modified: None },
        })
    }
}

const CATALOG: &str = r#"{
  "generatedAt": "2026-12-01T00:00:00Z", "sources": [], "families": ["Nintendo", "PC"],
  "platforms": [
    {"slug": "n64", "name": "Nintendo 64", "short": "N64", "family": "Nintendo"},
    {"slug": "pc", "name": "PC", "short": "WIN", "family": "PC"}
  ],
  "games": [
    {"slug": "mm", "title": "The Legend of Zelda: Majora's Mask", "platform": "n64", "year": 2000, "cover": "abc123"},
    {"slug": "sc2k", "title": "SimCity 2000", "platform": "pc", "year": 1994}
  ],
  "projects": [
    {"slug": "zelda64recomp", "game": "mm", "games": ["mm"], "platform": "n64", "name": "Zelda64Recomp",
     "kind": "static_recomp", "listing": "library", "takedown": false,
     "repoUrl": "https://github.com/Zelda64Recomp/Zelda64Recomp", "release": null, "hasWindowsExecutable": true}
  ],
  "mods": [
    {"slug": "recomprando", "name": "MMRecompRando", "kind": "mod", "platform": "n64", "game": "mm", "games": ["mm"],
     "baseProject": "zelda64recomp", "baseName": "Zelda64Recomp", "repoUrl": "https://github.com/RecompRando/MMRecompRando",
     "takedown": false},
    {"slug": "sc2kfix", "name": "sc2kfix", "kind": "mod", "platform": "pc", "game": "sc2k", "games": ["sc2k"],
     "baseProject": null, "repoUrl": "https://github.com/sc2kfix/sc2kfix", "takedown": false}
  ]
}"#;

const RELEASES: &str = r#"[{"tag_name": "v1.0", "html_url": "https://github.com/RecompRando/MMRecompRando/releases/tag/v1.0",
  "published_at": "2026-11-01T00:00:00Z", "prerelease": false,
  "assets": [{"name": "mm_recomp_rando.nrm", "size": 1000, "digest": null,
    "browser_download_url": "https://github.com/RecompRando/MMRecompRando/releases/download/v1.0/mm_recomp_rando.nrm"}]}]"#;

fn setup() -> Connection {
    let mut conn = db::open_in_memory().unwrap();
    catalog::import(&mut conn, &catalog::parse(CATALOG).unwrap()).unwrap();
    conn
}

#[test]
fn importa_y_lista_los_mods() {
    let conn = setup();
    let all = mods::list(&conn, None).unwrap();
    assert_eq!(all.len(), 2);
    let rando = mods::get(&conn, "recomprando").unwrap();
    assert_eq!(rando["baseInstalled"], false);
    assert_eq!(rando["baseName"], "Zelda64Recomp");
    assert_eq!(rando["cover"], "abc123");
    assert_eq!(mods::list(&conn, Some("rando")).unwrap().len(), 1);
    assert_eq!(mods::list(&conn, Some("majora")).unwrap().len(), 1);
    assert_eq!(mods::for_game(&conn, "sc2k").unwrap()[0]["slug"], "sc2kfix");
    assert_eq!(mods::count_by_game(&conn).unwrap()["mm"], 1);
    // Un mod sin recompilación base nunca cuenta como «base instalada».
    assert_eq!(mods::get(&conn, "sc2kfix").unwrap()["baseInstalled"], false);

    // Un catálogo sin mods los borra.
    let mut conn = conn;
    let old = CATALOG.replacen("2026-12-01", "2026-12-02", 1);
    let mut v: serde_json::Value = serde_json::from_str(&old).unwrap();
    v.as_object_mut().unwrap().remove("mods");
    catalog::import(&mut conn, &catalog::parse(&v.to_string()).unwrap()).unwrap();
    assert!(mods::list(&conn, None).unwrap().is_empty());
}

#[test]
fn no_descarga_sin_la_recompilacion_base() {
    let conn = setup();
    let f = Fake::default();
    f.routes.lock().unwrap().insert("https://api.github.com/repos/RecompRando/MMRecompRando/releases?per_page=30".into(), RELEASES.into());
    let dir = tempfile::tempdir().unwrap();
    let url = "https://github.com/RecompRando/MMRecompRando/releases/download/v1.0/mm_recomp_rando.nrm";

    let err = mods::enqueue(&conn, &f, dir.path(), "recomprando", url).unwrap_err().to_string();
    assert!(err.contains(mods::NEEDS_BASE), "{err}");

    conn.execute(
        "INSERT INTO installations (project, install_dir, state) VALUES ('zelda64recomp', ?1, 'ready')",
        params![dir.path().to_string_lossy()],
    )
    .unwrap();
    assert_eq!(mods::get(&conn, "recomprando").unwrap()["baseInstalled"], true);
    let id = mods::enqueue(&conn, &f, dir.path(), "recomprando", url).unwrap();

    // La descarga es del mod, va a su carpeta y la lista la enlaza con su ficha.
    let list = download::list(&conn).unwrap();
    let d = list.iter().find(|d| d["id"] == id).unwrap();
    assert_eq!(d["project"], "mod:recomprando");
    assert_eq!(d["modSlug"], "recomprando");
    assert_eq!(d["projectName"], "MMRecompRando");
    assert!(d["path"].as_str().unwrap().contains("mods"));

    // Solo archivos de las releases del propio repositorio del mod.
    let other = "https://github.com/someone/else/releases/download/v1/x.zip";
    assert!(mods::enqueue(&conn, &f, dir.path(), "recomprando", other).is_err());
}
