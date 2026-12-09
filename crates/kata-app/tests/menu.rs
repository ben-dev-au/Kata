// SPDX-License-Identifier: AGPL-3.0-or-later
//! The app menu's Quit (Cmd+Q) is Kata's own item, so it goes through the
//! hold on quitting; the rest of the standard menu is left as it is. On
//! macOS a menu is made on the main thread, so this runs without the usual
//! test harness, on it.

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
}

#[cfg(not(target_os = "macos"))]
fn main() {}
