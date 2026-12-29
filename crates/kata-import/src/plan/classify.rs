// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a source's note type becomes: the kind of Kata card, and which side
//! each field goes to, read from the type's templates.

use std::collections::HashSet;

use kata_core::model::CardKind;

use super::Side;
use crate::convert::{Signs, is_markdown_in_pre, markdown_signs, occlusion, shows_something};
use crate::package::{Note, NoteType, Template};

/// A note type, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Classified {
    pub kind: CardKind,
    /// One of the source's own types, unchanged.
    pub stock: bool,
    /// A custom type with its own styling, whose layout can't be kept.
    pub styled: bool,
    /// Where each field goes, in the type's field order.
    pub sides: Vec<Side>,
    pub asks: Asks,
    /// The type as each of its other cards asks, for a note with nothing in
    /// what this one asks from.
    pub instead: Vec<Reading>,
    /// A picture card's own two fields.
    pub picture: Option<PictureFields>,
    /// Fields the templates show as code.
    pub code: Vec<bool>,
    /// Its fields hold Markdown, not only HTML.
    pub markdown: bool,
}

/// Which of a type's cards, by place, a Kata card asks as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Asks {
    pub front: u32,
    /// The one that is it turned round, if any is.
    pub back: Option<u32>,
}

/// A type as one of its cards asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Reading {
    pub kind: CardKind,
    pub sides: Vec<Side>,
    pub asks: Asks,
}

/// Where an image occlusion type keeps its shapes and its picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PictureFields {
    pub boxes: usize,
    /// None when no field shown with the question can hold it.
    pub image: Option<usize>,
}

impl PictureFields {
    /// The fields most of `notes` keep them in, else the first and second:
    /// their names are in the source's language, so they say nothing. A note
    /// joined from a picture's own keeps them there. A picture only told with
    /// the answer is never the one asked about.
    fn of<'n>(t: &NoteType, notes: &(impl Iterator<Item = &'n Note> + Clone)) -> PictureFields {
        if notes.clone().any(|n| n.guid.starts_with(occlusion::JOINED)) {
            return PictureFields { boxes: 0, image: Some(1) };
        }
        let (is_bare, shown) = (on_front(t).is_empty(), plainly_on_front(t));
        let is_shown = |i: usize| is_bare || t.fields.get(i).is_some_and(|f| shown.contains(f));
        let most = |sign: fn(&str) -> bool, but: Option<usize>| {
            let mut best = (0, None);
            for i in (0..t.fields.len()).filter(|&i| Some(i) != but && (but.is_none() || is_shown(i))) {
                let holds = |n: &&Note| n.fields.get(i).is_some_and(|f| sign(f));
                let count = notes.clone().filter(holds).count();
                if count > best.0 {
                    best = (count, Some(i));
                }
            }
            best.1
        };
        let boxes = most(|f| f.contains(occlusion::MARK), None).unwrap_or(0);
        // One beside words is part of them, unless no field holds only one.
        let image = most(occlusion::is_one_image, Some(boxes))
            .or_else(|| most(|f| f.contains("<img"), Some(boxes)))
            .or_else(|| Some(1).filter(|&i| is_shown(i)));
        PictureFields { boxes, image }
    }
}

/// The source's own types, by name, and the kind each one is.
const STOCK: [(&str, CardKind); 6] = [
    ("Basic", CardKind::Basic),
    ("Basic (and reversed card)", CardKind::Reversed),
    ("Basic (optional reversed card)", CardKind::Reversed),
    ("Basic (type in the answer)", CardKind::Typed),
    ("Cloze", CardKind::Cloze),
    ("Image Occlusion", CardKind::Picture),
];

/// The kind of card a type makes; `questions` are its templates' fronts, and
/// `is_pair` whether one card is another turned round.
fn card_kind(t: &NoteType, questions: &str, is_pair: bool) -> CardKind {
    if t.cloze {
        CardKind::Cloze
    } else if questions.to_lowercase().contains("{{type:") {
        CardKind::Typed
    } else if is_pair {
        CardKind::Reversed
    } else {
        CardKind::Basic
    }
}

/// What each of a type's cards asks from and tells, by its fields' places:
/// never what the source fills in itself, such as `{{Tags}}`.
struct Cards {
    asked: Vec<HashSet<usize>>,
    told: Vec<HashSet<usize>>,
    /// Whether it asks with a sound alone, which Kata can't play.
    heard: Vec<bool>,
}

