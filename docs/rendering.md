# Kata rendering

How the `kata-render` crate turns a card field into safe HTML, and what the frontend can rely on.

## The pipeline

One call, `Renderer::render_field(text, clozes)` (or the same on `Renderer::card()` for each field of one card), runs five steps:

1. **Mark clozes** (`cloze.rs`, only when `clozes` is on). Each `{{cN::answer::hint}}` becomes marker characters. Any marker character already in the text, typed or written as an HTML entity, becomes U+FFFD first, so a card can't forge one.
2. **Markdown** (`markdown.rs`, comrak). GitHub-style Markdown: tables, strikethrough, task lists, autolinks, footnotes, maths. A task's checkbox sits in a `label` with the task's first paragraph, so screen readers name it by its text. Maths becomes one marked form (`math.rs`). Link and image addresses lose any cloze markers. Bare addresses are linked by comrak's own rule. A cloze marker ends an address as a space would: where an address runs into a marker, the field is parsed again with a break before that marker (a tab, which ends an address, then a reserved character that marks it as Kata's), and the break is then removed; a card's own tabs stay. Up to four parses in all (the first and three more), since an address inside another's text shows up only once that one ends; in a chain of five or more, the later addresses may stay text. Each parse that only places breaks is dropped before the next, so memory stays that of one parse. An address straight after a marker is linked too, if the source writes it plainly at that very place (no escape or entity). Block quotes nest at most 100 deep.
3. **Highlight code** (`highlight.rs`, syntect with the two-face grammars), inside step 2. The apps use syntect's Oniguruma engine; the web demo can't build it (it's C) and uses the pure-Rust engine, 2 to 4 times slower. Both give the same HTML: `check.sh` runs the render tests on each, golden fingerprint included.
4. **Sanitise** (`sanitise.rs`, ammonia). Everything the card contains passes an explicit allowlist.
   - **Heavy HTML first** (`probe.rs`). Under the HTML standard some HTML costs the sanitiser the square of its length: a tag can make its parser walk every element still open, formatting left open is reopened in every block after it, and its writer (html5ever's) searches on from every `&` in a text to the next `<` or `>`, in text the parser joins across tags it ignores. So before sanitising HTML of 1 KB or more, Kata runs the same parser over it into a tree that only counts what each step would cost, a little at a time, stopping as soon as the cost passes a budget: about 0.15 s of building the tree, or about 0.1 s of the writer's searches. The costs the tree never sees as steps are counted too: attributes compared within a tag, and copied each time formatting is reopened (charged by length); at each formatting tag, the parser's searches of its formatting in play (read from the parser itself, by a walk of every element it holds, which is charged too, though the count after an end tag, no longer than that walk, is not, so pastes holding many open elements stay HTML); attributes merged into the root, whose names the tree copies on every merge; and the sanitiser's climb above each `selectedcontent`. Not yet counted: the list's markers left behind when a table cell or `object` closes; HTML built to pile them up can take a second or more to render, and the time limit below bounds it. The shifting of open elements when formatting is closed out of order is charged by its work (below). And since reading the formatting in play walks every open element, HTML that leaves thousands of elements open and then uses formatting shows as text even when it would be quick to sanitise. HTML slow to parse is rendered again with its raw HTML shown as text, keeping the Markdown and maths; if that is still heavy, or the field is slow to write (text full of `&`), the field shows as plain text, escaped by Kata itself. The probe is an estimate, calibrated by measurement: ordinary HTML of the sizes cards hold stays HTML.
   - **A time limit as backstop** (`clock.rs`). The app may hand the renderer a steady clock (`Renderer::with_clock`, or `Library::time_renders`), because the web has none the renderer can reach. The probe then gets 1 s of a field's 2 s (the sanitiser repeats its parse, in about as long again), checked between chunks; raw HTML still being judged then shows as text, keeping the Markdown. One tag can't be split by a check, so the probe also charges by work the moves of a tag that lets go of formatting out of order over a deep stack (an end tag, or a second `<a>` or `<nobr>`), and judges such a tag before it runs when what the parser holds could cost the whole budget. Measured on the known slow shapes up to about 600 KB, a field stays near 2 s, also with a clock run ten times fast to stand for a slow phone. Comrak, the retry with raw HTML as text, and the sanitiser after a probe that finished are not stopped part way, so larger fields go past it whatever their HTML: on such a phone, about 2.5 s for 1 MB of plain Markdown and 5 s for 2 MB of the heaviest raw HTML. The 256 KB field limit the sync work brings will keep fields well inside it; until then nothing stops a larger field. A field whose raw HTML would show as text anyway (none at all, or only in an image's description) loses nothing when time runs out: it is only judged again by its work. Raw HTML in a hint is the card's like any other, so then it shows as text in the hint too. A field that ran out of time is stored under its version negated: it shows at once as it rendered, and the next launch tries it again, so a stall never keeps HTML as text for good. A field that runs out of time at every launch (a slow device, a field near the limit) is tried, and logged, at every launch, which is how it gets found and fixed. Without a clock (tests, and builds that give none), fields are judged by their work alone, the same on every device.
   - **Reports.** Each field reports how long it took (given a clock), what it showed as text (`Fallback`: nothing, its raw HTML, or all of it) and whether time ran out. The library tells the app's `RenderLog` (`Library::log_renders`) of every stored field that fell back, however quick, or took over 0.5 s, by card and field, with no card text, so each cause can be found and fixed.
   - **Bloated HTML:** HTML over 64 times the field's length and over 1 MB (a table header a thousand columns wide) shows as plain text too, since every card's HTML is stored.
5. **Cloze spans** (`segment.rs`). The markers become `kata-cloze` spans. This step only adds spans it builds itself and removes marker characters.

`Renderer::render(text, clozes)` returns just the HTML.

The same input always gives the same bytes, on every device.

## Clozes: the contract for the frontend

Each run of answer text sits in its own span:

```html
<span class="kata-cloze" data-cloze="2" data-first="" data-hint="capital">Canberra</span>
```

- **`data-cloze`:** the cloze number. To ask cloze 2, hide every span with `data-cloze="2"` and show the others.
- **`data-first`:** on the first span of each occurrence. Put the blank (or the hint) there.
- **`data-hint`:** the hint, on the first span, when the cloze has one. It is plain text.
- **One cloze can be several spans,** when it crosses paragraphs, list items or code tokens. Hide them all.
- **Inside code, line breaks and indentation are hidden too,** so a blank doesn't show the answer's shape.
- **A web address ends where a cloze starts or ends.** `{{c1::https://x.example}}` links the address and wraps the link whole; `https://x.example/{{c1::path}}` links `https://x.example/` and hides `path`. Formatting and punctuation around an address in a cloze work as outside one: `{{c1::**www.a.com**}}` is a bold link.
- **Inline elements are wrapped whole.** An image, link, checkbox, bold word or code token that sits wholly inside a cloze is inside its span, so its address, alt text or tick hides with it.
- **Wrappers nest around maths.** A cloze inside a formula wraps the whole formula. Two clozes in one formula give two nested wrappers; hiding either hides the formula. Around display maths (a `div`) the wrapper is a `div` too, so select on the class, `.kata-cloze`, never on `span`.
- **An empty answer** still gets an empty first span, to mark its place.
- **In the app,** `app/src/card/ask.ts` does this for review and the editor's preview: the asked cloze's first span shows `[hint]` (or `[…]`), its other spans go, and once the answer shows they are marked. The webview's sanitiser keeps the wrapper's class and its three attributes, and only a number from 1 to 65535 in `data-cloze`.

**Rules for what counts as a cloze:**
- A cloze ends at the end of the first run of two or more `}`.
- A new opener abandons an earlier unclosed one. An unclosed cloze stays as text.
- Numbers run from 1 to 65535.
- The hint starts at the last `::`, in prose only. In code and maths, `::` is part of the answer.
- **The answer to type or pick** is what the card shows (`answer.rs`). In prose the cloze's Markdown is removed; in code, maths and blocks of HTML its signs are its own, so `a*b*c` keeps its asterisks. A sign that maths needs a backslash to show, as in `50\%`, is asked for without it. A block of HTML shows maths as it is written too, dollars and all, and only an answer that is all maths is asked for without them (`dollars.rs`). In a block of HTML, what the sanitiser takes out whole, as it does a script, is no part of the answer.
- A hint is plain text. It is made in the last step, after sanitising, so the step that decides a hint stands also drops its tags: formatting, code, links and raw HTML in a hint become their text (`{{c1::answer::*hint*}}` has the hint `hint`, `{{c1::Paris::<b>capital</b> city}}` has the hint `capital city`), and addresses in it are not linked. What the sanitiser removes whole (a script or style, say) is gone from the hint too, and what it unwraps (an `iframe`, say) shows its content as text, as it does anywhere. A soft line break stays in the hint as a line break. Tags are dropped only when they open and close inside the hint. A `::` whose cloze ends inside formatting the hint opened (`{{c1::a::*b}}*`) or past a tag it didn't open (`*{{c1::a::b* c}}`, `<b>z {{c1::a::x</b> y}}`), or past an element with no end tag (a hard line break `<br>`, an image, a checkbox, `<hr>`), maths, an element with an id (a footnote reference, say) or block HTML that ends the paragraph (where there is no paragraph, as in a tight list item, a heading or a table cell, block HTML becomes its text), or that sits in code or maths, can't start a hint: the `::`, the text and its tags stay in the answer, unchanged.

**Clozes that can't be hidden.** A cloze inside an image's alt text, a link address, a comment or a `<style>` block can't become a span. Nor can a cloze whose start or end is lost that way: each marker carries its cloze's place in the field, so the halves of two clozes of one number are never joined around the text between them. Nor can a cloze that Markdown splits by moving part of it: a footnote's text moves to the card's end, so a cloze that opens in the body and closes in a footnote would wrap everything between. A cloze wholly inside one footnote stays. Its prompt still exists, because prompts come from the text alone and never change with the renderer. `Rendered::unhideable` lists these numbers, and `CardDetail::unhideable_clozes` carries them to the editor, which warns.

## Picture cards

A picture card's front is Markdown: its question, then its picture alone on a line, then its boxes, a line each.

```
What is this part?

![A plant cell](media/<hash>.png)

{{c1::image-occlusion:rect:left=.1:top=.2:width=.3:height=.1:name=Nucleus:oi=1}}
{{c2::image-occlusion:ellipse:left=.6:top=.2:rx=.1:ry=.05:name=Vacuole:oi=1}}
```

- **The picture** is the first image alone on a line. Its address has no spaces or brackets.
- **A box** is written as Anki writes a shape, plus `name`, which is Kata's. Places and sizes are parts of the picture's width and height, from 0 to 1. The shapes are `rect`, `ellipse`, `polygon` and `text` (a label).
- **Its number** is the question it is asked in. Boxes with one number are asked together. `c0` asks nothing. `c1,2` is one shape in two questions.
- **`oi=1`** covers the box while another is asked.
- **In a value,** `:`, `\`, `{` and `}` come after a backslash.
- **A box Kata can't read** asks nothing. It stays in the card's text, and the card's page and the editor show it.

`Renderer::render_picture` gives the question's HTML, then:

```html
<div class="kata-picture"><img src="media/<hash>.png" alt="A plant cell"><span class="kata-box" data-box="1" data-form="rect" data-at="10 20 30 10" data-covers="" data-name="Nucleus"></span></div>
```

- **`data-box`:** the box's numbers, a space between. Not there on one that asks nothing.
- **`data-form`:** `rect`, `ellipse`, `polygon` or `text`.
- **`data-at`:** left, top, width and height, as percentages of the picture.
- **`data-turn`:** how far it is turned about its top left corner, in degrees, if it is.
- **`data-points`:** a polygon's corners.
- **`data-covers`:** there when it is covered while another is asked.
- **`data-name`:** what it is, or a label's words.

`crates/kata-render/src/picture.rs` and `app/src/card/picture.ts` read this format alike. One list of cases, `app/src/core/picture-cases.json`, tests both.

## Maths: the contract for the frontend

Maths stays TeX. The frontend typesets each element with KaTeX when it shows the card.

```html
<span class="kata-math" data-math-style="inline">E = mc^2</span>
<div class="kata-math" data-math-style="display">\int_0^1 x^2 \, dx</div>
```

- Inline: `$...$` and `` $`...`$ ``. Display: `$$...$$` (a span) and a ```` ```math ```` block (a div).
- Dollar rules are strict, so `$5 and $10` stays text.
- The TeX is escaped text. Bad TeX is the frontend's to show (KaTeX with `throwOnError: false`).
- **Typeset from the element's `textContent`, with KaTeX's `trust: false`,** and replace the element's content. A card can write its own `kata-math` element holding other allowed markup, and TeX can ask for links (`\href`); with `trust` off neither gets through.

## Code: token classes

A fenced block in a known language becomes:

```html
<pre><code class="language-rust"><span class="tok-keyword">fn</span> ...</code></pre>
```

Ten classes. The frontend styles them, light and dark:

`tok-comment`, `tok-keyword`, `tok-string`, `tok-number`, `tok-function`, `tok-type`, `tok-variable`, `tok-property`, `tok-tag`, `tok-punctuation`.

- **23 languages:** bash, c, cpp, csharp, css, go, html, java, javascript, json, kotlin, lua, markdown, php, python, ruby, rust, sql, swift, toml, tsx, typescript, yaml.
- **Common aliases** work too (`js`, `py`, `rs`, `sh`, `c++`, `yml` and others).
- **An unknown language** gives plain, escaped code with no class.
- Comments, strings and numbers colour their own markers too (`//`, quotes, a decimal point).
- **Each card highlights at most 32 KB of code** (`HIGHLIGHT_ALLOWANCE`), in whole lines, shared by all its blocks in all its fields. Render a card's fields through one `Renderer::card()` to share it; `Renderer::render` treats a field as a card of its own. The slowest grammars (TypeScript, TSX) take about 0.11 s for that much in the apps, and about 0.4 s in the web demo.
- **A line over 1 KB ends highlighting** for the rest of its block (`LONGEST_LINE`): a grammar's time grows with the square of a line's length.
- Code past either limit is plain, escaped text; clozes in it still work.

## The allowlist

Only these survive sanitising:

- **Tags:** a, abbr, b, blockquote, br, code, dd, del, details, div, dl, dt, em, h1 to h6, hr, i, img, input, ins, kbd, label, li, mark, ol, p, pre, q, s, samp, section, small, span, strong, sub, summary, sup, table, tbody, td, tfoot, th, thead, tr, u, ul, var.
- **Attributes:** `lang` and `dir` anywhere; `href`, `title`, `id` on links; `src`, `alt`, `title`, `width`, `height` on images; `checked`, `disabled` on checkboxes; `title` on abbreviations; `start` on lists; `align` on table cells; `id` on list items and footnote marks; `data-math-style` on maths elements.
- **Classes:** the token classes and `kata-math` on spans, `kata-math` on divs, `language-<name>` on code.
- **Links:** `https:`, `http:` and `mailto:` only, with `rel="noopener noreferrer nofollow"`.
- **Images:** the deck's own media only (relative addresses), so a shared deck can't track who studies it or load content from elsewhere. Any address with a scheme (`https:`, `http:`, `data:`) is dropped. Addresses that start at the root (`/x`, which the app itself would answer) or name another host without a scheme (`//host`), or the same written with spaces, tabs or backslashes, are dropped, and so is any address holding a control character, since browsers skip those.
- **Ids** get a `kata-` prefix, and in-page `#` links follow them, read as a browser reads them (spaces around them ignored). Two rules for the frontend: its own element ids never start with `kata-`, and when several cards share one page (a list of cards), each card's HTML sits in its own scope (a shadow root), since footnote ids repeat from card to card.
- **Removed with their content:** script, style, template, textarea, title, noscript.

A `kata-cloze` class written into a card is removed, so a card can't fake a cloze.

**An attribute holding a cloze is removed whole** (an address, alt text, a title). Cloze markers come out after sanitising, so the value would otherwise change after it was checked: `java{{c1::}}script:` would join up into `javascript:`. The cloze is reported as one that can't be hidden.

## `RENDER_VERSION`

The HTML is cached per card in the core (see the data model). Each stored render carries the version that made it.

**Raise `RENDER_VERSION` by one whenever any input would render differently.** For example: a new Markdown extension, a highlighter or grammar update, an allowlist change, or a change to the cloze markup.

A dependency upgrade (comrak, ammonia, syntect, two-face) counts too. The test `changed_html_raises_the_version` pins a fingerprint of every golden card's HTML to the version, so HTML that changes without a raise fails the checks. Raise the version and add a line to `RENDERED_BY`, which keeps one line per version, each a raise of one. Never edit a line already there: the test can't tell an edited line from a new one, so review checks that past lines stay as they were.

After an update, older renders still read correctly: the core renders them on the fly. `Library::stale_renders` counts them and `Library::rerender(limit)` redoes them in small batches when the app is idle. Cards from an import or a large sync wait for the same batches (see the architecture doc).

## Performance

- `cargo run --release -p kata-render --example render_bench` renders 35,000 made-up cards and every golden card. Budget: 1 s. Measured: about 0.2 s on an M1 Max.
- The first block in each language loads its grammar once per app run (about 15 to 250 ms).
- `cargo run -p kata-render --example render_preview` writes every golden card into one HTML page to look at.
