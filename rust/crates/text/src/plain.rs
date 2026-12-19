//! Plain text: every line is a paragraph, except in tables.

use crate::chars::{trim, trim_end, trim_start};
use crate::error::DocumentError;
use crate::model::{Align, Block, Kind, Span};
use crate::tables::{Room, table_at};

/// "-> text <-" is centred, "-> text ->" is set to the right.
pub(crate) fn split_alignment(line: &str) -> Option<(&str, Align)> {
    let rest = trim_end(trim_start(line).strip_prefix("->")?);
    let (inside, align) = match rest.strip_suffix("<-") {
        Some(inside) => (inside, Align::Center),
        None => (rest.strip_suffix("->")?, Align::Right),
    };
    let text = trim(inside);
    if !text.is_empty() {
        return Some((text, align));
    }
    // of nothing but spaces the last one is the text
    let last = inside.char_indices().next_back()?.0;
    Some((&inside[last..], align))
}

/// Reads plain text.
///
/// # Errors
///
/// [`DocumentError::TableLarge`] for tables nobody could draw.
pub fn parse_plain(text: &str) -> Result<Vec<Block>, DocumentError> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut blocks = Vec::new();
    let mut room = Room::default();
    let words = |text: &str| if text.is_empty() { Vec::new() } else { vec![Span::new(text)] };
    for (number, page) in text.split('\x0c').enumerate() {
        if number > 0 {
            blocks.push(Block::new(Kind::PageBreak, Vec::new()));
        }
        let lines: Vec<&str> = page.split('\n').collect();
        let mut i = 0;
        while i < lines.len() {
            let line = lines[i];
            if let Some((block, after)) = table_at(&lines, i, words, &mut room)? {
                blocks.push(block);
                i = after;
                continue;
            }
            i += 1;
            blocks.push(if let Some((text, align)) = split_alignment(line) {
                Block { align, ..Block::paragraph(text) }
            } else if trim(line).is_empty() {
                Block::new(Kind::Blank, Vec::new())
            } else {
                Block::new(Kind::Paragraph { indent: true, scale: 1.0 }, vec![Span::new(trim(line))])
            });
        }
    }
    while blocks.last().is_some_and(|block| block.kind == Kind::Blank) {
        blocks.pop();
    }
    Ok(blocks)
}