impl Cards {
    fn of<'n>(t: &NoteType, notes: &(impl Iterator<Item = &'n Note> + Clone)) -> Cards {
        let places = |template: &str, typed: bool| -> HashSet<usize> {
            let named = refs(template).filter(|r| !r.section && (typed || !r.typed));
            named.filter_map(|r| t.fields.iter().position(|f| *f == r.field)).collect()
        };
        let asked: Vec<_> = t.templates.iter().map(|x| places(&x.front, false)).collect();
        let heard = asked.iter().map(|from| in_most(notes, |note| is_heard(note, from))).collect();
        Cards { told: t.templates.iter().map(|x| places(&x.back, true)).collect(), asked, heard }
    }

    /// The first card that asks with something to see.
    fn lead(&self) -> usize {
        self.heard.iter().position(|heard| !heard).unwrap_or(0)
    }

    /// The card that is `lead` turned round. Of two, the other; of more, one
    /// that asks from none of the same fields, each telling what the other
    /// asks. Never one asking with a sound alone.
    fn turned(&self, lead: usize) -> Option<usize> {
        let tells = |card: usize, other: usize| !self.told[card].is_disjoint(&self.asked[other]);
        let is_turned = |card: usize| {
            self.asked.len() == 2
                || self.asked[card].is_disjoint(&self.asked[lead]) && tells(card, lead) && tells(lead, card)
        };
        let is_seen = |card: &usize| !self.heard[*card];
        let mut others = (0..self.asked.len()).filter(|&card| card != lead).filter(is_seen);
        others.find(|&card| is_seen(&lead) && is_turned(card))
    }
}

/// Whether `note` has a sound in the fields `asked`, and nothing to see.
fn is_heard(note: &Note, asked: &HashSet<usize>) -> bool {
    let held = || asked.iter().filter_map(|&i| note.fields.get(i));
    held().any(|f| f.contains("[sound:")) && !held().any(|f| shows_something(f))
}

/// Whether more than half the notes read are as `is` says.
fn in_most<'n>(notes: &(impl Iterator<Item = &'n Note> + Clone), is: impl Fn(&Note) -> bool) -> bool {
    Judged::of(notes.clone(), |n| if is(n) { Signs::Strong } else { Signs::None }).strong_in_most()
}

/// The fields `t`'s cards name on the question's side, one to be typed in
/// among them, by name; not one named only by a section (`{{#Add Reverse}}`),
/// a switch.
pub(crate) fn on_front(t: &NoteType) -> HashSet<String> {
    asked(&t.templates)
}

/// The fields `t`'s cards show the whole of with the question, by name,
/// whether or not they also ask for it to be typed in.
pub(crate) fn plainly_on_front(t: &NoteType) -> HashSet<String> {
    let fronts = t.templates.iter().flat_map(|x| refs(&x.front));
    fronts.filter(|r| !r.section && !r.typed).map(|r| r.field).collect()
}

/// The fields `t`'s cards ask to be typed in, by name.
fn typed_in(t: &NoteType) -> HashSet<String> {
    let fronts = t.templates.iter().flat_map(|x| refs(&x.front));
    fronts.filter(|r| r.typed).map(|r| r.field).collect()
}

/// The fields `t`'s cards show with the question, by name: never one to be
/// typed in, which is shown only with the answer.
pub(crate) fn on_question(t: &NoteType) -> HashSet<String> {
    on_front(t).difference(&typed_in(t)).cloned().collect()
}

/// The fields `t`'s cards show only with the answer, by place.
pub(crate) fn only_on_answer(t: &NoteType) -> Vec<usize> {
    let asked = on_question(t);
    let backs = t.templates.iter().flat_map(|x| refs(&x.back));
    let told: HashSet<String> = backs.filter(|r| !r.section).map(|r| r.field).collect();
    let fields = t.fields.iter().enumerate();
    fields.filter(|(_, f)| told.contains(*f) && !asked.contains(*f)).map(|(i, _)| i).collect()
}

/// The fields the fronts of `cards` name, a section's own aside.
fn asked(cards: &[Template]) -> HashSet<String> {
    cards.iter().flat_map(|x| refs(&x.front)).filter(|r| !r.section).map(|r| r.field).collect()
}

