//! A page in the browser to build workflows out of boxes and wires, to look at frames, and to run
//! them one after another.
//!
//! The text of the workflow is all there is to edit: the page sends it along with what the user
//! did, and gets it back changed and drawn. So the server keeps nothing but the jobs.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod connections;
mod edit;
mod guard;
mod jobs;
mod pages;
mod password;
mod places;
mod program;
mod server;
mod sessions;
mod state;
mod work;

pub use password::Password;
pub use program::run_program;
pub use revontulet_workflow::Plugin;
pub use server::Options;
pub use server::serve;
pub use server::serve_on;
