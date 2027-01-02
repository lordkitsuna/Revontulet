//! Runs a workflow.

use std::collections::BTreeMap;
use std::ops::ControlFlow;
use std::path::Path;
use std::path::PathBuf;

use revontulet::Clip;
use revontulet::ClipInfo;

use crate::files::Files;
use crate::given::Given;
use crate::plugins;
use crate::problem::Problem;
use crate::save::Opened;
use crate::save::Saving;
use crate::save_settings::SaveSettings;
use crate::setting::Clips;
use crate::similar;
use crate::step_info::Apply;
use crate::steps;
use crate::workflow::Step;
use crate::workflow::Workflow;

/// By how many seconds a clip may differ from its file for the sound to fit.
const SOUND_TOLERANCE: f64 = 0.1;

/// Steps after which the sound does not fit, even if the clip is as long as before.
const MOVES_FRAMES: [&str; 4] = ["trim", "join", "reverse", "remove_frames"];

/// How far a file is.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct Progress<'run> {
    /// The file that is being saved.
    pub file: &'run Path,
    /// Frames that are done.
    pub done: usize,
    /// Frames that it will have.
    pub frame_count: usize,
}

/// Adds what to do about it where the filters only say what is wrong, as they know no steps.
pub(crate) fn with_advice(text: String) -> String {
    const INTERLACED: &str = "it is interlaced";
    if text.contains(INTERLACED) {
        format!(
            "{text}. Above it, deinterlace with `qtgmc`, or for films on DVD undo telecine with \
             `match_fields` and `decimate`"
        )
    } else {
        text
    }
}

/// The clip that the next step works on.
#[derive(Clone)]
struct Current {
    clip: Clip,
    /// The clip as it was opened.
    opened: Clip,
    file: PathBuf,
    /// Seconds, if the rate is constant.
    file_length: Option<f64>,
    moved_by: Option<String>,
}

/// Looks for mistakes, without saving anything. Opens the files, as a step may not fit them.
///
/// # Errors
/// The first problem. Some only show while frames are made.
pub fn check(workflow: &Workflow, folder: &Path, files: &Files) -> Result<(), Problem> {
    plan(workflow, folder, files).map(drop)
}

/// Does all steps, and saves the files one after another. Names of files count from `folder`.
///
/// `tell` hears how far it is, several times a second at least while a file is finished, and
/// stops everything with `ControlFlow::Break`. What is not finished then goes away.
///
/// # Errors
/// If a step is wrong, before anything is saved; if making frames or saving them fails; or if
/// `tell` stopped it.
pub fn run(
    workflow: &Workflow,
    folder: &Path,
    files: &Files,
    mut tell: impl FnMut(Progress<'_>) -> ControlFlow<()>,
) -> Result<(), Problem> {
    for (line, saving) in plan(workflow, folder, files)? {
        let file = saving.file().to_owned();
        let frame_count = saving.frame_count();
        let mut tell_done = |done| {
            tell(Progress {
                file: &file,
                done,
                frame_count,
            })
        };
        saving
            .run(&mut tell_done)
            .map_err(|text| Problem::new(line, with_advice(text)))?;
    }
    Ok(())
}

/// The clip as it is after the step on this line. The steps below it may be wrong.
pub(crate) fn clip_after(
    workflow: &Workflow,
    folder: &Path,
    files: &Files,
    line: usize,
) -> Result<Clip, Problem> {
    let mut planner = Planner::new(folder, files);
    for step in &workflow.steps {
        if step.line > line {
            break;
        }
        if step.name != "save" {
            planner
                .step(step)
                .map_err(|text| Problem::new(step.line, with_advice(text)))?;
        }
    }
    let current = planner
        .current()
        .map_err(|text| Problem::new(line, with_advice(text)))?;
    Ok(current.clip)
}

fn plan(
    workflow: &Workflow,
    folder: &Path,
    files: &Files,
) -> Result<Vec<(usize, Saving)>, Problem> {
    let mut planner = Planner::new(folder, files);
    check_names(workflow)?;
    for step in &workflow.steps {
        planner
            .step(step)
            .map_err(|text| Problem::new(step.line, with_advice(text)))?;
    }
    if planner.savings.is_empty() {
        let line = workflow.steps.last().map_or(1, |step| step.line);
        return Err(Problem::new(
            line,
            "nothing is saved. Add a line such as `save out.mkv`",
        ));
    }
    for (line, saving) in &planner.savings {
        // Saving would destroy it while it is read.
        if planner
            .read
            .iter()
            .any(|read| is_same_file(read, saving.file()))
        {
            let text = format!(
                "{} is a file which this workflow reads",
                saving.file().display()
            );
            return Err(Problem::new(*line, text));
        }
    }
    Ok(planner.savings)
}

/// Finds mistyped steps before a large file is opened.
fn check_names(workflow: &Workflow) -> Result<(), Problem> {
    for step in &workflow.steps {
        if !steps::steps().any(|known| known.name == step.name) {
            return Err(Problem::new(step.line, steps::no_step(&step.name)));
        }
    }
    Ok(())
}

/// Each network holds all that it has learned, which can be more than 100 MB.
const MOST_NETWORKS: usize = 8;

struct Planner<'run> {
    folder: &'run Path,
    files: &'run Files,
    current: Option<Current>,
    named: BTreeMap<String, Current>,
    /// The clips of `named`, for settings.
    clips: Clips,
    savings: Vec<(usize, Saving)>,
    network_count: usize,
    /// The files that frames and sound come from.
    read: Vec<PathBuf>,
}

