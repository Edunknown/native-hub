//! «Add to Steam» (Linux / Steam Deck): adds NATIVE HUB, or a game installed with it, to Steam
//! as a non-Steam game, with artwork, so it can be opened from game mode.
//!
//! - The shortcut goes into `userdata/<user>/config/shortcuts.vdf` (Steam's binary VDF).
//!   Steam rewrites that file while it runs, so it is only written with Steam closed.
//! - Artwork goes into `userdata/<user>/config/grid`, named after the shortcut's id: portrait
//!   capsule (`<id>p`), wide capsule (`<id>`), hero (`<id>_hero`), logo (`<id>_logo`) and icon
//!   (`<id>_icon`). For games it is made from the catalog cover (IGDB); for NATIVE HUB, from
//!   its icon.
//! - A game's shortcut opens NATIVE HUB with `--launch <project>`: it starts the game the same
//!   way the Launch button does (native or Proton) and stays until the game closes, so Steam
//!   knows when it is running.

use std::fs;
use std::path::{Path, PathBuf};

use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, ImageFormat, Rgba, RgbaImage};
use regex::Regex;

use crate::{Error, Result};

// ---------- Binary VDF ----------

/// A value of Steam's binary VDF: a map, a string or a 32-bit integer.
#[derive(Debug, Clone, PartialEq)]
pub enum Vdf {
    Map(Vec<(String, Vdf)>),
    Str(String),
    Int(u32),
}

