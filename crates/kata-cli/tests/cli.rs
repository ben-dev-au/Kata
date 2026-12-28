// SPDX-License-Identifier: AGPL-3.0-or-later
//! The `kata` command, run as built, against a made-up folder: with Kata
//! closed it opens the library itself; with Kata open it goes through the
//! local API, or, with Connections off, changes nothing and says why.

use std::fs::File;
use std::io::Write;
use std::net::TcpListener;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use kata_api::config::Config;
use kata_api::lock::LOCK_FILE;
use kata_api::server::{Limits, ServerHandle, serve};
use kata_api::{Backend, Direct, LIBRARY_FILE};
use kata_core::clock::SystemClock;
use kata_core::model::{CardKind, NewCard};
use kata_core::store::Library;
use serde_json::Value;

const KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const CONNECTIONS_OFF: &str =
    "Kata is open with Connections off. Turn them on in Settings › Connections, or quit Kata.";

fn library(folder: &Path) -> Library {
    Library::open(&folder.join(LIBRARY_FILE), Box::new(SystemClock)).unwrap()
}

fn basic(front: &str, back: &str) -> NewCard {
    NewCard {
        kind: CardKind::Basic,
        front: front.into(),
        back: back.into(),
        extra: String::new(),
        tags: vec![],
    }
}

/// A folder with a deck of two cards, added together.
fn seeded() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = library(dir.path());
    let deck = lib.create_deck("Biology", None).unwrap();
    lib.add_cards(deck, vec![basic("Mitochondria", "Powerhouse"), basic("Ribosome", "Makes protein")])
        .unwrap();
    dir
}

fn kata(folder: &Path, args: &[&str], stdin: Option<&str>) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_kata"))
        .args(args)
        .env("KATA_FOLDER", folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    if let Some(text) = stdin {
        input.write_all(text.as_bytes()).unwrap();
    }
    drop(input);
    child.wait_with_output().unwrap()
}

/// Its standard output, having checked it succeeded.
fn ok(folder: &Path, args: &[&str]) -> String {
    let out = kata(folder, args, None);
    assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

fn json(folder: &Path, args: &[&str]) -> Value {
    let mut args = args.to_vec();
    args.push("--json");
    serde_json::from_str(&ok(folder, &args)).unwrap()
}

/// Kata as the command sees it open: holding its lock, and with
/// Connections on, listening and saying where.
struct Open {
    _lock: File,
    server: Option<ServerHandle>,
}

impl Drop for Open {
    fn drop(&mut self) {
        if let Some(server) = self.server.take() {
            server.stop();
        }
    }
}

fn lock(folder: &Path) -> File {
    let lock = File::create(folder.join(LOCK_FILE)).unwrap();
    lock.lock().unwrap();
    lock
}

fn listen(folder: &Path, port: u16) -> ServerHandle {
    let config = Config { on: true, port, key: KEY.into(), allowed: vec![] };
    let backend: Arc<dyn Backend> = Arc::new(Direct::new(library(folder)));
    let server = serve(Arc::new(RwLock::new(config)), backend, None, Limits::DEFAULT).unwrap();
    // As Kata keeps the port it listens on for the command.
    kata_api::listening::record(folder, Some((server.port(), server.mark()))).unwrap();
    server
}

fn open_kata(folder: &Path, on: bool) -> Open {
    let lock = lock(folder);
    if !on {
        Config { on: false, port: 8765, key: KEY.into(), allowed: vec![] }.save(folder).unwrap();
        return Open { _lock: lock, server: None };
    }
    let server = listen(folder, 0);
    Config { on: true, port: server.port(), key: KEY.into(), allowed: vec![] }.save(folder).unwrap();
    Open { _lock: lock, server: Some(server) }
}

fn each_command(open: bool) {
    let dir = seeded();
    let folder = dir.path();
    let _kata = open.then(|| open_kata(folder, true));
    assert!(ok(folder, &["decks"]).contains("Biology"));
    assert!(ok(folder, &["find", "mito"]).contains("Mitochondria"));
    let found = json(folder, &["find", "mito"]);
    let id = found["cards"][0]["id"].as_str().unwrap().to_owned();
    assert!(ok(folder, &["card", &id]).contains("Powerhouse"));
    let added = ok(
        folder,
        &["add", "Biology", "--front", "Golgi", "--back", "Packages proteins", "--tags", "organelle,cell"],
    );
    assert_eq!(added.lines().count(), 1, "{added}");
    ok(folder, &["edit", &id, "--back", "The cell's power plant"]);
    assert!(ok(folder, &["card", &id]).contains("power plant"));
    let sheet = folder.join("more.csv");
    std::fs::write(&sheet, "front,back\nNucleus,Holds DNA\n").unwrap();
    assert!(ok(folder, &["import", sheet.to_str().unwrap()]).contains("Added 1"));
    let again = ok(folder, &["import", sheet.to_str().unwrap(), "--read-again"]);
    assert!(!again.contains("Added 1"), "its row is here already: {again}");
    assert!(ok(folder, &["find", "Nucleus"]).contains("Nucleus"));
    assert!(ok(folder, &["find", "tag:organelle"]).contains("Golgi"), "Kata's search");
}

#[test]
fn each_command_with_kata_closed() {
    each_command(false);
}

#[test]
fn each_command_through_kata() {
    each_command(true);
}

#[test]
fn with_kata_open_and_the_api_off_nothing_changes() {
    let dir = seeded();
    let folder = dir.path();
    let open = open_kata(folder, false);
    let out = kata(folder, &["add", "Biology", "--front", "X", "--back", "Y"], None);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&out.stderr).trim(), CONNECTIONS_OFF);
    drop(open);
    assert!(!ok(folder, &["find", "front:X"]).contains('X'));
}

