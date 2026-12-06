# Kata

A local-first flashcard app for code and Markdown, with spaced repetition.

- Cards are written in Markdown, with highlighted code, maths and images.
- Scheduling uses FSRS.
- Built with Rust and Tauri, for macOS and iOS first.
- Your data stays on your devices and syncs through a folder you choose, such as iCloud Drive.

**Status:** early development. Not ready for use.

## Building

You need Rust (rustup installs the version in `rust-toolchain.toml`), `cargo-deny` (`cargo install --locked cargo-deny`), pnpm and, for the Apple apps, Xcode.

- **Checks:** `scripts/check.sh` formats, lints, tests and checks the text rules, and stops at the first failure. It names any tool that is missing before it starts.
- **Install the frontend's packages:** `pnpm -C app install`.
- **Run on the Mac while developing:** from `crates/kata-app`, `../../app/node_modules/.bin/tauri dev`.
- **Build the Mac app:** from `crates/kata-app`, `../../app/node_modules/.bin/tauri build --bundles app -- --profile app`. The app is in `target/app/bundle/macos/Kata.app`.
- **iPhone:** needs Xcode's iOS platform and your Apple team ID in `APPLE_DEVELOPMENT_TEAM`. From `crates/kata-app`, run `../../app/node_modules/.bin/tauri ios init` once, then `tauri ios dev` for a simulator, or `tauri ios build` for a phone. A dev build on a phone would load its pages from this Mac's network address, which the app refuses to navigate to.
- **The screens in a browser:** `pnpm -C app dev` shows them over made-up data.

## Licence

GNU Affero General Public License v3.0 or later. See `LICENSE`.
