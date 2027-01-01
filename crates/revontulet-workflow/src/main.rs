//! `revontulet`: checks and runs workflow files.

#![forbid(unsafe_code)]

use std::process::ExitCode;

fn main() -> ExitCode {
    revontulet_workflow::run_program(&[])
}