#[test]
fn a_sheet_of_picture_cards_stays_one() {
    let dir = seeded();
    let folder = dir.path();
    let picture = format!("![A_leaf*](media/{}.png)", "a".repeat(64));
    let shape = "{{c1::image-occlusion:rect:left=.1:top=.2:width=.3:height=.1:name=a_b*:oi=1}}";
    let front = format!("Which **part**?\n\n{picture}\n\n{shape}");
    let sheet = folder.join("cells.csv");
    std::fs::write(&sheet, format!("front,back\n\"{front}\",\n")).unwrap();
    ok(folder, &["add", "Biology", "--file", sheet.to_str().unwrap(), "--kind", "picture"]);
    let found = json(folder, &["find", "Which"]);
    let id = found["cards"][0]["id"].as_str().unwrap().to_owned();
    let card = json(folder, &["card", &id]);
    assert_eq!((card["kind"].as_str(), card["front"].as_str()), (Some("picture"), Some(front.as_str())));
    // One with no box Kata can read is refused, not made another kind.
    std::fs::write(&sheet, format!("front,back\n\"{picture} {{{{c1::words}}}}\",Back\n")).unwrap();
    let out = kata(folder, &["add", "Biology", "--file", sheet.to_str().unwrap(), "--kind", "picture"], None);
    assert!(!out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
}

#[test]
fn json_output_parses() {
    let dir = seeded();
    let folder = dir.path();
    assert_eq!(json(folder, &["decks"])[0]["path"], "Biology");
    let found = json(folder, &["find", ""]);
    assert_eq!(found["cards"].as_array().unwrap().len(), 2);
    let id = found["cards"][0]["id"].as_str().unwrap().to_owned();
    assert_eq!(json(folder, &["card", &id])["front"], "Mitochondria");
}

#[test]
fn standard_input_adds_cards() {
    let dir = seeded();
    let folder = dir.path();
    let cards = r#"[{"front": "Lysosome", "back": "Digests"}, {"front": "Vacuole", "back": "Stores", "tags": ["plant"]}]"#;
    let out = kata(folder, &["add", "Biology", "--file", "-", "--format", "json"], Some(cards));
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8_lossy(&out.stdout).lines().count(), 2);
    let out = kata(folder, &["add", "Biology", "--front", "-", "--back", "Typed in"], Some("Chloroplast\n"));
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let sheet = folder.join("cards.tsv");
    std::fs::write(&sheet, "Centriole\tDivides\n").unwrap();
    ok(folder, &["add", "Biology", "--file", sheet.to_str().unwrap()]);
    for front in ["Lysosome", "Vacuole", "Chloroplast", "Centriole"] {
        assert!(ok(folder, &["find", &format!("front:{front}")]).contains(front), "{front}");
    }
    assert!(ok(folder, &["find", "tag:plant"]).contains("Vacuole"));
}

