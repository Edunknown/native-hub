//! «Send to Steam Deck»: a PC sends an installed game to a Steam Deck on the same network.
//!
//! No SSH and no commands on the Deck: NATIVE HUB runs on both. The Deck receives (TCP port
//! 47631) and answers discovery broadcasts (UDP port 47632).
//!
//! **Pairing.** The Deck shows a 6-digit code; it is typed on the PC. Both run SPAKE2 with it,
//! a password-authenticated key exchange: someone listening on the network cannot try codes
//! offline, and a wrong code just fails. Over that channel the Deck hands the PC a random
//! 32-byte key that both keep. From then on the Deck only accepts games from linked PCs.
//!
//! **Sending.** Each connection derives its own keys from that key and two random nonces
//! (HKDF-SHA256) and everything travels in ChaCha20-Poly1305 frames. A PC without the key
//! cannot produce a single valid frame. The game folder goes as a manifest (names, sizes,
//! permissions) followed by the file contents, each file checked with SHA-256 at the end.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, UdpSocket};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Nonce};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{Error, Result};

pub const PORT: u16 = 47631;
pub const DISCOVERY_PORT: u16 = 47632;
const DISCOVER_MSG: &[u8] = b"NATIVE-HUB-DISCOVER v1";
const MAX_FRAME: usize = 1 << 20;
const CHUNK: usize = 256 * 1024;

fn err(msg: impl Into<String>) -> Error {
    Error::Invalid(msg.into())
}

pub fn random<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).expect("system random generator");
    b
}

/// Random 6-digit pairing code.
pub fn pairing_code() -> String {
    let n = u32::from_le_bytes(random::<4>()) % 1_000_000;
    format!("{n:06}")
}

pub fn random_id() -> String {
    random::<12>().iter().map(|b| format!("{b:02x}")).collect()
}

// ---------- Frames ----------

fn write_raw(s: &mut impl Write, data: &[u8]) -> Result<()> {
    s.write_all(&(data.len() as u32).to_le_bytes()).and_then(|_| s.write_all(data)).map_err(|e| err(crate::t!("conexión cortada: {e}", "connection lost: {e}")))
}

fn read_raw(s: &mut impl Read) -> Result<Vec<u8>> {
    let mut len = [0u8; 4];
    s.read_exact(&mut len).map_err(|e| err(crate::t!("conexión cortada: {e}", "connection lost: {e}")))?;
    let len = u32::from_le_bytes(len) as usize;
    if len > MAX_FRAME + 64 {
        return Err(err("frame too large"));
    }
    let mut b = vec![0u8; len];
    s.read_exact(&mut b).map_err(|e| err(crate::t!("conexión cortada: {e}", "connection lost: {e}")))?;
    Ok(b)
}

fn write_json(s: &mut impl Write, v: &Value) -> Result<()> {
    write_raw(s, v.to_string().as_bytes())
}

fn read_json(s: &mut impl Read) -> Result<Value> {
    serde_json::from_slice(&read_raw(s)?).map_err(|_| err("bad message"))
}

fn hkdf(ikm: &[u8], salt: &[u8], info: &str) -> [u8; 32] {
    let hk = hkdf::Hkdf::<Sha256>::new(Some(salt), ikm);
    let mut out = [0u8; 32];
    hk.expand(info.as_bytes(), &mut out).expect("hkdf length");
    out
}

/// Encrypted, authenticated channel over a TCP stream: one key per direction, a counter
/// as nonce (never reused, frames can't be replayed or reordered).
pub struct Channel {
    stream: TcpStream,
    send: ChaCha20Poly1305,
    recv: ChaCha20Poly1305,
    n_send: u64,
    n_recv: u64,
}

fn nonce(n: u64) -> Nonce {
    let mut b = [0u8; 12];
    b[4..].copy_from_slice(&n.to_le_bytes());
    Nonce::from(b)
}

