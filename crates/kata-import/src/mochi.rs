// SPDX-License-Identifier: AGPL-3.0-or-later
//! Mochi's `.mochi` files, written from the format: a zip of `data.json`
//! (Transit JSON, newer) or `data.edn` (older), and the attachments by
//! name. Read into the same [`Package`] as an Anki file, so one plan serves
//! both. Mochi writes Markdown already; its own syntax is converted later.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::rc::Rc;

use crate::edn::{self, Value};
use crate::{
    ImportError, Limits, MediaEntry, Note, NoteType, Package, PackageFiles, SourceCard, SourceKind,
    SourceReview, SourceState, Template, transit,
};

const DATA_FILES: [&str; 2] = ["data.json", "data.edn"];
/// Mochi's answers say only remembered or not: Good or Again.
const REMEMBERED: u8 = 3;
const FORGOTTEN: u8 = 1;
/// Anki's kind for a review answer; Mochi has no learning steps.
const REVIEW: u8 = 1;
/// The note types every file has: a card split at `---`, and one with hidden text.
const PLAIN: i64 = 1;
const HIDDEN: i64 = 2;

fn not_mochi() -> ImportError {
    ImportError::Unsupported("This file isn't a Mochi export.".into())
}

/// Reads the Mochi file at `path`; its attachments stay in the zip, to be
/// read by entry with [`PackageFiles::open_attachments`].
///
/// # Errors
///
/// [`ImportError`] when the file isn't Mochi's, breaks a limit, or is damaged.
pub fn read(path: &Path, limits: &Limits) -> Result<Package, ImportError> {
    let mut files = PackageFiles::open_attachments(path, limits).map_err(|e| match e {
        ImportError::NotAPackage => not_mochi(),
        other => other,
    })?;
    let mut bytes = Vec::new();
    let data = if files.unpack("data.json", &mut bytes, limits.text_bytes)?.is_some() {
        let json: serde_json::Value = serde_json::from_slice(&bytes)
            .map_err(|e| ImportError::Damaged(format!("its data isn't JSON: {e}")))?;
        // Its cache codes may stand for as much as an entry may unpack to.
        let budget = (bytes.len() as u64).saturating_mul(limits.ratio).min(limits.text_bytes);
        transit::decode(&json, budget)?
    } else if files.unpack("data.edn", &mut bytes, limits.text_bytes)?.is_some() {
        edn::parse(
            std::str::from_utf8(&bytes).map_err(|_| ImportError::Damaged("its data isn't UTF-8".into()))?,
        )?
    } else {
        return Err(not_mochi());
    };
    drop(bytes);
    let mut package = Builder::new(limits).build(&data)?;
    package.media = files
        .entries()
        .into_iter()
        .filter(|(name, _)| !DATA_FILES.contains(&name.as_str()) && !name.ends_with('/'))
        .map(|(name, size)| {
            let shown = name.rsplit('/').next().unwrap_or(&name).to_string();
            (shown, MediaEntry { entry: name, size })
        })
        .collect();
    package.name = path.file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    Ok(package)
}

/// A Mochi template: its fields in order, and which of them each side shows.
struct Tpl {
    type_id: i64,
    /// Each field's id, as cards key their values.
    field_ids: Vec<String>,
}

struct Builder<'a> {
    limits: &'a Limits,
    package: Package,
    /// Mochi's deck ids to ours.
    decks: HashMap<String, i64>,
    templates: HashMap<String, Tpl>,
}

fn key(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str).map(str::to_string)
}

