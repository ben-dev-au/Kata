// SPDX-License-Identifier: AGPL-3.0-or-later
//! Image occlusion notes as picture cards: the shapes a note keeps as text
//! are the boxes Kata reads, so they come in as they are.

use kata_render::Picture;

use super::maths::strip_tags;

/// What makes a cloze a shape.
pub(crate) const MARK: &str = "::image-occlusion:";

/// What stands in for shapes that couldn't be read: a shape no reader
/// takes, so the note is left out and listed as any other whose shapes can't be.
pub(crate) const UNREAD: &str = "{{c1::image-occlusion:unread}}";

/// The front of a picture card, in its parts.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Parts {
    /// The question's Markdown; it may be empty.
    pub question: String,
    /// The picture's own line, `![alt](address)`.
    pub picture: String,
    /// Each box as written.
    pub boxes: Vec<String>,
}

impl Parts {
    /// A picture card's front, taken apart; a box that can't be read is
    /// kept with the rest.
    #[must_use]
    pub fn read(front: &str) -> Parts {
        let read = Picture::read(front);
        Parts {
            picture: read.image.map_or_else(String::new, |image| image.line.to_owned()),
            boxes: read.boxes.iter().map(|b| b.text).chain(read.broken).map(str::to_owned).collect(),
            question: read.question,
        }
    }

    /// The card's front. The first picture alone on its line is the one the
    /// boxes lie on, so a question with such a line of its own comes after.
    #[must_use]
    pub fn front(&self) -> String {
        let (question, picture, boxes) = (self.question.trim(), self.picture.trim(), self.boxes.join("\n"));
        let parts = if Picture::read(question).image.is_some() {
            [picture, &boxes, question]
        } else {
            [question, picture, &boxes]
        };
        parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n\n")
    }
}

/// The boxes in a note's shapes field, in order: none when one of them
/// can't be read, when they ask nothing, or when the field asks something
/// that isn't a box, as the card would lose a question without a word.
#[must_use]
pub fn boxes(html: &str) -> Option<Vec<String>> {
    let text = strip_tags(html).replace(['\n', '\r'], " ");
    let read = Picture::read(&text);
    let asks = read.boxes.iter().any(|b| !b.numbers.is_empty());
    (asks && read.broken.is_empty() && !read.question.contains("{{c"))
        .then(|| read.boxes.iter().map(|b| b.text.to_owned()).collect())
}

/// Whether `markdown` is one picture and nothing else.
#[must_use]
pub fn is_picture(markdown: &str) -> bool {
    let markdown = markdown.trim();
    // A name may hold brackets, which a stored picture's never does.
    let one = markdown.matches("](").count() == 1 && !markdown.contains('\n');
    one && markdown.starts_with("![") && markdown.ends_with(')')
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECT: &str = "{{c1::image-occlusion:rect:left=.1:top=.2:width=.3:height=.1:oi=1}}";
    const OVAL: &str = "{{c2,3::image-occlusion:ellipse:left=.5:top=.2:rx=.1:ry=.1}}";

    #[test]
    fn shapes_are_kept_as_written() {
        let label = "{{c0::image-occlusion:text:left=0:top=0:text=a &lt; b\\: c}}";
        let read = boxes(&format!("{RECT}<br>{OVAL}<div>{label}</div>")).unwrap();
        assert_eq!(read, [RECT, OVAL, "{{c0::image-occlusion:text:left=0:top=0:text=a < b\\: c}}"]);
    }

    #[test]
    fn a_field_with_anything_unread_gives_no_boxes() {
        let label = "{{c0::image-occlusion:text:left=0:top=0:text=only a label}}";
        let broken = "{{c2::image-occlusion:rect:left=.1:top=.2}}";
        for field in ["", "words", label, broken, "{{c1::an ordinary cloze}}"] {
            assert_eq!(boxes(field), None, "{field}");
            if field != label && field != "words" && !field.is_empty() {
                assert_eq!(boxes(&format!("{RECT}<br>{field}")), None, "beside a good one: {field}");
            }
        }
    }

    #[test]
    fn the_picture_with_the_boxes_comes_before_any_other() {
        let parts = |question: &str| Parts {
            question: question.into(),
            picture: "![](media/cell.png)".into(),
            boxes: vec![RECT.into()],
        };
        for question in ["", "Which part?", "Compare:\n\n![](media/other.png)\n\nWhich part?"] {
            let front = parts(question).front();
            let read = Picture::read(&front);
            assert_eq!(read.image.unwrap().src, "media/cell.png", "{front}");
            assert_eq!(read.boxes.len(), 1, "{front}");
            assert_eq!(Parts::read(&front), parts(question), "{front}");
        }
    }

    #[test]
    fn a_picture_is_one_and_nothing_else() {
        assert!(is_picture(" ![a](b%20(1).png) "));
        for not in ["", "words", "![a](b.png) words", "![a](b.png)\n\n![c](d.png)", "[a](b.png)"] {
            assert!(!is_picture(not), "{not}");
        }
    }
}
