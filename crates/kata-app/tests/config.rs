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

#[test]
fn capabilities_allow_only_kata_commands() {
    let capability = read("capabilities/default.json");
    let permissions = capability["permissions"].as_array().expect("a permissions list");
    assert_ne!(permissions.len(), 0);
    for permission in permissions {
        let name = permission.as_str().expect("plain permission names, no scoped ones");
        let allowed = ["core:default", "log:default"].contains(&name)
            || name
                .strip_prefix("allow-")
                .is_some_and(|command| KATA_COMMANDS.contains(&command.replace('-', "_").as_str()));
        assert!(allowed, "{name} is not Kata's own");
    }
    assert_eq!(capability["windows"], serde_json::json!(["main"]));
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
    assert_eq!(directive("default-src"), "'self'");
    assert_eq!(directive("script-src"), "'self'");
    assert_eq!(directive("object-src"), "'none'");
    assert_eq!(directive("base-uri"), "'none'");
    assert_eq!(directive("form-action"), "'none'");
    assert_eq!(directive("frame-src"), "'none'");
    for name in ["style-src", "img-src", "font-src", "connect-src"] {
        let sources = directive(name);
        assert!(!sources.is_empty(), "{name} is set");
        for source in sources.split_whitespace() {
            // Tauri's own bridge: a custom scheme, or this address where the
            // system has none (Windows, Android).
            let bridge = name == "connect-src" && ["ipc:", "http://ipc.localhost"].contains(&source);
            assert!(bridge || (!source.starts_with("http") && source != "*"), "{name}: {source}");
        }
    }
    assert!(!csp.contains("unsafe"), "no unsafe-inline or unsafe-eval");
    assert_eq!(security["dangerousDisableAssetCspModification"], Value::Null);
    assert_eq!(config["app"]["withGlobalTauri"], Value::Bool(false));
    assert_eq!(security["freezePrototype"], Value::Bool(true));
}

#[test]
fn bundle_id_is_kata_s() {
    assert_eq!(read("tauri.conf.json")["identifier"], "au.ben-dev.kata");
}
