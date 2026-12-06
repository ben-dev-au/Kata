// SPDX-License-Identifier: AGPL-3.0-or-later
//! HTML text escaping for the markup this crate writes itself.

use std::fmt;

/// Writes `text` with `&`, `<`, `>` and `"` escaped, so it is safe as element
/// text or inside a double-quoted attribute value.
pub(crate) fn escape_into(out: &mut dyn fmt::Write, text: &str) -> fmt::Result {
    let mut last = 0;
    for (i, c) in text.char_indices() {
        let entity = match c {
            '&' => "&amp;",
            '<' => "&lt;",
            '>' => "&gt;",
            '"' => "&quot;",
            _ => continue,
        };
        out.write_str(&text[last..i])?;
        out.write_str(entity)?;
        last = i + 1;
    }
    out.write_str(&text[last..])
}

#[cfg(test)]
mod tests {
    #[test]
    fn escapes_the_four_characters() {
        let mut out = String::new();
        super::escape_into(&mut out, r#"a < b & "c" > d"#).unwrap();
        assert_eq!(out, "a &lt; b &amp; &quot;c&quot; &gt; d");
    }
}
