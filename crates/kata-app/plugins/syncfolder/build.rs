// SPDX-License-Identifier: AGPL-3.0-or-later
// Command names are also the Swift method names, so each is one word.
const COMMANDS: &[&str] = &["pick", "resolve"];

fn main() {
    tauri_plugin::Builder::new(COMMANDS).ios_path("ios").build();
}
