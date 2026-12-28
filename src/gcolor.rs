// =============================================================================
// EH3D-PHOENIX-CNC - src/gcolor.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! What each piece of a G-code text is, so that the editor can colour it: moves, other G and M codes, axes, feed and speed, tool, line
//! numbers, comments and the lines that address the controller. It only says how to draw the text: nothing is read from it to move or to
//! check a machine. The pieces cover the text from end to end, in order, and never split a character. It needs nothing but the standard
//! library.

use std::ops::Range;

/// What a piece of the text is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Anything else (spaces, words the program does not know).
    Plain,
    /// `G0` to `G3`: a move.
    Motion,
    /// The other `G` codes.
    Code,
    /// An `M` code.
    Misc,
    /// An axis or a letter of the geometry (`X Y Z A B C U V W I J K R`) with its number.
    Axis,
    /// The feed or the speed (`F`, `S`) with its number.
    Rate,
    /// The tool (`T`, `H`, `D`) with its number.
    Tool,
    /// The number of a line (`N`), a checksum (`*57`), a program number (`O`) and the mark `%`.
    Number,
    /// A comment, `(...)` or `;` to the end of the line.
    Comment,
    /// A line for the controller itself (`$...`).
    System,
}

/// A text longer than this (bytes) is left without colours, so that typing in a very large program does not get slow.
pub const MAX_BYTES: usize = 200_000;

/// The kind of a word that starts with `letter` and whose number is `number`.
fn kind_of(letter: u8, number: &str) -> Kind {
    match letter.to_ascii_uppercase() {
        b'G' => match number.parse::<f64>() {
            Ok(v) if v == 0.0 || v == 1.0 || v == 2.0 || v == 3.0 => Kind::Motion,
            _ => Kind::Code,
        },
        b'M' => Kind::Misc,
        b'X' | b'Y' | b'Z' | b'A' | b'B' | b'C' | b'U' | b'V' | b'W' | b'I' | b'J' | b'K'
        | b'R' => Kind::Axis,
        b'F' | b'S' => Kind::Rate,
        b'T' | b'H' | b'D' => Kind::Tool,
        b'N' | b'O' => Kind::Number,
        _ => Kind::Plain,
    }
}

/// Where the number that starts at `from` ends: a sign, digits and a point, or a parameter (`#3`), with the spaces before it. `from` when
/// there is no number.
fn number_end(line: &[u8], from: usize) -> usize {
    let mut i = from;
    while i < line.len() && line[i] == b' ' {
        i += 1;
    }
    if i < line.len() && matches!(line[i], b'+' | b'-') {
        i += 1;
    }
    if i < line.len() && line[i] == b'#' {
        i += 1;
    }
    let digits_from = i;
    while i < line.len() && (line[i].is_ascii_digit() || line[i] == b'.') {
        i += 1;
    }
    if i == digits_from {
        from
    } else {
        i
    }
}

fn push(out: &mut Vec<(Range<usize>, Kind)>, range: Range<usize>, kind: Kind) {
    if range.is_empty() {
        return;
    }
    match out.last_mut() {
        Some((r, k)) if *k == kind && r.end == range.start => r.end = range.end,
        _ => out.push((range, kind)),
    }
}

/// The pieces of one line (without its end of line), placed from `base`.
fn line_spans(line: &str, base: usize, out: &mut Vec<(Range<usize>, Kind)>) {
    let b = line.as_bytes();
    let first = line.trim_start();
    if first.starts_with('$') {
        push(out, base..base + b.len(), Kind::System);
        return;
    }
    if first.starts_with('%') {
        push(out, base..base + b.len(), Kind::Number);
        return;
    }
    let mut i = 0;
    // where the text that is not a word started
    let mut plain = 0;
    while i < b.len() {
        let c = b[i];
        let (end, kind) = if c == b';' {
            (b.len(), Kind::Comment)
        } else if c == b'(' {
            let close = line[i..].find(')').map_or(b.len(), |p| i + p + 1);
            (close, Kind::Comment)
        } else if c == b'*' {
            let end = number_end(b, i + 1);
            (end.max(i + 1), Kind::Number)
        } else if c.is_ascii_alphabetic() {
            let end = number_end(b, i + 1);
            if end == i + 1 {
                i += 1;
                continue;
            }
            let number = line[i + 1..end].trim();
            (end, kind_of(c, number))
        } else {
            i += 1;
            continue;
        };
        push(out, base + plain..base + i, Kind::Plain);
        push(out, base + i..base + end, kind);
        // the words of a message (`M117 text`) are not G-code
        let message = kind == Kind::Misc && matches!(line[i + 1..end].trim(), "117" | "118");
        i = end;
        plain = end;
        if message {
            break;
        }
    }
    push(out, base + plain..base + b.len(), Kind::Plain);
}

