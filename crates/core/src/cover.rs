//! Portadas de los juegos.
//!
//! El catálogo solo guarda el `image_id` de IGDB de cada juego (portada y capturas). La imagen es pública
//! (images.igdb.com, sin clave): se descarga la primera vez que se muestra y se guarda en
//! la carpeta de caché de la app, así que después funciona sin conexión.
//!
//! El usuario también puede poner una portada propia a un juego (por ejemplo, uno que no
//! está en IGDB). Se guarda en `custom/` dentro de la misma carpeta, con un identificador
//! propio (`nhc` + 16 cifras hexadecimales) que nunca se pide a IGDB, y la tabla
//! `custom_covers` la asocia al juego. Vaciar la caché no la borra.
//!
//! Los juegos que llegan del catálogo público de Recompendium sin image_id de IGDB usan su
//! portada (`https://recompendium.com/portadas/<juego>.webp`, que Recompendium saca de IGDB),
//! con el identificador `rcp-<juego>`. Se descarga una vez, se convierte a JPEG y vale para
//! todos los tamaños.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crate::{Error, Result};

const HOST: &str = "images.igdb.com";
const RECOMPENDIUM_HOST: &str = "recompendium.com";
const RECOMPENDIUM_PREFIX: &str = "rcp-";
const USER_AGENT: &str = concat!("NATIVE-HUB/", env!("CARGO_PKG_VERSION"));
/// Una portada de IGDB pesa decenas de KB; más de esto no es una portada.
const MAX_BYTES: u64 = 4 * 1024 * 1024;

/// Tamaños de IGDB que usa la interfaz: miniatura de las listas y portada de la ficha, y las
/// capturas del juego (miniatura de la galería y vista ampliada).
pub const SIZES: &[&str] = &[
    "t_cover_small",
    "t_cover_small_2x",
    "t_cover_big",
    "t_cover_big_2x",
    "t_screenshot_med",
    "t_screenshot_big",
    "t_1080p",
];

/// Un image_id de IGDB: minúsculas y dígitos. Se comprueba porque acaba en una ruta y una URL.
pub fn valid_image_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 40 && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

/// ¿Es una portada de Recompendium (`rcp-<juego>`)?
pub fn is_recompendium(id: &str) -> bool {
    id.strip_prefix(RECOMPENDIUM_PREFIX).is_some_and(|slug| {
        !slug.is_empty()
            && slug.len() <= 96
            && !slug.starts_with('-')
            && slug.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    })
}

/// Cualquier identificador de portada que admite la app: IGDB, Recompendium o propia.
pub fn valid_cover_id(id: &str) -> bool {
    valid_image_id(id) || is_recompendium(id)
}

/// `https://recompendium.com/portadas/<juego>.webp` → `rcp-<juego>`.
pub fn recompendium_id_from_url(url: &str) -> Option<String> {
    let slug = url.strip_prefix("https://recompendium.com/portadas/")?.strip_suffix(".webp")?;
    let id = format!("{RECOMPENDIUM_PREFIX}{slug}");
    is_recompendium(&id).then_some(id)
}

fn check(size: &str, image_id: &str) -> Result<()> {
    if !SIZES.contains(&size) {
        return Err(Error::Http(crate::t!("tamaño de portada no válido: {size}", "invalid cover size: {size}")));
    }
    if !valid_cover_id(image_id) {
        return Err(Error::Http(crate::t!("portada no válida: {image_id}", "invalid cover: {image_id}")));
    }
    Ok(())
}

/// Prefijo de las portadas propias. Los image_id de IGDB empiezan por otras letras (co, ar, sc…).
const CUSTOM_PREFIX: &str = "nhc";
/// Lado mayor de una portada propia: el doble del tamaño grande de IGDB (264×374).
const CUSTOM_MAX: (u32, u32) = (528 * 2, 748 * 2);
/// Una imagen elegida por el usuario puede ser una foto grande, pero no más que esto.
pub const CUSTOM_MAX_FILE: u64 = 40 * 1024 * 1024;

