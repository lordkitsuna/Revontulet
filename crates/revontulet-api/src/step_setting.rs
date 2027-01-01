//! `StepSetting`: a setting of a plugin's step.

use std::ops::RangeInclusive;

use crate::StepValue;
use crate::plugin;

/// A setting of a [`PluginStep`](crate::PluginStep). It has to be in the file, unless it has a
/// default or is optional.
#[derive(Clone, Debug)]
pub struct StepSetting {
    name: &'static str,
    about: &'static str,
    input: StepInput,
    default: Option<StepValue>,
    is_optional: bool,
}

/// What a setting takes.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum StepInput {
    /// A number within these limits.
    Number(RangeInclusive<f64>),
    /// A number without a fraction, within these limits.
    WholeNumber(RangeInclusive<i64>),
    /// `yes` or `no`.
    YesNo,
    /// One of these names, each with what it means.
    Choice(&'static [(&'static str, &'static str)]),
    /// Any text.
    Text,
    /// A clip that the file gave a name.
    Clip,
    /// A file to read.
    File,
}

impl StepSetting {
    fn new(name: &'static str, about: &'static str, input: StepInput) -> Self {
        Self {
            name,
            about,
            input,
            default: None,
            is_optional: false,
        }
    }

    /// A number within limits, such as `0.0..=1.0`. `f64::INFINITY` stands for no limit.
    #[must_use]
    pub fn number(name: &'static str, about: &'static str, limits: RangeInclusive<f64>) -> Self {
        Self::new(name, about, StepInput::Number(limits))
    }

    /// A number without a fraction, within limits. `i64::MAX` stands for no limit.
    #[must_use]
    pub fn whole_number(
        name: &'static str,
        about: &'static str,
        limits: RangeInclusive<i64>,
    ) -> Self {
        Self::new(name, about, StepInput::WholeNumber(limits))
    }

    /// Yes or no.
    #[must_use]
    pub fn yes_no(name: &'static str, about: &'static str) -> Self {
        Self::new(name, about, StepInput::YesNo)
    }

    /// One of a few names, each with what it means.
    #[must_use]
    pub fn choice(
        name: &'static str,
        about: &'static str,
        choices: &'static [(&'static str, &'static str)],
    ) -> Self {
        Self::new(name, about, StepInput::Choice(choices))
    }

    /// Any text.
    #[must_use]
    pub fn text(name: &'static str, about: &'static str) -> Self {
        Self::new(name, about, StepInput::Text)
    }

    /// A second clip, such as a mask.
    #[must_use]
    pub fn clip(name: &'static str, about: &'static str) -> Self {
        Self::new(name, about, StepInput::Clip)
    }

    /// A file to read, such as the weights of a network. The step gets a path that it may open.
    /// It must not open others that this file names, as the page in the browser only lets people
    /// use some folders.
    #[must_use]
    pub fn file(name: &'static str, about: &'static str) -> Self {
        Self::new(name, about, StepInput::File)
    }

    /// What it is if the file does not say. The value is of the setting's own kind: `2.0` for a
    /// number, `2` for a whole number, and a name for a choice.
    #[must_use]
    pub fn default_to(mut self, value: impl Into<StepValue>) -> Self {
        self.default = Some(value.into());
        self
    }

    /// Lets files leave it out. [`StepValues::has`](crate::StepValues::has) says whether it is
    /// there.
    #[must_use]
    pub fn optional(mut self) -> Self {
        self.is_optional = true;
        self
    }

    /// How files name it.
    #[must_use]
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// What it does.
    #[must_use]
    pub fn about(&self) -> &'static str {
        self.about
    }

    /// What it takes.
    #[must_use]
    pub fn input(&self) -> &StepInput {
        &self.input
    }

    /// What it is if the file does not say.
    #[must_use]
    pub fn default(&self) -> Option<&StepValue> {
        self.default.as_ref()
    }

    /// Whether a file has to say it.
    #[must_use]
    pub fn is_needed(&self) -> bool {
        self.default.is_none() && !self.is_optional
    }

    /// Fails with what is wrong about a value.
    pub(crate) fn accepts(&self, value: &StepValue) -> Result<(), String> {
        let outside = |value: &dyn std::fmt::Display, limits: String| {
            Err(format!("it is {value}, but must be {limits}"))
        };
        match (&self.input, value) {
            (StepInput::Number(limits), StepValue::Number(value)) => {
                if value.is_finite() && limits.contains(value) {
                    return Ok(());
                }
                outside(
                    value,
                    format!("from {} to {}", limits.start(), limits.end()),
                )
            }
            (StepInput::WholeNumber(limits), StepValue::WholeNumber(value)) => {
                if limits.contains(value) {
                    return Ok(());
                }
                outside(
                    value,
                    format!("from {} to {}", limits.start(), limits.end()),
                )
            }
            (StepInput::Choice(choices), StepValue::Text(value)) => {
                if choices.iter().any(|(name, _)| name == value) {
                    return Ok(());
                }
                let names: Vec<&str> = choices.iter().map(|(name, _)| *name).collect();
                outside(value, format!("one of {}", names.join(", ")))
            }
            (StepInput::YesNo, StepValue::YesNo(_))
            | (StepInput::Text, StepValue::Text(_))
            | (StepInput::Clip, StepValue::Clip(_))
            | (StepInput::File, StepValue::File(_)) => Ok(()),
            _ => Err("the value is of another kind".to_owned()),
        }
    }

    pub(crate) fn check(&self) -> Result<(), String> {
        if !plugin::is_name(self.name) {
            return Err(plugin::NAME_RULE.to_owned());
        }
        if self.about.is_empty() {
            return Err("it is not explained".to_owned());
        }
        let has_values = match &self.input {
            StepInput::Number(limits) => limits.start() <= limits.end(),
            StepInput::WholeNumber(limits) => !limits.is_empty(),
            StepInput::Choice(choices) => {
                if !choices.iter().all(|(name, _)| plugin::is_name(name)) {
                    return Err(format!("of its choices, {}", plugin::NAME_RULE));
                }
                !choices.is_empty()
            }
            _ => true,
        };
        if !has_values {
            return Err("it takes no value at all".to_owned());
        }
        match &self.default {
            Some(_) if self.is_optional => {
                Err("it has a default, so it cannot be optional too".to_owned())
            }
            Some(StepValue::Clip(_) | StepValue::File(_)) => {
                Err("a clip or a file can be optional, but has no default".to_owned())
            }
            Some(default) => self
                .accepts(default)
                .map_err(|reason| format!("of its default, {reason}")),
            None => Ok(()),
        }
    }
}
