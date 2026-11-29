//! «Send to Steam Deck» protocol over loopback: pairing, a wrong code, sending a game, an
//! unlinked PC, and a tampered key.

use std::fs;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::thread;

use native_hub_core::link::{self, Device, Linked, Manifest, Receiver};
use serde_json::{Value, json};

struct Deck {
    code: Option<String>,
    root: PathBuf,
    linked: Mutex<Vec<Linked>>,
    got: Mutex<Option<(Manifest, PathBuf)>>,
}

impl Receiver for Deck {
    fn me(&self) -> Device {
        Device { id: "deck1".into(), name: "steamdeck".into() }
    }
    fn pairing_code(&self) -> Option<String> {
        self.code.clone()
    }
    fn linked(&self, id: &str) -> Option<Linked> {
        self.linked.lock().unwrap().iter().find(|l| l.id == id).cloned()
    }
    fn link(&self, l: Linked) {
        self.linked.lock().unwrap().push(l);
    }
    fn accept(&self, _from: &Linked, m: &Manifest) -> native_hub_core::Result<PathBuf> {
        let d = self.root.join(&m.project);
        fs::create_dir_all(&d).unwrap();
        Ok(d)
    }
    fn progress(&self, _d: u64, _t: u64) {}
    fn received(&self, _from: &Linked, m: &Manifest, dir: &Path) -> native_hub_core::Result<Value> {
        *self.got.lock().unwrap() = Some((m.clone(), dir.to_path_buf()));
        Ok(json!({"steam": "added"}))
    }
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("nh-link-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

/// Serves one connection with `deck` and returns the client side stream.
fn serve_once(deck: &'static Deck) -> (std::net::TcpStream, thread::JoinHandle<native_hub_core::Result<()>>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let h = thread::spawn(move || {
        let (s, _) = l.accept().unwrap();
        link::serve(s, deck)
    });
    (link::connect("127.0.0.1", port).unwrap(), h)
}

fn deck(name: &str, code: Option<&str>) -> &'static Deck {
    Box::leak(Box::new(Deck { code: code.map(Into::into), root: tmp(name), linked: Mutex::new(vec![]), got: Mutex::new(None) }))
}

fn pc() -> Device {
    Device { id: "pc1".into(), name: "PC de Eduardo".into() }
}

#[test]
fn pairing_code_is_six_digits() {
    for _ in 0..50 {
        let c = link::pairing_code();
        assert_eq!(c.len(), 6);
        assert!(c.chars().all(|c| c.is_ascii_digit()));
    }
}

#[test]
fn pair_then_send_a_game() {
    let d = deck("send", Some("123456"));
    let (s, h) = serve_once(d);
    let linked = link::pair_client(s, "123456", &pc(), "127.0.0.1").unwrap();
    h.join().unwrap().unwrap();
    assert_eq!(linked.id, "deck1");
    assert_eq!(linked.name, "steamdeck");
    let on_deck = d.linked("pc1").expect("the deck remembers the PC");
    assert_eq!(on_deck.key, linked.key);
    assert_eq!(on_deck.name, "PC de Eduardo");

    // A game folder with a nested file, an executable and an empty file.
    let src = tmp("src");
    fs::create_dir_all(src.join("assets/sub")).unwrap();
    fs::write(src.join("Game.exe"), vec![7u8; 600_000]).unwrap();
    fs::write(src.join("assets/sub/data.bin"), (0..300_000u32).map(|i| i as u8).collect::<Vec<_>>()).unwrap();
    fs::write(src.join("empty.txt"), b"").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(src.join("Game.exe"), fs::Permissions::from_mode(0o755)).unwrap();
    }
    let files = link::list_files(&src).unwrap();
    assert_eq!(files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["Game.exe", "assets/sub/data.bin", "empty.txt"]);
    let m = Manifest {
        project: "test-game".into(),
        title: "Test Game".into(),
        release_tag: Some("v1.0".into()),
        asset_os: "windows".into(),
        executable: "Game.exe".into(),
        files,
    };

    let (s, h) = serve_once(d);
    let progress = Mutex::new(0u64);
    let res = link::send_game(s, &pc(), &linked, &src, &m, &|done, _| *progress.lock().unwrap() = done).unwrap();
    h.join().unwrap().unwrap();
    assert_eq!(res["result"]["steam"], "added");
    assert_eq!(*progress.lock().unwrap(), m.total());
    let (got, dir) = d.got.lock().unwrap().clone().unwrap();
    assert_eq!(got, m);
    assert_eq!(fs::read(dir.join("Game.exe")).unwrap(), fs::read(src.join("Game.exe")).unwrap());
    assert_eq!(fs::read(dir.join("assets/sub/data.bin")).unwrap(), fs::read(src.join("assets/sub/data.bin")).unwrap());
    assert!(dir.join("empty.txt").is_file());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(dir.join("Game.exe")).unwrap().permissions().mode() & 0o111, 0o111);
    }
}

