// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a source's note type becomes: the kind of Kata card, and which side
//! each field goes to, read from the type's templates.

use std::collections::HashSet;

use kata_core::model::CardKind;

use super::Side;
use crate::convert::{Signs, is_markdown_in_pre, markdown_signs, occlusion};
use crate::package::{Note, NoteType};

/// A note type, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Classified {
    pub kind: CardKind,
    /// One of the source's own types, unchanged.
    pub stock: bool,
    /// A custom type with its own styling, whose layout can't be kept.
    pub styled: bool,
    /// Where each field goes for most of its notes, in the type's field
    /// order.
    pub sides: Vec<Side>,
    /// Where they can go, for each note to take one of: the last is with all
    /// the cards' questions at once.
    pub ways: Vec<Vec<Side>>,
    /// The fields each of the cards its templates make asks from, by place.
    pub asked: Vec<Vec<usize>>,
    /// A picture card's own two fields.
    pub picture: Option<PictureFields>,
    /// Fields the templates show as code.
    pub code: Vec<bool>,
    /// Its fields hold Markdown, not only HTML.
    pub markdown: bool,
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

/// The kind of card a type makes; `questions` are its templates' fronts.
fn card_kind(t: &NoteType, questions: &str) -> CardKind {
    if t.cloze {
        CardKind::Cloze
    } else if questions.to_lowercase().contains("{{type:") {
        CardKind::Typed
    } else if t.templates.len() == 2 {
        CardKind::Reversed
    } else {
        CardKind::Basic
    }
}

