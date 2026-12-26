// SPDX-License-Identifier: AGPL-3.0-or-later
//! Markdown's lines: what starts each one, and which are in a fence.

/// What starts a line: its quote, list and heading markers.
#[derive(Debug, Default, Clone, Copy)]
pub(super) struct Lead {
    /// How many bytes they take, with the space around them.
    pub(super) len: usize,
    pub(super) quotes: usize,
    /// The space before anything, and before what follows the last quote.
    pub(super) margin: usize,
    pub(super) indent: usize,
    pub(super) item: bool,
    pub(super) heading: bool,
    /// How far in from the last quote a list item's words are.
    column: usize,
}

/// The space `text` starts with, a tab being four, and what follows it.
fn indent(text: &str) -> (usize, &str) {
    let rest = text.trim_start_matches([' ', '\t']);
    (text[..text.len() - rest.len()].chars().map(|c| if c == '\t' { 4 } else { 1 }).sum(), rest)
}

/// `text` past a quote mark and the space that belongs to it.
fn past_quote(text: &str) -> Option<&str> {
    let after = text.strip_prefix('>')?;
    Some(after.strip_prefix(' ').unwrap_or(after))
}

/// The bytes of a list marker at the start of `text`, if one is there.
fn list_marker(text: &str) -> Option<usize> {
    let digits = text.bytes().take(9).take_while(u8::is_ascii_digit).count();
    let len = if text.starts_with(['-', '*', '+']) {
        1
    } else if digits > 0 && text[digits..].starts_with(['.', ')']) {
        digits + 1
    } else {
        return None;
    };
    ends(&text[len..]).then_some(len)
}

/// Whether `line` is a rule across the page: three marks or more, with or
/// without space between them.
pub(super) fn is_break(line: &str) -> bool {
    let mut marks = line.chars().filter(|c| !matches!(c, ' ' | '\t'));
    let Some(mark @ ('-' | '*' | '_')) = marks.next() else { return false };
    let mut more = 0;
    marks.all(|c| {
        more += 1;
        c == mark
    }) && more >= 2
}

/// The bytes at the end of `line` that hold one kind of mark and space, the
/// only part of it that can be a rule.
fn alike_at_end(line: &str) -> usize {
    let mut mark = None;
    let other = |c: char| !matches!(c, ' ' | '\t') && c != *mark.get_or_insert(c);
    line.len() - line.rfind(other).map_or(0, |at| at + line[at..].chars().next().map_or(0, char::len_utf8))
}

/// Whether a marker just before `text` is a word of its own.
fn ends(text: &str) -> bool {
    text.is_empty() || text.starts_with([' ', '\t'])
}

impl Lead {
    pub(super) fn of(line: &str) -> Lead {
        let mut lead = Lead::default();
        let mut rest = line;
        let mut first = true;
        // Whether a list marker came after the last quote.
        let mut listed = false;
        // Asked once: a line may be all markers.
        let mut alike = None;
        let mut is_rule =
            |rest: &str| rest.len() <= *alike.get_or_insert_with(|| alike_at_end(line)) && is_break(rest);
        loop {
            let (space, words) = indent(rest);
            rest = words;
            if first {
                lead.margin = space;
                first = false;
            }
            lead.column += space;
            if !listed {
                lead.indent = space;
            }
            if let Some(after) = past_quote(rest) {
                rest = after;
                lead.quotes += 1;
                (lead.column, listed) = (0, false);
            } else if let Some(marker) = list_marker(rest).filter(|_| !is_rule(rest)) {
                rest = &rest[marker..];
                lead.column += marker;
                (lead.item, listed) = (true, true);
            } else {
                break;
            }
        }
        if !listed {
            lead.column = 0;
        }
        let hashes = rest.bytes().take_while(|&b| b == b'#').count();
        if (1..=6).contains(&hashes) && ends(&rest[hashes..]) {
            lead.heading = true;
            rest = &rest[hashes..];
        }
        lead.len = line.len() - rest.len();
        lead
    }
}

/// The marks that opened a block of code, and what they were in.
#[derive(Debug, Clone, Copy)]
struct Fence {
    mark: char,
    len: usize,
    quotes: usize,
    column: usize,
    /// How far in from the last quote what holds it starts; in a list,
    /// which may hold it at any depth, how far in its marks are.
    indent: usize,
}

impl Fence {
    /// The fence `line` opens, if it opens one. After backticks the
    /// language holds no backtick, or the line is a code span.
    fn opened_by(line: &str) -> Option<Fence> {
        if !line.contains("```") && !line.contains("~~~") {
            return None;
        }
        let lead = Lead::of(line);
        let rest = line[lead.len..].trim_start_matches([' ', '\t']);
        let mark = rest.chars().next().filter(|c| matches!(c, '`' | '~'))?;
        let len = rest.len() - rest.trim_start_matches(mark).len();
        (len >= 3 && !lead.heading && (mark == '~' || !rest[len..].contains('`'))).then_some(Fence {
            mark,
            len,
            quotes: lead.quotes,
            column: lead.column,
            indent: lead.column.max(lead.indent),
        })
    }