impl Vdf {
    pub fn get(&self, key: &str) -> Option<&Vdf> {
        match self {
            Vdf::Map(m) => m.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn str(&self, key: &str) -> Option<&str> {
        match self.get(key) {
            Some(Vdf::Str(s)) => Some(s),
            _ => None,
        }
    }
    pub fn int(&self, key: &str) -> Option<u32> {
        match self.get(key) {
            Some(Vdf::Int(i)) => Some(*i),
            _ => None,
        }
    }
}

fn bad_vdf() -> Error {
    Error::Invalid(crate::i18n::tr("shortcuts.vdf de Steam no tiene el formato esperado; no se ha tocado", "Steam's shortcuts.vdf is not in the expected format; it was left untouched").into())
}

fn read_cstr(b: &[u8], i: &mut usize) -> Result<String> {
    let end = b[*i..].iter().position(|&c| c == 0).ok_or_else(bad_vdf)? + *i;
    let s = String::from_utf8_lossy(&b[*i..end]).into_owned();
    *i = end + 1;
    Ok(s)
}

fn read_map(b: &[u8], i: &mut usize) -> Result<Vec<(String, Vdf)>> {
    let mut out = Vec::new();
    loop {
        let t = *b.get(*i).ok_or_else(bad_vdf)?;
        *i += 1;
        match t {
            0x08 => return Ok(out),
            0x00 => {
                let k = read_cstr(b, i)?;
                out.push((k, Vdf::Map(read_map(b, i)?)));
            }
            0x01 => {
                let k = read_cstr(b, i)?;
                out.push((k, Vdf::Str(read_cstr(b, i)?)));
            }
            0x02 => {
                let k = read_cstr(b, i)?;
                let v = b.get(*i..*i + 4).ok_or_else(bad_vdf)?;
                *i += 4;
                out.push((k, Vdf::Int(u32::from_le_bytes([v[0], v[1], v[2], v[3]]))));
            }
            _ => return Err(bad_vdf()),
        }
    }
}

/// Reads a binary VDF file's content: its top-level map (for shortcuts.vdf, one key
/// "shortcuts").
pub fn parse_vdf(b: &[u8]) -> Result<Vec<(String, Vdf)>> {
    let mut i = 0;
    let mut out = Vec::new();
    while i < b.len() {
        if b[i] == 0x08 {
            break; // closing byte of the root
        }
        let t = b[i];
        i += 1;
        if t != 0x00 {
            return Err(bad_vdf());
        }
        let k = read_cstr(b, &mut i)?;
        out.push((k, Vdf::Map(read_map(b, &mut i)?)));
    }
    Ok(out)
}

fn write_map(m: &[(String, Vdf)], out: &mut Vec<u8>) {
    for (k, v) in m {
        match v {
            Vdf::Map(inner) => {
                out.push(0x00);
                out.extend(k.as_bytes());
                out.push(0);
                write_map(inner, out);
            }
            Vdf::Str(s) => {
                out.push(0x01);
                out.extend(k.as_bytes());
                out.push(0);
                out.extend(s.as_bytes());
                out.push(0);
            }
            Vdf::Int(n) => {
                out.push(0x02);
                out.extend(k.as_bytes());
                out.push(0);
                out.extend(n.to_le_bytes());
            }
        }
    }
    out.push(0x08);
}

pub fn write_vdf(root: &[(String, Vdf)]) -> Vec<u8> {
    let mut out = Vec::new();
    write_map(root, &mut out);
    out
}

// ---------- Shortcuts ----------

/// A non-Steam game to add.
#[derive(Debug, Clone)]
pub struct Shortcut {
    pub name: String,
    pub exe: PathBuf,
    pub start_dir: PathBuf,
    pub launch_options: String,
    pub icon: Option<PathBuf>,
}

fn quote(p: &Path) -> String {
    format!("\"{}\"", p.display())
}

/// Id Steam gives a non-Steam game: CRC-32 of the quoted executable and the name, with the
/// top bit set. Artwork files in `grid` are named after it.
pub fn shortcut_id(exe: &str, name: &str) -> u32 {
    crc32fast::hash(format!("{exe}{name}").as_bytes()) | 0x8000_0000
}

impl Shortcut {
    pub fn id(&self) -> u32 {
        shortcut_id(&quote(&self.exe), &self.name)
    }

    fn to_vdf(&self) -> Vdf {
        let s = |v: &str| Vdf::Str(v.to_owned());
        Vdf::Map(vec![
            ("appid".into(), Vdf::Int(self.id())),
            ("AppName".into(), s(&self.name)),
            ("Exe".into(), s(&quote(&self.exe))),
            ("StartDir".into(), s(&quote(&self.start_dir))),
            ("icon".into(), s(&self.icon.as_ref().map(|p| p.display().to_string()).unwrap_or_default())),
            ("ShortcutPath".into(), s("")),
            ("LaunchOptions".into(), s(&self.launch_options)),
            ("IsHidden".into(), Vdf::Int(0)),
            ("AllowDesktopConfig".into(), Vdf::Int(1)),
            ("AllowOverlay".into(), Vdf::Int(1)),
            ("OpenVR".into(), Vdf::Int(0)),
            ("Devkit".into(), Vdf::Int(0)),
            ("DevkitGameID".into(), s("")),
            ("DevkitOverrideAppID".into(), Vdf::Int(0)),
            ("LastPlayTime".into(), Vdf::Int(0)),
            ("FlatpakAppID".into(), s("")),
            ("tags".into(), Vdf::Map(vec![("0".into(), s("NATIVE HUB"))])),
        ])
    }
}

/// Adds `sc` to a shortcuts.vdf content (`None`: the file does not exist yet), replacing the
/// shortcut with the same id, or the same launch options for the same program (the same game
/// added before under another name). The other shortcuts are kept as they are.
pub fn upsert_shortcut(existing: Option<&[u8]>, sc: &Shortcut) -> Result<Vec<u8>> {
    let mut root = match existing {
        Some(b) if !b.is_empty() => parse_vdf(b)?,
        _ => vec![],
    };
    if !root.iter().any(|(k, _)| k.eq_ignore_ascii_case("shortcuts")) {
        root.push(("shortcuts".into(), Vdf::Map(vec![])));
    }
    let id = sc.id();
    let exe = quote(&sc.exe);
    let Some((_, Vdf::Map(list))) = root.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case("shortcuts")) else {
        return Err(bad_vdf());
    };
    let same = |v: &Vdf| {
        v.int("appid") == Some(id) || (v.str("Exe") == Some(exe.as_str()) && v.str("LaunchOptions") == Some(sc.launch_options.as_str()))
    };
    match list.iter_mut().find(|(_, v)| same(v)) {
        Some((_, v)) => {
            // Keep what Steam tracks (last played time, user's own tags) and replace the rest.
            let last = v.int("LastPlayTime");
            *v = sc.to_vdf();
            if let (Some(t), Vdf::Map(m)) = (last, v) {
                if let Some(e) = m.iter_mut().find(|(k, _)| k == "LastPlayTime") {
                    e.1 = Vdf::Int(t);
                }
            }
        }
        None => {
            let next = list.iter().filter_map(|(k, _)| k.parse::<u32>().ok()).max().map(|n| n + 1).unwrap_or(0);
            list.push((next.to_string(), sc.to_vdf()));
        }
    }
    Ok(write_vdf(&root))
}

// ---------- Steam folders ----------

/// Steam user folders (`userdata/<id>`) to write to: the user who last signed in, according
/// to `config/loginusers.vdf`; if that cannot be read, every user folder.
pub fn user_dirs(steam_root: &Path) -> Vec<PathBuf> {
    let userdata = steam_root.join("userdata");
    let all: Vec<PathBuf> = fs::read_dir(&userdata)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir() && p.file_name().is_some_and(|n| n.to_string_lossy().chars().all(|c| c.is_ascii_digit()) && n != "0"))
                .collect()
        })
        .unwrap_or_default();
    if let Ok(text) = fs::read_to_string(steam_root.join("config/loginusers.vdf")) {
        // "7656119…" { … "MostRecent" "1" … }
        let re = Regex::new(r#"(?s)"(\d{17})"\s*\{([^}]*)\}"#).expect("regex");
        for c in re.captures_iter(&text) {
            if Regex::new(r#"(?i)"MostRecent"\s*"1""#).expect("regex").is_match(&c[2]) {
                if let Ok(id64) = c[1].parse::<u64>() {
                    let account = id64.wrapping_sub(76_561_197_960_265_728);
                    let dir = userdata.join(account.to_string());
                    if dir.is_dir() {
                        return vec![dir];
                    }
                }
            }
        }
    }
    all
}

