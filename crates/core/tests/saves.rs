//! Save games: locations (also inside a Proton prefix), fingerprints, what to sync, replacing
//! with a backup, and a PC ↔ Deck session over loopback.

use std::fs;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::thread;

use native_hub_core::link::{self, Device, Linked, Manifest, Receiver, SaveState, SavesSession};
use native_hub_core::saves::{self, Env, Plan, SaveRule};
use serde_json::Value;

fn rule(os: &str, path: &str, when: Option<&str>) -> SaveRule {
    SaveRule { os: os.into(), path: path.into(), when: when.map(Into::into) }
}

fn zelda() -> Vec<SaveRule> {
    vec![
        rule("any", "{game}/saves", Some("portable.txt")),
        rule("windows", "{localappdata}/Zelda64Recompiled/saves", None),
        rule("linux", "{xdg_config}/Zelda64Recompiled/saves", None),
    ]
}

#[test]
fn resolves_each_build() {
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path().join("game");
    fs::create_dir_all(&game).unwrap();
    let win = Env { game: game.clone(), asset_os: "windows".into(), host_os: "windows".into(), localappdata: Some(PathBuf::from("C:/Users/Edu/AppData/Local")), ..Default::default() };
    assert_eq!(saves::resolve(&zelda(), &win), Some(PathBuf::from("C:/Users/Edu/AppData/Local/Zelda64Recompiled/saves")));

    let linux = Env { game: game.clone(), asset_os: "linux".into(), host_os: "linux".into(), home: PathBuf::from("/home/deck"), ..Default::default() };
    assert_eq!(saves::resolve(&zelda(), &linux), Some(PathBuf::from("/home/deck/.config/Zelda64Recompiled/saves")));

    // The Windows build on the Deck: its AppData is inside the game's Proton prefix.
    let prefix = tmp.path().join("prefixes/zelda");
    let proton = Env { game: game.clone(), asset_os: "windows".into(), host_os: "linux".into(), home: PathBuf::from("/home/deck"), prefix: Some(prefix.clone()), ..Default::default() };
    assert_eq!(saves::resolve(&zelda(), &proton), Some(prefix.join("pfx/drive_c/users/steamuser/AppData/Local/Zelda64Recompiled/saves")));

    // Portable mode wins.
    fs::write(game.join("portable.txt"), "").unwrap();
    assert_eq!(saves::resolve(&zelda(), &proton), Some(game.join("saves")));

    // Unknown tokens and ".." are refused.
    assert_eq!(linux.expand("{nope}/x"), None);
    assert_eq!(linux.expand("{home}/../etc"), None);
}

#[test]
fn plans() {
    assert_eq!(saves::plan(None, None, None), Plan::Nothing);
    assert_eq!(saves::plan(Some("a"), Some("a"), None), Plan::Same);
    assert_eq!(saves::plan(Some("a"), None, None), Plan::Push);
    assert_eq!(saves::plan(None, Some("a"), None), Plan::Pull);
    assert_eq!(saves::plan(Some("b"), Some("a"), Some("a")), Plan::Push);
    assert_eq!(saves::plan(Some("a"), Some("b"), Some("a")), Plan::Pull);
    assert_eq!(saves::plan(Some("b"), Some("c"), Some("a")), Plan::Conflict);
    // Never synced and different: ask, never overwrite blindly.
    assert_eq!(saves::plan(Some("b"), Some("c"), None), Plan::Conflict);
}

#[test]
fn snapshot_and_replace_keep_a_backup() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("saves");
    assert!(saves::snapshot(&dir).unwrap().is_none());
    fs::create_dir_all(dir.join("sub")).unwrap();
    fs::write(dir.join("file1.sav"), b"old").unwrap();
    fs::write(dir.join("sub/x.bin"), b"1").unwrap();
    let a = saves::snapshot(&dir).unwrap().unwrap();
    fs::write(dir.join("file1.sav"), b"new").unwrap();
    let b = saves::snapshot(&dir).unwrap().unwrap();
    assert_ne!(a.hash, b.hash);

    let incoming = tmp.path().join("in");
    fs::create_dir_all(&incoming).unwrap();
    fs::write(incoming.join("file1.sav"), b"from deck").unwrap();
    let backups = tmp.path().join("backups");
    let kept = saves::replace(&dir, &incoming, &backups, "pc").unwrap().unwrap();
    assert_eq!(fs::read(dir.join("file1.sav")).unwrap(), b"from deck");
    assert!(!dir.join("sub/x.bin").exists(), "exactly the other computer's files");
    assert_eq!(fs::read(kept.join("file1.sav")).unwrap(), b"new");
    assert_eq!(fs::read(kept.join("sub/x.bin")).unwrap(), b"1");
}

#[test]
fn running_marks() {
    let tmp = tempfile::tempdir().unwrap();
    saves::mark_running(tmp.path(), "zelda", std::process::id());
    assert!(saves::is_running(tmp.path(), "zelda"));
    saves::mark_closed(tmp.path(), "zelda");
    assert!(!saves::is_running(tmp.path(), "zelda"));
}