impl Channel {
    fn new(stream: TcpStream, secret: &[u8], salt: &[u8], client: bool) -> Channel {
        let c2s = hkdf(secret, salt, "native-hub link c2s");
        let s2c = hkdf(secret, salt, "native-hub link s2c");
        let (tx, rx) = if client { (c2s, s2c) } else { (s2c, c2s) };
        Channel {
            stream,
            send: ChaCha20Poly1305::new_from_slice(&tx).expect("key"),
            recv: ChaCha20Poly1305::new_from_slice(&rx).expect("key"),
            n_send: 0,
            n_recv: 0,
        }
    }

    pub fn send(&mut self, data: &[u8]) -> Result<()> {
        let ct = self.send.encrypt(&nonce(self.n_send), data).map_err(|_| err("encrypt"))?;
        self.n_send += 1;
        write_raw(&mut self.stream, &ct)
    }

    pub fn recv(&mut self) -> Result<Vec<u8>> {
        let ct = read_raw(&mut self.stream)?;
        let pt = self.recv.decrypt(&nonce(self.n_recv), ct.as_slice()).map_err(|_| {
            err(crate::i18n::tr("la otra parte no tiene la clave correcta (¿vinculación caducada o código erróneo?)", "the other side does not have the right key (expired link or wrong code?)"))
        })?;
        self.n_recv += 1;
        Ok(pt)
    }

    pub fn send_json(&mut self, v: &Value) -> Result<()> {
        self.send(v.to_string().as_bytes())
    }

    pub fn recv_json(&mut self) -> Result<Value> {
        serde_json::from_slice(&self.recv()?).map_err(|_| err("bad message"))
    }
}

// ---------- Devices ----------

/// This device, as the other side sees it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: String,
    pub name: String,
}

/// A linked device and the key shared with it (base64).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Linked {
    pub id: String,
    pub name: String,
    pub key: String,
    /// Last address it was reached at (PC side).
    #[serde(default)]
    pub host: Option<String>,
    #[serde(default)]
    pub linked_at: Option<String>,
}

impl Linked {
    fn key_bytes(&self) -> Result<Vec<u8>> {
        B64.decode(&self.key).map_err(|_| err("bad stored key"))
    }
}

// ---------- Discovery ----------

/// Answers discovery broadcasts while `run` returns true. Blocking: run it in a thread.
pub fn discovery_responder(me: &Device, run: impl Fn() -> bool) -> Result<()> {
    let sock = UdpSocket::bind(("0.0.0.0", DISCOVERY_PORT)).map_err(|e| err(crate::t!("no se puede escuchar en el puerto {DISCOVERY_PORT}: {e}", "cannot listen on port {DISCOVERY_PORT}: {e}")))?;
    sock.set_read_timeout(Some(Duration::from_millis(500))).ok();
    let reply = json!({"app": "native-hub", "v": 1, "id": me.id, "name": me.name, "port": PORT}).to_string();
    let mut buf = [0u8; 256];
    while run() {
        if let Ok((n, from)) = sock.recv_from(&mut buf)
            && &buf[..n] == DISCOVER_MSG
        {
            let _ = sock.send_to(reply.as_bytes(), from);
        }
    }
    Ok(())
}

/// A Steam Deck (or any NATIVE HUB receiving games) found on the network.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub id: String,
    pub name: String,
    pub host: String,
    pub port: u16,
}

/// Looks for receivers on the local network for `wait`.
pub fn discover(wait: Duration) -> Result<Vec<Found>> {
    let sock = UdpSocket::bind(("0.0.0.0", 0)).map_err(|e| err(e.to_string()))?;
    sock.set_broadcast(true).ok();
    sock.set_read_timeout(Some(Duration::from_millis(200))).ok();
    let _ = sock.send_to(DISCOVER_MSG, ("255.255.255.255", DISCOVERY_PORT));
    let _ = sock.send_to(DISCOVER_MSG, ("127.0.0.1", DISCOVERY_PORT));
    let end = std::time::Instant::now() + wait;
    let mut out: Vec<Found> = Vec::new();
    let mut buf = [0u8; 512];
    while std::time::Instant::now() < end {
        if let Ok((n, from)) = sock.recv_from(&mut buf)
            && let Ok(v) = serde_json::from_slice::<Value>(&buf[..n])
            && v["app"] == "native-hub"
        {
            let f = Found {
                id: v["id"].as_str().unwrap_or_default().into(),
                name: v["name"].as_str().unwrap_or_default().into(),
                host: from.ip().to_string(),
                port: v["port"].as_u64().unwrap_or(PORT as u64) as u16,
            };
            if !f.id.is_empty() && !out.iter().any(|o| o.id == f.id) {
                out.push(f);
            }
        }
    }
    Ok(out)
}

