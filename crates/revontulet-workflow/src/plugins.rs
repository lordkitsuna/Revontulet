//! Steps of plugins: how they join the others, and how their settings are read.

use std::path::PathBuf;
use std::sync::OnceLock;

use revontulet::Clip;
use revontulet::Plugin;
use revontulet::PluginStep;
use revontulet::StepInput;
use revontulet::StepSetting;
use revontulet::StepValue;
use revontulet::StepValues;

use crate::given::Given;
use crate::limits::Limits;
use crate::setting::Setting;
use crate::setting_info::Choice;
use crate::setting_info::Input;
use crate::setting_info::SettingInfo;
use crate::step_info::Apply;
use crate::step_info::StepInfo;

/// The steps of all plugins, which a program sets once. Each pair has the same place in both.
static ADDED: OnceLock<(Vec<StepInfo>, Vec<Added>)> = OnceLock::new();

/// A step of a plugin, with its settings as help and interfaces see them.
pub(crate) struct Added {
    step: PluginStep,
    pub(crate) settings: Vec<SettingInfo>,
}

/// Adds the steps of plugins, for this whole program. It has to happen before anything else here
/// is used, and only once. [`run_program`](crate::run_program) does it by itself.
///
/// # Errors
/// If a plugin is wrong, two have the same name, or this was called before. Nothing is added then.
pub fn add_plugins(plugins: &[Plugin]) -> Result<(), String> {
    for (place, plugin) in plugins.iter().enumerate() {
        plugin.check().map_err(|error| error.to_string())?;
        let is_same = |other: &Plugin| other.name() == plugin.name();
        if plugins[..place].iter().any(is_same) {
            return Err(format!("two plugins have the name `{}`", plugin.name()));
        }
    }
    let mut infos = Vec::new();
    let mut steps = Vec::new();
    for plugin in plugins {
        // These stay until the program ends, as the built-in steps do.
        let group: &'static str = format!("plugin {}", plugin.name()).leak();
        for step in plugin.steps() {
            infos.push(StepInfo {
                name: format!("{}.{}", plugin.name(), step.name()).leak(),
                group,
                about: step.about(),
                describe: |_| (),
                apply: Apply::Plugin(steps.len()),
            });
            steps.push(Added {
                step: step.clone(),
                settings: step.settings().iter().map(describe).collect(),
            });
        }
    }
    ADDED
        .set((infos, steps))
        .map_err(|_| "plugins can be added only once".to_owned())
}

pub(crate) fn steps() -> &'static [StepInfo] {
    ADDED.get().map_or(&[], |(infos, _)| infos)
}

/// The step at a place that `Apply::Plugin` holds.
pub(crate) fn added(place: usize) -> &'static Added {
    let (_, steps) = ADDED
        .get()
        .expect("only steps that were added have a place");
    &steps[place]
}

/// Why there is no such step, if that is because its plugin is not here.
pub(crate) fn missing_plugin(step: &str) -> Option<String> {
    let (plugin, _) = step.split_once('.')?;
    let start = format!("{plugin}.");
    if steps().iter().any(|known| known.name.starts_with(&start)) {
        return None;
    }
    Some(format!(
        ": this program was built without a plugin `{plugin}`"
    ))
}

impl Added {
    pub(crate) fn moves_frames(&self) -> bool {
        self.step.is_moving_frames()
    }

    pub(crate) fn apply(&self, clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
        let mut values = StepValues::new();
        for setting in self.step.settings() {
            if let Some(value) = read(setting, given)? {
                values = values.with(setting.name(), value);
            }
        }
        self.step
            .apply(clip, values)
            .map_err(|error| error.to_string())
    }
}

fn read(setting: &StepSetting, given: &mut Given<'_>) -> Result<Option<StepValue>, String> {
    Ok(match setting.input() {
        StepInput::Number(_) => take(setting, given)?.map(StepValue::Number),
        StepInput::WholeNumber(_) => take(setting, given)?.map(StepValue::WholeNumber),
        StepInput::YesNo => take(setting, given)?.map(StepValue::YesNo),
        StepInput::Text => take(setting, given)?.map(StepValue::Text),
        // As lenient as the built-in steps.
        StepInput::Choice(_) => take::<String>(setting, given)?
            .map(|name| StepValue::Text(name.to_lowercase().replace('-', "_"))),
        StepInput::Clip => take(setting, given)?.map(StepValue::Clip),
        StepInput::File => match take::<PathBuf>(setting, given)? {
            Some(file) => Some(StepValue::File(given.file(&file)?)),
            None => None,
        },
        _ => return Err(format!("`{}` is of an unknown kind", setting.name())),
    })
}

fn take<T: Setting>(setting: &StepSetting, given: &mut Given<'_>) -> Result<Option<T>, String> {
    if setting.is_needed() {
        return given.need(setting.name()).map(Some);
    }
    if setting.default().is_some() {
        return given.find(setting.name());
    }
    // It can say `none` too, which help shows as the default.
    Ok(given.find::<Option<T>>(setting.name())?.flatten())
}

fn describe(setting: &StepSetting) -> SettingInfo {
    let (input, limits) = match setting.input() {
        StepInput::Number(limits) => (Input::Number, limits_of(*limits.start(), *limits.end())),
        StepInput::WholeNumber(limits) => {
            let start = match *limits.start() {
                i64::MIN => f64::NEG_INFINITY,
                start => rounded(start),
            };
            let end = match *limits.end() {
                i64::MAX => f64::INFINITY,
                end => rounded(end),
            };
            (Input::WholeNumber, limits_of(start, end))
        }
        StepInput::YesNo => (Input::YesNo, None),
        StepInput::Choice(choices) => {
            let choices: Vec<Choice> = choices
                .iter()
                .map(|(name, about)| Choice { name, about })
                .collect();
            (Input::Choice(choices.leak()), None)
        }
        StepInput::Clip => (Input::Clip, None),
        StepInput::File => (Input::File, None),
        _ => (Input::Text, None),
    };
    let default = setting.default().map(|value| match value {
        StepValue::Number(value) => value.to_string(),
        StepValue::WholeNumber(value) => value.to_string(),
        StepValue::YesNo(value) => value.show(),
        StepValue::Text(value) => value.clone(),
        _ => String::new(),
    });
    let is_optional = default.is_none() && !setting.is_needed();
    SettingInfo {
        name: setting.name(),
        about: setting.about(),
        input: if is_optional {
            Input::OrNone(Box::new(input))
        } else {
            input
        },
        limits,
        default: if is_optional {
            Some("none".to_owned())
        } else {
            default
        },
    }
}

#[expect(clippy::cast_precision_loss, reason = "it is only shown")]
fn rounded(limit: i64) -> f64 {
    limit as f64
}

fn limits_of(start: f64, end: f64) -> Option<Limits> {
    match (start.is_finite(), end.is_finite()) {
        (true, true) => Some(Limits::Between(start, end)),
        (true, false) => Some(Limits::AtLeast(start)),
        (false, true) => Some(Limits::AtMost(end)),
        (false, false) => None,
    }
}
