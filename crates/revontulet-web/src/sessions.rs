//! `Sessions`: who gave the password.

use std::collections::VecDeque;
use std::fmt::Write;
use std::sync::Mutex;
use std::time::Duration;
use std::time::Instant;

use argon2::password_hash;

/// How long somebody stays let in.
pub(crate) const LENGTH: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// The most at once. The oldest goes for a new one.
const MOST: usize = 100;

/// The keys of those who are let in, until the program ends.
#[derive(Default)]
pub(crate) struct Sessions {
    open: Mutex<VecDeque<(String, Instant)>>,
}

impl Sessions {
    /// Lets somebody in, and gives their key.
    pub(crate) fn begin(&self) -> Result<String, String> {
        let mut key = String::new();
        for _ in 0..2 {
            // A salt is 16 random bytes from the system, which is what a key needs as well.
            let random = password_hash::try_generate_salt().map_err(|error| error.to_string())?;
            for byte in random {
                write!(key, "{byte:02x}").map_err(|error| error.to_string())?;
            }
        }
        let mut open = self.open.lock().expect("nothing panics while it is locked");
        open.truncate(MOST - 1);
        open.push_front((key.clone(), Instant::now()));
        Ok(key)
    }

    pub(crate) fn is_open(&self, key: &str) -> bool {
        let mut open = self.open.lock().expect("nothing panics while it is locked");
        open.retain(|(_, begun)| begun.elapsed() < LENGTH);
        // All of each are compared, so that the time it takes says nothing about a key.
        open.iter()
            .fold(false, |found, (other, _)| found | is_same(other, key))
    }

    pub(crate) fn end(&self, key: &str) {
        let mut open = self.open.lock().expect("nothing panics while it is locked");
        open.retain(|(other, _)| !is_same(other, key));
    }
}

fn is_same(one: &str, two: &str) -> bool {
    let pairs = one.bytes().zip(two.bytes());
    one.len() == two.len() && pairs.fold(0, |all, (one, two)| all | (one ^ two)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_open_until_they_end() {
        let sessions = Sessions::default();
        let (one, two) = (sessions.begin(), sessions.begin());
        let (one, two) = (one.expect("random"), two.expect("random"));
        assert_ne!(one, two, "each has its own");
        assert_eq!(one.len(), 64, "32 bytes");
        assert!(sessions.is_open(&one) && !sessions.is_open(""), "only keys");
        sessions.end(&one);
        assert!(
            !sessions.is_open(&one) && sessions.is_open(&two),
            "only that one ended"
        );
        for _ in 0..MOST {
            sessions.begin().expect("random");
        }
        assert!(!sessions.is_open(&two), "the oldest went");
    }
}