// ---------- Session over loopback ----------

struct Deck {
    root: PathBuf,
    running: bool,
    key: String,
}

impl Receiver for Deck {
    fn me(&self) -> Device {
        Device { id: "deck".into(), name: "deck".into() }
    }
    fn pairing_code(&self) -> Option<String> {
        None
    }
    fn linked(&self, id: &str) -> Option<Linked> {
        (id == "pc").then(|| Linked { id: "pc".into(), name: "PC".into(), key: self.key.clone(), host: None, linked_at: None })
    }
    fn link(&self, _l: Linked) {}
    fn accept(&self, _f: &Linked, _m: &Manifest) -> native_hub_core::Result<PathBuf> {
        unreachable!()
    }
    fn progress(&self, _d: u64, _t: u64) {}
    fn received(&self, _f: &Linked, _m: &Manifest, _d: &Path) -> native_hub_core::Result<Value> {
        unreachable!()
    }
    fn saves_list(&self) -> native_hub_core::Result<Vec<SaveState>> {
        let s = saves::snapshot(&self.root.join("saves"))?;
        Ok(vec![SaveState { project: "zelda".into(), hash: s.map(|s| s.hash), running: self.running, ..Default::default() }])
    }
    fn saves_dir(&self, _p: &str) -> native_hub_core::Result<(PathBuf, bool)> {
        Ok((self.root.join("saves"), self.running))
    }
    fn saves_incoming(&self, _p: &str) -> native_hub_core::Result<PathBuf> {
        Ok(self.root.join(".incoming"))
    }
    fn saves_store(&self, _p: &str, incoming: &Path) -> native_hub_core::Result<String> {
        saves::replace(&self.root.join("saves"), incoming, &self.root.join("backups"), "deck")?;
        Ok(saves::snapshot(&self.root.join("saves"))?.unwrap().hash)
    }
}

const KEY: &str = "QkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkI=";

fn session(deck: &'static Deck) -> (SavesSession, thread::JoinHandle<native_hub_core::Result<()>>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let h = thread::spawn(move || link::serve(l.accept().unwrap().0, deck));
    let me = Device { id: "pc".into(), name: "PC".into() };
    let to = Linked { id: "deck".into(), name: "deck".into(), key: KEY.into(), host: None, linked_at: None };
    (SavesSession::open(link::connect("127.0.0.1", port).unwrap(), &me, &to).unwrap(), h)
}

#[test]
fn pc_pulls_and_pushes_saves() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("deck");
    fs::create_dir_all(root.join("saves")).unwrap();
    fs::write(root.join("saves/file1.sav"), b"deck progress").unwrap();
    let deck: &'static Deck = Box::leak(Box::new(Deck { root: root.clone(), running: false, key: KEY.into() }));

    let (mut s, h) = session(deck);
    let list = s.list().unwrap();
    let deck_hash = list[0].hash.clone().unwrap();
    // Pull into the PC.
    let into = tmp.path().join("pc-in");
    assert_eq!(s.get("zelda", &into).unwrap(), deck_hash);
    assert_eq!(fs::read(into.join("file1.sav")).unwrap(), b"deck progress");

    // Push from the PC: refused when the Deck's saves are not what the PC expects.
    let pc = tmp.path().join("pc-saves");
    fs::create_dir_all(&pc).unwrap();
    fs::write(pc.join("file1.sav"), b"pc progress").unwrap();
    let snap = saves::snapshot(&pc).unwrap().unwrap();
    assert!(s.put("zelda", Some("stale"), &pc, &snap.files).is_err());
    let new_hash = s.put("zelda", Some(&deck_hash), &pc, &snap.files).unwrap();
    assert_eq!(new_hash, snap.hash, "same files, same fingerprint on both");
    s.close();
    h.join().unwrap().unwrap();
    assert_eq!(fs::read(root.join("saves/file1.sav")).unwrap(), b"pc progress");
    let backup = fs::read_dir(root.join("backups")).unwrap().next().unwrap().unwrap().path();
    assert_eq!(fs::read(backup.join("file1.sav")).unwrap(), b"deck progress");
}

#[test]
fn saves_of_a_running_game_are_not_touched() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("deck");
    fs::create_dir_all(root.join("saves")).unwrap();
    fs::write(root.join("saves/a"), b"x").unwrap();
    let deck: &'static Deck = Box::leak(Box::new(Deck { root: root.clone(), running: true, key: KEY.into() }));
    let (mut s, h) = session(deck);
    let hash = s.list().unwrap()[0].hash.clone();
    let pc = tmp.path().join("pc");
    fs::create_dir_all(&pc).unwrap();
    fs::write(pc.join("a"), b"y").unwrap();
    let snap = saves::snapshot(&pc).unwrap().unwrap();
    let e = s.put("zelda", hash.as_deref(), &pc, &snap.files).unwrap_err();
    assert!(e.to_string().contains("abierto") || e.to_string().contains("open"), "{e}");
    s.close();
    h.join().unwrap().unwrap();
    assert_eq!(fs::read(root.join("saves/a")).unwrap(), b"x");
}