/// The pieces of the whole text, in order and without holes.
pub fn spans(text: &str) -> Vec<(Range<usize>, Kind)> {
    let mut out = Vec::new();
    if text.len() > MAX_BYTES {
        push(&mut out, 0..text.len(), Kind::Plain);
        return out;
    }
    let mut base = 0;
    for piece in text.split_inclusive('\n') {
        let line = piece.trim_end_matches(['\n', '\r']);
        line_spans(line, base, &mut out);
        push(&mut out, base + line.len()..base + piece.len(), Kind::Plain);
        base += piece.len();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pieces that are not plain, as text.
    fn words(text: &str) -> Vec<(&str, Kind)> {
        spans(text)
            .into_iter()
            .filter(|(_, k)| *k != Kind::Plain)
            .map(|(r, k)| (&text[r], k))
            .collect()
    }

    fn whole(text: &str) {
        let mut at = 0;
        for (r, _) in spans(text) {
            assert_eq!(r.start, at, "{text:?}");
            assert!(text.get(r.clone()).is_some(), "{text:?} {r:?}");
            at = r.end;
        }
        assert_eq!(at, text.len(), "{text:?}");
    }

    #[test]
    fn the_words_of_a_line_have_their_kinds() {
        assert_eq!(
            words("N10 G1 X-1.5 F100 S 12000 T2 M6 G21 ; go"),
            vec![
                ("N10", Kind::Number),
                ("G1", Kind::Motion),
                ("X-1.5", Kind::Axis),
                ("F100", Kind::Rate),
                ("S 12000", Kind::Rate),
                ("T2", Kind::Tool),
                ("M6", Kind::Misc),
                ("G21", Kind::Code),
                ("; go", Kind::Comment),
            ]
        );
        assert_eq!(
            words("g00x1"),
            vec![("g00", Kind::Motion), ("x1", Kind::Axis)]
        );
        assert_eq!(words("G38.2 Z#1*57")[0], ("G38.2", Kind::Code));
        assert_eq!(words("G38.2 Z#1*57")[1], ("Z#1", Kind::Axis));
        assert_eq!(words("G38.2 Z#1*57")[2], ("*57", Kind::Number));
    }

    #[test]
    fn comments_messages_and_system_lines_are_not_read_as_words() {
        assert_eq!(
            words("(G0 X1) G1 (M3"),
            vec![
                ("(G0 X1)", Kind::Comment),
                ("G1", Kind::Motion),
                ("(M3", Kind::Comment)
            ]
        );
        assert_eq!(words("M117 Drilling X10"), vec![("M117", Kind::Misc)]);
        assert_eq!(words("$J=G91 X10"), vec![("$J=G91 X10", Kind::System)]);
        assert_eq!(words("%"), vec![("%", Kind::Number)]);
    }

    #[test]
    fn the_pieces_cover_any_text_and_never_split_a_character() {
        for t in [
            "",
            "\n",
            "G1 X1\r\nG0\n\n",
            "(café ñ) M117 機械 X1\nÑ1 ;é",
            "G X- Y+ Z. *",
        ] {
            whole(t);
        }
    }

    #[test]
    fn a_very_large_text_has_no_colours() {
        let big = "G1 X1\n".repeat(MAX_BYTES / 6 + 2);
        assert_eq!(spans(&big), vec![(0..big.len(), Kind::Plain)]);
    }
}
