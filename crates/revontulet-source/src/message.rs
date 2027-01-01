//! Tells the user which decoder was chosen.

use std::path::Path;

use crate::Messages;

/// Prints one line about a file, if the user wants messages.
pub(crate) fn tell(messages: &Messages, file: &Path, text: &str) {
    match messages {
        Messages::Stderr => {
            // The name is enough to tell which file is meant.
            let name = file.file_name().unwrap_or(file.as_os_str());
            eprintln!("revontulet: {}: {text}", name.display());
        }
        Messages::Off => {}
    }
}
