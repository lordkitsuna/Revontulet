//! Workflow files: what to do with a video, one step a line.
//!
//! ```text
//! open film.mkv
//! crop top=140 bottom=140
//! resize 1280 536
//! nl_means strength=2
//! save small.mkv codec=x265 quality=20
//! ```
//!
//! A step works on the clip of the line above it. `as` names a clip for later, and
//! `use` goes back to one.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod given;
mod problem;
mod run;
mod save;
mod save_settings;
mod setting;
mod setting_info;
mod similar;
mod step_info;
mod steps;
mod stream_words;
mod workflow;

pub use problem::Problem;
pub use run::Progress;
pub use run::check;
pub use run::run;
pub use setting_info::Choice;
pub use setting_info::Input;
pub use setting_info::SettingInfo;
pub use step_info::StepInfo;
pub use steps::steps;
pub use workflow::Argument;
pub use workflow::Step;
pub use workflow::Workflow;
pub use workflow::read_file;