/// ¿Es una portada propia del usuario (y no un image_id de IGDB)?
pub fn is_custom(image_id: &str) -> bool {
    image_id.len() == CUSTOM_PREFIX.len() + 16
        && image_id.starts_with(CUSTOM_PREFIX)
        && image_id[CUSTOM_PREFIX.len()..].bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub fn custom_path(cache_dir: &Path, image_id: &str) -> PathBuf {
    cache_dir.join("custom").join(format!("{image_id}.jpg"))
}

/// Convierte una imagen (JPEG, PNG o WebP) en portada propia: la reduce si es muy grande,
/// la guarda como JPEG en `custom/` y devuelve su identificador. Cada llamada crea un
/// identificador nuevo, así la interfaz no muestra la imagen anterior desde su caché.
pub fn save_custom(cache_dir: &Path, bytes: &[u8]) -> Result<String> {
    let img = image::load_from_memory(bytes)
        .map_err(|e| Error::Invalid(crate::t!("no se puede leer la imagen: {e}", "cannot read the image: {e}")))?;
    let (w, h) = (img.width(), img.height());
    if w < 16 || h < 16 {
        return Err(Error::Invalid(crate::i18n::tr("la imagen es demasiado pequeña", "the image is too small").into()));
    }
    let img = if w > CUSTOM_MAX.0 || h > CUSTOM_MAX.1 { img.resize(CUSTOM_MAX.0, CUSTOM_MAX.1, image::imageops::FilterType::Lanczos3) } else { img };
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90)
        .encode_image(&image::DynamicImage::ImageRgb8(img.to_rgb8()))
        .map_err(|e| Error::Invalid(e.to_string()))?;
    let mut r = [0u8; 8];
    getrandom::fill(&mut r).expect("system random generator");
    let id = format!("{CUSTOM_PREFIX}{}", r.iter().map(|b| format!("{b:02x}")).collect::<String>());
    let path = custom_path(cache_dir, &id);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(io)?;
    }
    let tmp = path.with_extension("part");
    fs::write(&tmp, &out).map_err(io)?;
    fs::rename(&tmp, &path).map_err(io)?;
    Ok(id)
}

/// Borra el archivo de una portada propia. Lo que no es una portada propia no se toca.
pub fn remove_custom(cache_dir: &Path, image_id: &str) -> Result<()> {
    if !is_custom(image_id) {
        return Ok(());
    }
    match fs::remove_file(custom_path(cache_dir, image_id)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(io(e)),
        _ => Ok(()),
    }
}

/// Lee la ruta de una petición `cover://localhost/<tamaño>/<image_id>` (o
/// `http://cover.localhost/...` en Windows). La interfaz la construye con `convertFileSrc`,
/// que codifica la barra como `%2F`.
pub fn parse_request_path(path: &str) -> Option<(&'static str, String)> {
    let p = path.trim_start_matches('/').replace("%2F", "/").replace("%2f", "/");
    let (size, file) = p.split_once('/')?;
    let id = file.strip_suffix(".jpg").unwrap_or(file);
    let size = SIZES.iter().copied().find(|s| *s == size)?;
    valid_cover_id(id).then(|| (size, id.to_owned()))
}

pub fn url(size: &str, image_id: &str) -> String {
    match image_id.strip_prefix(RECOMPENDIUM_PREFIX) {
        Some(slug) => format!("https://{RECOMPENDIUM_HOST}/portadas/{slug}.webp"),
        None => format!("https://{HOST}/igdb/image/upload/{size}/{image_id}.jpg"),
    }
}

pub fn cache_path(cache_dir: &Path, size: &str, image_id: &str) -> PathBuf {
    if is_recompendium(image_id) {
        return cache_dir.join("recompendium").join(format!("{image_id}.jpg"));
    }
    cache_dir.join(size).join(format!("{image_id}.jpg"))
}

/// Algo que sabe descargar una imagen. La app usa `UreqImages`; las pruebas, un doble.
pub trait ImageFetcher: Send + Sync {
    fn get(&self, url: &str) -> Result<Vec<u8>>;
}

