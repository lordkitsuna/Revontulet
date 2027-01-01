//! `StepInfo`: a kind of step, for help, for interfaces and for running it.

use revontulet::Clip;

use crate::given::Description;
use crate::given::Given;
use crate::limits;
use crate::plugins;
use crate::setting_info::SettingInfo;

/// A kind of step that files can have.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub struct StepInfo {
    /// How files name it.
    pub name: &'static str,
    /// Where it belongs, such as `noise`.
    pub group: &'static str,
    /// What it does.
    pub about: &'static str,
    pub(crate) describe: fn(&mut Description),
    pub(crate) apply: Apply,
}

/// What a step does to the clip above it.
#[derive(Clone, Copy)]
pub(crate) enum Apply {
    Filter(fn(Clip, &mut Given<'_>) -> Result<Clip, String>),
    /// A step of a plugin, by its place among those.
    Plugin(usize),
    /// What `run` does itself.
    Special,
}

impl StepInfo {
    /// What can be set, in the order in which values without a name count.
    #[must_use]
    pub fn settings(&self) -> Vec<SettingInfo> {
        if let Apply::Plugin(place) = self.apply {
            return plugins::added(place).settings.clone();
        }
        let mut description = Description::default();
        (self.describe)(&mut description);
        for setting in &mut description.settings {
            setting.limits = limits::of(self.name, setting.name);
        }
        description.settings
    }
}
