//! The words of formulas, and the names of clips in them.

use std::ops::Range;

use revontulet::Formula;

use crate::formula::token;
use crate::formula::token::Piece;

/// The clip that a formula changes.
pub(super) const CURRENT: &str = "clip";

/// Words that join or turn around what is true.
pub(super) const LOGIC: [&str; 3] = ["and", "or", "not"];

/// A word that stands for a number.
type Constant = (&'static str, fn() -> Formula);

/// What does not come from a clip.
pub(super) const PLACES: [Constant; 5] = [
    ("column", Formula::column),
    ("row", Formula::row),
    ("width", Formula::width),
    ("height", Formula::height),
    ("frame", Formula::frame),
];

/// What may be the name of a clip, and where it is, in bytes.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Word<'text> {
    pub(crate) name: &'text str,
    pub(crate) place: Range<usize>,
}

/// Whether formulas use this word for something else than a clip.
pub(super) fn is_taken(word: &str) -> bool {
    word == CURRENT || LOGIC.contains(&word) || PLACES.iter().any(|(name, _)| *name == word)
}

/// What can only be names of clips. Nothing if the text is no formula.
pub(crate) fn words(text: &str) -> Vec<Word<'_>> {
    let tokens = token::tokens(text).unwrap_or_default();
    let mut words = Vec::new();
    for (number, found) in tokens.iter().enumerate() {
        let next = tokens.get(number + 1).map(|token| token.piece);
        if let Piece::Word(name) = found.piece
            && next != Some(Piece::Sign("("))
            && !is_taken(name)
        {
            words.push(Word {
                name,
                place: found.place.clone(),
            });
        }
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn functions_are_no_clips() {
        let found = words("max(film, max) * row + clip[1, 0]");
        let names: Vec<&str> = found.iter().map(|word| word.name).collect();
        assert_eq!(names, ["film", "max"], "a clip can be called `max`");
        assert_eq!(found[1].place, 10..13, "its place");
        assert!(words("film = 2").is_empty(), "no formula");
    }
}
