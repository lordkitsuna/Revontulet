//! The ZIP archives in which PyTorch saves since version 1.6. It does not compress them.

use std::collections::HashMap;

use super::error::Unusable;

const FILE_START: &[u8] = b"PK\x03\x04";
const ENTRY_START: &[u8] = b"PK\x01\x02";
const END_START: &[u8] = b"PK\x05\x06";

/// The sizes of the parts before the names.
const FILE_HEADER: usize = 30;
const ENTRY_HEADER: usize = 46;
const END: usize = 22;

/// After the end there can be a comment that is this long.
const MOST_COMMENT: usize = 0xFFFF;

/// The files in an archive.
#[derive(Debug)]
pub(super) struct Archive<'bytes> {
    /// By their names, without that of the folder which all of them are in.
    files: HashMap<&'bytes [u8], &'bytes [u8]>,
}

fn part(bytes: &[u8], start: usize, size: usize) -> Result<&[u8], Unusable> {
    let end = start.checked_add(size).ok_or_else(Unusable::ends_early)?;
    bytes.get(start..end).ok_or_else(Unusable::ends_early)
}

fn short(bytes: &[u8], at: usize) -> usize {
    usize::from(u16::from_le_bytes([bytes[at], bytes[at + 1]]))
}

fn long(bytes: &[u8], at: usize) -> Result<usize, Unusable> {
    let number = u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    // Then the number is elsewhere, as it does not fit.
    if number == u32::MAX {
        return Err(Unusable::new("it is an archive for more than 4 GiB"));
    }
    usize::try_from(number).map_err(|_| Unusable::ends_early())
}

impl<'bytes> Archive<'bytes> {
    pub(super) fn is_archive(bytes: &[u8]) -> bool {
        bytes.starts_with(FILE_START)
    }

    pub(super) fn new(bytes: &'bytes [u8]) -> Result<Self, Unusable> {
        let last = bytes.len().saturating_sub(END);
        let first = last.saturating_sub(MOST_COMMENT);
        let end = (first..=last)
            .rev()
            .find(|&at| bytes[at..].starts_with(END_START))
            .ok_or_else(Unusable::ends_early)?;
        let end = part(bytes, end, END)?;
        let count = short(end, 10);
        let mut at = long(end, 16)?;
        let mut files = HashMap::new();
        // What is left if no files share bytes, which would make a small archive a large one.
        let mut left = bytes.len();
        for _ in 0..count {
            let header = part(bytes, at, ENTRY_HEADER)?;
            if !header.starts_with(ENTRY_START) {
                return Err(Unusable::new("its list of files is damaged"));
            }
            let name = part(bytes, at + ENTRY_HEADER, short(header, 28))?;
            if short(header, 10) != 0 {
                return Err(Unusable::new(format!(
                    "{} in it is compressed, which PyTorch does not do",
                    String::from_utf8_lossy(name)
                )));
            }
            let content = content(bytes, long(header, 42)?, long(header, 24)?)?;
            left = left
                .checked_sub(content.len())
                .ok_or_else(|| Unusable::new("the files in it overlap"))?;
            let folder = name.iter().position(|&byte| byte == b'/');
            files.insert(&name[folder.map_or(0, |end| end + 1)..], content);
            at += ENTRY_HEADER + name.len() + short(header, 30) + short(header, 32);
        }
        Ok(Self { files })
    }

    pub(super) fn file(&self, name: &str) -> Option<&'bytes [u8]> {
        self.files.get(name.as_bytes()).copied()
    }
}

/// `at` is where the file begins, with a header of its own.
fn content(bytes: &[u8], at: usize, size: usize) -> Result<&[u8], Unusable> {
    let header = part(bytes, at, FILE_HEADER)?;
    if !header.starts_with(FILE_START) {
        return Err(Unusable::new("its list of files is damaged"));
    }
    part(
        bytes,
        at + FILE_HEADER + short(header, 26) + short(header, 28),
        size,
    )
}