/// The sides of a type asked one way, by its first card: another card's
/// question is the first's answer.
struct OneWay {
    asked: HashSet<String>,
    typed: HashSet<String>,
    /// A field asked with though the first card doesn't name it: the type's
    /// first where that names none, and where it asks with a sound alone,
    /// which Kata can't play, the first shown that has something in it.
    leads: Option<usize>,
}

impl OneWay {
    fn of<'n>(t: &NoteType, notes: &(impl Iterator<Item = &'n Note> + Clone)) -> OneWay {
        let first = NoteType { templates: t.templates.iter().take(1).cloned().collect(), ..t.clone() };
        let mut typed = typed_in(&first);
        if typed.is_empty() {
            typed = typed_in(t).difference(&asked(&first.templates)).cloned().collect();
        }
        let asked: HashSet<String> = on_question(&first).difference(&typed).cloned().collect();
        let places = |of: &dyn Fn(&String) -> bool| -> HashSet<usize> {
            t.fields.iter().enumerate().filter(|(_, f)| of(f)).map(|(i, _)| i).collect()
        };
        let question = places(&|f| asked.contains(f));
        let leads = if question.is_empty() {
            Some(0)
        } else if in_most(notes, |note| is_heard(note, &question)) {
            let both = t.templates.iter().flat_map(|x| refs(&x.front).chain(refs(&x.back)));
            let named: HashSet<String> = both.filter(|r| !r.section).map(|r| r.field).collect();
            let rest = places(&|f| named.contains(f) && !asked.contains(f) && !typed.contains(f));
            let shows = |note: &Note, i: usize| note.fields.get(i).is_some_and(|f| shows_something(f));
            (0..t.fields.len()).find(|i| rest.contains(i) && in_most(notes, |note| shows(note, *i)))
        } else {
            None
        };
        OneWay { asked, typed, leads }
    }
}

/// Whether more than half of `notes` hold a shape: one with a shape among
/// ordinary clozes says nothing of the others.
fn most_have_shapes<'n>(notes: impl Iterator<Item = &'n Note>) -> bool {
    let (mut all, mut shaped) = (0_usize, 0_usize);
    for note in notes {
        all += 1;
        shaped += usize::from(note.fields.iter().any(|f| f.contains(occlusion::MARK)));
    }
    shaped * 2 > all
}

/// `t` as its card at `lead` asks. `picture` is set for a picture card, whose
/// cards, as a cloze's, are its parts.
fn read_as<'n>(
    t: &NoteType,
    notes: &(impl Iterator<Item = &'n Note> + Clone),
    picture: Option<PictureFields>,
    cards: &Cards,
    lead: usize,
) -> Reading {
    let back = if t.cloze || picture.is_some() { None } else { cards.turned(lead) };
    // The card it asks as first, then that one turned round.
    let rest = (0..t.templates.len()).filter(|&i| i != lead && Some(i) != back);
    let order = [lead].into_iter().chain(back).chain(rest);
    let templates = order.filter_map(|i| t.templates.get(i).cloned()).collect();
    let t = &NoteType { templates, ..t.clone() };
    let questions: Vec<&str> = t.templates.iter().map(|x| x.front.as_str()).collect();
    let q = questions.join("\n");
    let on_question = on_question(t);
    let on_answer: HashSet<String> =
        t.templates.iter().flat_map(|x| refs(&x.back)).filter(|r| !r.section).map(|r| r.field).collect();
    // What the first card asks from, and the second doesn't: a reversed
    // card's front. A hint of the back on the first card stays on the back.
    let second = asked(t.templates.get(1..2).unwrap_or_default());
    let first_question: HashSet<String> =
        asked(t.templates.get(..1).unwrap_or_default()).difference(&second).cloned().collect();
    let cloze_fields: HashSet<String> = refs(&q).filter(|r| r.cloze).map(|r| r.field).collect();
    let names_cloze = t.fields.iter().any(|f| cloze_fields.contains(f));
    let one_way = OneWay::of(t, notes);
    let kind = if picture.is_some() { CardKind::Picture } else { card_kind(t, &q, back.is_some()) };

    let mut sides: Vec<Side> = t
        .fields
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let shown = on_question.contains(f) || on_answer.contains(f);
            match kind {
                _ if picture.is_some_and(|p| i == p.boxes || Some(i) == p.image) => Side::Picture,
                CardKind::Cloze | CardKind::Picture => {
                    let asks = match kind {
                        CardKind::Cloze => {
                            cloze_fields.contains(f) || i == 0 && (!names_cloze || on_question.contains(f))
                        }
                        _ => on_question.contains(f),
                    };
                    if asks {
                        Side::Front
                    } else if shown {
                        Side::Extra
                    } else {
                        Side::Out
                    }
                }
                CardKind::Reversed => {
                    if first_question.contains(f) {
                        Side::Front
                    } else if shown || t.fields.len() == 2 {
                        Side::Back
                    } else {
                        Side::Out
                    }
                }
                _ => {
                    if one_way.typed.contains(f) {
                        Side::Back
                    } else if one_way.asked.contains(f) || one_way.leads == Some(i) {
                        Side::Front
                    } else if shown {
                        Side::Back
                    } else {
                        Side::Out
                    }
                }
            }
        })
        .collect();
    // Templates that don't tell a reversed card's sides apart: by position.
    if kind == CardKind::Reversed && t.fields.len() >= 2 && !sides.contains(&Side::Back) {
        for (i, side) in sides.iter_mut().enumerate() {
            if i == 0 {
                *side = Side::Front;
            } else if *side == Side::Front {
                *side = Side::Back;
            }
        }
    }
    if picture.is_none() {
        if !sides.contains(&Side::Front)
            && let Some(first) = sides.first_mut()
        {
            *first = Side::Front;
        }
        tag_fields(&t.fields, &mut sides);
    }
    let place = |i: usize| u32::try_from(i).unwrap_or(u32::MAX);
    Reading { kind, sides, asks: Asks { front: place(lead), back: back.map(place) } }
}

