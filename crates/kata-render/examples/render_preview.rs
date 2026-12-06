// SPDX-License-Identifier: AGPL-3.0-or-later
//! Render every golden card into one HTML page to look at: plain styles for
//! the token classes (light and dark), maths typeset with `KaTeX`, and, on
//! cloze cards, a switch between each question and the answer.
//!
//! Run with `cargo run -p kata-render --example render_preview [-- <output>]`.
//! Without an output path, write into the design mockups folder of the
//! private `dev` checkout inside the workspace root (git-ignored).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use kata_render::{Renderer, cloze_numbers};

const KATEX: &str = "https://cdn.jsdelivr.net/npm/katex@0.19.1/dist";
const KATEX_JS_SRI: &str = "sha384-a1WQdjRj162i159OYq041X6I4K8NenkrI09LlPmiHg0YOb7CR+wJOraXwK9abpnE";
const KATEX_CSS_SRI: &str = "sha384-WwGtaC6ywCHxA5cstpj/3+xIZvTez8dq2IcBQaXRkenHZ7FVVq1ZROtURwfbtTlG";

const STYLE: &str = r#"
:root { color-scheme: light dark; --bg: #f7f7f5; --card: #fff; --text: #1d1d1f; --muted: #6b6b70; --line: #e2e2e0;
  --code-bg: #f2f2ef; --blank: #e8e6f8;
  --comment: #7a7a80; --keyword: #a3238e; --string: #1d7a3a; --number: #b04a00; --function: #2457c5;
  --type: #0f7a86; --variable: #1d1d1f; --property: #5b4bb7; --tag: #b0243a; --punctuation: #6b6b70; }
:root.dark { --bg: #161618; --card: #202023; --text: #ececee; --muted: #9a9aa0; --line: #333338;
  --code-bg: #2a2a2e; --blank: #3a3560;
  --comment: #8b8b92; --keyword: #e08ad2; --string: #8fd19e; --number: #f0a868; --function: #8ab4ff;
  --type: #6fd3dc; --variable: #ececee; --property: #b7a8ff; --tag: #ff8f9f; --punctuation: #a0a0a8; }
body { background: var(--bg); color: var(--text); font: 16px/1.5 system-ui, sans-serif; margin: 0; padding: 2rem; }
header { display: flex; gap: 1rem; align-items: baseline; max-width: 52rem; margin: 0 auto 1.5rem; }
header p { color: var(--muted); margin: 0; flex: 1; }
article { background: var(--card); border: 1px solid var(--line); border-radius: 12px; max-width: 52rem;
  margin: 0 auto 1.25rem; padding: 1rem 1.5rem; }
article h2 { font-size: .85rem; font-weight: 600; color: var(--muted); margin: 0 0 .5rem; letter-spacing: .02em; }
.switch { display: flex; gap: .4rem; flex-wrap: wrap; margin-bottom: .5rem; }
button { font: inherit; font-size: .85rem; border: 1px solid var(--line); background: var(--bg); color: var(--text);
  border-radius: 8px; padding: .2rem .7rem; cursor: pointer; }
button[aria-pressed="true"] { background: var(--text); color: var(--card); }
pre { background: var(--code-bg); border-radius: 8px; padding: .75rem 1rem; overflow-x: auto; }
code { background: var(--code-bg); border-radius: 4px; padding: .05rem .3rem; font-size: .9em; }
pre code { padding: 0; background: none; }
table { border-collapse: collapse; } td, th { border: 1px solid var(--line); padding: .3rem .6rem; }
a { color: inherit; text-decoration-color: var(--muted); text-underline-offset: .15em; }
a:hover { text-decoration-color: currentColor; }
img { max-width: 100%; }
li:has(> input[type=checkbox]) { list-style: none; margin-left: -1.2em; }
input[type=checkbox] { appearance: none; width: 1.1em; height: 1.1em; margin: 0 .5em 0 0; vertical-align: -.18em;
  border: 1.5px solid var(--text); border-radius: .35em; background: transparent; display: inline-grid;
  place-content: center; }
input[type=checkbox]:checked::after { content: ""; width: .28em; height: .56em; margin-top: -.12em;
  border: solid var(--text); border-width: 0 .14em .14em 0; transform: rotate(45deg); }
.note { color: var(--muted); font-size: .85rem; margin: 0 0 .5rem; }
.tok-comment { color: var(--comment); font-style: italic; } .tok-keyword { color: var(--keyword); }
.tok-string { color: var(--string); } .tok-number { color: var(--number); } .tok-function { color: var(--function); }
.tok-type { color: var(--type); } .tok-variable { color: var(--variable); } .tok-property { color: var(--property); }
.tok-tag { color: var(--tag); } .tok-punctuation { color: var(--punctuation); }
.kata-cloze { background: var(--blank); border-radius: 3px; }
.kata-cloze.hide { font-size: 0; background: none; }
.kata-cloze.hide .katex { display: none; }
.kata-cloze.hide[data-first]::after { content: "[" attr(data-blank) "]"; font-size: 1rem; background: var(--blank);
  border-radius: 3px; padding: 0 .3rem; color: var(--muted); }
div.kata-math { margin: .75rem 0; }
"#;

const SCRIPT: &str = r"
// Without KaTeX (offline, say), maths stays as its TeX source and the
// controls below still work.
if (window.katex) {
  document.querySelectorAll('.kata-math').forEach(el => {
    katex.render(el.textContent, el, { displayMode: el.dataset.mathStyle === 'display', throwOnError: false });
  });
}
document.querySelectorAll('.kata-cloze[data-first]').forEach(el => { el.dataset.blank = el.dataset.hint || '...'; });
document.querySelectorAll('.switch').forEach(bar => {
  const card = bar.closest('article');
  bar.addEventListener('click', e => {
    const b = e.target.closest('button'); if (!b) return;
    bar.querySelectorAll('button').forEach(x => x.setAttribute('aria-pressed', x === b));
    card.querySelectorAll('.kata-cloze').forEach(s => s.classList.toggle('hide', s.dataset.cloze === b.dataset.ask));
  });
});
document.getElementById('theme').addEventListener('click', () => document.documentElement.classList.toggle('dark'));
if (matchMedia('(prefers-color-scheme: dark)').matches) document.documentElement.classList.add('dark');
";

/// Read every golden card in name order: (name, Markdown, clozes on).
fn golden() -> Vec<(String, String, bool)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let mut cards: Vec<_> = std::fs::read_dir(dir)
        .expect("the golden folder")
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            (path.extension()? == "md").then(|| {
                let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                let clozes = name.starts_with("cloze");
                (name, std::fs::read_to_string(&path).unwrap_or_default(), clozes)
            })
        })
        .collect();
    cards.sort();
    cards
}

