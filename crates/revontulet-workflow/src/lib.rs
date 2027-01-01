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

mod assumed_colour;
mod child;
mod compare;
mod files;
mod formula;
mod gathered;
mod given;
mod graph;
mod limit_table;
mod limits;
#[cfg(test)]
mod limits_test;
mod plugins;
mod preview;
mod problem;
mod program;
mod run;
mod save;
mod save_settings;
mod setting;
mod setting_info;
mod similar;
mod step_info;
mod steps;
mod stream_words;
mod whole_file;
mod workflow;

pub use compare::Comparison;
pub use compare::Score;
pub use compare::compare;
pub use files::ENDING;
pub use files::Files;
pub use graph::FARTHEST;
pub use graph::Graph;
pub use graph::Node;
pub use graph::takes_clips;
pub use limits::Limits;
pub use plugins::add_plugins;
pub use preview::Preview;
pub use preview::preview;
pub use problem::Problem;
pub use program::run_program;
pub use revontulet::Plugin;
pub use revontulet::PluginStep;
pub use revontulet::StepSetting;
pub use run::Progress;
pub use run::check;
pub use run::run;
pub use setting_info::Choice;
pub use setting_info::Input;
pub use setting_info::SettingInfo;
pub use step_info::StepInfo;
pub use steps::steps;
pub use whole_file::write_file;
pub use workflow::Argument;
pub use workflow::Step;
pub use workflow::Workflow;
pub use workflow::read_file;