/// `notes` are the type's notes, for telling image occlusion apart.
pub(crate) fn classify<'n>(t: &NoteType, notes: impl Iterator<Item = &'n Note> + Clone) -> Classified {
    let io = t.name.to_lowercase().contains("image occlusion")
        || t.css.contains("image-occlusion")
        || most_have_shapes(notes.clone());
    let picture = io.then(|| PictureFields::of(t, &notes));
    let cards = Cards::of(t, &notes);
    let has_parts = t.cloze || io;
    let lead = if has_parts { 0 } else { cards.lead() };
    let read = |lead: usize| read_as(t, &notes, picture, &cards, lead);
    let Reading { kind, sides, asks } = read(lead);
    let others = (0..t.templates.len()).filter(|&i| !has_parts && i != lead);
    let instead = others.map(read).collect();
    let base = stock_name(&t.name);
    let stock = STOCK.iter().any(|(name, k)| *name == base && *k == kind);
    let both =
        t.templates.iter().flat_map(|x| [x.front.as_str(), x.back.as_str()]).collect::<Vec<_>>().join("\n");
    let mut code: Vec<bool> = t.fields.iter().map(|f| shown_as_code(&both, f)).collect();
    let said = reads_markdown(t);
    if said {
        // A template that reads Markdown may keep it in a `<pre>` for its
        // lines: only a field that isn't Markdown there is code.
        for (i, code) in code.iter_mut().enumerate().filter(|(_, code)| **code) {
            let signs = |n: &Note| match n.fields.get(i) {
                Some(field) if is_markdown_in_pre(field) => Signs::Strong,
                _ => Signs::None,
            };
            *code = !Judged::of(notes.clone(), signs).strong_in_most();
        }
    }
    // A damaged note may hold more fields than its type has.
    let shown =
        |i: usize| sides.get(i).is_some_and(|side| !matches!(side, Side::Out | Side::Tags | Side::Picture));
    let markdown = said || mostly_markdown(notes, |i| shown(i) && !code[i]);
    Classified {
        kind,
        stock,
        styled: !t.css.is_empty() && !stock,
        sides,
        asks,
        instead,
        picture,
        code,
        markdown,
    }
}

