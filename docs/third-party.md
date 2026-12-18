# Third-party software

Written by `scripts/licences.sh` from the Rust and JavaScript packages the apps ship; don't edit it by hand.
Each package is listed under its licence as it declares it. The full texts come with each package.

## Bundled with the apps

- IBM Plex fonts: OFL-1.1, text in `app/static/fonts/LICENSE.txt`.

## Rust crates

### (MIT OR Apache-2.0) AND Unicode-3.0

`unicode-ident`, `unicode-normalization`

### (MIT OR Apache-2.0) AND Unicode-DFS-2016

`finl_unicode`

### 0BSD OR MIT OR Apache-2.0

`adler2`

### Apache-2.0

`borsh-derive`, `sync_wrapper`, `tao`

### Apache-2.0 / MIT

`fnv`

### Apache-2.0 AND MIT

`dpi`

### Apache-2.0 OR MIT

`async-channel`, `atomic-waker`, `autocfg`, `bit-set`, `bit-vec`, `cargo_toml`, `concurrent-queue`, `const-oid`, `ctor`, `equivalent`, `event-listener`, `event-listener-strategy`, `fastrand`, `fearless_simd`, `fearless_simd_macros`, `idna_adapter`, `indexmap`, `libappindicator`, `libappindicator-sys`, `link-section`, `muda`, `parking`, `pin-project-lite`, `portable-atomic`, `portable-atomic-util`, `rustc-hash`, `tauri`, `tauri-build`, `tauri-codegen`, `tauri-macros`, `tauri-plugin`, `tauri-runtime`, `tauri-runtime-wry`, `tauri-utils`, `utf8_iter`, `utf_types`, `uuid`, `window-vibrancy`, `wry`, `zeroize`, `zeroize_derive`

### Apache-2.0 WITH LLVM-exception

`target-lexicon`

### Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT

`linux-raw-sys`, `rustix`, `wasi`, `wasip2`, `wit-bindgen`

### Apache-2.0/MIT

`cesu8`, `dbus`, `libdbus-sys`

### BSD-2-Clause

`comrak`

### BSD-3-Clause

`alloc-no-stdlib`, `alloc-stdlib`, `fsrs`

### BSD-3-Clause AND MIT

`brotli`

### BSD-3-Clause OR MIT OR Apache-2.0

`num_enum`, `num_enum_derive`

### BSD-3-Clause/MIT

`brotli-decompressor`

### CC0-1.0

`notify`

### CC0-1.0 OR MIT-0 OR Apache-2.0

`constant_time_eq`, `dunce`

### ISC

`inotify`, `inotify-sys`, `libloading`

### MIT

`atk`, `atk-sys`, `bincode`, `block2`, `bytes`, `cairo-rs`, `cairo-sys-rs`, `cargo_metadata`, `caseless`, `cfb`, `cfg_aliases`, `combine`, `darling`, `darling_core`, `darling_macro`, `derive_more`, `derive_more-impl`, `dlopen2`, `dlopen2_derive`, `dom_query`, `embed-resource`, `entities`, `fancy-regex`, `fsevent-sys`, `gdk`, `gdk-pixbuf`, `gdk-pixbuf-sys`, `gdk-sys`, `gdkwayland-sys`, `gdkx11`, `gdkx11-sys`, `gio`, `gio-sys`, `glib`, `glib-macros`, `glib-sys`, `gobject-sys`, `gtk`, `gtk-sys`, `gtk3-macros`, `http-body`, `http-body-util`, `hyper`, `hyper-util`, `ico`, `infer`, `javascriptcore-rs`, `javascriptcore-rs-sys`, `kqueue`, `kqueue-sys`, `libm`, `libredox`, `libsqlite3-sys`, `memoffset`, `mio`, `new_debug_unreachable`, `nix`, `objc2`, `objc2-encode`, `objc2-foundation`, `onig`, `onig_sys`, `pango`, `pango-sys`, `peak_alloc`, `phf`, `phf_codegen`, `phf_generator`, `phf_macros`, `phf_shared`, `plist`, `precomputed-hash`, `quick-xml`, `redox_syscall`, `redox_users`, `rsqlite-vfs`, `rusqlite`, `ruzstd`, `schemars`, `schemars_derive`, `serde-wasm-bindgen`, `simd-adler32`, `slab`, `soup3`, `soup3-sys`, `sqlite-wasm-rs`, `sqlite-wasm-vfs`, `strsim`, `synstructure`, `syntect`, `tauri-winres`, `tokio`, `tokio-util`, `tower`, `tower-http`, `tower-layer`, `tower-service`, `tracing`, `tracing-core`, `try-lock`, `twox-hash`, `typed-arena`, `urlpattern`, `version-compare`, `vswhom`, `vswhom-sys`, `want`, `webkit2gtk`, `webkit2gtk-sys`, `webview2-com`, `webview2-com-macros`, `webview2-com-sys`, `winnow`, `winreg`, `x11`, `x11-dl`, `zip`, `zmij`