pub fn connect(host: &str, port: u16) -> Result<TcpStream> {
    let addr: SocketAddr = format!("{host}:{port}")
        .parse()
        .or_else(|_| std::net::ToSocketAddrs::to_socket_addrs(&(host, port)).ok().and_then(|mut a| a.next()).ok_or(()))
        .map_err(|_| err(crate::t!("dirección no válida: {host}", "invalid address: {host}")))?;
    let s = TcpStream::connect_timeout(&addr, Duration::from_secs(5))
        .map_err(|e| err(crate::t!("no se puede conectar con {host}: {e}. ¿Está NATIVE HUB abierto en la Steam Deck con «Recibir juegos» activado?", "cannot connect to {host}: {e}. Is NATIVE HUB open on the Steam Deck with \"Receive games\" on?")))?;
    s.set_read_timeout(Some(Duration::from_secs(120))).ok();
    Ok(s)
}

// ---------- Pairing ----------

fn spake_ids() -> (spake2::Identity, spake2::Identity) {
    (spake2::Identity::new(b"native-hub sender"), spake2::Identity::new(b"native-hub receiver"))
}

/// PC side: links with the receiver at `stream` using the code shown on it. Returns the
/// receiver to remember.
pub fn pair_client(mut stream: TcpStream, code: &str, me: &Device, host: &str) -> Result<Linked> {
    let (a, b) = spake_ids();
    let (state, msg) = spake2::Spake2::<spake2::Ed25519Group>::start_a(&spake2::Password::new(code.trim().as_bytes()), &a, &b);
    write_json(&mut stream, &json!({"v": 1, "kind": "pair", "spake": B64.encode(&msg)}))?;
    let reply = read_json(&mut stream)?;
    if let Some(e) = reply["error"].as_str() {
        return Err(err(e.to_owned()));
    }
    let theirs = B64.decode(reply["spake"].as_str().unwrap_or_default()).map_err(|_| err("bad message"))?;
    let secret = state.finish(&theirs).map_err(|_| err("pairing failed"))?;
    let mut ch = Channel::new(stream, &secret, b"pair", true);
    ch.send_json(&json!({"id": me.id, "name": me.name}))?;
    let v = ch.recv_json().map_err(|_| err(crate::i18n::tr("el código no es correcto o ha caducado", "the code is wrong or has expired")))?;
    Ok(Linked {
        id: v["id"].as_str().unwrap_or_default().into(),
        name: v["name"].as_str().unwrap_or_default().into(),
        key: v["key"].as_str().unwrap_or_default().into(),
        host: Some(host.into()),
        linked_at: Some(crate::time::now_iso()),
    })
}

/// What a receiver needs to answer a connection.
pub trait Receiver {
    fn me(&self) -> Device;
    /// Current pairing code, if pairing is open.
    fn pairing_code(&self) -> Option<String>;
    fn linked(&self, id: &str) -> Option<Linked>;
    /// A new PC was linked.
    fn link(&self, l: Linked);
    /// Someone tried a wrong code. After a few the receiver should stop pairing.
    fn pair_failed(&self) {}
    /// Where to put an incoming game (a new, empty folder), or an error to refuse it.
    fn accept(&self, from: &Linked, manifest: &Manifest) -> Result<PathBuf>;
    fn progress(&self, done: u64, total: u64);
    /// The game is complete in `dir`. Returns what to tell the PC (e.g. whether it was added
    /// to Steam).
    fn received(&self, from: &Linked, manifest: &Manifest, dir: &Path) -> Result<Value>;