#[test]
fn a_short_id_that_matches_two_cards_says_so() {
    let dir = seeded();
    let folder = dir.path();
    let found = json(folder, &["find", ""]);
    let ids: Vec<&str> =
        found["cards"].as_array().unwrap().iter().map(|c| c["id"].as_str().unwrap()).collect();
    assert_eq!(ids[0][..8], ids[1][..8], "added together, so their ids start alike");
    let out = kata(folder, &["card", &ids[0][..8]], None);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("matches 2 cards"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let differ = ids[0].bytes().zip(ids[1].bytes()).position(|(a, b)| a != b).unwrap();
    assert!(
        ok(folder, &["card", &ids[0][..=differ.max(8)]]).contains("Mitochondria"),
        "enough of it to tell"
    );
    let out = kata(folder, &["card", "zz"], None);
    assert_eq!(out.status.code(), Some(1));
}

#[test]
fn wrong_arguments_exit_2() {
    let dir = seeded();
    for args in [
        &["import", "a.apkg", "--read-again", "--replace"][..],
        &["frobnicate"][..],
        &["add"],
        &["add", "Biology", "--colour", "red"],
        &[],
    ] {
        assert_eq!(kata(dir.path(), args, None).status.code(), Some(2), "{args:?}");
    }
}

#[test]
fn two_writers_at_once_both_land() {
    let dir = seeded();
    let folder = dir.path().to_path_buf();
    let cli = {
        let folder = folder.clone();
        std::thread::spawn(move || {
            for n in 0..10 {
                ok(&folder, &["add", "Biology", "--front", &format!("From the command {n}"), "--back", "b"]);
            }
        })
    };
    let mut lib = library(&folder);
    let deck = lib.decks(&kata_core::day::Day::utc(0)).unwrap()[0].id;
    for n in 0..10 {
        lib.add_cards(deck, vec![basic(&format!("From Kata {n}"), "b")]).unwrap();
    }
    cli.join().unwrap();
    assert_eq!(json(&folder, &["find", "", "--limit", "500"])["cards"].as_array().unwrap().len(), 22);
}

#[test]
fn the_cli_while_kata_opens_waits_for_the_lock_or_the_library() {
    let dir = seeded();
    let folder = dir.path().to_path_buf();
    let _lock = lock(&folder);
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    Config { on: true, port, key: KEY.into(), allowed: vec![] }.save(&folder).unwrap();
    // Kata is still opening: it holds the lock, and listens a moment later.
    let opening = {
        let folder = folder.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            listen(&folder, port)
        })
    };
    let decks = ok(&folder, &["decks"]);
    opening.join().unwrap().stop();
    assert!(decks.contains("Biology"));
}

#[test]
fn the_key_goes_only_to_the_port_kata_says_it_listens_on() {
    let dir = seeded();
    let folder = dir.path();
    let open = open_kata(folder, true);
    // Another program on the port Connections names (Anki, say, when Kata
    // found it in use): it must never hear the key.
    let bystander = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    bystander.set_nonblocking(true).unwrap();
    let theirs = bystander.local_addr().unwrap().port();
    Config { on: true, port: theirs, key: KEY.into(), allowed: vec![] }.save(folder).unwrap();
    assert!(ok(folder, &["decks"]).contains("Biology"), "through the port Kata listens on");
    assert!(bystander.accept().is_err(), "nothing was sent to the other program");
    drop(open);
}

