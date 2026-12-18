# Kata

A local-first flashcard app for code and Markdown, with spaced repetition.

- Cards are written in Markdown, with highlighted code, maths and images.
- Scheduling uses FSRS.
- Built with Rust and Tauri, for macOS and iOS first.
- Your data stays on your devices and syncs through a folder you choose, such as iCloud Drive.

**Status:** early development. Not ready for use.

## See it running

What works so far: Home, decks, Browse and search, and naming decks and collections. Review, the card editor and import come in later phases, so the Mac app can't add cards yet.

**To see the screens with cards in them,** run them in a browser over made-up data:

1. Install Rust, pnpm and Xcode (see Building, below), then `pnpm -C app install` once.
2. `pnpm -C app dev`
3. Open <http://localhost:1420>.

Add `?library=` to the address for other made-up libraries:

| Address | Library |
|---|---|
| `http://localhost:1420` | A few decks, some cards due |
| `?library=large` | 35,000 cards, for speed |
| `?library=wide` | 500 decks in 100 collections |
| `?library=resting` | Nothing due |
| `?library=empty` | No decks |

Widen or narrow the window to see the phone and desktop layouts.

**To run the real Mac app** (your own library, empty for now): from `crates/kata-app`, `../../app/node_modules/.bin/tauri dev`. The first build takes a while; later ones are quick. The library is `~/Library/Application Support/au.ben-dev.kata/library.kata`.

## Other apps and assistants

With Kata open, apps built for AnkiConnect (Yomitan, Obsidian_to_Anki), the `kata` command and assistants such as Claude Desktop reach your cards through You › Connections, on this computer only and off until you turn it on. With Kata closed, the `kata` command and assistants open the library themselves. [docs/api.md](docs/api.md) lists every operation, the safety rules and the setup lines.

## Building

You need Rust (rustup installs the version in `rust-toolchain.toml`), `cargo-deny` (`cargo install --locked cargo-deny`), pnpm, Python 3.14 or later (for the checks) and, for the Apple apps, Xcode.

- **Checks:** `scripts/check.sh` formats, lints, tests and checks the text rules, and stops at the first failure. It names any tool that is missing before it starts.
- **Install the frontend's packages:** `pnpm -C app install`.
- **Run on the Mac while developing:** from `crates/kata-app`, `../../app/node_modules/.bin/tauri dev`.
- **Build the Mac app:** from `crates/kata-app`, `../../app/node_modules/.bin/tauri build --bundles app --config tauri.bundle.conf.json -- --profile app`. The app is in `target/app/bundle/macos/Kata.app`, with the `kata` command inside it (`Contents/MacOS/kata`).
- **The `kata` command alone:** `cargo build -p kata-cli --release`, then `target/release/kata --help`.
- **iPhone:** needs Xcode's iOS platform and your Apple team ID in `APPLE_DEVELOPMENT_TEAM`. From `crates/kata-app`, run `../../app/node_modules/.bin/tauri ios init` once, then `tauri ios dev` for a simulator, or `tauri ios build` for a phone. A dev build on a phone would load its pages from this Mac's network address, which the app refuses to navigate to.
- **The screens in a browser:** `pnpm -C app dev` shows them over made-up data.

## Licence

GNU Affero General Public License v3.0 or later. See `LICENSE`.
