// SPDX-License-Identifier: AGPL-3.0-or-later
//! Connections in the app: other apps reach the library through the local
//! server, their writes go behind the window's own and tell the window, and
//! quitting finishes or refuses a request under way, never half of one.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use kata_api::config::Config;
use kata_api::server::State;
use kata_api::{Backend, Caller, Request, Response};
use kata_app::api_backend::{ApiBackend, Window};
use kata_app::commands::CommandError;
use kata_app::connections::{Connections, ConnectionsView};
use kata_app::state::{LIBRARY_FILE, OpenFailed, OpenFailure, Shared, open_library};
use tauri::ipc::{Channel, InvokeResponseBody};

fn shared_in(dir: &tempfile::TempDir) -> Arc<Shared> {
    let shared = Arc::new(Shared::default());
    shared.opener().finish(open_library(&dir.path().join(LIBRARY_FILE)));
    shared
}

/// A window that keeps what it was told.
fn window() -> (Arc<Window>, Arc<Mutex<Vec<String>>>) {
    let window = Arc::new(Window::default());
    let told = listen(&window);
    (window, told)
}

/// The window starts listening; what it is told from then on.
fn listen(window: &Window) -> Arc<Mutex<Vec<String>>> {
    let told = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&told);
    window.watch(Channel::new(move |body| {
        if let InvokeResponseBody::Json(json) = body {
            kept.lock().unwrap().push(json);
        }
        Ok(())
    }));
    told
}