/// A program on a port Kata no longer listens on, still named in Kata's
/// record (a clear that failed): it answers like any server, and hears
/// whatever is sent until told to stop.
struct Squatter {
    port: u16,
    heard: Arc<std::sync::Mutex<Vec<u8>>>,
    stop: Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Squatter {
    fn new() -> Self {
        use std::io::Read;
        use std::sync::atomic::Ordering;
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let heard = Arc::new(std::sync::Mutex::new(Vec::new()));
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let thread = {
            let (heard, stop) = (Arc::clone(&heard), Arc::clone(&stop));
            std::thread::spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    let Ok((mut stream, _)) = listener.accept() else {
                        std::thread::sleep(Duration::from_millis(10));
                        continue;
                    };
                    stream.set_nonblocking(false).unwrap();
                    stream.set_read_timeout(Some(Duration::from_millis(300))).unwrap();
                    let mut buffer = vec![0u8; 64 * 1024];
                    while let Ok(n) = stream.read(&mut buffer) {
                        if n == 0 {
                            break;
                        }
                        heard.lock().unwrap().extend_from_slice(&buffer[..n]);
                        let _ = stream.write_all(
                            b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
                        );
                    }
                }
            })
        };
        Self { port, heard, stop, thread: Some(thread) }
    }

    fn heard(mut self) -> String {
        self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        self.thread.take().unwrap().join().unwrap();
        String::from_utf8_lossy(&self.heard.lock().unwrap()).into_owned()
    }
}

#[test]
fn the_key_never_goes_to_a_port_kata_no_longer_listens_on() {
    let dir = seeded();
    let folder = dir.path();
    let _lock = lock(folder);
    let squatter = Squatter::new();
    Config { on: true, port: squatter.port, key: KEY.into(), allowed: vec![] }.save(folder).unwrap();
    // Kata listened there once, and couldn't clear the record when it stopped.
    kata_api::listening::record(folder, Some((squatter.port, "a mark only Kata's server knew"))).unwrap();
    let out = kata(folder, &["decks"], None);
    let heard = squatter.heard();
    assert!(!heard.contains(KEY), "the key was sent to another program: {heard}");
    assert!(!out.status.success(), "it says Kata isn't answering");
}

/// A command whose output nobody reads yet (a pager, a full pipe) has let
/// go of the library already: Kata opening meanwhile doesn't wait on it.
#[test]
fn a_command_waiting_to_print_leaves_kata_free_to_open() {
    use std::io::Read;

    let dir = tempfile::tempdir().unwrap();
    let mut lib = library(dir.path());
    // Enough decks that the list is more than a pipe holds.
    for n in 0..1500 {
        lib.create_deck(&format!("A deck with a long name to fill the pipe, number {n}"), None).unwrap();
    }
    drop(lib);
    let mut child = Command::new(env!("CARGO_BIN_EXE_kata"))
        .args(["decks"])
        .env("KATA_FOLDER", dir.path())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    // The command is printing once its first line comes; the rest, more
    // than a pipe holds, waits unread.
    let mut stdout = child.stdout.take().unwrap();
    let mut first = [0u8; 16];
    stdout.read_exact(&mut first).unwrap();
    let waited = kata_api::lock::wait_for_direct(dir.path(), Duration::from_secs(5)).unwrap();
    let mut out = String::from_utf8_lossy(&first).into_owned();
    stdout.read_to_string(&mut out).unwrap();
    assert!(child.wait().unwrap().success());
    assert!(out.len() > 64 * 1024, "the list fills a pipe: {} bytes", out.len());
    assert_ne!(waited, kata_api::lock::Waited::StillAtWork, "Kata was kept waiting by a command printing");
}