#[test]
fn wrong_code_links_nothing() {
    let d = deck("wrong", Some("123456"));
    let (s, h) = serve_once(d);
    assert!(link::pair_client(s, "654321", &pc(), "127.0.0.1").is_err());
    assert!(h.join().unwrap().is_err());
    assert!(d.linked.lock().unwrap().is_empty());
}

#[test]
fn pairing_closed_is_refused() {
    let d = deck("closed", None);
    let (s, h) = serve_once(d);
    let e = link::pair_client(s, "123456", &pc(), "127.0.0.1").unwrap_err();
    h.join().unwrap().unwrap();
    assert!(e.to_string().contains("Steam Deck"), "{e}");
}

fn manifest() -> Manifest {
    Manifest { project: "x".into(), title: "X".into(), release_tag: None, asset_os: "linux".into(), executable: "x".into(), files: vec![] }
}

#[test]
fn unlinked_pc_is_refused() {
    let d = deck("unlinked", None);
    let stranger = Linked { id: "pc1".into(), name: "deck".into(), key: "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=".into(), host: None, linked_at: None };
    let (s, h) = serve_once(d);
    let e = link::send_game(s, &pc(), &stranger, Path::new("."), &manifest(), &|_, _| {}).unwrap_err();
    h.join().unwrap().unwrap();
    assert!(e.to_string().contains("vincul") || e.to_string().contains("link"), "{e}");
    assert!(d.got.lock().unwrap().is_none());
}

#[test]
fn wrong_key_is_refused() {
    let d = deck("badkey", None);
    d.link(Linked { id: "pc1".into(), name: "PC".into(), key: "QkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkI=".into(), host: None, linked_at: None });
    // Same id, another key: someone pretending to be the linked PC.
    let fake = Linked { id: "deck1".into(), name: "deck".into(), key: "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=".into(), host: None, linked_at: None };
    let (s, h) = serve_once(d);
    assert!(link::send_game(s, &pc(), &fake, Path::new("."), &manifest(), &|_, _| {}).is_err());
    assert!(h.join().unwrap().is_err());
    assert!(d.got.lock().unwrap().is_none());
}

#[test]
fn bad_paths_are_refused() {
    let d = deck("paths", Some("111111"));
    let (s, h) = serve_once(d);
    let linked = link::pair_client(s, "111111", &pc(), "127.0.0.1").unwrap();
    h.join().unwrap().unwrap();
    for bad in ["../escape", "/etc/passwd", "a/../../b", "C:\\x", ""] {
        let mut m = manifest();
        m.files = vec![link::FileEntry { path: bad.into(), size: 1, mode: 0 }];
        let (s, h) = serve_once(d);
        assert!(link::send_game(s, &pc(), &linked, Path::new("."), &m, &|_, _| {}).is_err(), "{bad}");
        assert!(h.join().unwrap().is_err());
    }
    assert!(d.got.lock().unwrap().is_none());
}
