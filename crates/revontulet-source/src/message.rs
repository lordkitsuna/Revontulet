//! Tells the user which decoder was chosen.

use std::fs::Metadata;
use std::path::Path;

use crate::Messages;

/// Files of this size take more than a few seconds on a hard disk.
const LARGE: u64 = 1_000_000_000;

/// Says why nothing happens for a while.
pub(crate) fn tell_of_listing(messages: &Messages, file: &Path, metadata: &Metadata) {
    if metadata.len() >= LARGE {
        let text = "listing its frames. This takes a while, but only the first time";
        tell(messages, file, text);
    }
}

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