    /// Save state of every installed game with a known save folder.
    fn saves_list(&self) -> Result<Vec<SaveState>> {
        Ok(vec![])
    }
    /// Save folder of a game and whether the game is open now.
    fn saves_dir(&self, _project: &str) -> Result<(PathBuf, bool)> {
        Err(err("saves not supported"))
    }
    /// Temporary folder for incoming saves (on the same disk as the saves, ideally).
    fn saves_incoming(&self, _project: &str) -> Result<PathBuf> {
        Err(err("saves not supported"))
    }
    /// Puts the complete incoming saves in place (keeping a backup). Returns the new fingerprint.
    fn saves_store(&self, _project: &str, _incoming: &Path) -> Result<String> {
        Err(err("saves not supported"))
    }
}

/// Receiver side: handles one connection (pairing or a game).
pub fn serve(mut stream: TcpStream, r: &dyn Receiver) -> Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(120))).ok();
    let hello = read_json(&mut stream)?;
    match hello["kind"].as_str() {
        Some("pair") => {
            let Some(code) = r.pairing_code() else {
                write_json(&mut stream, &json!({"error": crate::i18n::tr("la Steam Deck no está esperando un código: pulsa «Vincular un PC» en ella", "the Steam Deck is not waiting for a code: press \"Link a PC\" on it")}))?;
                return Ok(());
            };
            let (a, b) = spake_ids();
            let (state, msg) = spake2::Spake2::<spake2::Ed25519Group>::start_b(&spake2::Password::new(code.as_bytes()), &a, &b);
            let theirs = B64.decode(hello["spake"].as_str().unwrap_or_default()).map_err(|_| err("bad message"))?;
            write_json(&mut stream, &json!({"spake": B64.encode(&msg)}))?;
            let secret = state.finish(&theirs).map_err(|_| err("pairing failed"))?;
            let mut ch = Channel::new(stream, &secret, b"pair", false);
            // A wrong code makes this fail: nothing is linked.
            let pc = match ch.recv_json() {
                Ok(v) => v,
                Err(e) => {
                    r.pair_failed();
                    return Err(e);
                }
            };
            let me = r.me();
            let key = B64.encode(random::<32>());
            ch.send_json(&json!({"id": me.id, "name": me.name, "key": key}))?;
            r.link(Linked {
                id: pc["id"].as_str().unwrap_or_default().into(),
                name: pc["name"].as_str().unwrap_or_default().into(),
                key,
                host: None,
                linked_at: Some(crate::time::now_iso()),
            });
            Ok(())
        }
        Some(kind @ ("send" | "saves")) => {
            let pc_id = hello["id"].as_str().unwrap_or_default();
            let Some(pc) = r.linked(pc_id) else {
                write_json(&mut stream, &json!({"error": crate::i18n::tr("este PC no está vinculado con la Steam Deck: vincúlalo otra vez", "this PC is not linked with the Steam Deck: link it again")}))?;
                return Ok(());
            };
            let nonce_s = random::<16>();
            write_json(&mut stream, &json!({"nonce": B64.encode(nonce_s)}))?;
            let nonce_c = B64.decode(hello["nonce"].as_str().unwrap_or_default()).map_err(|_| err("bad message"))?;
            let salt = [nonce_c.as_slice(), &nonce_s].concat();
            let mut ch = Channel::new(stream, &pc.key_bytes()?, &salt, false);
            if kind == "send" { receive_game(&mut ch, &pc, r) } else { serve_saves(&mut ch, r) }
        }
        _ => Err(err("unknown request")),
    }
}

// ---------- Game transfer ----------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    /// Relative path with "/" separators.
    pub path: String,
    pub size: u64,
    /// Unix permission bits (executables keep them); 0 if unknown.
    #[serde(default)]
    pub mode: u32,
}

/// What is being sent: the game and its files.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    /// Catalog project slug.
    pub project: String,
    pub title: String,
    pub release_tag: Option<String>,
    /// "windows" (opened with Proton on the Deck) or "linux".
    pub asset_os: String,
    /// Executable, relative to the game folder ("/" separators).
    pub executable: String,
    pub files: Vec<FileEntry>,
}

