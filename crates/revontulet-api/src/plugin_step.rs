//! `PluginStep`: a step of a plugin, for workflow files.

use std::sync::Arc;

use crate::Clip;
use crate::Error;
use crate::Result;
use crate::StepSetting;
use crate::StepValues;
use crate::plugin;

type Make = dyn Fn(Clip, &StepValues) -> Result<Clip> + Send + Sync;

/// A step that a plugin adds to workflow files: its name, its settings, and the call that it
/// stands for.
#[derive(Clone)]
pub struct PluginStep {
    name: &'static str,
    about: &'static str,
    settings: Vec<StepSetting>,
    moves_frames: bool,
    make: Arc<Make>,
}

impl PluginStep {
    /// A step without settings. `about` explains it to people who do not program. `make` gets the
    /// clip of the line above and what the file says, and gives the clip for the line below.
    #[must_use]
    pub fn new(
        name: &'static str,
        about: &'static str,
        make: impl Fn(Clip, &StepValues) -> Result<Clip> + Send + Sync + 'static,
    ) -> Self {
        Self {
            name,
            about,
            settings: Vec::new(),
            moves_frames: false,
            make: Arc::new(make),
        }
    }

    /// Adds a setting. Files can give those that are needed without their names, in this order.
    #[must_use]
    pub fn setting(mut self, setting: StepSetting) -> Self {
        self.settings.push(setting);
        self
    }

    /// Says that frames change their places though there are as many as before, as when a clip
    /// is turned around. The sound of the file does not fit then.
    #[must_use]
    pub fn moves_frames(mut self) -> Self {
        self.moves_frames = true;
        self
    }

    /// Its name, without that of the plugin.
    #[must_use]
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// What it does.
    #[must_use]
    pub fn about(&self) -> &'static str {
        self.about
    }

    /// Its settings.
    #[must_use]
    pub fn settings(&self) -> &[StepSetting] {
        &self.settings
    }

    /// Whether the sound does not fit any more, though the clip is as long as before.
    #[must_use]
    pub fn is_moving_frames(&self) -> bool {
        self.moves_frames
    }

    /// Does the step. Programs that run files call this, and so can a plugin's tests. Defaults
    /// stand in for what is left out.
    ///
    /// # Errors
    /// If a value is missing, unknown or outside of its limits, or if the step fails.
    pub fn apply(&self, clip: Clip, mut values: StepValues) -> Result<Clip> {
        let unknown = values
            .names()
            .find(|name| self.settings.iter().all(|setting| setting.name() != *name));
        if let Some(unknown) = unknown {
            let reason = format!("there is no setting `{unknown}`");
            return Err(Error::invalid_argument(
                self.name,
                unknown.to_owned(),
                reason,
            ));
        }
        for setting in &self.settings {
            let wrong = |reason| Error::invalid_argument(self.name, setting.name(), reason);
            match (values.get(setting.name()), setting.default()) {
                (Some(value), _) => setting.accepts(value).map_err(wrong)?,
                (None, Some(default)) => values = values.with(setting.name(), default.clone()),
                (None, None) if setting.is_needed() => return Err(wrong("it is missing".into())),
                (None, None) => {}
            }
        }
        (self.make)(clip, &values.of_step(self.name))
    }

    pub(crate) fn check(&self) -> Result<()> {
        let wrong = |setting: &'static str, reason: String| {
            Err(Error::invalid_argument(self.name, setting, reason))
        };
        if !plugin::is_name(self.name) {
            return wrong("name", plugin::NAME_RULE.to_owned());
        }
        if self.about.is_empty() {
            return wrong("about", "it is not explained".to_owned());
        }
        for (place, setting) in self.settings.iter().enumerate() {
            if self.settings[..place]
                .iter()
                .any(|other| other.name() == setting.name())
            {
                return wrong(setting.name(), "it is there twice".to_owned());
            }
            if let Err(reason) = setting.check() {
                return wrong(setting.name(), reason);
            }
        }
        Ok(())
    }
}
