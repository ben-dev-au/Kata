// SPDX-License-Identifier: AGPL-3.0-or-later
//! The webview is untrusted: what it may call and load is fixed in two
//! config files, checked here so a loosening never goes unnoticed.

use serde_json::Value;

fn read(path: &str) -> Value {
    let full = format!("{}/{path}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(&full).unwrap_or_else(|e| panic!("{full}: {e}"))).unwrap()
}

/// The commands Kata itself registers; a permission `allow-<command>` per
/// command is generated at build time.
const KATA_COMMANDS: &[&str] = kata_app::COMMANDS;

/// What the build compiled the webview's capabilities to: every file in
/// `capabilities/` and any written inline in `tauri.conf.json`, merged. The
/// build script writes it before the tests are compiled.
const COMPILED: &str = "gen/schemas/capabilities.json";

#[test]
fn capabilities_allow_only_kata_commands() {
    let compiled = read(COMPILED);
    let capabilities = compiled.as_object().expect("capabilities by name");
    assert_eq!(capabilities.keys().collect::<Vec<_>>(), ["default"], "one capability, Kata's own");
    let capability = &capabilities["default"];
    let permissions = capability["permissions"].as_array().expect("a permissions list");
    let mut names: Vec<&str> =
        permissions.iter().map(|p| p.as_str().expect("plain permission names, no scoped ones")).collect();
    names.sort_unstable();
    let mut expected: Vec<String> =
        KATA_COMMANDS.iter().map(|c| format!("allow-{}", c.replace('_', "-"))).collect();
    expected.sort_unstable();
    // Only Kata's commands: none of Tauri's own (menus, paths, windows),
    // which a tricked webview could use against the user.
    assert_eq!(names, expected);
    assert_eq!(capability["windows"], serde_json::json!(["main"]));
    assert_eq!(capability["local"], Value::Bool(true));
    assert!(capability.get("remote").is_none(), "no remote origin may call commands");
}

#[test]
fn csp_allows_no_remote_or_inline_script() {
    let config = read("tauri.conf.json");
    let security = &config["app"]["security"];
    let csp = security["csp"].as_str().expect("a CSP string");
    let directive = |name: &str| {
        csp.split(';')
            .map(str::trim)
            .find_map(|d| d.strip_prefix(name))
            .map_or_else(String::new, |sources| sources.trim().to_owned())
    };
    // Only the directives named here: another (`script-src-elem`, say)
    // could widen what these allow.
    let known = [
        "default-src",
        "script-src",
        "style-src",
        "img-src",
        "font-src",
        "connect-src",
        "object-src",
        "base-uri",
        "form-action",
        "frame-src",
    ];
    for d in csp.split(';').map(str::trim).filter(|d| !d.is_empty()) {
        let name = d.split_whitespace().next().unwrap_or_default();
        assert!(known.contains(&name), "unchecked directive {name}");
    }
    assert_eq!(directive("default-src"), "'self'");
    // WebAssembly may compile (the code formatters, decision 54); script
    // text still can't run.
    assert_eq!(directive("script-src"), "'self' 'wasm-unsafe-eval'");
    assert_eq!(directive("object-src"), "'none'");
    assert_eq!(directive("base-uri"), "'none'");
    assert_eq!(directive("form-action"), "'none'");
    assert_eq!(directive("frame-src"), "'none'");
    // Only the app's own files, so a card can't load anything from a site
    // (a bare host such as `cards.example` is remote too).
    for name in ["style-src", "font-src"] {
        assert_eq!(directive(name), "'self'", "{name}");
    }
    // Images also from the library's own, through the `kata-media` scheme,
    // or this address where the system has no custom schemes.
    assert_eq!(directive("img-src"), "'self' kata-media: http://kata-media.localhost");
    // Tauri's own bridge (a custom scheme, or this address where the system
    // has none: Windows, Android); the app's own files (the formatters'
    // WebAssembly); and the one file clang-format downloads, checked against
    // its pinned hash, at the version the app pins.
    let connect_src = directive("connect-src");
    let mut connect: Vec<&str> = connect_src.split_whitespace().collect();
    connect.sort_unstable();
    let download = "https://cdn.jsdelivr.net/npm/@wasm-fmt/clang-format@23.1.6/clang-format.wasm";
    assert_eq!(connect, ["'self'", "http://ipc.localhost", download, "ipc:"], "connect-src");
    let version = kata_app::formatter_store::CLANG_FORMAT
        .file
        .trim_start_matches("clang-format-")
        .trim_end_matches(".wasm");
    assert!(download.contains(&format!("@{version}/")), "the policy's download is the pinned version");
    let unsafe_sources: Vec<&str> =
        csp.split([' ', ';']).filter(|s| s.contains("unsafe") && *s != "'wasm-unsafe-eval'").collect();
    assert_eq!(unsafe_sources, Vec::<&str>::new(), "no unsafe-inline or unsafe-eval");
    // The development build's policy shows images and runs WebAssembly the same way.
    let dev = security["devCsp"].as_str().expect("a development CSP string");
    assert!(dev.contains("img-src 'self' kata-media: http://kata-media.localhost;"), "{dev}");
    assert!(dev.contains("script-src 'self' 'wasm-unsafe-eval';"), "{dev}");
    assert_eq!(security["dangerousDisableAssetCspModification"], Value::Null);
    assert_eq!(config["app"]["withGlobalTauri"], Value::Bool(false));
    assert_eq!(security["freezePrototype"], Value::Bool(true));
}

#[test]
fn bundle_id_is_kata_s() {
    assert_eq!(read("tauri.conf.json")["identifier"], "au.ben-dev.kata");
}

/// Every command `handlers.rs` registers has its permission, and nothing else
/// does: a command left out of `COMMANDS` is refused in the built app,
/// which no page test (all on the made-up library) would see.
#[test]
fn every_registered_command_is_permitted() {
    let path = format!("{}/src/handlers.rs", env!("CARGO_MANIFEST_DIR"));
    let source = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let start = source.find("generate_handler![").expect("the handler list") + "generate_handler![".len();
    let list = &source[start..start + source[start..].find(']').expect("the list's end")];
    let mut registered: Vec<&str> = list
        .split(',')
        .map(|name| name.trim().rsplit("::").next().unwrap_or_default())
        .filter(|name| !name.is_empty())
        .collect();
    registered.sort_unstable();
    let mut permitted = KATA_COMMANDS.to_vec();
    permitted.sort_unstable();
    assert_eq!(registered, permitted);
}