/// Whether Steam is running (a process named `steam`). Linux only.
pub fn steam_running() -> bool {
    let Ok(rd) = fs::read_dir("/proc") else { return false };
    rd.flatten().any(|e| fs::read_to_string(e.path().join("comm")).is_ok_and(|c| c.trim() == "steam"))
}

// ---------- Artwork ----------

/// Background of the generated artwork (the app's dark colour, #111214).
const BG: Rgba<u8> = Rgba([0x11, 0x12, 0x14, 0xff]);

/// The image scaled to cover `w`×`h`, cropped in the middle.
fn fill(img: &DynamicImage, w: u32, h: u32) -> DynamicImage {
    img.resize_to_fill(w, h, FilterType::Lanczos3)
}

/// Blurred and darkened background made from the image.
fn backdrop(img: &DynamicImage, w: u32, h: u32) -> RgbaImage {
    // Blur at a small size (fast), then scale up.
    let small = fill(img, (w / 8).max(1), (h / 8).max(1)).blur(4.0);
    let mut out = small.resize_exact(w, h, FilterType::Triangle).to_rgba8();
    for p in out.pixels_mut() {
        for c in 0..3 {
            p.0[c] = ((p.0[c] as u32 * 45 + BG.0[c] as u32 * 55) / 100) as u8;
        }
    }
    out
}

fn overlay_centered(base: &mut RgbaImage, top: &DynamicImage, x: i64) {
    let y = (base.height() as i64 - top.height() as i64) / 2;
    image::imageops::overlay(base, &top.to_rgba8(), x, y);
}

/// The five pieces of artwork Steam shows for a game.
pub struct Artwork {
    pub portrait: DynamicImage,
    pub wide: DynamicImage,
    pub hero: DynamicImage,
    pub logo: Option<DynamicImage>,
    pub icon: DynamicImage,
}

/// Artwork for a game from its cover (portrait, as in the catalog).
pub fn artwork_from_cover(cover: &[u8]) -> Result<Artwork> {
    let img = image::load_from_memory(cover).map_err(|e| Error::Invalid(crate::t!("portada no válida: {e}", "invalid cover: {e}")))?;
    let portrait = fill(&img, 600, 900);
    let mut wide = backdrop(&img, 920, 430);
    let front = img.resize(920, 390, FilterType::Lanczos3);
    overlay_centered(&mut wide, &front, (920 - front.width() as i64) - 40);
    let hero = DynamicImage::ImageRgba8(backdrop(&img, 1920, 620));
    let (w, h) = img.dimensions();
    let side = w.min(h);
    let icon = img.crop_imm((w - side) / 2, (h - side) / 4, side, side).resize_exact(256, 256, FilterType::Lanczos3);
    Ok(Artwork { portrait, wide: DynamicImage::ImageRgba8(wide), hero, logo: None, icon })
}