/// Makes a field that says how hard a card is, or holds its tags, the card's
/// tags, unless it's all a side of the card has.
fn tag_fields(names: &[String], sides: &mut [Side]) {
    for (i, name) in names.iter().enumerate() {
        let shares = sides.iter().enumerate().any(|(at, side)| at != i && *side == sides[i]);
        let spare = shares || matches!(sides[i], Side::Extra | Side::Out);
        if spare && ["difficulty", "tags"].contains(&name.trim().to_lowercase().as_str()) {
            sides[i] = Side::Tags;
        }
    }
}

/// Whether the type's name or templates say its fields are Markdown, as one
/// that runs a Markdown reader over them does.
fn reads_markdown(t: &NoteType) -> bool {
    let said = |text: &str| {
        // A style for pages made from Markdown says nothing of the fields.
        let text = text.to_lowercase().replace("markdown-body", "");
        ["markdown", "marked.parse", "marked.min.js", "showdown.", "new remarkable"]
            .iter()
            .any(|word| text.contains(word))
    };
    said(&t.name) || t.templates.iter().any(|x| said(&x.front) || said(&x.back))
}

/// Whether a type's notes read as Markdown, from the fields `read` picks:
/// those that are a side of a card, and not code. Fences, backticks and bold need more
/// than half the notes; headings and lists, which plain notes have too, need
/// three quarters, and enough notes to be a habit.
fn mostly_markdown<'n>(notes: impl Iterator<Item = &'n Note> + Clone, read: impl Fn(usize) -> bool) -> bool {
    let judged = Judged::of(notes, |note| {
        let fields = note.fields.iter().enumerate().filter(|&(i, _)| read(i));
        fields.map(|(_, f)| markdown_signs(f)).max().unwrap_or(Signs::None)
    });
    judged.strong_in_most() || (judged.any >= HABIT && judged.any * 4 >= judged.notes * 3)
}

/// The fewest notes whose headings and lists say a type is Markdown.
const HABIT: usize = 3;

/// How many of a type's notes are read to tell whether it holds Markdown.
const JUDGED: usize = 400;

/// How many notes show signs of Markdown, from up to [`JUDGED`] of them
/// spread over the file.
struct Judged {
    notes: usize,
    strong: usize,
    any: usize,
}

impl Judged {
    fn of<'n>(notes: impl Iterator<Item = &'n Note> + Clone, signs: impl Fn(&Note) -> Signs) -> Judged {
        let step = notes.clone().count().div_ceil(JUDGED).max(1);
        let mut judged = Judged { notes: 0, strong: 0, any: 0 };
        for signs in notes.step_by(step).map(signs) {
            judged.notes += 1;
            judged.strong += usize::from(signs == Signs::Strong);
            judged.any += usize::from(signs != Signs::None);
        }
        judged
    }

    fn strong_in_most(&self) -> bool {
        self.strong * 2 > self.notes
    }
}

/// A type's name without the number or `+` the source adds to a copy.
fn stock_name(name: &str) -> &str {
    let trimmed = name.strip_suffix('+').unwrap_or_else(|| {
        let digits = name.trim_end_matches(|c: char| c.is_ascii_digit());
        digits.strip_suffix(['+', '-']).unwrap_or(name)
    });
    trimmed.trim()
}

/// A field a template names.
struct Ref {
    field: String,
    /// Named as `{{type:..}}`: the answer typed in.
    typed: bool,
    /// Named as `{{cloze:..}}`, whatever else is done with it.
    cloze: bool,
    /// Named by a section's opening or closing (`{{#..}}`, `{{^..}}`, `{{/..}}`).
    section: bool,
}

/// The fields a template names, as `{{Field}}`, `{{#Field}}`, `{{/Field}}`,
/// `{{^Field}}` or with filters, `{{text:hint:Field}}`.
fn refs(template: &str) -> impl Iterator<Item = Ref> + '_ {
    template.split("{{").skip(1).filter_map(|piece| {
        let inner = &piece[..piece.find("}}")?];
        let section = inner.starts_with(['#', '^', '/']);
        let inner = inner.strip_prefix(['#', '^', '/']).unwrap_or(inner);
        let (filters, field) = split_filters(inner);
        let field = field.trim();
        (!field.is_empty()).then(|| Ref {
            field: field.to_string(),
            typed: filters.first().is_some_and(|f| f.eq_ignore_ascii_case("type")),
            cloze: filters.iter().any(|f| f.eq_ignore_ascii_case("cloze")),
            section,
        })
    })
}