### MIT OR Apache-2.0

`ammonia`, `android_system_properties`, `anyhow`, `base64`, `bitflags`, `block-buffer`, `borsh`, `bumpalo`, `camino`, `cargo-platform`, `cc`, `cfg-expr`, `cfg-if`, `chacha20`, `chrono`, `cookie`, `core-foundation`, `core-foundation-sys`, `core-graphics`, `core-graphics-types`, `cpufeatures`, `crc32fast`, `crossbeam-channel`, `crossbeam-deque`, `crossbeam-epoch`, `crossbeam-utils`, `crypto-common`, `deranged`, `digest`, `dirs`, `dirs-sys`, `displaydoc`, `dtoa`, `dyn-clone`, `either`, `embed_plist`, `erased-serde`, `errno`, `fdeflate`, `field-offset`, `find-msvc-tools`, `flate2`, `form_urlencoded`, `futures-channel`, `futures-core`, `futures-executor`, `futures-io`, `futures-macro`, `futures-sink`, `futures-task`, `futures-util`, `getrandom`, `glob`, `hashbrown`, `hashlink`, `heck`, `hex`, `html5ever`, `http`, `httparse`, `hybrid-array`, `iana-time-zone`, `iana-time-zone-haiku`, `idna`, `ipnet`, `itertools`, `itoa`, `jni-sys`, `jni-sys-macros`, `js-sys`, `jsonptr`, `keyboard-types`, `libc`, `lock_api`, `log`, `markup5ever`, `memchr-n`, `mime`, `ndarray`, `ndk`, `ndk-context`, `ndk-sys`, `notify-types`, `num-complex`, `num-conv`, `num-integer`, `num-traits`, `once_cell`, `parking_lot`, `parking_lot_core`, `percent-encoding`, `pkg-config`, `png`, `powerfmt`, `proc-macro-crate`, `proc-macro2`, `proptest`, `quote`, `rand`, `rand_core`, `rand_distr`, `rand_xorshift`, `rayon`, `rayon-core`, `ref-cast`, `ref-cast-impl`, `regex`, `regex-automata`, `regex-syntax`, `reqwest`, `rustc_version`, `rustversion`, `scopeguard`, `semver`, `serde`, `serde-untagged`, `serde_core`, `serde_derive`, `serde_derive_internals`, `serde_json`, `serde_repr`, `serde_spanned`, `serde_with`, `serde_with_macros`, `serialize-to-javascript`, `serialize-to-javascript-impl`, `servo_arc`, `sha2`, `shlex`, `siphasher`, `smallvec`, `snafu`, `snafu-derive`, `socket2`, `softbuffer`, `stable_deref_trait`, `string_cache`, `string_cache_codegen`, `swift-rs`, `syn`, `system-deps`, `tao-macros`, `tempfile`, `tendril`, `thiserror`, `thiserror-impl`, `time`, `time-core`, `time-macros`, `toml`, `toml_datetime`, `toml_edit`, `toml_parser`, `toml_writer`, `tray-icon`, `two-face`, `typed-path`, `typeid`, `typenum`, `unarray`, `unicode-segmentation`, `url`, `wasm-bindgen`, `wasm-bindgen-futures`, `wasm-bindgen-macro`, `wasm-bindgen-macro-support`, `wasm-bindgen-shared`, `wasm-streams`, `web-sys`, `web-time`, `web_atoms`, `windows`, `windows-collections`, `windows-core`, `windows-future`, `windows-implement`, `windows-interface`, `windows-link`, `windows-numerics`, `windows-result`, `windows-strings`, `windows-sys`, `windows-targets`, `windows-threading`, `windows-version`, `windows_aarch64_gnullvm`, `windows_aarch64_msvc`, `windows_i686_gnu`, `windows_i686_gnullvm`, `windows_i686_msvc`, `windows_x86_64_gnu`, `windows_x86_64_gnullvm`, `windows_x86_64_msvc`

