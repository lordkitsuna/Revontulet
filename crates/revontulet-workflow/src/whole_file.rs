//! Files that get their name only when they are whole.

use std::fs;
use std::fs::File;
use std::io;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;
use std::process;

/// Makes an empty file beside the one to come, which no other program uses.
pub(crate) fn new_unfinished(file: &Path) -> io::Result<PathBuf> {
    /// As many as one program can leave behind, which has a number that was used before.
    const MOST_TRIES: usize = 1000;
    for number in 0..MOST_TRIES {
        let mut name = file.file_stem().unwrap_or_default().to_owned();
        name.push(format!(".{}-{number}.part.", process::id()));
        name.push(file.extension().unwrap_or_default());
        let unfinished = file.with_file_name(name);
        match File::options()
            .write(true)
            .create_new(true)
            .open(&unfinished)
        {
            Ok(_) => return Ok(unfinished),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::other(
        "too many unfinished files are there already",
    ))
}

/// Gives the finished file its name. Without `overwrite`, it fails with `AlreadyExists` if another
/// one has it.
pub(crate) fn put_in_place(unfinished: &Path, file: &Path, overwrite: bool) -> io::Result<()> {
    if !overwrite {
        // Unlike renaming, this fails if the name is taken.
        match fs::hard_link(unfinished, file) {
            Ok(()) => {
                // Both names are the whole file, so that one too many does no harm.
                let _ = fs::remove_file(unfinished);
                return Ok(());
            }
            // Some drives have no links.
            Err(_) if file.exists() => return Err(io::ErrorKind::AlreadyExists.into()),
            Err(_) => {}
        }
    }
    fs::rename(unfinished, file)
}

/// Writes a workflow file as a whole or not at all.
///
/// # Errors
/// If it cannot be written. With `AlreadyExists` if one is there and `overwrite` is not set.
pub fn write_file(file: &Path, text: &str, overwrite: bool) -> io::Result<()> {
    let unfinished = new_unfinished(file)?;
    let result = File::options()
        .write(true)
        .open(&unfinished)
        .and_then(|mut writer| {
            writer.write_all(text.as_bytes())?;
            writer.sync_all()
        })
        .and_then(|()| put_in_place(&unfinished, file, overwrite));
    if result.is_err() {
        // The reason of the failure counts more than this.
        let _ = fs::remove_file(&unfinished);
    }
    result
}
