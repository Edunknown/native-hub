//! Datos abiertos de Recompendium (recompendium.com/datos/catalogo.json), sin red.
//! La muestra de `fixtures/` son 12 entradas reales del 12 dic 2026 con los textos recortados.

use std::sync::Mutex;

use native_hub_core::http::{self, Fetcher, Origin, Response};
use native_hub_core::{Error, Result, catalog, cover, db, query, scanner, sync};
use rusqlite::Connection;
use serde_json::{Value, json};

const SAMPLE: &str = include_str!("fixtures/recompendium-catalogo.json");
const TREE: &str = "https://api.github.com/repos/Nio03/unricopie/git/trees/main?recursive=1";
const RAW: &str = "https://raw.githubusercontent.com/Nio03/unricopie/main/";

/// Qué hace el servidor del catálogo en la próxima petición.
#[derive(Clone)]
enum Mode {
    Ok(String),
    Fail,
    Broken,
}

struct Fake {
    mode: Mutex<Mode>,
    /// Peticiones al catálogo: (If-None-Match, If-Modified-Since).
    calls: Mutex<Vec<(Option<String>, Option<String>)>>,
}

impl Fake {
    fn new(body: &str) -> Self {
        Self { mode: Mutex::new(Mode::Ok(body.into())), calls: Mutex::new(Vec::new()) }
    }
    fn set(&self, m: Mode) {
        *self.mode.lock().unwrap() = m;
    }
    fn catalog_calls(&self) -> usize {
        self.calls.lock().unwrap().len()
    }
}

const ETAG: &str = "W/\"6b183955-454c38\"";
const LAST_MODIFIED: &str = "Tue, 08 Dec 2026 17:07:33 GMT";

impl Fetcher for Fake {
    fn get(&self, url: &str, etag: Option<&str>) -> Result<Response> {
        self.get_conditional(url, etag, None)
    }