impl Manifest {
    pub fn total(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
}

/// Safe relative path from a manifest, or None (absolute, "..", empty).
fn rel_path(p: &str) -> Option<PathBuf> {
    if p.is_empty() || p.contains('\\') || p.contains(':') {
        return None;
    }
    let pb = PathBuf::from(p);
    pb.components().all(|c| matches!(c, Component::Normal(_))).then_some(pb)
}

/// Files of a game folder for the manifest (symbolic links and anything outside it skipped).
pub fn list_files(dir: &Path) -> Result<Vec<FileEntry>> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).map_err(|e| err(crate::t!("no se puede leer {}: {e}", "cannot read {}: {e}", d.display())))?.flatten() {
            let p = e.path();
            let Ok(t) = e.file_type() else { continue };
            if t.is_dir() {
                stack.push(p);
            } else if t.is_file() {
                let meta = e.metadata().map_err(|e| err(e.to_string()))?;
                #[cfg(unix)]
                let mode = std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o777;
                #[cfg(not(unix))]
                let mode = 0;
                let rel = p.strip_prefix(dir).map_err(|_| err("path"))?;
                let rel: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().to_string()).collect();
                out.push(FileEntry { path: rel.join("/"), size: meta.len(), mode });
            }
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

/// PC side: sends the game in `dir` to the linked receiver. `progress(done, total)`.
/// Returns the receiver's final answer.
pub fn send_game(stream: TcpStream, me: &Device, to: &Linked, dir: &Path, manifest: &Manifest, progress: &dyn Fn(u64, u64)) -> Result<Value> {
    let mut ch = open(stream, me, to, "send")?;
    ch.send_json(&serde_json::to_value(manifest)?)?;
    let answer = ch.recv_json()?;
    if answer["accept"] != true {
        return Err(err(answer["reason"].as_str().unwrap_or("refused").to_owned()));
    }
    send_files(&mut ch, dir, &manifest.files, progress)?;
    let fin = ch.recv_json()?;
    if let Some(e) = fin["error"].as_str() {
        return Err(err(e.to_owned()));
    }
    Ok(fin)
}

fn receive_game(ch: &mut Channel, pc: &Linked, r: &dyn Receiver) -> Result<()> {
    let manifest: Manifest = serde_json::from_slice(&ch.recv()?).map_err(|_| err("bad manifest"))?;
    if rel_path(&manifest.executable).is_none() || manifest.files.iter().any(|f| rel_path(&f.path).is_none()) || manifest.files.len() > 200_000 {
        ch.send_json(&json!({"accept": false, "reason": "invalid paths"}))?;
        return Err(err("invalid manifest"));
    }
    let dir = match r.accept(pc, &manifest) {
        Ok(d) => d,
        Err(e) => {
            ch.send_json(&json!({"accept": false, "reason": e.to_string()}))?;
            return Err(e);
        }
    };
    ch.send_json(&json!({"accept": true}))?;
    let result = recv_files(ch, &dir, &manifest.files, &|d, t| r.progress(d, t));
    match result.and_then(|_| r.received(pc, &manifest, &dir)) {
        Ok(v) => ch.send_json(&json!({"ok": true, "result": v})),
        Err(e) => {
            let _ = ch.send_json(&json!({"error": e.to_string()}));
            Err(e)
        }
    }
}

/// Opens an authenticated, encrypted session with a linked receiver.
fn open(mut stream: TcpStream, me: &Device, to: &Linked, kind: &str) -> Result<Channel> {
    let nonce_c = random::<16>();
    write_json(&mut stream, &json!({"v": 1, "kind": kind, "id": me.id, "nonce": B64.encode(nonce_c)}))?;
    let reply = read_json(&mut stream)?;
    if let Some(e) = reply["error"].as_str() {
        return Err(err(e.to_owned()));
    }
    let nonce_s = B64.decode(reply["nonce"].as_str().unwrap_or_default()).map_err(|_| err("bad message"))?;
    let salt = [nonce_c.as_slice(), nonce_s.as_slice()].concat();
    Ok(Channel::new(stream, &to.key_bytes()?, &salt, true))
}

// ---------- Save games ----------

/// One game's saves on the receiver.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SaveState {
    pub project: String,
    /// Fingerprint (`saves::snapshot`), None when there are no saves.
    pub hash: Option<String>,
    /// The game is open: its saves are not touched.
    pub running: bool,
    #[serde(default)]
    pub modified: i64,
    /// Why there is no state (no known save folder...), for the interface.
    #[serde(default)]
    pub error: Option<String>,
}

