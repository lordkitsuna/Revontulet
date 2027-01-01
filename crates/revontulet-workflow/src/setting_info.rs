//! What a setting is, for help and for interfaces.

use crate::limits::Limits;

/// A setting of a step.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct SettingInfo {
    /// How files name it.
    pub name: &'static str,
    /// What it does.
    pub about: &'static str,
    /// What it takes.
    pub input: Input,
    /// Which numbers it takes, if it takes any.
    pub limits: Option<Limits>,
    /// What it is if it is left out. `None` if it cannot be.
    pub default: Option<String>,
}

/// What a setting takes.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Input {
    /// Any number.
    Number,
    /// A number without a fraction.
    WholeNumber,
    /// `yes` or `no`.
    YesNo,
    /// One of these.
    Choice(&'static [Choice]),
    /// The name of a clip, which `as` gave it.
    Clip,
    /// Two numbers with `..` between them.
    Range,
    /// A file.
    File,
    /// A word with numbers behind it. This says which there are.
    Phrase(&'static str),
    /// A formula for samples, such as `(film + clean) / 2`, with names of clips in it.
    Formula,
    /// Any text.
    Text,
    /// Several, with commas between them.
    List(Box<Self>),
    /// That, or `none`.
    OrNone(Box<Self>),
}

/// One of the values that a setting can have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Choice {
    /// How files name it.
    pub name: &'static str,
    /// What it means.
    pub about: &'static str,
}

impl SettingInfo {
    /// What to write, in a few words, with the limits of numbers.
    #[must_use]
    pub fn takes(&self) -> String {
        let limits = self.limits.map(Limits::describe).unwrap_or_default();
        self.input.describe_within(&limits)
    }
}

impl Input {
    /// What to write, in a few words.
    #[must_use]
    pub fn describe(&self) -> String {
        self.describe_within("")
    }

    /// The same with the limits behind the numbers.
    fn describe_within(&self, limits: &str) -> String {
        match self {
            Self::Number => format!("a number{limits}"),
            Self::WholeNumber => format!("a whole number{limits}"),
            Self::YesNo => "yes or no".to_owned(),
            Self::Choice(choices) => {
                let names: Vec<&str> = choices.iter().map(|choice| choice.name).collect();
                format!("one of {}", names.join(", "))
            }
            Self::Clip => "the name of a clip".to_owned(),
            Self::Range if limits.is_empty() => "two numbers, such as 0.2..0.5".to_owned(),
            Self::Range => format!("two numbers with .. between{limits}"),
            Self::File => "a file".to_owned(),
            Self::Phrase(which) if limits.is_empty() => (*which).to_owned(),
            Self::Phrase(which) => {
                let limits = limits.trim_start_matches([':', ' ']);
                format!("{which}. Limits: {limits}")
            }
            Self::Formula => "a formula".to_owned(),
            Self::Text => "text".to_owned(),
            Self::List(each) => {
                format!(
                    "{}, or several with commas between",
                    each.describe_within(limits)
                )
            }
            Self::OrNone(other) => format!("{}, or none", other.describe_within(limits)),
        }
    }
}