/// Artwork for NATIVE HUB itself, from its square icon (PNG) on the app's dark colour.
pub fn artwork_from_icon(icon_png: &[u8]) -> Result<Artwork> {
    let icon = image::load_from_memory(icon_png).map_err(|e| Error::Invalid(e.to_string()))?;
    let canvas = |w: u32, h: u32, size: u32| {
        let mut base = RgbaImage::from_pixel(w, h, BG);
        let i = icon.resize(size, size, FilterType::Lanczos3);
        overlay_centered(&mut base, &i, (w as i64 - i.width() as i64) / 2);
        DynamicImage::ImageRgba8(base)
    };
    Ok(Artwork {
        portrait: canvas(600, 900, 300),
        wide: canvas(920, 430, 240),
        hero: DynamicImage::ImageRgba8(RgbaImage::from_pixel(1920, 620, BG)),
        logo: Some(icon.resize(400, 400, FilterType::Lanczos3)),
        icon: icon.resize(256, 256, FilterType::Lanczos3),
    })
}

/// Writes the artwork into `grid` for shortcut `id`. Returns the icon's path (for the
/// shortcut's own icon).
pub fn write_artwork(grid: &Path, id: u32, art: &Artwork) -> Result<PathBuf> {
    fs::create_dir_all(grid).map_err(|e| Error::Invalid(e.to_string()))?;
    let save = |img: &DynamicImage, name: String, fmt: ImageFormat| -> Result<PathBuf> {
        let p = grid.join(name);
        let img = if fmt == ImageFormat::Jpeg { DynamicImage::ImageRgb8(img.to_rgb8()) } else { img.clone() };
        img.save_with_format(&p, fmt).map_err(|e| Error::Invalid(crate::t!("no se pudo guardar {}: {e}", "could not save {}: {e}", p.display())))?;
        Ok(p)
    };
    // Earlier artwork with the other extension would hide the new one.
    for suffix in ["p", "", "_hero", "_logo", "_icon"] {
        for ext in ["png", "jpg"] {
            let _ = fs::remove_file(grid.join(format!("{id}{suffix}.{ext}")));
        }
    }
    save(&art.portrait, format!("{id}p.jpg"), ImageFormat::Jpeg)?;
    save(&art.wide, format!("{id}.jpg"), ImageFormat::Jpeg)?;
    save(&art.hero, format!("{id}_hero.jpg"), ImageFormat::Jpeg)?;
    if let Some(l) = &art.logo {
        save(l, format!("{id}_logo.png"), ImageFormat::Png)?;
    }
    save(&art.icon, format!("{id}_icon.png"), ImageFormat::Png)
}

/// Adds `sc` with its artwork for every Steam user in `users`. Steam must be closed.
/// Returns the shortcut id.
pub fn add(users: &[PathBuf], sc: &Shortcut, art: &Artwork) -> Result<u32> {
    if users.is_empty() {
        return Err(Error::Invalid(crate::i18n::tr("no se ha encontrado ningún usuario de Steam en este equipo: abre Steam e inicia sesión una vez", "no Steam user was found on this computer: open Steam and sign in once").into()));
    }
    let id = sc.id();
    for u in users {
        let config = u.join("config");
        let icon = write_artwork(&config.join("grid"), id, art)?;
        let sc = Shortcut { icon: Some(icon), ..sc.clone() };
        let file = config.join("shortcuts.vdf");
        let existing = fs::read(&file).ok();
        let new = upsert_shortcut(existing.as_deref(), &sc)?;
        if let Some(old) = &existing {
            // One backup of the previous file, just in case.
            let _ = fs::write(config.join("shortcuts.vdf.native-hub.bak"), old);
        }
        let tmp = config.join("shortcuts.vdf.native-hub.tmp");
        fs::write(&tmp, &new).and_then(|_| fs::rename(&tmp, &file)).map_err(|e| Error::Invalid(crate::t!("no se pudo escribir shortcuts.vdf: {e}", "could not write shortcuts.vdf: {e}")))?;
    }
    Ok(id)
}