#[test]
fn a_change_before_the_window_listens_is_told_when_it_does() {
    let dir = tempfile::tempdir().unwrap();
    let window = Arc::new(Window::default());
    let backend = ApiBackend::new(shared_in(&dir), Arc::clone(&window));
    // Kata's server answers before the page has asked to hear.
    backend.call(&Caller::Cli, Request::CreateDeck { path: "Biology".into() }).unwrap();
    let told = listen(&window);
    assert_eq!(*told.lock().unwrap(), [r#"{"kind":"changed"}"#], "read again once");
    let again = listen(&window);
    assert_eq!(*again.lock().unwrap(), Vec::<String>::new(), "told once only");
}

/// A page gone before it heard (its channel refuses) leaves the change
/// for the next page that listens.
#[test]
fn a_change_a_gone_page_couldnt_hear_waits_for_the_next() {
    let dir = tempfile::tempdir().unwrap();
    let window = Arc::new(Window::default());
    let backend = ApiBackend::new(shared_in(&dir), Arc::clone(&window));
    backend.call(&Caller::Cli, Request::CreateDeck { path: "Biology".into() }).unwrap();
    window.watch(Channel::new(|_| Err(std::io::Error::other("the page has gone").into())));
    let told = listen(&window);
    assert_eq!(*told.lock().unwrap(), [r#"{"kind":"changed"}"#]);
}

fn decks(backend: &dyn Backend) -> usize {
    match backend.call(&Caller::Cli, Request::Decks).unwrap() {
        Response::Decks(lines) => lines.len(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_write_through_the_api_tells_the_window() {
    let dir = tempfile::tempdir().unwrap();
    let (window, told) = window();
    let backend = ApiBackend::new(shared_in(&dir), Arc::clone(&window));
    assert_eq!(decks(&backend), 0);
    assert_eq!(*told.lock().unwrap(), Vec::<String>::new(), "a read tells nothing");
    backend.call(&Caller::Cli, Request::CreateDeck { path: "Biology".into() }).unwrap();
    assert_eq!(*told.lock().unwrap(), [r#"{"kind":"changed"}"#]);
    assert_eq!(decks(&backend), 1);
    // A write refused changes nothing, so tells nothing.
    assert!(backend.call(&Caller::Cli, Request::CreateDeck { path: "Biology".into() }).is_err());
    assert_eq!(told.lock().unwrap().len(), 1);
    let forward = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = Arc::clone(&forward);
    window.bring_forward_with(move || {
        counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    });
    backend.call(&Caller::Cli, Request::CreateDeck { path: "Cells".into() }).unwrap();
    assert_eq!(forward.load(std::sync::atomic::Ordering::SeqCst), 0, "a change elsewhere stays behind");
    backend.call(&Caller::Cli, Request::Browse { query: "cell".into(), card: None }).unwrap();
    assert_eq!(told.lock().unwrap()[2], r#"{"kind":"browse","query":"cell","card":null}"#);
    backend.call(&Caller::Cli, Request::Browse { query: String::new(), card: Some("c1".into()) }).unwrap();
    assert_eq!(told.lock().unwrap()[3], r#"{"kind":"browse","query":"","card":"c1"}"#);
    assert_eq!(
        forward.load(std::sync::atomic::Ordering::SeqCst),
        2,
        "asked to show something, Kata comes forward"
    );
}

fn listening(view: &ConnectionsView) -> u16 {
    match view.state {
        State::Listening(port) => port,
        other => panic!("{other:?}"),
    }
}

fn started(dir: &tempfile::TempDir, shared: &Arc<Shared>) -> Connections {
    Config { on: true, port: 0, ..Config::fresh().unwrap() }.save(dir.path()).unwrap();
    let backend = Arc::new(ApiBackend::new(Arc::clone(shared), Arc::new(Window::default())));
    Connections::start(dir.path(), backend, None, true).unwrap()
}

#[test]
fn quitting_mid_request_finishes_or_refuses_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let shared = shared_in(&dir);
    let connections = started(&dir, &shared);
    let view = connections.view();
    let port = listening(&view);
    let head = |length: usize| {
        format!(
            "POST /v1/createDeck HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {}\r\nContent-Length: {length}\r\n\r\n",
            view.key
        )
    };
    let body = r#"{"path": "Biology"}"#;
    let mut whole = TcpStream::connect(("127.0.0.1", port)).unwrap();
    whole.write_all(format!("{}{body}", head(body.len())).as_bytes()).unwrap();
    let mut half = TcpStream::connect(("127.0.0.1", port)).unwrap();
    half.write_all(format!("{}{{\"path\":", head(body.len())).as_bytes()).unwrap();
    let started = Instant::now();
    connections.stop();
    shared.leave();
    assert!(started.elapsed() < Duration::from_secs(5), "{:?}", started.elapsed());
    for stream in [&mut whole, &mut half] {
        // macOS refuses a timeout on a socket the server has already closed.
        drop(stream.set_read_timeout(Some(Duration::from_secs(5))));
    }
    let mut answer = String::new();
    let _ = whole.read_to_string(&mut answer);
    let mut nothing = Vec::new();
    let _ = half.read_to_end(&mut nothing);
    assert_eq!(nothing, b"", "half a request is dropped unanswered");
    let reopened = open_library(&dir.path().join(LIBRARY_FILE)).unwrap();
    let made = reopened.decks(&kata_core::day::Day::utc(0)).unwrap().len();
    if answer.starts_with("HTTP/1.1 200") {
        assert_eq!(made, 1, "answered, so written");
    } else {
        assert_eq!((answer.as_str(), made), ("", 0), "refused, so nothing written");
    }
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err(), "nothing listens after quitting");
}

#[test]
fn connections_keep_only_what_can_be_used() {
    let dir = tempfile::tempdir().unwrap();
    let shared = shared_in(&dir);
    let connections = started(&dir, &shared);
    let before = connections.view();
    for (port, allowed) in [
        (0, vec![]),
        (80, vec![]),
        (8765, vec!["null".to_owned()]),
        (8765, vec!["https://example.com/path".to_owned()]),
        (8765, vec!["example.com".to_owned()]),
        (8765, vec!["http://:3000".to_owned()]),
        (8765, vec!["http://localhost:".to_owned()]),
        (8765, vec!["http://localhost:30x0".to_owned()]),
        (8765, vec!["https://a.example".to_owned(); 101]),
    ] {
        let refused = connections.set(false, port, allowed.clone());
        assert!(matches!(refused, Err(CommandError::BadInput { .. })), "{port} {allowed:?}");
    }
    assert_eq!(connections.view(), before, "nothing changed");
    let kept = connections.set(false, 8766, vec!["http://localhost:3000".into(), "http://[::1]:5173".into()]);
    assert_eq!(kept.unwrap().allowed.len(), 2, "a host with a port, and an IPv6 one");
    let view = connections.set(false, 8766, vec![" app://obsidian.md ".into()]).unwrap();
    assert_eq!(
        (view.on, view.port, view.allowed.clone(), view.state),
        (false, 8766, vec!["app://obsidian.md".to_owned()], State::Off)
    );
    assert_eq!(Config::load(dir.path()).unwrap().allowed, ["app://obsidian.md"]);
    let renewed = connections.new_key().unwrap();
    assert_ne!(renewed.key, view.key);
    assert_eq!(Config::load(dir.path()).unwrap().key, renewed.key);
}

#[test]
fn a_second_kata_never_listens_or_changes_connections() {
    let dir = tempfile::tempdir().unwrap();
    Config { on: true, port: 0, ..Config::fresh().unwrap() }.save(dir.path()).unwrap();
    let shared = shared_in(&dir);
    let backend = Arc::new(ApiBackend::new(shared, Arc::new(Window::default())));
    let second = Connections::start(dir.path(), backend, None, false).unwrap();
    assert_eq!(second.view().state, State::Off);
    assert!(second.set(false, 8765, vec![]).is_err());
    assert!(second.new_key().is_err());
    assert!(Config::load(dir.path()).unwrap().on, "the file is left as it was");
}

#[test]
fn an_import_through_the_api_tells_the_window_once() {
    let dir = tempfile::tempdir().unwrap();
    let (window, told) = window();
    let backend = ApiBackend::new(shared_in(&dir), window);
    let file = dir.path().join("words.csv");
    let rows: String = (0..1_200).flat_map(|n| [format!("word {n},meaning {n}"), "\n".to_owned()]).collect();
    std::fs::write(&file, rows).unwrap();
    let done = backend.call(&Caller::Cli, Request::Import { path: file, how: None }).unwrap();
    assert!(matches!(done, kata_api::Response::Imported(ref d) if d.added == 1_200), "{done:?}");
    assert_eq!(*told.lock().unwrap(), [r#"{"kind":"changed"}"#]);
}

#[test]
fn an_import_into_a_library_that_didnt_open_says_so_as_every_request_does() {
    let dir = tempfile::tempdir().unwrap();
    let shared = Arc::new(Shared::default());
    shared.opener().finish(Err(OpenFailed { reason: OpenFailure::Damaged, folder: String::new() }));
    let backend = ApiBackend::new(shared, Arc::new(Window::default()));
    let file = dir.path().join("words.csv");
    std::fs::write(&file, "word,meaning\n").unwrap();
    let import = backend.call(&Caller::Cli, Request::Import { path: file, how: None }).unwrap_err();
    let other = backend.call(&Caller::Cli, Request::CreateDeck { path: "Biology".into() }).unwrap_err();
    assert_eq!(import.to_string(), other.to_string());
    assert_eq!(import.to_string(), "Kata couldn't open its library; its window says why.");
}

#[test]
fn an_assistant_cant_import_through_kata() {
    let dir = tempfile::tempdir().unwrap();
    let backend = ApiBackend::new(shared_in(&dir), Arc::new(Window::default()));
    let file = dir.path().join("words.csv");
    std::fs::write(&file, "hablar,to speak\n").unwrap();
    let assistant = Caller::Assistant { name: "Claude Desktop".into() };
    let refused = backend.call(&assistant, Request::Import { path: file, how: None }).unwrap_err();
    assert!(refused.to_string().contains("for the person"), "{refused}");
    assert_eq!(decks(&backend), 0, "nothing imported");
}

#[test]
fn kata_keeps_the_port_it_really_listens_on_for_the_kata_command() {
    let dir = tempfile::tempdir().unwrap();
    // One left by a Kata that stopped without clearing it.
    kata_api::listening::record(dir.path(), Some((1234, "m"))).unwrap();
    let connections = started(&dir, &shared_in(&dir));
    let port = listening(&connections.view());
    assert_eq!(kata_api::listening::port(dir.path()), Some(port));
    let (_, mark) = kata_api::listening::read(dir.path()).unwrap();
    assert!(kata_api::prove::proves(port, &mark), "its server proves the mark kept beside it");
    connections.set(false, port, vec![]).unwrap();
    assert_eq!(kata_api::listening::port(dir.path()), None, "off listens on none");
    connections.set(true, port, vec![]).unwrap();
    assert_eq!(kata_api::listening::port(dir.path()), Some(port));
    // Another program holding the port: Kata listens on none.
    let other = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let taken = other.local_addr().unwrap().port();
    connections.set(true, taken, vec![]).unwrap();
    assert_eq!(kata_api::listening::port(dir.path()), None, "a port in use isn't Kata's");
    connections.set(true, port, vec![]).unwrap();
    connections.stop();
    assert_eq!(kata_api::listening::port(dir.path()), None, "quitting clears it");
}

#[test]
fn a_second_kata_leaves_the_first_ones_port_alone() {
    let dir = tempfile::tempdir().unwrap();
    kata_api::listening::record(dir.path(), Some((8766, "m"))).unwrap();
    Config { on: true, ..Config::fresh().unwrap() }.save(dir.path()).unwrap();
    let backend = Arc::new(ApiBackend::new(shared_in(&dir), Arc::new(Window::default())));
    let second = Connections::start(dir.path(), backend, None, false).unwrap();
    second.stop();
    assert_eq!(kata_api::listening::port(dir.path()), Some(8766));
}

#[test]
fn an_import_through_the_api_waits_its_turn_behind_the_screens() {
    let dir = tempfile::tempdir().unwrap();
    let imports = Arc::new(kata_app::import_session::Imports::new(
        dir.path().join("scratch"),
        kata_import::Limits::DEFAULT,
    ));
    let backend =
        ApiBackend::new(shared_in(&dir), Arc::new(Window::default())).with_imports(Arc::clone(&imports));
    let file = dir.path().join("words.csv");
    std::fs::write(&file, "one,first\ntwo,second\n").unwrap();
    // The Import screen's import is writing: planning now would count its
    // cards as new, so the command's import is turned away to try again.
    let screens = imports.claim().unwrap();
    let refused = backend.call(&Caller::Cli, Request::Import { path: file.clone(), how: None }).unwrap_err();
    assert!(refused.to_string().contains("Another import"), "{refused}");
    assert!(matches!(refused, kata_api::ApiError::Busy(_)), "{refused:?}");
    assert_eq!(decks(&backend), 0, "nothing was written");
    drop(screens);
    let done = backend.call(&Caller::Cli, Request::Import { path: file, how: None }).unwrap();
    assert!(matches!(done, Response::Imported(ref d) if d.added == 2), "{done:?}");
    // And while the command's import writes, the screen's can't start.
    assert!(imports.claim().is_ok(), "the command's import let go when done");
}

#[test]
fn once_stopped_for_quitting_a_change_doesnt_start_listening_again() {
    let dir = tempfile::tempdir().unwrap();
    let connections = started(&dir, &shared_in(&dir));
    let port = listening(&connections.view());
    connections.stop();
    // A change that was waiting behind the stop, or arrives during it.
    assert!(connections.set(true, port, vec![]).is_err(), "Kata is quitting");
    assert!(connections.new_key().is_err());
    assert_eq!(connections.view().state, State::Off);
    assert_eq!(kata_api::listening::port(dir.path()), None);
}
