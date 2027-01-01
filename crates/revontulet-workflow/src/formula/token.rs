//! Takes a formula apart into numbers, words and signs.

use std::ops::Range;

/// The signs, those of two letters first.
const SIGNS: [&str; 16] = [
    "==", "!=", ">=", "<=", "+", "-", "*", "/", "%", ">", "<", "(", ")", "[", "]", ",",
];

/// A piece of a formula.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Piece<'text> {
    Number(f32),
    /// The name of a clip, a function or the like.
    Word(&'text str),
    Sign(&'static str),
}

/// A piece and where it is, in bytes.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Token<'text> {
    pub piece: Piece<'text>,
    pub place: Range<usize>,
}

/// Fails with what is no piece of a formula.
pub(super) fn tokens(text: &str) -> Result<Vec<Token<'_>>, String> {
    let mut tokens = Vec::new();
    let mut start = 0;
    loop {
        let rest = text.get(start..).unwrap_or_default();
        let trimmed = rest.trim_start();
        start += rest.len() - trimmed.len();
        let Some(first) = trimmed.chars().next() else {
            return Ok(tokens);
        };
        let (piece, length) = if first.is_ascii_digit() || first == '.' {
            let length = number_length(trimmed);
            let digits = trimmed.get(..length).unwrap_or_default();
            let number = digits
                .parse()
                .map_err(|_| format!("`{digits}` is no number"))?;
            (Piece::Number(number), length)
        } else if is_letter(first) {
            let length = trimmed.find(|letter| !is_letter(letter));
            let length = length.unwrap_or(trimmed.len());
            (
                Piece::Word(trimmed.get(..length).unwrap_or_default()),
                length,
            )
        } else {
            let sign = SIGNS.into_iter().find(|sign| trimmed.starts_with(sign));
            let sign = sign.ok_or_else(|| no_sign(first))?;
            (Piece::Sign(sign), sign.len())
        };
        tokens.push(Token {
            piece,
            place: start..start + length,
        });
        start += length;
    }
}

fn no_sign(letter: char) -> String {
    let instead = match letter {
        '=' => ". Write `==` to compare",
        '&' => ". Write `and`",
        '|' => ". Write `or`",
        '!' => ". Write `not`, or `!=` for two that differ",
        '^' => ". Write `pow(a, b)` for a power",
        '?' => ". Write `if(a > b, 1, 0)` to choose",
        _ => "",
    };
    format!("`{letter}` means nothing in a formula{instead}")
}

/// What names of clips are made of.
fn is_letter(letter: char) -> bool {
    letter.is_alphanumeric() || letter == '_'
}

/// How long the number at the start is: digits, a point, and a power of ten such as `e-3`.
fn number_length(text: &str) -> usize {
    let digits = |from: usize| {
        let rest = text.get(from..).unwrap_or_default();
        from + rest.len()
            - rest
                .trim_start_matches(|letter: char| letter.is_ascii_digit())
                .len()
    };
    let mut end = digits(0);
    if text.get(end..).is_some_and(|rest| rest.starts_with('.')) {
        end = digits(end + 1);
    }
    let rest = text.get(end..).unwrap_or_default();
    if let Some(power) = rest.strip_prefix(['e', 'E']) {
        let sign = usize::from(power.starts_with(['+', '-']));
        let start = end + 1 + sign;
        if digits(start) > start {
            end = digits(start);
        }
    }
    end
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_end_where_the_next_begins() {
        let found = tokens("1.5e-3*größe>=.5[2]").expect("it is right");
        let pieces: Vec<_> = found.iter().map(|token| token.piece).collect();
        assert_eq!(
            pieces,
            [
                Piece::Number(0.0015),
                Piece::Sign("*"),
                Piece::Word("größe"),
                Piece::Sign(">="),
                Piece::Number(0.5),
                Piece::Sign("["),
                Piece::Number(2.0),
                Piece::Sign("]"),
            ],
            "the pieces"
        );
        assert_eq!(found[2].place, 7..14, "in bytes");
    }

    #[test]
    fn what_is_no_piece_is_refused() {
        for (text, expected) in [
            ("a = b", "=="),
            ("a & b", "and"),
            ("a # b", "#"),
            (".", "."),
        ] {
            let reason = tokens(text).expect_err("it is wrong");
            assert!(reason.contains(expected), "{text}: {reason}");
        }
    }
}
