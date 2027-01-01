//! `Password`: what lets people in from elsewhere.

use std::env;
use std::fmt;
use std::fs;
use std::io;
use std::path::PathBuf;

use argon2::Argon2;
use argon2::PasswordHash;
use argon2::PasswordHasher;
use argon2::PasswordVerifier;

const SHORTEST: usize = 10;
const LONGEST: usize = 1000;

/// A password as a hash, from which nobody gets it back.
#[derive(Clone)]
pub struct Password {
    hash: String,
}

impl Password {
    /// Hashes a new one.
    ///
    /// # Errors
    /// If it is too short or too long.
    pub fn new(text: &str) -> Result<Self, String> {
        if !(SHORTEST..=LONGEST).contains(&text.len()) {
            return Err(format!(
                "it needs {SHORTEST} letters at least, and {LONGEST} at most"
            ));
        }
        let hash = Argon2::default()
            .hash_password(text.as_bytes())
            .map_err(|error| error.to_string())?;
        Ok(Self {
            hash: hash.to_string(),
        })
    }

    /// Hashes a new one and writes it to the user's settings. Gives the file.
    ///
    /// # Errors
    /// If it is too short or too long, or cannot be written.
    pub fn set(text: &str) -> Result<PathBuf, String> {
        let password = Self::new(text)?;
        let file = place()?;
        let worded = |error: io::Error| format!("{}: {error}", file.display());
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder).map_err(worded)?;
        }
        write_private(&file, &password.hash).map_err(worded)?;
        Ok(file)
    }

    /// The one that was set, if there is one.
    ///
    /// # Errors
    /// If it cannot be read.
    pub fn load() -> Result<Option<Self>, String> {
        let file = place()?;
        let hash = match fs::read_to_string(&file) {
            Ok(hash) => hash.trim().to_owned(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(format!("{}: {error}", file.display())),
        };
        // Or everybody would be told that theirs is wrong.
        PasswordHash::new(&hash).map_err(|error| format!("{}: {error}", file.display()))?;
        Ok(Some(Self { hash }))
    }

    /// Whether it is this one. Takes a part of a second and some memory, on purpose.
    pub(crate) fn is(&self, text: &str) -> bool {
        text.len() <= LONGEST
            && Argon2::default()
                .verify_password(text.as_bytes(), self.hash.as_str())
                .is_ok()
    }
}

impl fmt::Debug for Password {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Password(redacted)")
    }
}

fn place() -> Result<PathBuf, String> {
    let named = |name: &str| env::var_os(name).filter(|value| !value.is_empty());
    let settings = named("XDG_CONFIG_HOME")
        .or_else(|| named("APPDATA"))
        .map(PathBuf::from)
        .or_else(|| named("HOME").map(|home| PathBuf::from(home).join(".config")));
    let settings = settings.ok_or("there is no folder for settings: HOME is not set")?;
    Ok(settings.join("revontulet").join("web-password"))
}

/// Writes a file that only its owner can read, also while it is written.
fn write_private(file: &std::path::Path, text: &str) -> io::Result<()> {
    use std::io::Write;
    let new = file.with_extension("new");
    match fs::remove_file(&new) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let mut options = fs::File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut writer = options.open(&new)?;
    writer.write_all(text.as_bytes())?;
    writer.sync_all()?;
    fs::rename(new, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_right_one_is_right() {
        let password = Password::new("correct horse").expect("it is long enough");
        assert!(password.is("correct horse"), "the right one");
        assert!(!password.is("correct horsf"), "another");
        assert!(!password.is(""), "none");
        assert!(Password::new("short").is_err(), "too short");
        assert!(
            !format!("{password:?}").contains("argon2"),
            "the hash is not shown"
        );
    }
}
