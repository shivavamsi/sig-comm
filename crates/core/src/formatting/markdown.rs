//! Five kinds of marks, read in one pass: `**bold**`, `_italic_`, `~~struck~~`, `` `code` `` and
//! `||hidden||`. Whatever does not make a whole, properly nested pair stays as it is written.

use super::Style;

/// The marks other than the backtick, which is its own kind.
const MARKS: [(&str, Style); 4] = [
    ("**", Style::Bold),
    ("_", Style::Italic),
    ("~~", Style::Strikethrough),
    ("||", Style::Spoiler),
];

/// A text without the marks that became styles.
pub(super) struct Styled {
    pub(super) text: String,
    /// Each style with the bytes of `text` it covers, from and to.
    pub(super) styles: Vec<(Style, usize, usize)>,
}

enum Piece<'a> {
    Text(&'a str),
    /// One of `MARKS`, which may open or close a pair.
    Mark(usize),
    Code(&'a str),
}

fn mark_at(rest: &str) -> Option<usize> {
    MARKS.iter().position(|(mark, _)| rest.starts_with(mark))
}

/// The text cut into plain stretches, marks and code.
fn pieces(text: &str) -> Vec<Piece<'_>> {
    let mut pieces = Vec::new();
    let mut plain = 0;
    let mut at = 0;
    while let Some(rest) = text.get(at..).filter(|rest| !rest.is_empty()) {
        let (length, piece) = if let Some(quoted) = rest.strip_prefix('\\') {
            let mark = mark_at(quoted)
                .and_then(|kind| MARKS.get(kind))
                .map(|&(mark, _)| mark.len())
                .or_else(|| quoted.starts_with(['\\', '`']).then_some(1));
            match mark {
                // The backslash goes and what it quotes stays.
                Some(length) => (length + 1, quoted.get(..length).map(Piece::Text)),
                None => (1, None),
            }
        } else if let Some(after) = rest.strip_prefix('`') {
            // Only the last backtick can be without a closing one, so no stretch is read twice.
            match after.find('`') {
                Some(0) => (2, None),
                Some(end) => (end + 2, after.get(..end).map(Piece::Code)),
                None => (1, None),
            }
        } else if let Some((kind, &(mark, _))) =
            mark_at(rest).and_then(|kind| Some((kind, MARKS.get(kind)?)))
        {
            (mark.len(), Some(Piece::Mark(kind)))
        } else {
            (rest.chars().next().map_or(1, char::len_utf8), None)
        };
        if let Some(piece) = piece {
            pieces.extend(text.get(plain..at).map(Piece::Text));
            pieces.push(piece);
            plain = at + length;
        }
        at += length;
    }
    pieces.extend(text.get(plain..).map(Piece::Text));
    pieces
}

/// For each piece that opens or closes a style, the piece it pairs with.
fn pairs(pieces: &[Piece<'_>]) -> Vec<Option<usize>> {
    // Marks of one kind pair in the order they come, so pairs of a kind never overlap.
    let mut of_kind: [Vec<(usize, usize)>; MARKS.len()] = std::array::from_fn(|_| Vec::new());
    let mut open = [None; MARKS.len()];
    for (index, piece) in pieces.iter().enumerate() {
        if let Piece::Mark(kind) = *piece
            && let (Some(waiting), Some(found)) = (open.get_mut(kind), of_kind.get_mut(kind))
        {
            match waiting.take() {
                Some(from) => found.push((from, index)),
                None => *waiting = Some(index),
            }
        }
    }
    // Which pair of a kind a piece lies inside of.
    let inside = |found: &[(usize, usize)], index: usize| {
        let after = found.partition_point(|&(from, _)| from < index);
        let before = after.checked_sub(1)?;
        found
            .get(before)
            .is_some_and(|&(_, to)| index < to)
            .then_some(before)
    };
    let mut partner = vec![None; pieces.len()];
    for (kind, found) in of_kind.iter().enumerate() {
        for &(from, to) in found {
            // Nothing between the two, so there is nothing to style.
            let is_empty = pieces
                .get(from + 1..to)
                .is_none_or(|between| between.iter().all(|piece| matches!(piece, Piece::Text(""))));
            let is_crossing = of_kind
                .iter()
                .enumerate()
                .any(|(other, others)| other != kind && inside(others, from) != inside(others, to));
            if !is_empty && !is_crossing {
                if let Some(opening) = partner.get_mut(from) {
                    *opening = Some(to);
                }
                if let Some(closing) = partner.get_mut(to) {
                    *closing = Some(from);
                }
            }
        }
    }
    partner
}

pub(super) fn styled(source: &str) -> Styled {
    let pieces = pieces(source);
    let partner = pairs(&pieces);
    let mut text = String::with_capacity(source.len());
    let mut styles = Vec::new();
    // Where in `text` each open style began, by the piece that opened it.
    let mut began = vec![0; pieces.len()];
    for (index, piece) in pieces.iter().enumerate() {
        match *piece {
            Piece::Text(plain) => text.push_str(plain),
            Piece::Code(code) => {
                let from = text.len();
                text.push_str(code);
                styles.push((Style::Monospace, from, text.len()));
            }
            Piece::Mark(kind) => {
                let Some(&(mark, style)) = MARKS.get(kind) else {
                    continue;
                };
                match partner.get(index).copied().flatten() {
                    None => text.push_str(mark),
                    Some(closing) if closing > index => {
                        if let Some(from) = began.get_mut(index) {
                            *from = text.len();
                        }
                    }
                    Some(opening) => {
                        if let Some(&from) = began.get(opening) {
                            styles.push((style, from, text.len()));
                        }
                    }
                }
            }
        }
    }
    // In the order they begin, which is the order an app's marks were written in.
    styles.sort_by_key(|&(style, from, _)| (from, style.code()));
    Styled { text, styles }
}
