//! Why a file cannot be used.

use std::fmt;

/// What is wrong with a file's content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Unusable(pub String);

impl Unusable {
    pub(super) fn new(reason: impl Into<String>) -> Self {
        Self(reason.into())
    }

    pub(super) fn ends_early() -> Self {
        Self::new("the file ends early")
    }
}

impl fmt::Display for Unusable {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}