pub struct UreqImages {
    agent: ureq::Agent,
}

impl Default for UreqImages {
    fn default() -> Self {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(20)))
            .https_only(true)
            .build()
            .into();
        Self { agent }
    }
}

impl ImageFetcher for UreqImages {
    fn get(&self, url: &str) -> Result<Vec<u8>> {
        let ok = match crate::http::host_of(url) {
            Some(HOST) => true,
            Some(RECOMPENDIUM_HOST) => url.starts_with("https://recompendium.com/portadas/"),
            _ => false,
        };
        if !ok {
            return Err(Error::Http(crate::t!("host no permitido: {url}", "host not allowed: {url}")));
        }
        let mut resp = self.agent.get(url).header("User-Agent", USER_AGENT).call().map_err(|e| Error::Http(e.to_string()))?;
        let mut buf = Vec::new();
        resp.body_mut()
            .as_reader()
            .take(MAX_BYTES + 1)
            .read_to_end(&mut buf)
            .map_err(|e| Error::Http(e.to_string()))?;
        if buf.len() as u64 > MAX_BYTES {
            return Err(Error::Http(crate::i18n::tr("portada demasiado grande", "cover too large").into()));
        }
        Ok(buf)
    }
}

/// Devuelve la portada en JPEG: de la caché si está, si no la descarga y la guarda.
pub fn get(cache_dir: &Path, f: &dyn ImageFetcher, size: &str, image_id: &str) -> Result<Vec<u8>> {
    check(size, image_id)?;
    // Una portada propia vale para todos los tamaños y nunca se descarga.
    if is_custom(image_id) {
        return fs::read(custom_path(cache_dir, image_id)).map_err(io);
    }
    let path = cache_path(cache_dir, size, image_id);
    if let Ok(bytes) = fs::read(&path) {
        if is_jpeg(&bytes) {
            return Ok(bytes);
        }
    }
    let mut bytes = f.get(&url(size, image_id))?;
    if is_recompendium(image_id) {
        bytes = to_jpeg(&bytes)?;
    }
    if !is_jpeg(&bytes) {
        return Err(Error::Http(crate::i18n::tr("la portada no es una imagen JPEG", "the cover is not a JPEG image").into()));
    }
    // Se escribe a un temporal y se renombra: una descarga cortada nunca queda como portada.
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(io)?;
    }
    // Nombre temporal único: dos peticiones simultáneas de la misma portada no se pisan.
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let tmp = path.with_extension(format!("{}-{}.part", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed)));
    fs::write(&tmp, &bytes).map_err(io)?;
    fs::rename(&tmp, &path).map_err(io)?;
    Ok(bytes)
}

fn io(e: std::io::Error) -> Error {
    Error::Invalid(crate::t!("caché de portadas: {e}", "cover cache: {e}"))
}

/// Las portadas de Recompendium son WebP: se guardan como JPEG, como todas las demás.
fn to_jpeg(bytes: &[u8]) -> Result<Vec<u8>> {
    if is_jpeg(bytes) {
        return Ok(bytes.to_vec());
    }
    let img = image::load_from_memory(bytes)
        .map_err(|e| Error::Http(crate::t!("no se puede leer la portada: {e}", "cannot read the cover: {e}")))?;
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90)
        .encode_image(&image::DynamicImage::ImageRgb8(img.to_rgb8()))
        .map_err(|e| Error::Http(e.to_string()))?;
    Ok(out)
}

fn is_jpeg(b: &[u8]) -> bool {
    b.len() > 3 && b[..3] == [0xFF, 0xD8, 0xFF]
}

