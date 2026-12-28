# Kata

Flashcards for code and Markdown, with spaced repetition.

- **Cards in Markdown:** highlighted code, maths, images and clozes.
- **Picture cards:** cover the parts of a picture, and name them from memory.
- **Five ways to study:** flip, type the answer, multiple choice, match, or cram.
- **Smart timing:** FSRS picks the day to show each card again.
- **Import:** from Anki, Mochi, Obsidian, spreadsheets and [more](docs/import.md).
- **Yours:** no account. Cards stay on your devices, and sync through a folder you choose.

**Status:** early development, for Mac and iPhone. There's no download yet, so you build it yourself.

## Build it

Pick one:

- [Try the screens](#try-the-screens) in a browser. The quickest.
- [Mac app](#mac-app)
- [iPhone app](#iphone-app)

### Get the tools

| Tool | For | How to get it |
|---|---|---|
| Apple's command line tools | Everything | `xcode-select --install` |
| Node, the current LTS | Everything | [nodejs.org](https://nodejs.org) |
| pnpm | Everything | [pnpm.io/installation](https://pnpm.io/installation) |
| Rust | Mac and iPhone | [rustup.rs](https://rustup.rs) (it picks the right version by itself) |
| Xcode | iPhone | The App Store |
| Homebrew | iPhone | [brew.sh](https://brew.sh) |

### Get the code

```sh
git clone https://github.com/ben-dev-au/Kata.git
cd Kata
pnpm -C app install
```

Run every command below from this `Kata` folder.

### Try the screens

```sh
pnpm -C app dev
```

Open <http://localhost:1420>. The decks are made up, and nothing is saved.

### Mac app

```sh
cd crates/kata-app
../../app/node_modules/.bin/tauri build --bundles app --config tauri.bundle.conf.json -- --profile app
cd ../..
open target/app/bundle/macos/Kata.app
```

The first build is slow. Later ones are quicker.

To keep Kata, drag `Kata.app` from `target/app/bundle/macos` into Applications.

### iPhone app

You need an iPhone on iOS 17 or later, its cable, and an Apple Account. A free account works.

**1. Set up Xcode** (once)

1. Run `sudo xcode-select -s /Applications/Xcode.app`.
2. Open Xcode. If it offers to install **iOS**, say yes.
3. In **Settings › Accounts**, add your Apple Account.
4. Choose **Manage Certificates**, then **+**, then **Apple Development**.

**2. Set up the iPhone** (once)

1. Connect it by cable, unlock it, and tap **Trust**.
2. Turn on **Settings › Privacy & Security › Developer Mode**. If it isn't there, open **Window › Devices and Simulators** in Xcode, then look again.

**3. Build**

Change the first two lines to your own:

- **Team ID:** 10 letters and numbers. In the Keychain Access app, open your **Apple Development** certificate. It's the **Organisational Unit**.
- **App ID:** any name nobody else uses, such as `com.yourname.kata`.

```sh
export APPLE_DEVELOPMENT_TEAM="your team ID"
export APP_ID='{"identifier":"com.yourname.kata"}'
cd crates/kata-app
../../app/node_modules/.bin/tauri ios init --config "$APP_ID"
../../app/node_modules/.bin/tauri ios build --config "$APP_ID" --export-method debugging
cd ../..
```

**4. Install**

The first command shows your iPhone's name. Put it in the second.

```sh
xcrun devicectl list devices
xcrun devicectl device install app --device "My iPhone" crates/kata-app/gen/apple/build/arm64/Kata.ipa
```

**5. Open it**

The first time, the iPhone must trust you: **Settings › General › VPN & Device Management**, tap your account, then **Trust**.

With a free account, Kata stops opening after 7 days. Do steps 3 and 4 again: your cards are still there.

**If it stops**

| It says | Do this |
|---|---|
| Your team has no devices | Run `open crates/kata-app/gen/apple/kata-app.xcodeproj`. Pick your iPhone at the top of the window, then your team under **Signing & Capabilities**. Build again. |
| The device was locked | Unlock the iPhone, and keep it unlocked. |

## Use it with other apps

Kata works with AnkiConnect apps (such as Yomitan), assistants (such as Claude Desktop) and its own `kata` command, all on this computer only.

- **While Kata is open:** they're blocked until you turn on **Settings › Connections**.
- **While Kata is closed:** assistants you've set up and the `kata` command open your cards directly. AnkiConnect apps need Kata open.

Setup and safety rules: [the local API](docs/api.md).

## Work on the code

- **Run the Mac app as you edit:** from `crates/kata-app`, `../../app/node_modules/.bin/tauri dev`. It opens your real library.
- **Run it in an iPhone simulator:** from `crates/kata-app`, `../../app/node_modules/.bin/tauri ios dev` (after `ios init`, above). This doesn't work on a real iPhone.
- **See other made-up libraries:** add one of these to the browser address, such as `localhost:1420/?library=large`.

  | Name | Shows |
  |---|---|
  | `large` | 35,000 cards |
  | `wide` | 500 decks |
  | `resting` | Nothing due |
  | `empty` | No decks |
  | `new` | First launch |

- **Build only the `kata` command:** `cargo build -p kata-cli --release`, then `target/release/kata --help`.
- **Run every check:** `scripts/check.sh`. It needs Xcode, Python 3.14 or later, and these, once:

  ```sh
  cargo install --locked cargo-deny
  rustup target add aarch64-apple-ios-sim
  pnpm -C app exec playwright install chromium webkit
  ```

More: [contributing](CONTRIBUTING.md), [how Kata is built](docs/architecture.md), [security](SECURITY.md).

## Where your cards are

On a Mac: `~/Library/Application Support/au.ben-dev.kata/`. Deleting the app leaves them there.

## Licence

GNU Affero General Public License v3.0 or later. See [LICENSE](LICENSE).
