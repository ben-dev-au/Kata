# Kata

A local-first flashcard app for code and Markdown, with spaced repetition.

- Cards are written in Markdown, with highlighted code, maths and images.
- Scheduling uses FSRS.
- Built with Rust and Tauri, for macOS and iOS first.
- Your data stays on your devices and syncs through a folder you choose, such as iCloud Drive.

**Status:** early development. Not ready for use.

## Building

Run `scripts/check.sh`. It formats, lints, tests and checks the text rules, and stops at the first failure. It needs Rust (rustup installs the version in `rust-toolchain.toml`) and `cargo-deny` (`cargo install --locked cargo-deny`); it names any tool that is missing before it starts.

## Licence

GNU Affero General Public License v3.0 or later. See `LICENSE`.