/// Build the page. Card names are file stems (letters and underscores), so
/// they need no escaping.
fn page(renderer: &Renderer) -> String {
    let mut html = String::new();
    let _ = write!(
        html,
        r#"<!DOCTYPE html>
<html lang="en-AU"><head><meta charset="utf-8"><title>Kata: rendered cards</title>
<meta name="viewport" content="width=device-width, initial-scale=1">
<link rel="stylesheet" href="{KATEX}/katex.min.css" integrity="{KATEX_CSS_SRI}" crossorigin="anonymous">
<style>{STYLE}</style></head><body>
<header><h1>Rendered cards</h1><p>Every golden card, as kata-render {version} writes it. Maths is typeset here with KaTeX, as the app's frontend will.</p><button id="theme">Light / dark</button></header>
"#,
        version = kata_render::RENDER_VERSION,
    );
    for (name, text, clozes) in golden() {
        let _ = write!(html, "<article><h2>{name}</h2>");
        if let Some(note) = note(&name) {
            let _ = write!(html, r#"<p class="note">{note}</p>"#);
        }
        if clozes {
            html.push_str(r#"<div class="switch"><button aria-pressed="true" data-ask="">Answer</button>"#);
            for n in cloze_numbers(&text) {
                let _ = write!(html, r#"<button aria-pressed="false" data-ask="{n}">Ask c{n}</button>"#);
            }
            html.push_str("</div>");
        }
        html.push_str(&renderer.render(&text, clozes));
        html.push_str("</article>\n");
    }
    let _ = write!(
        html,
        r#"<script src="{KATEX}/katex.min.js" integrity="{KATEX_JS_SRI}" crossorigin="anonymous"></script>
<script>{SCRIPT}</script></body></html>
"#
    );
    html
}

fn default_output() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dev/docs/design/mockups/2026-12-04-rendered-cards.html")
}

/// What a reader of the preview should know about a card that looks wrong
/// on purpose.
fn note(name: &str) -> Option<&'static str> {
    match name {
        "links_images" => Some(
            "No images show here, by design: the remote ones are never loaded, so cards work offline and no \
             server learns who is studying; the local one is the card's own media file, which the app supplies.",
        ),
        _ => None,
    }
}

fn main() -> ExitCode {
    let output = std::env::args().nth(1).map_or_else(default_output, PathBuf::from);
    // A bare file name's folder is the current one.
    let folder = output.parent().map(|p| if p.as_os_str().is_empty() { Path::new(".") } else { p });
    if !folder.is_some_and(Path::is_dir) {
        eprintln!("No folder for {}; pass an output path.", output.display());
        return ExitCode::FAILURE;
    }
    match std::fs::write(&output, page(&Renderer::new())) {
        Ok(()) => {
            println!("Wrote {}", output.display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("Couldn't write {}: {e}", output.display());
            ExitCode::FAILURE
        }
    }
}
