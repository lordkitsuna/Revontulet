//! `Plugin`: what a plugin adds to workflow files.

use crate::Error;
use crate::PluginStep;
use crate::Result;

/// The steps that a plugin adds to workflow files. A plugin has a function that makes it, usually
/// called `plugin`, and the program that runs the files is built with it.
///
/// Files name a step with its plugin, such as `mix.mix_with_next`. So it is never confused with a
/// step of another plugin, or with one that comes with Revontulet later.
#[derive(Clone)]
pub struct Plugin {
    name: &'static str,
    steps: Vec<PluginStep>,
}

impl Plugin {
    /// A plugin without steps. Its name has lowercase letters, digits and `_`.
    #[must_use]
    pub fn new(name: &'static str) -> Self {
        Self {
            name,
            steps: Vec::new(),
        }
    }

    /// Adds a step.
    #[must_use]
    pub fn step(mut self, step: PluginStep) -> Self {
        self.steps.push(step);
        self
    }

    /// Its name.
    #[must_use]
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// Its steps.
    #[must_use]
    pub fn steps(&self) -> &[PluginStep] {
        &self.steps
    }

    /// Looks for mistakes in the names, explanations and defaults. Programs refuse a plugin that
    /// has one, so it belongs in the plugin's tests.
    ///
    /// # Errors
    /// The first mistake.
    pub fn check(&self) -> Result<()> {
        let wrong = |step: &'static str, reason: &str| {
            Err(Error::invalid_argument(self.name, step, reason))
        };
        if !is_name(self.name) {
            return wrong("name", NAME_RULE);
        }
        for (place, step) in self.steps.iter().enumerate() {
            if self.steps[..place]
                .iter()
                .any(|other| other.name() == step.name())
            {
                return wrong(step.name(), "it is there twice");
            }
            step.check()?;
        }
        Ok(())
    }
}

/// What files can read as a name.
pub(crate) const NAME_RULE: &str =
    "a name has lowercase letters, digits and `_`, and starts with a letter";

pub(crate) fn is_name(text: &str) -> bool {
    text.starts_with(|first: char| first.is_ascii_lowercase())
        && text
            .chars()
            .all(|letter| letter.is_ascii_lowercase() || letter.is_ascii_digit() || letter == '_')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Clip;
    use crate::ClipInfo;
    use crate::Filter;
    use crate::Frame;
    use crate::FrameShape;
    use crate::Inputs;
    use crate::PlaneLayout;
    use crate::RenderContext;
    use crate::Requests;
    use crate::SampleFormat;
    use crate::StepSetting;
    use crate::StepValues;

    fn with(setting: StepSetting) -> Plugin {
        let step = PluginStep::new("step", "It does nothing.", |clip, _| Ok(clip));
        Plugin::new("test").step(step.setting(setting))
    }

    fn amount() -> StepSetting {
        StepSetting::number("amount", "How much.", 0.0..=1.0)
    }

    #[test]
    fn mistakes_of_plugins_are_found() {
        with(amount().default_to(0.5)).check().expect("it is right");
        with(amount()).check().expect("it can be needed");
        let twice = with(amount()).steps()[0].clone().setting(amount());
        for (plugin, part) in [
            (with(amount().default_to(2.0)), "must be from 0 to 1"),
            (with(amount().default_to(1)), "of another kind"),
            (with(amount().default_to(0.5).optional()), "optional too"),
            (with(StepSetting::yes_no("Yes", "A name.")), "lowercase"),
            (with(StepSetting::yes_no("yes", "")), "not explained"),
            (
                with(StepSetting::choice("one", "Of none.", &[])),
                "no value",
            ),
            (Plugin::new("a.b"), "lowercase"),
            (Plugin::new("test").step(twice), "there twice"),
        ] {
            let mistake = plugin.check().expect_err(part).to_string();
            assert!(mistake.contains(part), "no {part} in {mistake}");
        }
        let step = with(amount()).steps()[0].clone();
        let same = Plugin::new("test").step(step.clone()).step(step);
        assert!(same.check().is_err(), "two steps with one name");
    }

    struct Nothing(ClipInfo);

    impl Filter for Nothing {
        fn name(&self) -> &str {
            "nothing"
        }

        fn output(&self) -> &ClipInfo {
            &self.0
        }

        fn request(&self, _n: usize, _requests: &mut Requests) {}

        fn render(&self, _: usize, _: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
            Ok(context.new_frame().finish())
        }
    }

    #[test]
    fn a_step_gets_checked_values_and_defaults() {
        let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 4, 4);
        let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
        let clip = Clip::from_filter(Vec::new(), Nothing(info));
        let step = PluginStep::new("step", "It reads.", |clip, values| {
            assert_eq!(values.number("amount")?, 0.5, "the default");
            let count: u8 = values.whole_number("count")?;
            assert_eq!(count, 7, "what was given");
            assert!(!values.has("mask"), "it was left out");
            assert!(values.clip("mask").is_err(), "so it cannot be read");
            assert!(values.text("amount").is_err(), "a number is no text");
            Ok(clip)
        })
        .setting(amount().default_to(0.5))
        .setting(StepSetting::whole_number(
            "count",
            "How many.",
            0..=i64::MAX,
        ))
        .setting(StepSetting::clip("mask", "Where.").optional());
        let apply = |values| step.apply(clip.clone(), values);
        apply(StepValues::new().with("count", 7)).expect("it is right");
        for (values, part) in [
            (StepValues::new(), "missing"),
            (StepValues::new().with("count", -1), "it is -1"),
            (StepValues::new().with("count", 256), "too large"),
            (
                StepValues::new().with("count", 7).with("x", 1),
                "no setting",
            ),
            (StepValues::new().with("count", true), "another kind"),
        ] {
            let mistake = apply(values).expect_err(part).to_string();
            assert!(mistake.contains(part), "no {part} in {mistake}");
        }
    }
}