### MIT OR Apache-2.0 OR LGPL-2.1-or-later

`r-efi`

### MIT OR Apache-2.0 OR Zlib

`raw-window-handle`, `static_vcruntime`

### MIT OR Zlib OR Apache-2.0

`miniz_oxide`

### MIT/Apache-2.0

`bs58`, `core_detect`, `fallible-iterator`, `fallible-streaming-iterator`, `foreign-types`, `foreign-types-macros`, `foreign-types-shared`, `ident_case`, `jni`, `json-patch`, `maplit`, `matrixmultiply`, `quick-error`, `rawpointer`, `rusty-fork`, `vcpkg`, `version_check`, `wait-timeout`, `winapi`, `winapi-i686-pc-windows-gnu`, `winapi-x86_64-pc-windows-gnu`

### MPL-2.0

`cssparser`, `cssparser-macros`, `dtoa-short`, `option-ext`, `selectors`

### Unicode-3.0

`icu_collections`, `icu_locale_core`, `icu_normalizer`, `icu_normalizer_data`, `icu_properties`, `icu_properties_data`, `icu_provider`, `litemap`, `potential_utf`, `tinystr`, `writeable`, `yoke`, `yoke-derive`, `zerofrom`, `zerofrom-derive`, `zerotrie`, `zerovec`, `zerovec-derive`

### Unlicense OR MIT

`aho-corasick`, `byteorder`, `jiff`, `jiff-core`, `jiff-static`, `jiff-tzdb`, `jiff-tzdb-platform`, `memchr`, `winapi-util`

### Unlicense/MIT

`same-file`, `walkdir`

### Zlib

`foldhash`, `zlib-rs`

### Zlib OR Apache-2.0 OR MIT

`bytemuck`, `dispatch2`, `objc2-app-kit`, `objc2-cloud-kit`, `objc2-core-data`, `objc2-core-foundation`, `objc2-core-graphics`, `objc2-core-image`, `objc2-core-location`, `objc2-core-text`, `objc2-exception-helper`, `objc2-io-surface`, `objc2-quartz-core`, `objc2-ui-kit`, `objc2-user-notifications`, `objc2-web-kit`, `safe_arch`, `tinyvec`, `wide`

## JavaScript packages

### (MPL-2.0 OR Apache-2.0)

`dompurify`

### Apache-2.0

`aria-query`, `axobject-query`

### Apache-2.0 OR MIT

`@tauri-apps/api`

### BSD-3-Clause

`moo`

### CC0-1.0

`railroad-diagrams`

### MIT

`@codemirror/autocomplete`, `@codemirror/commands`, `@codemirror/lang-cpp`, `@codemirror/lang-css`, `@codemirror/lang-go`, `@codemirror/lang-html`, `@codemirror/lang-java`, `@codemirror/lang-javascript`, `@codemirror/lang-json`, `@codemirror/lang-markdown`, `@codemirror/lang-python`, `@codemirror/lang-rust`, `@codemirror/lang-sql`, `@codemirror/language`, `@codemirror/lint`, `@codemirror/state`, `@codemirror/streamparser`, `@codemirror/view`, `@jridgewell/gen-mapping`, `@jridgewell/remapping`, `@jridgewell/resolve-uri`, `@jridgewell/sourcemap-codec`, `@jridgewell/trace-mapping`, `@lezer/common`, `@lezer/cpp`, `@lezer/css`, `@lezer/go`, `@lezer/highlight`, `@lezer/html`, `@lezer/java`, `@lezer/javascript`, `@lezer/json`, `@lezer/lr`, `@lezer/markdown`, `@lezer/python`, `@lezer/rust`, `@marijn/find-cluster-break`, `@sveltejs/acorn-typescript`, `@types/estree`, `@types/trusted-types`, `@typescript-eslint/types`, `@wasm-fmt/clang-format`, `@wasm-fmt/gofmt`, `@wasm-fmt/ruff_fmt`, `acorn`, `clsx`, `commander`, `crelt`, `devalue`, `discontinuous-range`, `esm-env`, `esrap`, `is-reference`, `katex`, `locate-character`, `magic-string`, `nearley`, `prettier`, `randexp`, `ret`, `sql-formatter`, `style-mod`, `svelte`, `w3c-keyname`, `zimmerframe`

### Python-2.0

`argparse`