/// PC side of a save sync session with the Deck (the PC drives it).
pub struct SavesSession {
    ch: Channel,
}

impl SavesSession {
    pub fn open(stream: TcpStream, me: &Device, to: &Linked) -> Result<SavesSession> {
        Ok(SavesSession { ch: open(stream, me, to, "saves")? })
    }

    fn ask(&mut self, v: Value) -> Result<Value> {
        self.ch.send_json(&v)?;
        let a = self.ch.recv_json()?;
        match a["error"].as_str() {
            Some(e) => Err(err(e.to_owned())),
            None => Ok(a),
        }
    }

    /// Save state of every game installed on the receiver.
    pub fn list(&mut self) -> Result<Vec<SaveState>> {
        let a = self.ask(json!({"op": "list"}))?;
        serde_json::from_value(a["games"].clone()).map_err(|_| err("bad message"))
    }

    /// Brings the receiver's saves of `project` into `into` (a new folder). Returns their
    /// fingerprint.
    pub fn get(&mut self, project: &str, into: &Path) -> Result<String> {
        let a = self.ask(json!({"op": "get", "project": project}))?;
        let files: Vec<FileEntry> = serde_json::from_value(a["files"].clone()).map_err(|_| err("bad message"))?;
        recv_files(&mut self.ch, into, &files, &|_, _| {})?;
        Ok(a["hash"].as_str().unwrap_or_default().to_owned())
    }

    /// Replaces the receiver's saves of `project` with `dir`, only if they still are `expect`
    /// (they did not change in between). The receiver keeps a backup of what it had.
    pub fn put(&mut self, project: &str, expect: Option<&str>, dir: &Path, files: &[FileEntry]) -> Result<String> {
        self.ask(json!({"op": "put", "project": project, "expect": expect, "files": files}))?;
        send_files(&mut self.ch, dir, files, &|_, _| {})?;
        let a = self.ch.recv_json()?;
        match a["error"].as_str() {
            Some(e) => Err(err(e.to_owned())),
            None => Ok(a["hash"].as_str().unwrap_or_default().to_owned()),
        }
    }

    pub fn close(mut self) {
        let _ = self.ch.send_json(&json!({"op": "bye"}));
    }
}

fn serve_saves(ch: &mut Channel, r: &dyn Receiver) -> Result<()> {
    loop {
        let req = ch.recv_json()?;
        let project = req["project"].as_str().unwrap_or_default().to_owned();
        match req["op"].as_str() {
            Some("list") => match r.saves_list() {
                Ok(games) => ch.send_json(&json!({"games": games}))?,
                Err(e) => ch.send_json(&json!({"error": e.to_string()}))?,
            },
            Some("get") => match r.saves_dir(&project).and_then(|(dir, _)| Ok((crate::saves::snapshot(&dir)?, dir))) {
                Ok((snap, dir)) => {
                    let (hash, files) = snap.map(|s| (Some(s.hash), s.files)).unwrap_or((None, vec![]));
                    ch.send_json(&json!({"hash": hash, "files": files}))?;
                    send_files(ch, &dir, &files, &|_, _| {})?;
                }
                Err(e) => ch.send_json(&json!({"error": e.to_string()}))?,
            },
            Some("put") => {
                let files: Vec<FileEntry> = serde_json::from_value(req["files"].clone()).map_err(|_| err("bad message"))?;
                let expect = req["expect"].as_str();
                let check = r.saves_dir(&project).and_then(|(dir, running)| {
                    if running {
                        return Err(err(crate::i18n::tr("el juego está abierto en la Steam Deck", "the game is open on the Steam Deck")));
                    }
                    let now = crate::saves::snapshot(&dir)?.map(|s| s.hash);
                    if now.as_deref() != expect {
                        return Err(err(crate::i18n::tr("las partidas de la Steam Deck han cambiado mientras tanto", "the saves on the Steam Deck changed in the meantime")));
                    }
                    if files.iter().any(|f| rel_path(&f.path).is_none()) || files.iter().map(|f| f.size).sum::<u64>() > crate::saves::MAX_SAVES_BYTES {
                        return Err(err("invalid saves"));
                    }
                    Ok(dir)
                });
                match check {
                    Err(e) => ch.send_json(&json!({"error": e.to_string()}))?,
                    Ok(_) => {
                        ch.send_json(&json!({"ok": true}))?;
                        let tmp = r.saves_incoming(&project)?;
                        let _ = fs::remove_dir_all(&tmp);
                        let res = recv_files(ch, &tmp, &files, &|_, _| {}).and_then(|_| r.saves_store(&project, &tmp));
                        match res {
                            Ok(hash) => ch.send_json(&json!({"ok": true, "hash": hash}))?,
                            Err(e) => {
                                let _ = fs::remove_dir_all(&tmp);
                                ch.send_json(&json!({"error": e.to_string()}))?
                            }
                        }
                    }
                }
            }
            _ => return Ok(()),
        }
    }
}