impl<'a> Builder<'a> {
    fn new(limits: &'a Limits) -> Builder<'a> {
        let mut types = BTreeMap::new();
        types.insert(
            PLAIN,
            NoteType {
                name: "Card (front --- back)".into(),
                fields: vec!["Front".into(), "Back".into()],
                templates: vec![Template {
                    name: "Card".into(),
                    front: "{{Front}}".into(),
                    back: "{{Back}}".into(),
                }],
                css: String::new(),
                cloze: false,
            },
        );
        types.insert(
            HIDDEN,
            NoteType {
                name: "Card with hidden text".into(),
                fields: vec!["Text".into(), "Back".into()],
                templates: vec![Template {
                    name: "Card".into(),
                    front: "{{cloze:Text}}".into(),
                    back: "{{Back}}".into(),
                }],
                css: String::new(),
                cloze: true,
            },
        );
        Builder {
            limits,
            package: Package {
                source: SourceKind::Mochi,
                name: String::new(),
                decks: BTreeMap::new(),
                types,
                notes: Vec::new(),
                cards: Vec::new(),
                reviews: Vec::new(),
                media: BTreeMap::new(),
                skipped: Vec::new(),
            },
            decks: HashMap::new(),
            templates: HashMap::new(),
        }
    }

    fn build(mut self, data: &Value) -> Result<Package, ImportError> {
        if !matches!(data, Value::Map(_)) {
            return Err(not_mochi());
        }
        let decks = data.get("decks").map_or(&[][..], Value::items);
        self.decks(decks);
        for t in data.get("templates").map_or(&[][..], Value::items) {
            self.template(t);
        }
        for deck in decks {
            let id = key(deck.get("id"));
            for card in deck.get("cards").map_or(&[][..], Value::items) {
                let in_deck = key(card.get("deck-id")).or_else(|| id.clone());
                self.card(card, in_deck.as_deref())?;
            }
        }
        for card in data.get("cards").map_or(&[][..], Value::items) {
            self.card(card, key(card.get("deck-id")).as_deref())?;
        }
        Ok(self.package)
    }

    /// Each deck's path, through its parents; a loop stops where it repeats.
    /// A deck nested deeper than the library allows sits at the deepest
    /// level, under its top ancestors. Each deck's top levels are worked out
    /// once and shared, so a long chain of decks reads in linear time.
    fn decks(&mut self, decks: &[Value]) {
        let ids: Vec<String> = decks
            .iter()
            .enumerate()
            .map(|(i, d)| key(d.get("id")).unwrap_or_else(|| format!("#{i}")))
            .collect();
        let by_id: HashMap<&str, usize> = ids.iter().enumerate().map(|(i, id)| (id.as_str(), i)).collect();
        let name = |i: usize| {
            decks[i]
                .get("name")
                .and_then(Value::as_str)
                .filter(|n| !n.trim().is_empty())
                .unwrap_or("Untitled")
        };
        let parent = |i: usize| key(decks[i].get("parent-id")).and_then(|p| by_id.get(p.as_str()).copied());
        // Each deck's path cut to the levels a deck under it keeps.
        let top = kata_core::MAX_DECK_LEVELS - 1;
        let mut tops: Vec<Option<Rc<Vec<String>>>> = vec![None; decks.len()];
        // The levels each deck sits under, once known.
        let mut under: Vec<Option<Rc<Vec<String>>>> = vec![None; decks.len()];
        let path_under = |above: Option<&Rc<Vec<String>>>, i: usize| {
            let mut path = above.map_or_else(Vec::new, |a| a.as_ref().clone());
            path.push(name(i).to_string());
            path
        };
        for start in 0..decks.len() {
            // Walk up to a deck already done, the top, or a repeat.
            let mut chain = Vec::new();
            let mut on_chain = HashSet::new();
            let mut at = Some(start);
            while let Some(i) = at {
                if tops[i].is_some() || !on_chain.insert(i) {
                    break;
                }
                chain.push(i);
                at = parent(i);
            }
            let mut above = at.and_then(|i| tops[i].clone());
            for &i in chain.iter().rev() {
                let kept = match &above {
                    Some(a) if a.len() >= top => Rc::clone(a),
                    _ => Rc::new(path_under(above.as_ref(), i)),
                };
                under[i] = above;
                tops[i] = Some(Rc::clone(&kept));
                above = Some(kept);
            }
        }
        for (i, id) in ids.into_iter().enumerate() {
            let ours = i64::try_from(self.package.decks.len()).unwrap_or(i64::MAX) + 1;
            self.package.decks.insert(ours, path_under(under[i].as_ref(), i));
            self.decks.insert(id, ours);
        }
    }

    /// A template's fields go in their `pos` order; the front shows those
    /// named before the first `---`, the back the rest.
    fn template(&mut self, t: &Value) {
        let Some(id) = key(t.get("id")) else { return };
        let mut fields: Vec<(String, String, String)> = t
            .get("fields")
            .map_or(&[][..], Value::pairs)
            .iter()
            .map(|(k, f)| {
                let field_id =
                    key(f.get("id")).or_else(|| k.as_str().map(str::to_string)).unwrap_or_default();
                let name = f.get("name").and_then(Value::as_str).unwrap_or(&field_id).to_string();
                let pos = f.get("pos").and_then(Value::as_str).unwrap_or("").to_string();
                (pos, name, field_id)
            })
            .collect();
        fields.sort_by(|a, b| a.0.cmp(&b.0));
        let content = t.get("content").and_then(Value::as_str).unwrap_or("");
        let (front, back) = content.split_once("\n---\n").unwrap_or((content, ""));
        let shows = |side: &str| {
            let named = mentioned(side);
            fields.iter().filter(|f| named.contains(f.1.as_str())).fold(String::new(), |mut out, f| {
                out.push_str("{{");
                out.push_str(&f.1);
                out.push_str("}}");
                out
            })
        };
        let template = Template { name: "Card".into(), front: shows(front), back: shows(back) };
        let type_id = i64::try_from(self.package.types.len()).unwrap_or(i64::MAX) + 1;
        self.package.types.insert(
            type_id,
            NoteType {
                name: t.get("name").and_then(Value::as_str).unwrap_or("Template").to_string(),
                fields: fields.iter().map(|f| f.1.clone()).collect(),
                templates: vec![template],
                css: String::new(),
                cloze: false,
            },
        );
        self.templates.insert(id, Tpl { type_id, field_ids: fields.into_iter().map(|f| f.2).collect() });
    }

    fn card(&mut self, c: &Value, deck: Option<&str>) -> Result<(), ImportError> {
        let content = c.get("content").and_then(Value::as_str).unwrap_or("");
        let template = key(c.get("template-id")).and_then(|t| self.templates.get(&t));
        let (mid, fields) = if let Some(tpl) = template {
            let values = c.get("fields");
            let fields = tpl
                .field_ids
                .iter()
                .map(|id| match values.and_then(|v| v.get(id)) {
                    Some(v @ Value::Map(_)) => v.get("value").map_or_else(String::new, text),
                    Some(v) => text(v),
                    None => String::new(),
                })
                .collect();
            (tpl.type_id, fields)
        } else {
            let mut sides = content.split("\n---\n");
            let front = sides.next().unwrap_or("").to_string();
            let back = sides.collect::<Vec<_>>().join("\n\n---\n\n");
            (if has_hidden(&front) { HIDDEN } else { PLAIN }, vec![front, back])
        };
        let count = if mid == HIDDEN { hidden_cards(&fields[0]) } else { 1 };
        if self.package.notes.len() >= self.limits.notes as usize {
            return Err(ImportError::TooLarge { what: "too many notes" });
        }
        if self.package.cards.len() + count as usize > self.limits.cards as usize {
            return Err(ImportError::TooLarge { what: "too many cards" });
        }
        // Numbered in file order, skipped notes included, so each id is its own.
        let note =
            i64::try_from(self.package.notes.len() + self.package.skipped.len()).unwrap_or(i64::MAX) + 1;
        let text_bytes: u64 = fields.iter().map(|f| f.len() as u64).sum();
        if text_bytes > self.limits.field_bytes {
            self.package.skipped.push(crate::SkippedNote { id: note, bytes: text_bytes });
            return Ok(());
        }
        let deck = deck.and_then(|d| self.decks.get(d).copied()).unwrap_or_else(|| self.fallback_deck());
        let tags = c
            .get("tags")
            .map_or(&[][..], Value::items)
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        self.package.notes.push(Note {
            id: note,
            // No id, no guid: the plan lists the card rather than match it by its place.
            guid: key(c.get("id"))
                .filter(|id| !id.trim().is_empty())
                .map_or_else(String::new, |id| format!("mochi:{id}")),
            mid,
            modified_s: c.get("updated-at").and_then(Value::as_ms).map_or(0, |ms| ms.div_euclid(1_000)),
            fields,
            tags,
        });
        let archived = c.get("archived?").is_some_and(Value::truthy);
        let answers: Vec<&Value> = c
            .get("reviews")
            .map_or(&[][..], Value::items)
            .iter()
            .filter(|r| r.get("date").and_then(Value::as_ms).is_some())
            .collect();
        let first = i64::try_from(self.package.cards.len()).unwrap_or(i64::MAX) + 1;
        for ord in 0..count {
            self.package.cards.push(SourceCard {
                id: first + i64::from(ord),
                note,
                deck,
                ord,
                state: if answers.is_empty() { SourceState::New } else { SourceState::Review },
                suspended: archived,
            });
        }
        // Mochi keeps one history per note: it goes to the note's first card.
        if self.package.reviews.len() + answers.len() > self.limits.reviews as usize {
            return Err(ImportError::TooLarge { what: "too many answers" });
        }
        for r in answers {
            let seconds =
                r.get("duration").and_then(Value::as_i64).unwrap_or(0).clamp(0, i64::from(u32::MAX / 1_000));
            self.package.reviews.push(SourceReview {
                card: first,
                at_ms: r.get("date").and_then(Value::as_ms).unwrap_or(0),
                grade: if r.get("remembered?").is_some_and(Value::truthy) { REMEMBERED } else { FORGOTTEN },
                duration_ms: u32::try_from(seconds * 1_000).unwrap_or(u32::MAX),
                kind: REVIEW,
            });
        }
        Ok(())
    }

    /// The deck for a card whose own isn't in the file: the first, or one made for it.
    fn fallback_deck(&mut self) -> i64 {
        if let Some((&id, _)) = self.package.decks.iter().next() {
            return id;
        }
        self.package.decks.insert(1, vec!["Mochi".into()]);
        1
    }
}

/// A field's value as text: a string, or a number or keyword written out.
fn text(v: &Value) -> String {
    match v {
        Value::Str(s) | Value::Keyword(s) => s.clone(),
        Value::Int(n) => n.to_string(),
        Value::Float(f) => f.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

/// Whether `side` names field `name` as `<< name >>`.
/// Each name a side shows as `<< name >>`, read in one pass: each `>>`
/// closes the nearest `<<` before it.
fn mentioned(side: &str) -> HashSet<&str> {
    let mut names = HashSet::new();
    let mut from = 0;
    while let Some(end) = side[from..].find(">>").map(|i| from + i) {
        if let Some(open) = side[from..end].rfind("<<") {
            names.insert(side[from + open + 2..end].trim());
        }
        from = end + 2;
    }
    names
}

#[cfg(test)]
fn mentions(side: &str, name: &str) -> bool {
    mentioned(side).contains(name)
}

/// Each `{{...}}` in `s`: whether it starts with a group number (`{{1::`),
/// and that number. Anki's own `{{c1::` isn't Mochi's hidden text.
fn hidden_spans(s: &str) -> Vec<Option<u32>> {
    let mut spans = Vec::new();
    let mut rest = s;
    while let Some(at) = rest.find("{{") {
        let inner = &rest[at + 2..];
        let Some(end) = inner.find("}}") else { break };
        let body = &inner[..end];
        rest = &inner[end + 2..];
        if body.is_empty() || body.contains('}') {
            continue;
        }
        if body.strip_prefix('c').and_then(group).is_some() {
            continue;
        }
        spans.push(group(body));
    }
    spans
}

/// The group number `body` starts with, as `12::`.
fn group(body: &str) -> Option<u32> {
    let digits = body.bytes().take_while(u8::is_ascii_digit).count();
    if digits > 0 && body[digits..].starts_with("::") { body[..digits].parse().ok() } else { None }
}

fn has_hidden(s: &str) -> bool {
    !hidden_spans(s).is_empty()
}

/// How many cards a note with hidden text makes: one per numbered group,
/// and one more for the text hidden without a number, when there are groups.
fn hidden_cards(s: &str) -> u32 {
    let spans = hidden_spans(s);
    let groups: HashSet<u32> = spans.iter().flatten().copied().collect();
    let plain = spans.iter().any(Option::is_none);
    let n = u32::try_from(groups.len()).unwrap_or(u32::MAX) + u32::from(plain && !groups.is_empty());
    n.max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::fmt::Write as _;

    #[test]
    fn hidden_text_counts_its_cards() {
        assert_eq!(hidden_cards("A `{{1::goroutine}}` and a `{{2::channel}}`."), 2);
        assert_eq!(hidden_cards("Close with {{close(ch)}} and {{range}}."), 1);
        assert_eq!(hidden_cards("{{1::a}} and {{b}}"), 2);
        assert!(!has_hidden("Anki's {{c1::cloze}} isn't Mochi's"));
        assert!(!has_hidden("no braces"));
    }

    #[test]
    fn a_side_names_its_fields() {
        assert!(mentions("# << Word >>", "Word"));
        assert!(!mentions("<< Meaning >>", "Word"));
    }

    #[test]
    fn a_long_template_with_many_fields_is_read_in_one_pass() {
        let mut fields = String::new();
        for i in 0..5_000 {
            let _ = write!(fields, "\"f{i}\" {{:id \"f{i}\" :name \"F{i}\" :pos \"{i:05}\"}} ");
        }
        let content = format!("{}<< F1 >>\n---\n<< F2 >>", "<<".repeat(100_000));
        let edn = format!("{{:id \"t\" :name \"T\" :content \"{content}\" :fields {{{fields}}}}}");
        let value = crate::edn::parse(&edn).unwrap();
        let limits = Limits::DEFAULT;
        let mut b = Builder::new(&limits);
        let started = std::time::Instant::now();
        b.template(&value);
        assert!(started.elapsed() < std::time::Duration::from_secs(1), "{:?}", started.elapsed());
        let t = &b.package.types.values().last().unwrap().templates[0];
        assert_eq!((t.front.as_str(), t.back.as_str()), ("{{F1}}", "{{F2}}"));
    }
}
