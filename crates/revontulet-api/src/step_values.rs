//! `StepValues`: what a workflow file says for a plugin's step.

use std::collections::BTreeMap;
use std::path::Path;
use std::path::PathBuf;

use crate::Clip;
use crate::Error;
use crate::Result;

/// The values of a step's settings. The step's function reads them by their names.
///
/// Tests make them with [`with`](Self::with):
/// `StepValues::new().with("share", 0.5)`.
#[derive(Clone, Debug, Default)]
pub struct StepValues {
    /// Whose they are, for messages.
    step: &'static str,
    values: BTreeMap<String, StepValue>,
}

/// The value of a setting.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum StepValue {
    /// A number.
    Number(f64),
    /// A number without a fraction.
    WholeNumber(i64),
    /// Yes, which is `true`, or no.
    YesNo(bool),
    /// A text, or the name of a choice.
    Text(String),
    /// A clip.
    Clip(Clip),
    /// A file.
    File(PathBuf),
}

impl StepValues {
    /// No values.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds the value of a setting, or replaces it.
    #[must_use]
    pub fn with(mut self, name: &str, value: impl Into<StepValue>) -> Self {
        self.values.insert(name.to_owned(), value.into());
        self
    }

    /// Whether an optional setting has a value.
    #[must_use]
    pub fn has(&self, name: &str) -> bool {
        self.values.contains_key(name)
    }

    /// The value of a number.
    ///
    /// # Errors
    /// Like all that follow: if it has no value, or is of another kind.
    pub fn number(&self, name: &str) -> Result<f64> {
        match self.values.get(name) {
            Some(StepValue::Number(value)) => Ok(*value),
            _ => Err(self.misread(name, "a number")),
        }
    }

    /// The value of a whole number, as the type that the filter takes.
    ///
    /// # Errors
    /// Also if that type cannot hold it.
    pub fn whole_number<T: TryFrom<i64>>(&self, name: &str) -> Result<T> {
        let Some(StepValue::WholeNumber(value)) = self.values.get(name) else {
            return Err(self.misread(name, "a whole number"));
        };
        T::try_from(*value).map_err(|_| {
            let reason = format!("{value} is too large or too small");
            Error::invalid_argument(self.step, name.to_owned(), reason)
        })
    }

    /// Whether it is yes.
    ///
    /// # Errors
    /// If it has no value, or is of another kind.
    pub fn yes_no(&self, name: &str) -> Result<bool> {
        match self.values.get(name) {
            Some(StepValue::YesNo(value)) => Ok(*value),
            _ => Err(self.misread(name, "yes or no")),
        }
    }

    /// A text, or the name of a choice.
    ///
    /// # Errors
    /// If it has no value, or is of another kind.
    pub fn text(&self, name: &str) -> Result<&str> {
        match self.values.get(name) {
            Some(StepValue::Text(value)) => Ok(value),
            _ => Err(self.misread(name, "a text or a choice")),
        }
    }

    /// A clip.
    ///
    /// # Errors
    /// If it has no value, or is of another kind.
    pub fn clip(&self, name: &str) -> Result<&Clip> {
        match self.values.get(name) {
            Some(StepValue::Clip(value)) => Ok(value),
            _ => Err(self.misread(name, "a clip")),
        }
    }

    /// A file.
    ///
    /// # Errors
    /// If it has no value, or is of another kind.
    pub fn file(&self, name: &str) -> Result<&Path> {
        match self.values.get(name) {
            Some(StepValue::File(value)) => Ok(value),
            _ => Err(self.misread(name, "a file")),
        }
    }

    pub(crate) fn names(&self) -> impl Iterator<Item = &str> {
        self.values.keys().map(String::as_str)
    }

    pub(crate) fn get(&self, name: &str) -> Option<&StepValue> {
        self.values.get(name)
    }

    pub(crate) fn of_step(mut self, step: &'static str) -> Self {
        self.step = step;
        self
    }

    fn misread(&self, name: &str, kind: &str) -> Error {
        let reason = format!("the step reads it as {kind}, but it has no such value");
        Error::invalid_argument(self.step, name.to_owned(), reason)
    }
}

impl From<f64> for StepValue {
    fn from(value: f64) -> Self {
        Self::Number(value)
    }
}

impl From<i64> for StepValue {
    fn from(value: i64) -> Self {
        Self::WholeNumber(value)
    }
}

impl From<bool> for StepValue {
    fn from(value: bool) -> Self {
        Self::YesNo(value)
    }
}

impl From<&str> for StepValue {
    fn from(value: &str) -> Self {
        Self::Text(value.to_owned())
    }
}

impl From<Clip> for StepValue {
    fn from(value: Clip) -> Self {
        Self::Clip(value)
    }
}

impl From<PathBuf> for StepValue {
    fn from(value: PathBuf) -> Self {
        Self::File(value)
    }
}
