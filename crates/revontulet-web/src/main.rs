//! `revontulet-web`: serves the page.

#![forbid(unsafe_code)]

use std::process::ExitCode;

fn main() -> ExitCode {
    revontulet_web::run_program(&[])
}
