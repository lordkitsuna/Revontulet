//! `steps`: every kind of step.

use crate::plugins;
use crate::similar;
use crate::step_info::StepInfo;
use crate::steps::by_hand;
use crate::steps::generated;

/// All steps that files can have, with those first that open and save, and those of plugins last.
pub fn steps() -> impl Iterator<Item = &'static StepInfo> + Clone {
    by_hand::STEPS
        .iter()
        .chain(generated::STEPS)
        .chain(plugins::steps())
}

/// What to say about a name that no step has.
pub(crate) fn no_step(name: &str) -> String {
    let hint = plugins::missing_plugin(name)
        .unwrap_or_else(|| similar::suggestion(name, steps().map(|known| known.name)));
    format!("there is no step `{name}`{hint}")
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::setting_info::Input;

    #[test]
    fn every_step_and_setting_has_one_name_and_an_explanation() {
        let mut names = BTreeSet::new();
        for step in steps() {
            assert!(names.insert(step.name), "{} is there twice", step.name);
            assert!(!step.about.is_empty(), "{} is not explained", step.name);
            let mut settings = BTreeSet::new();
            for setting in step.settings() {
                let name = format!("{} {}", step.name, setting.name);
                assert!(settings.insert(setting.name), "{name} is there twice");
                assert!(!setting.about.is_empty(), "{name} is not explained");
            }
        }
        assert!(names.len() > 100, "only {} steps", names.len());
    }

    /// Its readers do not know Rust.
    #[test]
    fn help_shows_no_code() {
        for step in steps() {
            let settings = step.settings();
            let abouts = settings.iter().map(|setting| setting.about);
            let help: Vec<&str> = abouts.chain([step.about]).collect();
            let help = help.join("\n");
            for code in [
                "::",
                "&[",
                "calculate",
                "crate",
                "_settings",
                "|--",
                "; 3]",
                "f32",
            ] {
                assert!(!help.contains(code), "{} says {code}: {help}", step.name);
            }
        }
    }

    /// Help and interfaces show them, so files have to be able to say them.
    #[test]
    fn files_can_name_every_default() {
        let mut wrong = Vec::new();
        for step in steps() {
            for setting in step.settings() {
                let Some(default) = &setting.default else {
                    continue;
                };
                let (is_none, input) = match &setting.input {
                    Input::OrNone(input) => (default == "none", input.as_ref()),
                    input => (false, input),
                };
                let is_fine = is_none
                    || match input {
                        Input::Choice(choices) => {
                            choices.iter().any(|choice| choice.name == default)
                        }
                        Input::Number | Input::WholeNumber => default.parse::<f64>().is_ok(),
                        Input::YesNo => ["yes", "no"].contains(&default.as_str()),
                        Input::Range => default.contains(".."),
                        Input::Clip => false,
                        Input::File
                        | Input::Phrase(_)
                        | Input::Formula
                        | Input::Text
                        | Input::List(_)
                        | Input::OrNone(_) => !default.contains("cannot name"),
                    };
                if !is_fine {
                    wrong.push(format!("{} {}={default}", step.name, setting.name));
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}
