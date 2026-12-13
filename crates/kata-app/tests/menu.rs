// SPDX-License-Identifier: AGPL-3.0-or-later
//! The app menu's Quit (Cmd+Q) is Kata's own item, so it goes through the
//! hold on quitting, on the same keys; the rest of the standard menu is
//! left as it is. On macOS a menu is made on the main thread, so this runs
//! without the usual test harness, on it.

#[cfg(target_os = "macos")]
fn main() {
    use kata_app::app_quit::{QUIT_ITEM, menu};
    use tauri::menu::{Menu, MenuItemKind};
    use tauri::test::{mock_builder, mock_context, noop_assets};

    fn texts<R: tauri::Runtime>(items: &[MenuItemKind<R>]) -> Vec<String> {
        items
            .iter()
            .map(|item| match item {
                MenuItemKind::Predefined(p) => p.text().unwrap(),
                MenuItemKind::MenuItem(m) => m.text().unwrap(),
                MenuItemKind::Submenu(s) => s.text().unwrap(),
                MenuItemKind::Check(c) => c.text().unwrap(),
                MenuItemKind::Icon(i) => i.text().unwrap(),
            })
            .collect()
    }

    fn app_menu<R: tauri::Runtime>(menu: &Menu<R>) -> Vec<MenuItemKind<R>> {
        match menu.items().unwrap().into_iter().next() {
            Some(MenuItemKind::Submenu(s)) => s.items().unwrap(),
            _ => panic!("no app menu"),
        }
    }

    let app = mock_builder().build(mock_context(noop_assets())).expect("the app builds");
    let standard = Menu::default(app.handle()).unwrap();
    let ours = menu(app.handle()).unwrap();
    // Every menu as standard, by name.
    assert_eq!(texts(&ours.items().unwrap()), texts(&standard.items().unwrap()));
    let (standard_app, our_app) = (app_menu(&standard), app_menu(&ours));
    assert_eq!(texts(&our_app), texts(&standard_app), "the same items, in the same words");
    let quit = our_app.iter().position(|i| i.id() == QUIT_ITEM).expect("Kata's own Quit");
    assert!(matches!(&our_app[quit], MenuItemKind::MenuItem(_)));
    assert!(matches!(&standard_app[quit], MenuItemKind::Predefined(_)), "in the standard Quit's place");
    assert!(texts(&our_app)[quit].starts_with("Quit"));
    // No standard Quit is left to go round the hold.
    let standard_quits = our_app
        .iter()
        .filter(|i| matches!(i, MenuItemKind::Predefined(p) if p.text().unwrap().starts_with("Quit")))
        .count();
    assert_eq!(standard_quits, 0);
    println!("the app menu's Quit is Kata's own: ok");
    quit_keys_and_choosing_it_go_through_the_hold(app.handle());
}

/// Kata's Quit is on the standard Quit's keys (Cmd+Q), and choosing it asks
/// to quit as closing the window does: a write still failing holds it.
#[cfg(target_os = "macos")]
fn quit_keys_and_choosing_it_go_through_the_hold<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    use std::sync::{Arc, mpsc};
    use std::time::Duration;

    use kata_app::app_quit::{QUIT_ITEM, QUIT_KEYS, on_menu_event};
    use kata_app::commands::PromptInput;
    use kata_app::state::{OpenFailed, OpenFailure, Shared};
    use kata_app::writes::Unsaved;
    use kata_core::model::{Grade, StudyMode};
    use tauri::menu::{MenuEvent, MenuId};

    // The standard Quit's keys, as the menu's own Quit item is made with.
    assert_eq!(QUIT_KEYS, "CmdOrCtrl+Q");
    // A library that can't be written to, and one answer queued for it.
    let shared = Arc::new(Shared::default());
    shared.opener().finish(Err(OpenFailed { reason: OpenFailure::Disk, folder: String::new() }));
    let answer = PromptInput { card: "0193a1b2-0000-7000-8000-000000000001".into(), key: "front".into() };
    shared.review_later(&answer, Grade::Good, StudyMode::Flip, 1_000).unwrap();
    // Another item asks nothing: answers are still taken.
    on_menu_event(&shared, app, &MenuEvent { id: MenuId::new("kata-other") });
    shared.review_later(&answer, Grade::Easy, StudyMode::Flip, 1_000).unwrap();
    on_menu_event(&shared, app, &MenuEvent { id: MenuId::new(QUIT_ITEM) });
    let (told, heard) = mpsc::channel();
    let waiting = Arc::clone(&shared);
    std::thread::spawn(move || told.send(waiting.quit_held()));
    let held = heard.recv_timeout(Duration::from_secs(20)).expect("the quit is held, not gone round");
    assert_eq!(held, Unsaved { answers: 2, edits: 0, undos: 0 });
    assert!(!shared.may_quit());
    println!("Cmd+Q goes through the hold on quitting: ok");
}

#[cfg(not(target_os = "macos"))]
fn main() {}
