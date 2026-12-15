// SPDX-License-Identifier: AGPL-3.0-or-later
//! A field too long for a card keeps its opening, cut where Markdown allows:
//! at a block boundary near 2,000 characters, never inside a code block or
//! a cloze. The whole field is kept as a text file the card links to.

use kata_core::event::MAX_FIELD_BYTES;

/// About how much of a long field the card shows.
const OPENING_CHARS: usize = 2_000;
/// Room left in the field for the "Show all" link after the opening.
const LINK_ROOM: usize = 1_024;

/// The field's opening: up to the last block boundary within about 2,000
/// characters, else the first after them. A blank line is a block
/// boundary; failing one, a line break is. Empty when nothing can be cut.
pub(crate) fn opening(text: &str) -> &str {
    let target = text.char_indices().nth(OPENING_CHARS).map_or(text.len(), |(i, _)| i);
    let limit = MAX_FIELD_BYTES - LINK_ROOM;
    let mut blank = Cuts::new(target);
    let mut line = Cuts::new(target);
    // The open code block's fence: its mark and how many.
    let mut fence: Option<(char, usize)> = None;
    let mut clozes = 0_usize;
    let mut at = 0;
    let mut previous_blank = false;
    for row in text.split_inclusive('\n') {
        if at > limit {
            break;
        }
        if at > 0 && fence.is_none() && clozes == 0 {
            line.offer(at);
            if previous_blank {
                blank.offer(at);
            }
        }
        // A fence may follow a list item's marker or a quote's.
        let trimmed = row.trim().trim_start_matches(|c: char| {
            matches!(c, ' ' | '>' | '-' | '*' | '+' | '.' | ')') || c.is_ascii_digit()
        });
        let mark = trimmed.chars().next().filter(|c| matches!(c, '`' | '~'));
        let run = mark.map_or(0, |c| trimmed.chars().take_while(|&x| x == c).count());
        match (fence, mark) {
            // A block closes only at a fence of its own mark, as long or longer, with nothing after.
            (Some((open, len)), Some(c)) if c == open && run >= len && trimmed[run..].trim().is_empty() => {
                fence = None;
            }
            // A backtick fence's info string holds no backtick: "```x``` and" is inline code.
            (None, Some(c)) if run >= 3 && !(c == '`' && trimmed[run..].contains('`')) => {
                fence = Some((c, run));
            }
            _ => {}
        }
        if fence.is_none() {
            clozes = cloze_depth(row, clozes);
        }
        previous_blank = row.trim().is_empty();
        at += row.len();
    }
    let cut = blank.best().or_else(|| line.best()).unwrap_or(0);
    text[..cut].trim_end()
}

/// The cut points seen, keeping the last at or before the target and the
/// first after it.
struct Cuts {
    target: usize,
    before: Option<usize>,
    after: Option<usize>,
}

impl Cuts {
    const fn new(target: usize) -> Self {
        Cuts { target, before: None, after: None }
    }

    fn offer(&mut self, at: usize) {
        if at <= self.target {
            self.before = Some(at);
        } else if self.after.is_none() {
            self.after = Some(at);
        }
    }

    fn best(&self) -> Option<usize> {
        self.before.or(self.after)
    }
}

/// How many clozes are open after `row`, given `open` before it.
fn cloze_depth(row: &str, mut open: usize) -> usize {
    let bytes = row.as_bytes();
    let mut i = 0;
    while i + 1 < bytes.len() {
        if bytes[i..].starts_with(b"{{c") {
            let digits = bytes[i + 3..].iter().take_while(|b| b.is_ascii_digit()).count();
            if digits > 0 && bytes[i + 3 + digits..].starts_with(b"::") {
                open += 1;
                i += 5 + digits;
                continue;
            }
        }
        if open > 0 && bytes[i..].starts_with(b"}}") {
            open -= 1;
            i += 2;
            continue;
        }
        i += 1;
    }
    open
}

#[cfg(test)]
#[allow(clippy::format_collect, reason = "made-up text, built once")]
mod tests {
    use super::*;

    #[test]
    fn a_long_field_is_cut_at_a_blank_line_near_2000_characters() {
        let text: String = (0..200).map(|i| format!("Paragraph {i:03} is here.\n\n")).collect();
        let cut = opening(&text);
        assert!(cut.len() <= 2_000 && cut.len() > 1_900, "{}", cut.len());
        assert!(cut.ends_with("is here."));
    }

    #[test]
    fn a_line_break_serves_when_there_is_no_blank_line() {
        let text: String = (0..200).map(|i| format!("Line {i:03} of one paragraph.\n")).collect();
        let cut = opening(&text);
        assert!(cut.len() <= 2_000 && cut.ends_with("of one paragraph."), "{}", cut.len());
    }

    #[test]
    fn never_inside_a_code_block() {
        let code: String = (0..300).map(|i| format!("let x{i} = {i};\n")).collect();
        let text = format!("Intro.\n\n```rust\n{code}```\n\nAfter.\n");
        assert_eq!(opening(&text), "Intro.");
    }

    #[test]
    fn never_inside_a_four_backtick_block_holding_a_fence() {
        let code: String = (0..300).map(|i| format!("let x{i} = {i};\n")).collect();
        let text = format!("Intro.\n\n````md\n```\nlet a = 1;\n\n{code}```\n````\n\nAfter.\n");
        assert_eq!(opening(&text), "Intro.");
    }

    #[test]
    fn inline_code_at_a_line_start_opens_no_block() {
        let rest: String = (0..200).map(|i| format!("Paragraph {i:03} is here.\n\n")).collect();
        let text = format!("```x``` is inline code.\n\n{rest}");
        let cut = opening(&text);
        assert!(cut.len() > 1_900 && cut.ends_with("is here."), "{}", cut.len());
    }

    #[test]
    fn never_inside_a_code_block_in_a_list_item_or_quote() {
        let code: String = (0..300).map(|i| format!("   let x{i} = {i};\n\n")).collect();
        for marker in ["- ", "1. ", "> "] {
            let text = format!("Intro.\n\n{marker}```rust\n{code}   ```\n\nAfter.\n");
            assert_eq!(opening(&text), "Intro.", "{marker:?}");
        }
    }

    #[test]
    fn never_inside_a_cloze() {
        let inside: String = (0..300).map(|i| format!("line {i}\n\n")).collect();
        let text = format!("Intro.\n\n{{{{c1::{inside}}}}}\n\nAfter.\n");
        assert_eq!(opening(&text), "Intro.");
    }

    #[test]
    fn nothing_to_cut_leaves_an_empty_opening() {
        assert_eq!(opening(&"x".repeat(300_000)), "");
    }
}