/// Sends the contents of `files` (relative to `dir`), each followed by its SHA-256.
pub fn send_files(ch: &mut Channel, dir: &Path, files: &[FileEntry], progress: &dyn Fn(u64, u64)) -> Result<()> {
    let total: u64 = files.iter().map(|f| f.size).sum();
    let mut done = 0u64;
    let mut buf = vec![0u8; CHUNK];
    for f in files {
        let path = dir.join(rel_path(&f.path).ok_or_else(|| err("path"))?);
        let mut file = File::open(&path).map_err(|e| err(crate::t!("no se puede leer {}: {e}", "cannot read {}: {e}", path.display())))?;
        let mut hash = Sha256::new();
        let mut left = f.size;
        while left > 0 {
            let n = file.read(&mut buf[..(left.min(CHUNK as u64) as usize)]).map_err(|e| err(e.to_string()))?;
            if n == 0 {
                return Err(err(crate::t!("{} ha cambiado mientras se enviaba", "{} changed while sending", f.path)));
            }
            hash.update(&buf[..n]);
            ch.send(&buf[..n])?;
            left -= n as u64;
            done += n as u64;
            progress(done, total);
        }
        let digest: Vec<u8> = hash.finalize().to_vec();
        ch.send(&digest)?;
    }
    Ok(())
}

/// Receives `files` into `dir` (which must be a fresh folder), checking each SHA-256.
pub fn recv_files(ch: &mut Channel, dir: &Path, files: &[FileEntry], progress: &dyn Fn(u64, u64)) -> Result<()> {
    if files.iter().any(|f| rel_path(&f.path).is_none()) {
        return Err(err("invalid paths"));
    }
    let total: u64 = files.iter().map(|f| f.size).sum();
    let mut done = 0u64;
    fs::create_dir_all(dir).map_err(|e| err(e.to_string()))?;
    for f in files {
        let out = dir.join(rel_path(&f.path).expect("checked"));
        if let Some(p) = out.parent() {
            fs::create_dir_all(p).map_err(|e| err(e.to_string()))?;
        }
        let mut w = File::create(&out).map_err(|e| err(crate::t!("no se puede escribir {}: {e}", "cannot write {}: {e}", out.display())))?;
        let mut hash = Sha256::new();
        let mut left = f.size;
        while left > 0 {
            let chunk = ch.recv()?;
            if chunk.len() as u64 > left {
                return Err(err("too much data"));
            }
            hash.update(&chunk);
            w.write_all(&chunk).map_err(|e| err(crate::t!("no se puede escribir (¿disco lleno?): {e}", "cannot write (disk full?): {e}")))?;
            left -= chunk.len() as u64;
            done += chunk.len() as u64;
            progress(done, total);
        }
        let expected = ch.recv()?;
        if hash.finalize().as_slice() != expected.as_slice() {
            return Err(err(crate::t!("{} ha llegado dañado", "{} arrived damaged", f.path)));
        }
        #[cfg(unix)]
        if f.mode != 0 {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&out, fs::Permissions::from_mode((f.mode & 0o777) | 0o600));
        }
    }
    Ok(())
}
