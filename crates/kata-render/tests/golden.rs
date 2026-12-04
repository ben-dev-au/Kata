// SPDX-License-Identifier: AGPL-3.0-or-later
//! Each `golden/*.md` renders to exactly the `*.html` beside it.
//! `KATA_UPDATE_GOLDEN=1 cargo test -p kata-render --test golden` rewrites
//! them; review the diff by eye before committing.

use kata_render::Renderer;
use std::fs;
use std::path::Path;

#[test]
fn every_golden_card_renders_as_expected() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let update = std::env::var_os("KATA_UPDATE_GOLDEN").is_some();
    let renderer = Renderer::new();
    let mut checked = 0;
    let mut failures = Vec::new();
    let mut paths: Vec<_> = fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()).collect();
    paths.sort();
    for md in paths.into_iter().filter(|p| p.extension().is_some_and(|e| e == "md")) {
        let source = fs::read_to_string(&md).unwrap();
        let clozes = md.file_name().unwrap().to_string_lossy().starts_with("cloze");
        let html = renderer.render(&source, clozes);
        let expected_path = md.with_extension("html");
        if update {
            fs::write(&expected_path, &html).unwrap();
        } else {
            match fs::read_to_string(&expected_path) {
                Ok(expected) if expected == html => {}
                Ok(expected) => {
                    failures.push(format!("{}:\n--- expected\n{expected}\n--- got\n{html}", md.display()));
                }
                Err(_) => failures.push(format!("{}: no expected HTML yet", md.display())),
            }
        }
        checked += 1;
    }
    assert!(checked >= 8, "expected at least 8 golden cards, found {checked}");
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}