/// The fields `t`'s cards name on the question's side, one to be typed in
/// among them, by name; not one named only by a section (`{{#Add Reverse}}`),
/// a switch.
pub(crate) fn on_front(t: &NoteType) -> HashSet<String> {
    let fronts = t.templates.iter().flat_map(|x| refs(&x.front));
    fronts.filter(|r| !r.section).map(|r| r.field).collect()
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

/// The fields `t`'s card at `card` shows with its question, by place.
fn asked_by(t: &NoteType, card: usize) -> Vec<usize> {
    let shown = refs(&t.templates[card].front).filter(|r| !r.section && !r.typed);
    let shown: HashSet<String> = shown.map(|r| r.field).collect();
    (0..t.fields.len()).filter(|&i| shown.contains(&t.fields[i])).collect()
}

/// Where a type's fields go when the front asks only from what its card at
/// `card` does: another card's question is that one's answer. None when that
/// card's question names no field, or only another's has the answer typed in,
/// and that is what this one asks.
fn as_asked(t: &NoteType, card: usize, shown: &HashSet<String>) -> Option<Vec<Side>> {
    let front = || refs(&t.templates[card].front).filter(|r| !r.section);
    let asked: HashSet<String> = front().filter(|r| !r.typed).map(|r| r.field).collect();
    let mut typed: HashSet<String> = front().filter(|r| r.typed).map(|r| r.field).collect();
    if typed.is_empty() {
        let elsewhere = typed_in(t);
        typed = elsewhere.difference(&asked).cloned().collect();
        // A card typed must have what is typed on its back, not here.
        if typed.is_empty() && !elsewhere.is_empty() {
            return None;
        }
    }
    let side = |f: &String| match f {
        f if typed.contains(f) => Side::Back,
        f if asked.contains(f) => Side::Front,
        // Beside an answer to be typed, it would have to be typed as well.
        f if shown.contains(f) => {
            if typed.is_empty() {
                Side::Back
            } else {
                Side::Extra
            }
        }
        _ => Side::Out,
    };
    let mut sides: Vec<Side> = t.fields.iter().map(side).collect();
    tag_fields(&t.fields, &mut sides);
    sides.contains(&Side::Front).then_some(sides)
}

/// Where a cloze type's fields go when its first is asked only if its card
/// shows it with the cloze. None when its card names no cloze.
fn as_clozed(t: &NoteType, clozes: &HashSet<String>, shown: &HashSet<String>) -> Option<Vec<Side>> {
    let asked = on_question(t);
    let side = |(i, f): (usize, &String)| match f {
        f if clozes.contains(f) || i == 0 && asked.contains(f) => Side::Front,
        f if shown.contains(f) => Side::Extra,
        _ => Side::Out,
    };
    let mut sides: Vec<Side> = t.fields.iter().enumerate().map(side).collect();
    tag_fields(&t.fields, &mut sides);
    t.fields.iter().any(|f| clozes.contains(f)).then_some(sides)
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

/// Where a type's fields can go: by what each of its cards asks, the first
/// card before the rest, and last as `together`, with all of them asked at
/// once, whether or not that is one card's way too.
fn ways(
    t: &NoteType,
    kind: CardKind,
    clozes: &HashSet<String>,
    shown: &HashSet<String>,
    together: Vec<Side>,
) -> Vec<Vec<Side>> {
    let mut ways: Vec<Vec<Side>> = match kind {
        CardKind::Basic | CardKind::Typed => {
            (0..t.templates.len()).filter_map(|card| as_asked(t, card, shown)).collect()
        }
        CardKind::Cloze => as_clozed(t, clozes, shown).into_iter().collect(),
        CardKind::Reversed | CardKind::Picture | CardKind::MultipleChoice => Vec::new(),
    };
    let mut met = HashSet::new();
    ways.retain(|sides| met.insert(sides.clone()));
    ways.push(together);
    ways
}

/// Which of the type's fields its templates show as code; `is_markdown` when
/// they read Markdown.
fn code_fields<'n>(
    t: &NoteType,
    notes: &(impl Iterator<Item = &'n Note> + Clone),
    is_markdown: bool,
) -> Vec<bool> {
    let both =
        t.templates.iter().flat_map(|x| [x.front.as_str(), x.back.as_str()]).collect::<Vec<_>>().join("\n");
    let mut code: Vec<bool> = t.fields.iter().map(|f| shown_as_code(&both, f)).collect();
    if is_markdown {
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
    code
}

/// `notes` are the type's notes, for telling image occlusion apart.
pub(crate) fn classify<'n>(t: &NoteType, notes: impl Iterator<Item = &'n Note> + Clone) -> Classified {
    let questions: Vec<&str> = t.templates.iter().map(|x| x.front.as_str()).collect();
    let answers: Vec<&str> = t.templates.iter().map(|x| x.back.as_str()).collect();
    let (q, a) = (questions.join("\n"), answers.join("\n"));
    let (typed, on_question) = (typed_in(t), on_question(t));
    let on_answer: HashSet<String> = refs(&a).filter(|r| !r.section).map(|r| r.field).collect();
    // What the first card asks from, and the second doesn't: a reversed
    // card's front. A hint of the back on the first card stays on the back.
    let asked = |q: &str| -> HashSet<String> { refs(q).filter(|r| !r.section).map(|r| r.field).collect() };
    let second_question = questions.get(1).map_or_else(HashSet::new, |q| asked(q));
    let first_question: HashSet<String> = questions.first().map_or_else(HashSet::new, |q| {
        asked(q).into_iter().filter(|f| !second_question.contains(f)).collect()
    });
    let cloze_fields: HashSet<String> = refs(&q).filter(|r| r.cloze).map(|r| r.field).collect();

    let io = t.name.to_lowercase().contains("image occlusion")
        || t.css.contains("image-occlusion")
        || most_have_shapes(notes.clone());
    let kind = if io { CardKind::Picture } else { card_kind(t, &q) };
    let picture = io.then(|| PictureFields::of(t, &notes));
    let base = stock_name(&t.name);
    let stock = STOCK.iter().any(|(name, k)| *name == base && *k == kind);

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
                        CardKind::Cloze => i == 0 || cloze_fields.contains(f),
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
                    if typed.contains(f) {
                        Side::Back
                    } else if on_question.contains(f) || shown && i == 0 {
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
    let named: HashSet<String> = on_question.iter().chain(&on_answer).chain(&typed).cloned().collect();
    let said = reads_markdown(t);
    let code = code_fields(t, &notes, said);
    // A damaged note may hold more fields than its type has.
    let shown =
        |i: usize| sides.get(i).is_some_and(|side| !matches!(side, Side::Out | Side::Tags | Side::Picture));
    let markdown = said || mostly_markdown(notes, |i| shown(i) && !code[i]);
    let ways = ways(t, kind, &cloze_fields, &named, sides);
    Classified {
        kind,
        stock,
        styled: !t.css.is_empty() && !stock,
        sides: ways[0].clone(),
        ways,
        asked: (0..t.templates.len()).map(|card| asked_by(t, card)).collect(),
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

/// `a:b:Field` as its filters (letters and `-` only, or `tts` and how to
/// speak) and the field.
fn split_filters(inner: &str) -> (Vec<&str>, &str) {
    let mut filters = Vec::new();
    let mut rest = inner;
    while let Some((head, tail)) = rest.split_once(':') {
        let is_name = !head.is_empty() && head.chars().all(|c| c.is_ascii_alphabetic() || c == '-');
        if !is_name && !head.starts_with("tts ") {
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
    use crate::package::Template;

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
    fn a_type_of_many_cards_asks_as_its_first() {
        let fields = ["Word", "Reading", "Meaning"];
        let cards = vec![
            template("{{Word}}", "{{Reading}} {{Meaning}}"),
            template("{{Meaning}}", "{{Word}}"),
            template("{{Reading}}", "{{Word}}"),
        ];
        let c = classify(&note_type("Words", &fields, cards), std::iter::empty());
        assert_eq!((c.kind, c.sides), (CardKind::Basic, vec![Side::Front, Side::Back, Side::Back]));
        // Then as each other, then with all their questions at once.
        let tried = [
            [Side::Back, Side::Back, Side::Front],
            [Side::Back, Side::Front, Side::Back],
            [Side::Front, Side::Front, Side::Front],
        ];
        assert_eq!(c.ways[1..], tried);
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