/// Tamaño total de la caché de portadas, en bytes.
pub fn cache_size(cache_dir: &Path) -> u64 {
    SIZES
        .iter()
        .chain(std::iter::once(&"recompendium"))
        .filter_map(|s| fs::read_dir(cache_dir.join(s)).ok())
        .flatten()
        .filter_map(|e| e.ok()?.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}

/// Borra la caché de portadas. Se vuelven a descargar cuando hagan falta.
pub fn clear_cache(cache_dir: &Path) -> Result<()> {
    for s in SIZES.iter().chain(std::iter::once(&"recompendium")) {
        let dir = cache_dir.join(s);
        if dir.exists() {
            fs::remove_dir_all(dir).map_err(io)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    struct Fake {
        calls: AtomicUsize,
        body: Vec<u8>,
    }
    impl ImageFetcher for Fake {
        fn get(&self, url: &str) -> Result<Vec<u8>> {
            assert_eq!(url, "https://images.igdb.com/igdb/image/upload/t_cover_big/co3pah.jpg");
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(self.body.clone())
        }
    }

    #[test]
    fn valida_identificadores() {
        assert!(valid_image_id("co3pah"));
        assert!(!valid_image_id(""));
        assert!(!valid_image_id("../x"));
        assert!(!valid_image_id("CO3PAH"));
        assert!(check("t_original", "co3pah").is_err());
    }

    #[test]
    fn lee_la_ruta_de_la_peticion() {
        assert_eq!(parse_request_path("/t_cover_big%2Fco3pah"), Some(("t_cover_big", "co3pah".into())));
        assert_eq!(parse_request_path("/t_cover_small/co3pah.jpg"), Some(("t_cover_small", "co3pah".into())));
        assert_eq!(parse_request_path("/t_screenshot_big%2Fsc6abc"), Some(("t_screenshot_big", "sc6abc".into())));
        assert_eq!(parse_request_path("/t_original/co3pah"), None);
        assert_eq!(parse_request_path("/t_cover_big/..%2F..%2Fx"), None);
        assert_eq!(parse_request_path("/"), None);
    }

    #[test]
    fn descarga_una_vez_y_luego_sirve_de_cache() {
        let dir = tempfile::tempdir().unwrap();
        let f = Fake { calls: AtomicUsize::new(0), body: vec![0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3] };
        let a = get(dir.path(), &f, "t_cover_big", "co3pah").unwrap();
        let b = get(dir.path(), &f, "t_cover_big", "co3pah").unwrap();
        assert_eq!(a, b);
        assert_eq!(f.calls.load(Ordering::SeqCst), 1);
        assert_eq!(cache_size(dir.path()), 7);
        clear_cache(dir.path()).unwrap();
        assert_eq!(cache_size(dir.path()), 0);
    }

    #[test]
    fn portada_propia() {
        let dir = tempfile::tempdir().unwrap();
        let mut png = Vec::new();
        image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(3000, 4000, image::Rgb([200, 30, 30])))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let id = save_custom(dir.path(), &png).unwrap();
        assert!(is_custom(&id) && valid_image_id(&id), "{id}");
        assert!(!is_custom("co3pah"));
        assert_eq!(parse_request_path(&format!("/t_cover_small/{id}")), Some(("t_cover_small", id.clone())));
        // Se sirve sin descargar nada, en cualquier tamaño, y ya reducida.
        let f = Fake { calls: AtomicUsize::new(0), body: vec![] };
        let bytes = get(dir.path(), &f, "t_cover_big_2x", &id).unwrap();
        assert_eq!(f.calls.load(Ordering::SeqCst), 0);
        let img = image::load_from_memory(&bytes).unwrap();
        assert!(img.width() <= 1056 && img.height() <= 1496);
        // Vaciar la caché no la borra; quitarla sí.
        clear_cache(dir.path()).unwrap();
        assert!(custom_path(dir.path(), &id).exists());
        remove_custom(dir.path(), &id).unwrap();
        assert!(!custom_path(dir.path(), &id).exists());
        assert!(save_custom(dir.path(), b"no es una imagen").is_err());
    }

    #[test]
    fn rechaza_lo_que_no_es_jpeg() {
        let dir = tempfile::tempdir().unwrap();
        let f = Fake { calls: AtomicUsize::new(0), body: b"<html>".to_vec() };
        assert!(get(dir.path(), &f, "t_cover_big", "co3pah").is_err());
        assert!(!cache_path(dir.path(), "t_cover_big", "co3pah").exists());
    }
}