/// `a:b:Field` as its filters (letters and `-` only) and the field.
fn split_filters(inner: &str) -> (Vec<&str>, &str) {
    let mut filters = Vec::new();
    let mut rest = inner;
    while let Some((head, tail)) = rest.split_once(':') {
        if head.is_empty() || !head.chars().all(|c| c.is_ascii_alphabetic() || c == '-') {
            break;
        }
        filters.push(head);
        rest = tail;
    }
    (filters, rest)
}

/// Whether the templates wrap `field` alone in `<pre>` or `<code>`.
fn shown_as_code(templates: &str, field: &str) -> bool {
    let lower = templates.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = templates[from..].find("{{").map(|i| from + i) {
        let Some(len) = templates[at..].find("}}") else { break };
        let end = at + len + 2;
        let (filters, named) = split_filters(&templates[at + 2..end - 2]);
        let plain = !templates[at + 2..].starts_with(['#', '^', '/']);
        if plain && named.trim() == field && filters.iter().all(|f| !f.eq_ignore_ascii_case("cloze")) {
            let before = lower[..at].trim_end();
            let after = lower[end..].trim_start();
            for tag in ["pre", "code"] {
                if opens_with(before, tag) && after.starts_with(&format!("</{tag}>")) {
                    return true;
                }
            }
        }
        from = end;
    }
    false
}

