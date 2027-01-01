//! `Given`: the settings on one line, while a step takes them.

use crate::setting::Clips;
use crate::setting::Setting;
use crate::setting_info::Input;
use crate::setting_info::SettingInfo;
use crate::similar;
use crate::workflow::Argument;

/// What a line gives a step. What nobody took is a mistake of the file's author.
pub(crate) struct Given<'line> {
    arguments: Vec<&'line Argument>,
    /// The names of those that were taken.
    taken: Vec<String>,
    clips: &'line Clips,
}

impl<'line> Given<'line> {
    pub(crate) fn new(arguments: &'line [Argument], clips: &'line Clips) -> Self {
        Self {
            arguments: arguments.iter().collect(),
            taken: Vec::new(),
            clips,
        }
    }

    /// A setting that has to be there, with its name or else in its place.
    pub(crate) fn need<T: Setting>(&mut self, name: &str) -> Result<T, String> {
        let found = self.take(name)?.or_else(|| {
            let place = self.arguments.iter().position(|one| one.name.is_none())?;
            Some(self.arguments.remove(place))
        });
        if let Some(argument) = found {
            self.taken.push(name.to_owned());
            return self.read(name, argument);
        }
        let missing = format!("`{name}` is missing: {}", T::input().describe());
        match self.arguments.first() {
            Some(Argument {
                name: Some(before),
                value,
            }) if T::input() == Input::File => Err(format!(
                "{missing}. A name with `=` in it needs quotes: \"{before}={value}\""
            )),
            _ => Err(missing),
        }
    }

    /// A setting that may be left out.
    pub(crate) fn set<T: Setting>(&mut self, name: &str, value: &mut T) -> Result<(), String> {
        if let Some(argument) = self.take(name)? {
            self.taken.push(name.to_owned());
            *value = self.read(name, argument)?;
        }
        Ok(())
    }

    fn take(&mut self, name: &str) -> Result<Option<&'line Argument>, String> {
        let is_it = |argument: &&Argument| argument.name.as_deref() == Some(name);
        let Some(place) = self.arguments.iter().position(is_it) else {
            return Ok(None);
        };
        let found = self.arguments.remove(place);
        if self.arguments.iter().any(is_it) {
            return Err(format!("`{name}` is there twice"));
        }
        Ok(Some(found))
    }

    fn read<T: Setting>(&self, name: &str, argument: &Argument) -> Result<T, String> {
        T::read(&argument.value, self.clips).map_err(|reason| format!("`{name}`: {reason}"))
    }

    /// Fails if something is left that no setting took.
    pub(crate) fn finish(self, step: &str, settings: &[SettingInfo]) -> Result<(), String> {
        let Some(left) = self.arguments.first() else {
            return Ok(());
        };
        let Some(name) = &left.name else {
            let free = settings
                .iter()
                .find(|setting| !self.taken.iter().any(|taken| taken == setting.name));
            let hint = match free {
                Some(free) => format!(
                    "Write what it is for, such as `{}={}`",
                    free.name, left.value
                ),
                None => format!("`{step}` has no more settings"),
            };
            return Err(format!("`{}` is too much. {hint}", left.value));
        };
        let names = settings.iter().map(|setting| setting.name);
        let suggestion = similar::suggestion(name, names);
        Err(format!("`{step}` has no setting `{name}`{suggestion}"))
    }
}

/// Collects what a step takes.
#[derive(Default)]
pub(crate) struct Description {
    pub(crate) settings: Vec<SettingInfo>,
}

impl Description {
    pub(crate) fn needs<T: Setting>(&mut self, name: &'static str, about: &'static str) {
        self.settings.push(SettingInfo {
            name,
            about,
            input: T::input(),
            default: None,
        });
    }

    pub(crate) fn has<T: Setting>(&mut self, name: &'static str, about: &'static str, value: &T) {
        self.settings.push(SettingInfo {
            name,
            about,
            input: T::input(),
            default: Some(value.show()),
        });
    }
}
