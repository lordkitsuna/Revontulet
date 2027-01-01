//! `Given`: the settings on one line, while a step takes them.

use std::path::Path;
use std::path::PathBuf;

use revontulet_networks::NetworkModel;
use revontulet_networks::NetworkWeights;

use crate::files::Files;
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
    /// Where the names of files count from.
    folder: &'line Path,
    files: &'line Files,
    /// Files that were read for settings.
    read: Vec<PathBuf>,
    network_count: usize,
}

impl<'line> Given<'line> {
    pub(crate) fn new(
        arguments: &'line [Argument],
        clips: &'line Clips,
        folder: &'line Path,
        files: &'line Files,
    ) -> Self {
        Self {
            arguments: arguments.iter().collect(),
            taken: Vec::new(),
            clips,
            folder,
            files,
            read: Vec::new(),
            network_count: 0,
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

    /// What a network has learned, from a file that has to be there.
    pub(crate) fn weights(&mut self, name: &str) -> Result<NetworkWeights, String> {
        self.network(name, Files::weights)
    }

    /// A whole network, from a file that has to be there.
    pub(crate) fn model(&mut self, name: &str) -> Result<NetworkModel, String> {
        self.network(name, Files::model)
    }

    fn network<T>(
        &mut self,
        name: &str,
        open: fn(&Files, &Path) -> Result<T, String>,
    ) -> Result<T, String> {
        let file = self.folder.join(self.need::<PathBuf>(name)?);
        let network = open(self.files, &file)?;
        self.read.push(file);
        self.network_count += 1;
        Ok(network)
    }

    /// The clips above that have a name.
    pub(crate) fn clips(&self) -> &'line Clips {
        self.clips
    }

    /// How many networks were read.
    pub(crate) fn network_count(&self) -> usize {
        self.network_count
    }

    /// The true place of a file that a plugin is going to read.
    pub(crate) fn file(&mut self, file: &Path) -> Result<PathBuf, String> {
        let file = self.files.existing(&self.folder.join(file))?;
        self.read.push(file.clone());
        Ok(file)
    }

    /// The files that were read for settings.
    pub(crate) fn read_files(&self) -> &[PathBuf] {
        &self.read
    }

    /// Whether a setting is there whose name begins like this.
    pub(crate) fn has_any(&self, start: &str) -> bool {
        let names = self.arguments.iter().filter_map(|one| one.name.as_ref());
        names.into_iter().any(|name| name.starts_with(start))
    }

    /// A setting that may be left out.
    pub(crate) fn set<T: Setting>(&mut self, name: &str, value: &mut T) -> Result<(), String> {
        if let Some(found) = self.find(name)? {
            *value = found;
        }
        Ok(())
    }

    /// The same without a default.
    pub(crate) fn find<T: Setting>(&mut self, name: &str) -> Result<Option<T>, String> {
        let Some(argument) = self.take(name)? else {
            return Ok(None);
        };
        self.taken.push(name.to_owned());
        self.read(name, argument).map(Some)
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
            limits: None,
            default: None,
        });
    }

    pub(crate) fn has<T: Setting>(&mut self, name: &'static str, about: &'static str, value: &T) {
        self.settings.push(SettingInfo {
            name,
            about,
            input: T::input(),
            limits: None,
            default: Some(value.show()),
        });
    }
}