    fn get_conditional(&self, url: &str, etag: Option<&str>, last_modified: Option<&str>) -> Result<Response> {
        let resp = |status: u16, body: &str| Response { status, etag: None, body: body.into(), rate: None, last_modified: None };
        if url == sync::RECOMPENDIUM_CATALOG {
            self.calls.lock().unwrap().push((etag.map(str::to_owned), last_modified.map(str::to_owned)));
            return match self.mode.lock().unwrap().clone() {
                Mode::Fail => Err(Error::Http("sin conexión".into())),
                Mode::Broken => Ok(resp(200, "<html>mantenimiento</html>")),
                Mode::Ok(_) if etag == Some(ETAG) || last_modified == Some(LAST_MODIFIED) => Ok(resp(304, "")),
                Mode::Ok(body) => Ok(Response {
                    status: 200,
                    etag: Some(ETAG.into()),
                    body,
                    rate: None,
                    last_modified: Some(LAST_MODIFIED.into()),
                }),
            };
        }
        // Repositorio de datos: solo se usa si nunca se pudo leer el catálogo.
        if url == TREE {
            return Ok(resp(200, r#"{"tree":[{"path":"src/data/recomps/banjo-kazooie.yaml"},{"path":"src/data/decomps/sm64.yaml"}]}"#));
        }
        if url == format!("{RAW}src/data/games.yaml") {
            return Ok(resp(200, "super-mario-64:\n  name: Super Mario 64\n  year: 1996\n  platforms: [n64]\n"));
        }
        if url == format!("{RAW}src/data/decomps/sm64.yaml") {
            return Ok(resp(200, "name: sm64\ngames: [super-mario-64]\nconsole: n64\nstatus: fully\nrepo: n64decomp/sm64\ndesc: Decompilación.\n"));
        }
        Ok(resp(404, "{}"))
    }
}

const CATALOG: &str = r#"{"generatedAt":"2026-11-01T00:00:00Z","sources":[],"families":["Nintendo"],
  "platforms":[{"slug":"switch2","name":"Nintendo Switch 2","short":"NS2","family":"Nintendo"},
               {"slug":"n64","name":"Nintendo 64","short":"N64","family":"Nintendo"},
               {"slug":"xbox","name":"Xbox","short":"XBOX","family":"Nintendo"},
               {"slug":"x360","name":"Xbox 360","short":"X360","family":"Nintendo"},
               {"slug":"other","name":"Otras","short":"ETC","family":"Nintendo"}],
  "games":[{"slug":"banjo-kazooie","title":"Banjo-Kazooie","platform":"n64","cover":"co5x1a"}],
  "projects":[{"slug":"banjo","sourceId":"recomps/banjo-kazooie","game":"banjo-kazooie","games":["banjo-kazooie"],"platform":"n64",
     "name":"BanjoRecomp","kind":"static_recomp","listing":"library","repoUrl":"https://github.com/BanjoRecomp/BanjoRecomp"}]}"#;

fn setup() -> (Connection, Fake) {
    let mut conn = db::open_in_memory().unwrap();
    catalog::import(&mut conn, &catalog::parse(CATALOG).unwrap()).unwrap();
    (conn, Fake::new(SAMPLE))
}

fn age_cache(conn: &Connection, hours: i64) {
    conn.execute("UPDATE http_cache SET fetched_at = datetime('now', ?1)", [format!("-{hours} hours")]).unwrap();
}

#[test]
fn convierte_las_entradas_del_json() {
    let cat: Value = serde_json::from_str(SAMPLE).unwrap();
    let e = &cat["entradas"];
    let s = sync::suggestion_from_entry(&e[0]).unwrap();
    assert_eq!(s["sourceId"], "recomps/007-agent-under-fire", "el mismo id que las fichas YAML");
    assert_eq!(s["repoUrl"], "https://github.com/hk21x/007-agentunderfire-recomp");
    assert_eq!(s["game"], "007-agent-under-fire");
    assert_eq!(s["gameTitle"], "007: Agent Under Fire");
    assert_eq!(s["gameYear"], 2001);
    assert_eq!(s["platform"], "xbox");
    assert_eq!(s["kind"], "static_recomp");
    assert_eq!(s["devStatus"], "playable");
    assert_eq!(s["name"], "007-agentunderfire-recomp", "si se llama como el juego, el nombre del repositorio");
    assert_eq!(s["developers"], "hk21x");
    assert_eq!(s["toolchain"], "XboxXBE-Recomp");
    assert_eq!(s["summaryEn"].as_str().unwrap().split(',').next().unwrap(), "An unofficial native PC port of the original Xbox version");
    assert!(s["requirementsText"].as_str().unwrap().starts_with("Tu propia copia"));
    assert_eq!(s["stars"], 93);
    assert_eq!(s["latestVersionDate"], "2026-11-15");
    assert_eq!(s["tags"][0], "x86");
    assert_eq!(s["recompendium"]["id"], "recomps/007-agent-under-fire");
    assert_eq!(s["recompendium"]["updatedAt"], "2026-11-08");
    assert_eq!(s["recompendium"]["url"]["en"], "https://recompendium.com/en/recomp/007-agent-under-fire/");
    assert!(s["recompendium"].get("systems").is_none(), "solo si Unricopie lo instala");
    assert_eq!(s["latestVersion"], "v1.0.3");
    assert_eq!(s["coverUrl"], "https://recompendium.com/portadas/007-agent-under-fire.webp");
    assert_eq!(s["takedown"], false);

    let ace = sync::suggestion_from_entry(&e[1]).unwrap();
    assert_eq!(ace["withdrawn"], true);
    assert_eq!(ace["takedown"], true, "«retirado» es un aviso legal (DMCA): no se instala");
    assert_eq!(ace["name"], "AC6_recomp", "«Juego (autor)» → nombre del repositorio, como con el YAML");
    assert!(ace["latestVersion"].is_null(), "versión vacía → null");

    let banjo = sync::suggestion_from_entry(&e[2]).unwrap();
    assert_eq!(banjo["recompendium"]["systems"], json!(["windows", "linux"]));

    assert!(sync::suggestion_from_entry(&e[3]).is_none(), "forja vacía: el JSON no da la dirección del repositorio");
    assert_eq!(sync::suggestion_from_entry(&e[4]).unwrap()["noLink"], true);

    let ship = sync::suggestion_from_entry(&e[5]).unwrap();
    assert_eq!(ship["kind"], "decomp_port");
    assert_eq!(ship["name"], "2 Ship 2 Harkinian");
    assert!(ship["toolchain"].is_null());

    assert!(sync::suggestion_from_entry(&e[6]).is_none(), "ScummVM no tiene juego");
    let ipod = sync::suggestion_from_entry(&e[7]).unwrap();
    assert!(ipod["gameYear"].is_null(), "año 0 → desconocido");
    assert!(ipod["coverUrl"].is_null(), "sin portada");
    assert_eq!(ipod["games"].as_array().unwrap().len(), 6);

    let anno = sync::suggestion_from_entry(&e[8]).unwrap();
    assert_eq!(anno["games"], json!(["anno-1404", "anno-1404-venice"]));
    assert_eq!(anno["platform"], "pc");

    let sm64 = sync::suggestion_from_entry(&e[9]).unwrap();
    assert_eq!(sm64["kind"], "decompilation");
    assert_eq!(sm64["repoUrl"], "https://github.com/n64decomp/sm64");
    assert_eq!(sm64["devStatus"], "unknown");
    assert!(sm64["requirementsText"].is_null());

    assert!(sync::suggestion_from_entry(&e[10]).is_none(), "los mods no van a la cola");
    assert!(sync::suggestion_from_entry(&e[11]).is_none(), "las herramientas tampoco");
}

#[test]
fn lee_tambien_el_formato_anterior() {
    // El formato anterior (entry, juego, consola, proyecto, repo_url…) se sigue entendiendo.
    let e = json!({
        "entry": "recomps/futuro", "juego": "futuro", "nombre": "Futuro",
        "proyecto": "Futuro Recomp", "repo": "", "repo_url": "https://gitlab.com/grupo/futuro-recomp.git",
        "consola": "n64", "estado": "beta", "updated_at": "2026-12-20T10:00:00Z",
        "plataformas": ["windows", "linux", "android"], "desconocido": {"x": 1},
        "desc": "Solo en un idioma", "arte": {"portada": "http://otro.sitio/x.png"}
    });
    let s = sync::suggestion_from_entry(&e).unwrap();
    assert_eq!(s["sourceId"], "recomps/futuro");
    assert_eq!(s["repoUrl"], "https://gitlab.com/grupo/futuro-recomp");
    assert_eq!(s["name"], "futuro-recomp", "se llama como el juego: el nombre del repositorio");
    assert_eq!(s["devStatus"], "beta");
    assert_eq!(s["summary"], "Solo en un idioma");
    assert_eq!(s["summaryEn"], "Solo en un idioma");
    assert!(s["coverUrl"].is_null(), "solo imágenes del propio Recompendium");
    assert_eq!(s["recompendium"]["id"], "recomps/futuro");
    assert_eq!(s["recompendium"]["updatedAt"], "2026-12-20T10:00:00Z");
    assert_eq!(s["recompendium"]["systems"], json!(["windows", "linux"]));
}

#[test]
fn sincroniza_desde_el_json_y_solo_a_la_cola() {
    let (conn, f) = setup();
    let s = sync::sync_recompendium(&conn, &f, 100);
    assert!(s.errors.is_empty(), "{:?}", s.errors);
    assert_eq!(s.catalog_origin, Some(Origin::Network));
    assert_eq!(s.catalog_format, Some(1));
    assert_eq!(s.catalog_generated.as_deref(), Some("2026-12-12T21:06:27.374Z"));
    // 12 entradas del JSON menos el mod y la herramienta; el repositorio de datos no se usa.
    assert_eq!(s.entries, 10);
    assert_eq!(s.already_known, 1, "Banjo ya está en el catálogo");
    // 007, Ace Combat, Pokopia, 2 Ship, iPod, Anno y la decompilación sm64 (Digimon y ScummVM no valen).
    assert_eq!(s.new_candidates, 7, "{s:?}");
    assert_eq!(s.fetched, 0, "las decompilaciones ya vienen en el JSON");

    // Nada entra en el catálogo sin aprobar.
    assert!(query::search(&conn, "007-agentunderfire", 10).unwrap().is_empty());
    let list = scanner::list_candidates_from(&conn, "new", Some("recompendium"), 50).unwrap();
    assert_eq!(list.len(), 7);
    assert!(list.iter().any(|c| c["fullName"] == "n64decomp/sm64"));

    // La segunda pasada del día no vuelve a pedir el catálogo ni repite nada.
    let s2 = sync::sync_recompendium(&conn, &f, 100);
    assert_eq!(f.catalog_calls(), 1);
    assert_eq!(s2.catalog_origin, Some(Origin::Cache));
    assert_eq!(s2.new_candidates, 0);
}

#[test]
fn pide_el_catalogo_como_mucho_una_vez_al_dia_y_de_forma_condicional() {
    let (conn, f) = setup();
    let valid = |b: &str| sync::validate_catalog(b);
    let d = http::daily_get(&conn, &f, sync::RECOMPENDIUM_CATALOG, 86400, false, &valid).unwrap();
    assert_eq!(d.origin, Origin::Network);
    assert_eq!(f.calls.lock().unwrap()[0], (None, None));

    // Dentro del día: sin peticiones.
    age_cache(&conn, 23);
    assert_eq!(http::daily_get(&conn, &f, sync::RECOMPENDIUM_CATALOG, 86400, false, &valid).unwrap().origin, Origin::Cache);
    assert_eq!(f.catalog_calls(), 1);

    // Pasado el día: petición con ETag y Last-Modified; el servidor dice que no ha cambiado.
    age_cache(&conn, 25);
    let d = http::daily_get(&conn, &f, sync::RECOMPENDIUM_CATALOG, 86400, false, &valid).unwrap();
    assert_eq!(d.origin, Origin::NotModified);
    assert_eq!(d.body, SAMPLE);
    assert_eq!(f.calls.lock().unwrap()[1], (Some(ETAG.into()), Some(LAST_MODIFIED.into())));

    // A mano (force) se pregunta aunque sea de hoy, también de forma condicional.
    let d = http::daily_get(&conn, &f, sync::RECOMPENDIUM_CATALOG, 86400, true, &valid).unwrap();
    assert_eq!(d.origin, Origin::NotModified);
    assert_eq!(f.catalog_calls(), 3);
}

#[test]
fn si_falla_usa_la_copia_guardada() {
    let (conn, f) = setup();
    sync::sync_recompendium(&conn, &f, 100);

    for mode in [Mode::Fail, Mode::Broken] {
        f.set(mode);
        age_cache(&conn, 48);
        let s = sync::sync_recompendium(&conn, &f, 100);
        assert_eq!(s.catalog_origin, Some(Origin::StaleCache));
        assert_eq!(s.errors.len(), 1, "{:?}", s.errors);
        assert_eq!(s.entries, 10, "las entradas salen de la copia guardada");
    }
    // Una respuesta rota no sustituye a la copia buena.
    let body: String = conn.query_row("SELECT body FROM http_cache WHERE url = ?1", [sync::RECOMPENDIUM_CATALOG], |r| r.get(0)).unwrap();
    assert_eq!(body, SAMPLE);
}

#[test]
fn sin_catalogo_ni_copia_usa_las_fichas_del_repositorio() {
    let (conn, f) = setup();
    f.set(Mode::Fail);
    let s = sync::sync_recompendium(&conn, &f, 100);
    assert_eq!(s.catalog_origin, None);
    assert_eq!(s.errors.len(), 1, "{:?}", s.errors);
    // Lee recomps, ports y decomps del árbol: Banjo (conocido) y sm64.
    assert_eq!(s.entries, 2);
    assert_eq!(s.new_candidates, 1);
}

#[test]
fn aprobar_trae_la_portada_de_recompendium() {
    let (mut conn, f) = setup();
    sync::sync_recompendium(&conn, &f, 100);
    let list = scanner::list_candidates_from(&conn, "new", Some("recompendium"), 50).unwrap();
    let id = list.iter().find(|c| c["fullName"] == "hk21x/007-agentunderfire-recomp").unwrap()["id"].as_i64().unwrap();
    let slug = sync::approve_suggested(&mut conn, id).unwrap();
    let found = query::search(&conn, "007-agentunderfire", 10).unwrap();
    assert_eq!(found[0]["slug"], slug.as_str());
    assert_eq!(found[0]["listing"], "in_development", "hasta comprobar su release no es instalable");
    let cover: Option<String> = conn.query_row("SELECT cover FROM games WHERE slug = '007-agent-under-fire'", [], |r| r.get(0)).unwrap();
    assert_eq!(cover.as_deref(), Some("rcp-007-agent-under-fire"));
}

#[test]
fn identificadores_de_portada_de_recompendium() {
    assert_eq!(cover::recompendium_id_from_url("https://recompendium.com/portadas/banjo-kazooie.webp").as_deref(), Some("rcp-banjo-kazooie"));
    assert_eq!(cover::recompendium_id_from_url("https://recompendium.com/portadas/../x.webp"), None);
    assert_eq!(cover::recompendium_id_from_url("https://otro.sitio/portadas/x.webp"), None);
    assert!(cover::valid_cover_id("rcp-007-agent-under-fire"));
    assert!(cover::valid_cover_id("co3pah"));
    assert!(!cover::valid_cover_id("rcp-"));
    assert!(!cover::valid_cover_id("rcp-Mayus"));
    assert_eq!(cover::url("t_cover_big", "rcp-doom"), "https://recompendium.com/portadas/doom.webp");
    assert_eq!(cover::parse_request_path("/t_cover_small/rcp-doom.jpg"), Some(("t_cover_small", "rcp-doom".into())));
}

struct WebpImages;
impl cover::ImageFetcher for WebpImages {
    fn get(&self, url: &str) -> Result<Vec<u8>> {
        assert_eq!(url, "https://recompendium.com/portadas/doom.webp");
        let img = image::RgbaImage::from_pixel(32, 48, image::Rgba([200, 30, 30, 255]));
        let mut out = Vec::new();
        image::codecs::webp::WebPEncoder::new_lossless(&mut out).encode(&img, 32, 48, image::ExtendedColorType::Rgba8).unwrap();
        Ok(out)
    }
}

#[test]
fn la_portada_webp_se_guarda_como_jpeg_una_vez() {
    let dir = std::env::temp_dir().join(format!("nh-rcp-cover-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let a = cover::get(&dir, &WebpImages, "t_cover_big", "rcp-doom").unwrap();
    assert_eq!(&a[..3], &[0xFF, 0xD8, 0xFF]);
    assert!(dir.join("recompendium").join("rcp-doom.jpg").exists());
    // Otro tamaño sale de la misma copia, sin descargar.
    struct Never;
    impl cover::ImageFetcher for Never {
        fn get(&self, _: &str) -> Result<Vec<u8>> {
            panic!("no debería descargar")
        }
    }
    assert_eq!(cover::get(&dir, &Never, "t_cover_small", "rcp-doom").unwrap(), a);
    assert!(cover::cache_size(&dir) > 0);
    cover::clear_cache(&dir).unwrap();
    assert!(!dir.join("recompendium").exists());
    let _ = std::fs::remove_dir_all(&dir);
}
