//! Makes a `Formula` of a text.

use revontulet::Clip;
use revontulet::Condition;
use revontulet::Formula;
use revontulet::SampleRead;

use crate::formula::token;
use crate::formula::token::Piece;
use crate::formula::token::Token;
use crate::formula::words;
use crate::setting::Clips;
use crate::similar;

/// How deep brackets can be inside each other, as each level takes some of the stack.
const MOST_LEVELS: usize = 64;

/// The most numbers that `median` takes. More would take hundreds of operations.
const MOST_SORTED: usize = 25;

/// How far a clip can be read from the place that is made.
const FARTHEST: f32 = 4096.0;

const FUNCTIONS: [&str; 15] = [
    "abs", "sqrt", "exp", "log", "sin", "cos", "floor", "round", "trunc", "min", "max", "median",
    "clamp", "pow", "if",
];

/// A formula, and the clips that it reads after the current one.
#[derive(Debug)]
pub(super) struct Found {
    pub formula: Formula,
    pub names: Vec<String>,
    pub clips: Vec<Clip>,
}

enum Value {
    Number(Formula),
    Truth(Condition),
}

struct Reader<'text> {
    text: &'text str,
    tokens: Vec<Token<'text>>,
    next: usize,
    levels: usize,
    clips: &'text Clips,
    found: Vec<(&'text str, Clip)>,
}

/// Fails with what is wrong, and where.
pub(super) fn read(text: &str, clips: &Clips) -> Result<Found, String> {
    let mut reader = Reader {
        text,
        tokens: token::tokens(text)?,
        next: 0,
        levels: 0,
        clips,
        found: Vec::new(),
    };
    let result = reader.whole();
    let formula = result.map_err(|reason| reader.placed(&reason))?;
    let (names, clips) = reader.found.into_iter().unzip::<_, _, Vec<&str>, _>();
    Ok(Found {
        formula,
        names: names.into_iter().map(str::to_owned).collect(),
        clips,
    })
}

impl<'text> Reader<'text> {
    fn whole(&mut self) -> Result<Formula, String> {
        let value = self.either()?;
        if let Some(piece) = self.peek() {
            return Err(format!("{} is too much", shown(piece)));
        }
        number(value)
    }

    /// The reason with what was read before it.
    fn placed(&self, reason: &str) -> String {
        let read = self.tokens.get(..self.next).unwrap_or_default();
        let Some(last) = read.last() else {
            return reason.to_owned();
        };
        // Some words are enough to find it.
        let first = &read[read.len().saturating_sub(6)];
        let before = self.text.get(first.place.start..last.place.end);
        let dots = if read.len() > 6 { "…" } else { "" };
        format!("{reason} (at `{dots}{}`)", before.unwrap_or_default())
    }