/// Whether `before` ends with an opening `<tag ...>`.
fn opens_with(before: &str, tag: &str) -> bool {
    let Some(open) = before.strip_suffix('>') else { return false };
    let Some(start) = open.rfind('<') else { return false };
    let element = &open[start + 1..];
    element.strip_prefix(tag).is_some_and(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
        && !element.contains('<')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn template(front: &str, back: &str) -> Template {
        Template { name: "Card".into(), front: front.into(), back: back.into() }
    }

    fn note_type(name: &str, fields: &[&str], templates: Vec<Template>) -> NoteType {
        NoteType {
            name: name.into(),
            fields: fields.iter().map(ToString::to_string).collect(),
            templates,
            css: String::new(),
            cloze: false,
        }
    }

    fn note(fields: &[&str]) -> Note {
        let fields = fields.iter().map(ToString::to_string).collect();
        Note { id: 1, guid: "g".into(), mid: 1, modified_s: 0, tags: vec![], fields }
    }

    #[test]
    fn question_fields_go_to_the_front_and_unused_ones_out() {
        let t = note_type(
            "Code card",
            &["Prompt", "Code", "Answer", "Source"],
            vec![template("{{Prompt}}<pre><code>{{Code}}</code></pre>", "{{FrontSide}}<hr>{{Answer}}")],
        );
        let c = classify(&t, std::iter::empty());
        assert_eq!(c.kind, CardKind::Basic);
        assert!(!c.stock);
        assert_eq!(c.sides, [Side::Front, Side::Front, Side::Back, Side::Out]);
        assert_eq!(c.code, [false, true, false, false]);
    }

    #[test]
    fn a_first_field_told_only_with_the_answer_goes_to_the_back() {
        let t = note_type(
            "Downloaded",
            &["answer", "question", "source"],
            vec![template("{{question}}", "{{question}}<hr>{{answer}}")],
        );
        assert_eq!(classify(&t, std::iter::empty()).sides, [Side::Back, Side::Front, Side::Out]);
        // One asking only with a sound, which Kata can't play, needs words:
        // the first field that has any.
        let t = note_type(
            "Heard",
            &["Sound", "Word", "Meaning"],
            vec![template("{{Sound}}", "{{Word}}<hr>{{Meaning}}")],
        );
        let heard = |sound: &str| note(&[sound, "sap", "what a leaf carries"]);
        let sides = |sound: &str| classify(&t, [&heard(sound)].into_iter()).sides;
        assert_eq!(sides("[sound:sap.mp3]"), [Side::Front, Side::Front, Side::Back]);
        assert_eq!(sides("Say it: [sound:sap.mp3]"), [Side::Front, Side::Back, Side::Back]);
    }

    #[test]
    fn a_cloze_types_first_field_is_asked_only_where_its_card_shows_it() {
        let sides = |front: &str, back: &str| {
            let mut t = note_type("Numbered", &["Id", "Text", "More"], vec![template(front, back)]);
            t.cloze = true;
            classify(&t, std::iter::empty()).sides
        };
        let text = "{{cloze:Text}}";
        assert_eq!(sides(text, "{{cloze:Text}}{{More}}"), [Side::Out, Side::Front, Side::Extra]);
        assert_eq!(sides(text, "{{Id}}{{cloze:Text}}"), [Side::Extra, Side::Front, Side::Out]);
        assert_eq!(sides("{{Id}}{{cloze:Text}}", text), [Side::Front, Side::Front, Side::Out]);
        // One to be typed in is a cloze as well, beside another or not.
        let typed = "{{type:cloze:Id}}{{cloze:Text}}";
        assert_eq!(sides(typed, typed), [Side::Front, Side::Front, Side::Out]);
        // Templates that name no cloze: by position.
        assert_eq!(sides("static", "{{More}}"), [Side::Front, Side::Out, Side::Extra]);
    }

    #[test]
    fn a_type_of_many_cards_is_read_by_its_first_and_that_one_turned_round() {
        let fields = ["Word", "Reading", "Meaning"];
        let seen = template("{{Word}}", "{{Reading}} {{Meaning}}");
        let said = template("{{Meaning}}", "{{Word}} {{Reading}}");
        let read = template("{{Reading}}", "{{Word}} {{Meaning}}");
        let of = |templates: Vec<Template>| {
            let c = classify(&note_type("Words", &fields, templates), std::iter::empty());
            (c.kind, c.sides)
        };
        let sides = vec![Side::Front, Side::Back, Side::Back];
        assert_eq!(of(vec![seen.clone(), said, read]), (CardKind::Reversed, sides.clone()));
        // A second card asking from the same side isn't the first turned round.
        let again = template("{{Word}}!", "{{Meaning}}");
        assert_eq!(of(vec![seen.clone(), again.clone(), again]), (CardKind::Basic, sides));
    }

    #[test]
    fn a_pair_typed_in_both_ways_keeps_its_first_cards_sides() {
        let t = note_type(
            "Typed pair",
            &["Answer", "Question"],
            vec![
                template("{{Question}}{{type:Answer}}", "{{Answer}}"),
                template("{{Answer}}{{type:Question}}", "{{Question}}"),
            ],
        );
        let c = classify(&t, std::iter::empty());
        assert_eq!((c.kind, c.sides), (CardKind::Typed, vec![Side::Back, Side::Front]));
    }

    #[test]
    fn typed_answers_go_to_the_back() {
        let t = note_type(
            "Basic (type in the answer)",
            &["Front", "Back"],
            vec![template("{{Front}}\n{{type:Back}}", "{{Front}}<hr>{{Back}}")],
        );
        let c = classify(&t, std::iter::empty());
        assert_eq!((c.kind, c.stock), (CardKind::Typed, true));
        assert_eq!(c.sides, [Side::Front, Side::Back]);
    }

    #[test]
    fn a_copy_of_a_stock_type_is_stock() {
        assert_eq!(stock_name("Basic-2"), "Basic");
        assert_eq!(stock_name("Cloze+"), "Cloze");
        assert_eq!(stock_name("Basic (and reversed card) "), "Basic (and reversed card)");
        assert_eq!(stock_name("Vocab"), "Vocab");
    }

    #[test]
    fn a_reversed_type_whose_second_card_names_no_field_splits_by_position() {
        let t = note_type(
            "Odd pair",
            &["A", "B"],
            vec![template("{{A}} {{B}}", "{{B}}"), template("static", "{{A}}")],
        );
        assert_eq!(classify(&t, std::iter::empty()).sides, [Side::Front, Side::Back]);
    }

    #[test]
    fn a_type_naming_no_front_field_keeps_its_first() {
        let t = note_type("Odd", &["A", "B"], vec![template("static text", "{{B}}")]);
        assert_eq!(classify(&t, std::iter::empty()).sides, [Side::Front, Side::Back]);
    }

    #[test]
    fn filters_and_sections_name_their_field() {
        let names: Vec<String> =
            refs("{{#Hint}}{{hint:Hint}}{{/Hint}} {{text:Front}} {{ Back }}").map(|r| r.field).collect();
        assert_eq!(names, ["Hint", "Hint", "Hint", "Front", "Back"]);
    }
}