    /// `line` past the quotes and space this fence is in, and how much
    /// further in than the fence it starts; `None` when it is outside the
    /// quote or the list item, which ends the fence.
    fn inside(self, line: &str) -> Option<(usize, &str)> {
        let mut rest = line;
        for _ in 0..self.quotes {
            rest = past_quote(indent(rest).1)?;
        }
        let (space, rest) = indent(rest);
        (space >= self.column || rest.is_empty()).then_some((space.saturating_sub(self.indent), rest))
    }

    /// Whether `rest`, a line past what the fence is in, closes it: as many
    /// marks or more, and nothing after them.
    fn closed_by(self, rest: &str) -> bool {
        let after = rest.trim_start_matches(self.mark);
        rest.len() - after.len() >= self.len && indent(after).1.is_empty()
    }
}

/// Where a line is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    Outside,
    /// The fence's first line.
    Opens,
    Inside,
    /// Its last.
    Closes,
}

/// Reads lines in order, keeping track of the fence they are in.
#[derive(Debug, Default, Clone, Copy)]
pub(super) struct Fences {
    open: Option<Fence>,
    in_list: bool,
}

impl Fences {
    pub(super) fn read(&mut self, line: &str) -> Place {
        if let Some(fence) = self.open
            && let Some((further, rest)) = fence.inside(line)
        {
            if further < 4 && fence.closed_by(rest) {
                self.open = None;
                return Place::Closes;
            }
            return Place::Inside;
        }
        let lead = Lead::of(line);
        if lead.item {
            self.in_list = true;
        } else if lead.margin + lead.indent == 0 && !line.trim().is_empty() {
            self.in_list = false;
        }
        // Far enough in, outside a list, a line is code already.
        self.open = Fence::opened_by(line).filter(|_| self.in_list || lead.indent < 4);
        if let Some(fence) = self.open.as_mut().filter(|_| !self.in_list) {
            fence.indent = 0;
        }
        if self.open.is_some() { Place::Opens } else { Place::Outside }
    }

    /// Whether the lines read so far leave a fence open.
    pub(super) fn open(self) -> bool {
        self.open.is_some()
    }

    /// Whether the last line outside a fence belongs to a list.
    pub(super) fn in_list(self) -> bool {
        self.in_list
    }

    /// The line that closes the open fence, if one is needed: a fence in a
    /// typed quote or list item ends with it.
    pub(super) fn closing(self) -> Option<String> {
        self.open.filter(|f| f.quotes == 0 && f.column == 0).map(|f| f.mark.to_string().repeat(f.len))
    }
}

/// Whether some line of `text` opens a fence.
pub(super) fn holds_fence(text: &str) -> bool {
    text.split('\n').any(|line| Fence::opened_by(line).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places(text: &str) -> Vec<Place> {
        let mut fences = Fences::default();
        text.split('\n').map(|line| fences.read(line)).collect()
    }

    #[test]
    fn a_long_line_of_list_markers_is_read_once() {
        let line = format!("{}x", "- ".repeat(60_000));
        let began = std::time::Instant::now();
        let lead = Lead::of(&line);
        assert!(lead.item && lead.len == line.len() - 1);
        assert!(began.elapsed().as_secs() < 2, "{:?}", began.elapsed());
        // A rule in an item is still the item's.
        assert_eq!((Lead::of("* - - -").len, Lead::of("- - -").len, Lead::of("- -").len), (2, 0, 3));
    }

    #[test]
    fn a_line_starts_with_its_markers() {
        let of = |line: &'static str| {
            let lead = Lead::of(line);
            (&line[lead.len..], lead.quotes, lead.item, lead.heading)
        };
        assert_eq!(of("> - ## words"), (" words", 1, true, true));
        assert_eq!(of("  12. words"), ("words", 0, true, false));
        assert_eq!(of("-words #no"), ("-words #no", 0, false, false));
        assert_eq!(of("-"), ("", 0, true, false));
        assert_eq!((Lead::of("  > a").margin, Lead::of("  > a").indent), (2, 0));
    }

    #[test]
    fn a_fence_ends_with_its_marks_or_with_what_it_is_in() {
        use Place::{Closes, Inside, Opens, Outside};
        assert_eq!(places("```rs\n- ```\n~~~\n````\na"), [Opens, Inside, Inside, Closes, Outside]);
        assert_eq!(places("```\n    ```\n   ```"), [Opens, Inside, Closes]);
        assert_eq!(places("> ```\n> a\nb"), [Opens, Inside, Outside]);
        assert_eq!(places("- ```\n\n  a\nb"), [Opens, Inside, Inside, Outside]);
        assert_eq!(places("    ```\na\n- b\n    ```"), [Outside, Outside, Outside, Opens]);
        assert_eq!(places("-```\n```a`b```\n~~~ `"), [Outside, Outside, Opens]);
        // How far in the closing marks may be is told from the page's edge.
        assert_eq!(places("   ~~~\n      ~~~\n<b>\n   ~~~"), [Opens, Inside, Inside, Closes]);
        assert_eq!(places("> ```\n>     ```\n> ```"), [Opens, Inside, Closes]);
        assert_eq!(places("10. a\n    ```\n    ```\nb"), [Outside, Opens, Closes, Outside]);
    }
}