    fn peek(&self) -> Option<Piece<'text>> {
        self.tokens.get(self.next).map(|token| token.piece)
    }

    /// Goes on if this comes next.
    fn takes(&mut self, piece: Piece<'_>) -> bool {
        let is_next = self.peek() == Some(piece);
        self.next += usize::from(is_next);
        is_next
    }

    fn needs(&mut self, sign: &'static str) -> Result<(), String> {
        if self.takes(Piece::Sign(sign)) {
            return Ok(());
        }
        Err(match self.peek() {
            Some(piece) => format!("`{sign}` is missing before {}", shown(piece)),
            None => format!("`{sign}` is missing at the end"),
        })
    }

    /// Which of these signs comes next.
    fn sign(&mut self, signs: &[&'static str]) -> Option<&'static str> {
        let found = signs
            .iter()
            .find(|sign| self.peek() == Some(Piece::Sign(sign)))?;
        self.next += 1;
        Some(found)
    }

    /// Something in brackets or behind a sign, which can hold the same again.
    fn deeper<T>(
        &mut self,
        part: impl FnOnce(&mut Self) -> Result<T, String>,
    ) -> Result<T, String> {
        if self.levels == MOST_LEVELS {
            return Err("there are too many brackets in each other".to_owned());
        }
        self.levels += 1;
        let result = part(self);
        self.levels -= 1;
        result
    }

    fn either(&mut self) -> Result<Value, String> {
        let mut value = self.both()?;
        while self.takes(Piece::Word("or")) {
            let other = truth(self.both()?)?;
            value = Value::Truth(truth(value)? | other);
        }
        Ok(value)
    }

    fn both(&mut self) -> Result<Value, String> {
        let mut value = self.opposite()?;
        while self.takes(Piece::Word("and")) {
            let other = truth(self.opposite()?)?;
            value = Value::Truth(truth(value)? & other);
        }
        Ok(value)
    }

    fn opposite(&mut self) -> Result<Value, String> {
        if self.takes(Piece::Word("not")) {
            let value = self.deeper(Self::opposite)?;
            return Ok(Value::Truth(!truth(value)?));
        }
        self.comparison()
    }

    fn comparison(&mut self) -> Result<Value, String> {
        let value = self.sum()?;
        let Some(sign) = self.sign(&["==", "!=", ">=", "<=", ">", "<"]) else {
            return Ok(value);
        };
        let (one, other) = (number(value)?, number(self.sum()?)?);
        Ok(Value::Truth(match sign {
            "==" => one.is_equal_to(other),
            "!=" => !one.is_equal_to(other),
            ">=" => one.is_at_least(other),
            "<=" => one.is_at_most(other),
            ">" => one.is_above(other),
            _ => one.is_below(other),
        }))
    }

    fn sum(&mut self) -> Result<Value, String> {
        let mut value = self.product()?;
        while let Some(sign) = self.sign(&["+", "-"]) {
            let (one, other) = (number(value)?, number(self.product()?)?);
            value = Value::Number(if sign == "+" {
                one + other
            } else {
                one - other
            });
        }
        Ok(value)
    }

    fn product(&mut self) -> Result<Value, String> {
        let mut value = self.signed()?;
        while let Some(sign) = self.sign(&["*", "/", "%"]) {
            let (one, other) = (number(value)?, number(self.signed()?)?);
            value = Value::Number(match sign {
                "*" => one * other,
                "/" => one / other,
                _ => one % other,
            });
        }
        Ok(value)
    }

    fn signed(&mut self) -> Result<Value, String> {
        if self.takes(Piece::Sign("-")) {
            return Ok(Value::Number(-number(self.deeper(Self::signed)?)?));
        }
        self.single()
    }

    fn single(&mut self) -> Result<Value, String> {
        let piece = self.peek().ok_or("something is missing at the end")?;
        self.next += 1;
        match piece {
            Piece::Number(number) => Ok(Value::Number(number.into())),
            Piece::Sign("(") => {
                let value = self.deeper(Self::either)?;
                self.needs(")")?;
                Ok(value)
            }
            Piece::Word(name)
                if self.peek() == Some(Piece::Sign("(")) && !words::is_taken(name) =>
            {
                self.next += 1;
                self.deeper(|reader| reader.function(name))
            }
            Piece::Word(name) => self.word(name),
            Piece::Sign(sign) => {
                self.next -= 1;
                Err(format!("a number or a clip is missing before `{sign}`"))
            }
        }
    }

    fn word(&mut self, name: &'text str) -> Result<Value, String> {
        let is_clip = self.clips.contains_key(name);
        if is_clip && words::is_taken(name) {
            return Err(format!(
                "`{name}` is a word of formulas, and also a clip above. Give that another name"
            ));
        }
        if let Some((_, make)) = words::PLACES.iter().find(|(word, _)| *word == name) {
            return Ok(Value::Number(make()));
        }
        if words::LOGIC.contains(&name) {
            return Err(format!("something is missing before `{name}`"));
        }
        let mut read = SampleRead::clip(self.clip(name)?);
        if self.takes(Piece::Sign("[")) {
            let right = self.distance()?;
            self.needs(",")?;
            let down = self.distance()?;
            read = read.shifted(right, down);
            if self.takes(Piece::Sign(",")) {
                let later = self.distance()?;
                read = read.later(isize::try_from(later).map_err(|error| error.to_string())?);
            }
            self.needs("]")?;
        }
        Ok(Value::Number(read.into()))
    }

    /// The number of a clip. 0 is the one that the formula changes.
    fn clip(&mut self, name: &'text str) -> Result<usize, String> {
        if name == words::CURRENT {
            return Ok(0);
        }
        if let Some(place) = self.found.iter().position(|(other, _)| *other == name) {
            return Ok(place + 1);
        }
        let Some(clip) = self.clips.get(name) else {
            let names = self.clips.keys().map(String::as_str);
            let known = names
                .chain([words::CURRENT])
                .chain(words::PLACES.iter().map(|(word, _)| *word));
            return Err(format!(
                "no clip above is named `{name}`{}",
                similar::suggestion(name, known)
            ));
        };
        self.found.push((name, clip.clone()));
        Ok(self.found.len())
    }

    /// A plain whole number, as places around a sample have to be known.
    fn distance(&mut self) -> Result<i32, String> {
        let is_negative = self.takes(Piece::Sign("-"));
        match self.peek() {
            Some(Piece::Number(number)) if number.fract() == 0.0 && number <= FARTHEST => {
                self.next += 1;
                #[expect(clippy::cast_possible_truncation, reason = "it is small and whole")]
                let number = number as i32;
                Ok(if is_negative { -number } else { number })
            }
            _ => Err(format!(
                "`[right, down]` takes plain whole numbers up to {FARTHEST}"
            )),
        }
    }

    /// A function whose bracket is open.
    fn function(&mut self, name: &str) -> Result<Value, String> {
        if name == "if" {
            let condition = truth(self.either()?)?;
            self.needs(",")?;
            let if_true = number(self.either()?)?;
            self.needs(",")?;
            let if_not = number(self.either()?)?;
            self.needs(")")?;
            return Ok(Value::Number(condition.choose(if_true, if_not)));
        }
        if !FUNCTIONS.contains(&name) {
            return Err(format!(
                "there is no function `{name}`{}",
                similar::suggestion(name, FUNCTIONS)
            ));
        }
        let mut numbers = vec![number(self.either()?)?];
        while self.takes(Piece::Sign(",")) {
            numbers.push(number(self.either()?)?);
        }
        self.needs(")")?;
        applied(name, &numbers).map(Value::Number)
    }
}

fn applied(name: &str, numbers: &[Formula]) -> Result<Formula, String> {
    let needed = match (name, numbers) {
        ("abs", [one]) => return Ok(one.abs()),
        ("sqrt", [one]) => return Ok(one.sqrt()),
        ("exp", [one]) => return Ok(one.exp()),
        ("log", [one]) => return Ok(one.ln()),
        ("sin", [one]) => return Ok(one.sin()),
        ("cos", [one]) => return Ok(one.cos()),
        ("floor", [one]) => return Ok(one.floor()),
        ("round", [one]) => return Ok(one.round()),
        ("trunc", [one]) => return Ok(one.trunc()),
        ("pow", [one, other]) => return Ok(one.pow(other)),
        ("clamp", [one, least, most]) => return Ok(one.clamp(least, most)),
        ("min", [first, others @ ..]) if !others.is_empty() => {
            return Ok(others
                .iter()
                .fold(first.clone(), |least, one| least.min(one)));
        }
        ("max", [first, others @ ..]) if !others.is_empty() => {
            return Ok(others.iter().fold(first.clone(), |most, one| most.max(one)));
        }
        ("median", all) if all.len() % 2 == 1 && all.len() <= MOST_SORTED => {
            return Ok(Formula::sorted_list(all).swap_remove(all.len() / 2));
        }
        ("pow", _) => "2 numbers".to_owned(),
        ("clamp", _) => "3 numbers: what to limit, the least and the most".to_owned(),
        ("min" | "max", _) => "2 numbers or more".to_owned(),
        ("median", _) => format!("an odd count of numbers, at most {MOST_SORTED}"),
        _ => "1 number".to_owned(),
    };
    Err(format!("`{name}` takes {needed}, not {}", numbers.len()))
}

fn number(value: Value) -> Result<Formula, String> {
    match value {
        Value::Number(formula) => Ok(formula),
        Value::Truth(_) => Err("a number is needed, but this is true or false. \
             Write `if(a > b, 255, 0)` to make a number of it"
            .to_owned()),
    }
}

fn truth(value: Value) -> Result<Condition, String> {
    match value {
        Value::Truth(condition) => Ok(condition),
        Value::Number(_) => {
            Err("a comparison such as `a > b` is needed, but this is a number".to_owned())
        }
    }
}

fn shown(piece: Piece<'_>) -> String {
    match piece {
        Piece::Number(number) => format!("`{number}`"),
        Piece::Word(word) => format!("`{word}`"),
        Piece::Sign(sign) => format!("`{sign}`"),
    }
}

#[cfg(test)]
mod tests {
    use revontulet::ClipInfo;
    use revontulet::FiltersExt;
    use revontulet::FrameShape;
    use revontulet::PlaneFormulas;
    use revontulet::PlaneLayout;
    use revontulet::RenderExt;
    use revontulet::SampleFormat;

    use super::*;

    /// A grey clip of 4 by 4 samples, each of which is a number that a formula gives.
    fn filled(formula: impl Into<Formula>) -> Clip {
        let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, 4, 4);
        let info = ClipInfo::try_new(shape, 3).expect("the shape is possible");
        revontulet_testkit::generated_clip(info)
            .calculate([], &PlaneFormulas::all(formula))
            .expect("the formula is right")
    }

    /// The clip `film` has 10 times the column and the frame on top, and `clean` has 7.
    fn clips() -> Clips {
        let film = Formula::column() * 10.0 + Formula::frame();
        Clips::from([
            ("film".to_owned(), filled(film)),
            ("clean".to_owned(), filled(7.0)),
            ("row".to_owned(), filled(1.0)),
        ])
    }

    /// What a formula gives in column 2 and row 1 of frame 1, if the current clip has 100.
    fn value(text: &str) -> f32 {
        let found = read(text, &clips()).unwrap_or_else(|reason| panic!("{text}: {reason}"));
        let made = filled(100.0)
            .calculate(found.clips, &PlaneFormulas::all(found.formula))
            .expect("it can be calculated");
        let frame = made.frame(1).expect("it renders");
        let mut rows = frame.rows::<f32>(0).expect("it has floats");
        // Floats are stored with white as 1.
        rows.nth(1).expect("four rows")[2] * 255.0
    }

    #[test]
    fn formulas_calculate_as_they_are_read() {
        for (text, expected) in [
            ("clip", 100.0),
            ("film", 21.0),
            ("(film + clean) / 2", 14.0),
            ("2 + 3 * 4", 14.0),
            ("20 - 3 - 4", 13.0),
            ("100 / 5 / 2", 10.0),
            ("-2 * -3 + 17 % 5", 8.0),
            ("10 - -clean", 17.0),
            ("film[-1, 0] + film[1,2]", 42.0),
            ("film[0, 0, 1] - film[0, 0, -1]", 2.0),
            ("column + frame + width * height", 19.0),
            ("min(film, clean, 9) + max(1, 2)", 9.0),
            ("median(film, clean, 9)", 9.0),
            ("clamp(film, 0, 20) + pow(3, 2)", 29.0),
            (
                "sqrt(16) + abs(-3) + floor(2.7) + round(2.7) + trunc(1.5)",
                13.0,
            ),
            ("if(film > clean, 1, 2)", 1.0),
            ("if(film < clean or frame == 1 and film >= 20, 1, 2)", 1.0),
            ("if(not film > clean, 1, 2)", 2.0),
            ("if(not (column != 2) and (clean <= 8), 1, 2)", 1.0),
        ] {
            let found = value(text);
            assert!((found - expected).abs() < 0.001, "{text}: {found}");
        }
    }

    #[test]
    fn each_clip_is_read_once() {
        let found = read("clean + film + clean + clip", &clips()).expect("it is right");
        assert_eq!(found.names, ["clean", "film"], "in their order");
        assert_eq!(found.clips.len(), 2, "without the current one");
    }

    #[test]
    fn mistakes_say_what_and_where() {
        for (text, expected) in [
            ("", "missing at the end"),
            ("film +", "missing at the end (at `film +`)"),
            ("film clean", "`clean` is too much (at `film`)"),
            ("(film", "`)` is missing at the end"),
            ("film * / 2", "missing before `/`"),
            ("filmm + 1", "Did you mean `film`?"),
            ("row + 1", "Give that another name"),
            ("mix(film, 2)", "no function `mix`"),
            ("mun(film, 2)", "Did you mean `min`?"),
            ("film > 3", "true or false"),
            ("film > 3 > 2", "`>` is too much"),
            ("if(film, 1, 2)", "a comparison"),
            ("min(film)", "2 numbers or more, not 1"),
            ("median(film, 1)", "an odd count"),
            ("film[1]", "`,` is missing"),
            ("film[clean, 1]", "plain whole numbers"),
            ("film[0.5, 1]", "plain whole numbers"),
            ("film[0, 5000]", "plain whole numbers"),
            ("3 and film > 1", "a comparison"),
            ("3 + and", "missing before `and`"),
            ("film = 3", "Write `==`"),
        ] {
            let reason = read(text, &clips()).expect_err("it is wrong");
            assert!(reason.contains(expected), "{text}: {reason}");
        }
    }

    /// A text of a megabyte ends with a reason, and not with a crash.
    #[test]
    fn long_formulas_do_no_harm() {
        for text in [
            "(".repeat(1 << 20),
            "-".repeat(1 << 20),
            "not ".repeat(1 << 18),
            "abs(".repeat(1 << 18),
        ] {
            let reason = read(&text, &clips()).expect_err("it is too deep");
            assert!(reason.contains("too many brackets"), "{reason}");
        }
        let sum = format!("1{}", "+1".repeat(1 << 18));
        let found = read(&sum, &clips()).expect("each part is right");
        let made = filled(1.0).calculate([], &PlaneFormulas::all(found.formula));
        assert!(made.is_err(), "the filter refuses it");
    }
}