impl<'run> Planner<'run> {
    fn new(folder: &'run Path, files: &'run Files) -> Self {
        Self {
            folder,
            files,
            current: None,
            named: BTreeMap::new(),
            clips: Clips::new(),
            savings: Vec::new(),
            network_count: 0,
            read: Vec::new(),
        }
    }

    fn step(&mut self, step: &Step) -> Result<(), String> {
        let known = steps::steps()
            .find(|known| known.name == step.name)
            .ok_or("there is no such step")?;
        let clips = self.clips.clone();
        let mut given = Given::new(&step.arguments, &clips, self.folder, self.files);
        match known.apply {
            Apply::Filter(filter) => {
                let mut current = self.current()?;
                current.clip = filter(current.clip, &mut given)?;
                if MOVES_FRAMES.contains(&known.name) {
                    current.moved_by = Some(known.name.to_owned());
                }
                self.current = Some(current);
            }
            Apply::Plugin(place) => {
                let added = plugins::added(place);
                let mut current = self.current()?;
                current.clip = added.apply(current.clip, &mut given)?;
                if added.moves_frames() {
                    current.moved_by = Some(known.name.to_owned());
                }
                self.current = Some(current);
            }
            Apply::Special => self.special(step, &mut given)?,
        }
        self.network_count += given.network_count();
        if self.network_count > MOST_NETWORKS {
            return Err(format!(
                "there are more than {MOST_NETWORKS} steps with networks, and each needs much memory"
            ));
        }
        self.read.extend_from_slice(given.read_files());
        given.finish(known.name, &known.settings())
    }

    fn special(&mut self, step: &Step, given: &mut Given<'_>) -> Result<(), String> {
        match step.name.as_str() {
            "open" => {
                let file = self.folder.join(given.need::<PathBuf>("file")?);
                let clip = self.files.open(&file)?;
                self.read.push(file.clone());
                self.current = Some(Current {
                    file_length: seconds(clip.info()),
                    opened: clip.clone(),
                    clip,
                    file,
                    moved_by: None,
                });
            }
            "as" => {
                let name: String = given.need("name")?;
                let is_fine = |letter: char| letter.is_alphanumeric() || letter == '_';
                if name.is_empty() || name == "none" || !name.chars().all(is_fine) {
                    return Err(format!(
                        "`{name}` cannot be a name: use letters, digits and `_`"
                    ));
                }
                let current = self.current()?;
                self.clips.insert(name.clone(), current.clip.clone());
                self.named.insert(name, current);
            }
            "use" => {
                let name: String = given.need("name")?;
                if name == "none" {
                    self.current = None;
                    return Ok(());
                }
                let found = self.named.get(&name).cloned().ok_or_else(|| {
                    let names = self.named.keys().map(String::as_str);
                    let suggestion = similar::suggestion(&name, names);
                    format!("no clip above is named `{name}`{suggestion}")
                })?;
                self.current = Some(found);
            }
            _ => {
                let what = SaveSettings::read(given)?;
                let current = self.current()?;
                let saving = Saving::new(
                    current.clip.clone(),
                    self.folder,
                    self.files,
                    what,
                    &current.opened(),
                )?;
                self.read.extend(saving.sound_file().map(Path::to_owned));
                if self
                    .savings
                    .iter()
                    .any(|(_, other)| other.file() == saving.file())
                {
                    return Err("a line above saves to the same file".to_owned());
                }
                self.savings.push((step.line, saving));
            }
        }
        Ok(())
    }

    fn current(&self) -> Result<Current, String> {
        let nothing = "there is no clip yet. Start with a line such as `open film.mkv`";
        self.current.clone().ok_or_else(|| nothing.to_owned())
    }
}

impl Current {
    fn opened(&self) -> Opened<'_> {
        Opened {
            file: &self.file,
            clip: &self.opened,
            misfit: self.misfit(),
        }
    }

    /// Why the sound of the file would not fit the clip.
    fn misfit(&self) -> Option<&'static str> {
        if let Some(step) = &self.moved_by {
            return Some(match step.as_str() {
                "trim" => "`trim` cut the clip",
                "join" => "`join` put other clips after it",
                "remove_frames" => "`remove_frames` left some frames out",
                "reverse" => "`reverse` turned the clip around",
                _ => "a step of a plugin moved its frames",
            });
        }
        match (self.file_length, seconds(self.clip.info())) {
            (Some(before), Some(now)) if (before - now).abs() > SOUND_TOLERANCE => {
                Some("the clip is not as long as its file")
            }
            (None, _) => Some("its pictures come at no constant rate"),
            _ => None,
        }
    }
}

/// Whether both names lead to one file that exists.
fn is_same_file(one: &Path, two: &Path) -> bool {
    match (one.canonicalize(), two.canonicalize()) {
        (Ok(one), Ok(two)) => one == two,
        _ => false,
    }
}

#[expect(clippy::cast_precision_loss, reason = "a tenth of a second is enough")]
fn seconds(info: &ClipInfo) -> Option<f64> {
    let rate = info.frame_rate?;
    Some(info.frame_count as f64 * rate.denominator as f64 / rate.numerator as f64)
}
