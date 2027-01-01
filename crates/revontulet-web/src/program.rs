//! `run_program`: the program `revontulet-web`, with or without plugins.

use std::env;
use std::ffi::OsString;
use std::io;
use std::io::BufRead;
use std::net::IpAddr;
use std::net::Ipv4Addr;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;

use revontulet_workflow::Plugin;
use tokio::runtime::Runtime;

use crate::password::Password;
use crate::server;
use crate::server::Options;

const USAGE: &str = "\
revontulet-web FOLDER...    serves the page for the videos in these folders
    --port NUMBER           8420 if left out
    --listen ADDRESS        where others may reach it, such as 0.0.0.0 for everywhere.
                            127.0.0.1 if left out, which is this machine only
revontulet-web password     sets the password, which it reads from the next line";

const PORT: u16 = 8420;

/// The program `revontulet-web` with the steps of these plugins besides its own. It takes its
/// options from the command line.
pub fn run_program(plugins: &[Plugin]) -> ExitCode {
    match revontulet_workflow::add_plugins(plugins).and_then(|()| start()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(text) => {
            eprintln!("{text}");
            ExitCode::FAILURE
        }
    }
}

fn start() -> Result<(), String> {
    let words: Vec<OsString> = env::args_os().skip(1).collect();
    match words.first().and_then(|word| word.to_str()) {
        None | Some("help" | "--help" | "-h") => {
            println!("{USAGE}");
            Ok(())
        }
        Some("password") => set_password(),
        _ => {
            let options = options(words)?;
            let runtime = Runtime::new().map_err(|error| error.to_string())?;
            let served = runtime.block_on(server::serve(options));
            // A picture for a page that is gone would take its time otherwise.
            runtime.shutdown_background();
            served
        }
    }
}

fn set_password() -> Result<(), String> {
    eprintln!("The new password (it shows while you type):");
    let mut line = String::new();
    io::stdin()
        .lock()
        .read_line(&mut line)
        .map_err(|error| error.to_string())?;
    let place = Password::set(line.trim_end_matches(['\r', '\n']))?;
    eprintln!(
        "It is set. {} holds it, but not in a readable form.",
        place.display()
    );
    Ok(())
}

fn options(words: Vec<OsString>) -> Result<Options, String> {
    let mut folders: Vec<PathBuf> = Vec::new();
    let mut address = IpAddr::V4(Ipv4Addr::LOCALHOST);
    let mut port = PORT;
    let mut words = words.into_iter();
    while let Some(word) = words.next() {
        let mut value = |what: &str| {
            let value = words.next().and_then(|value| value.into_string().ok());
            value.ok_or_else(|| format!("{what} is missing\n{USAGE}"))
        };
        match word.to_str() {
            Some("--port") => {
                let value = value("the port")?;
                port = value.parse().map_err(|_| format!("`{value}` is no port"))?;
            }
            Some("--listen") => {
                let value = value("the address")?;
                address = value
                    .parse()
                    .map_err(|_| format!("`{value}` is no address such as 0.0.0.0"))?;
            }
            Some(other) if other.starts_with('-') => {
                return Err(format!("there is no option `{other}`\n{USAGE}"));
            }
            _ => folders.push(word.into()),
        }
    }
    Options::new(folders, SocketAddr::new(address, port), Password::load()?)
}
