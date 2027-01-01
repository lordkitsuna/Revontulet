//! `Limits`: which numbers a setting takes.

use crate::limit_table;

/// Which numbers a setting takes.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum Limits {
    /// From the first to the second, with both.
    Between(f64, f64),
    /// More than the first, and up to the second.
    Above(f64, f64),
    /// This or more.
    AtLeast(f64),
    /// This or less.
    AtMost(f64),
    /// More than this.
    MoreThan(f64),
    /// Only these.
    OneOf(&'static [f64]),
    /// What depends on the clip or on other settings, and what has numbers inside of words.
    Words(&'static str),
}

// No limit is NaN, the one float that does not equal itself.
impl Eq for Limits {}

impl Limits {
    /// What to write after "a number".
    pub(crate) fn describe(self) -> String {
        match self {
            Self::Between(least, most) => format!(" from {least} to {most}"),
            Self::Above(least, most) => format!(" above {least} and up to {most}"),
            Self::AtLeast(least) => format!(", {least} or more"),
            Self::AtMost(most) => format!(", {most} or less"),
            Self::MoreThan(least) => format!(" above {least}"),
            Self::OneOf(numbers) => {
                let mut numbers: Vec<String> = numbers.iter().map(f64::to_string).collect();
                let last = numbers.pop().unwrap_or_default();
                format!(": {} or {last}", numbers.join(", "))
            }
            Self::Words(words) if words.starts_with("from ") || words.starts_with("above ") => {
                format!(" {words}")
            }
            Self::Words(words) => format!(": {words}"),
        }
    }
}

/// The limits of a setting. `None` if it has no numbers.
pub(crate) fn of(step: &str, setting: &str) -> Option<Limits> {
    let (_, settings) = limit_table::LIMITS.iter().find(|(name, _)| *name == step)?;
    let (_, limits) = settings.iter().find(|(name, _)| *name == setting)?;
    Some(*limits)
}
