//! Keeps indexes in a folder, so that a file is read only once.

use std::env;
use std::fmt::Write as _;
use std::fs;
use std::fs::File;
use std::fs::Metadata;
use std::io;
use std::io::Read;
use std::path::Path;
use std::path::PathBuf;
use std::process;
use std::time::UNIX_EPOCH;

use crate::IndexCache;
use crate::SourceSettings;
use crate::frame_index::FrameIndex;
use crate::frame_index::Frames;

/// Change this when the format or the meaning of an index changes.
const FORMAT: &str = "revontulet-index-1";

/// How much of the start of a video its key covers.
const HEADER_BYTES: u64 = 65_536;

/// Larger cache files are ignored. Fits the longest index the indexer makes.
const MAX_FILE_BYTES: u64 = 4_294_967_296;

/// The oldest indexes beyond this number are deleted.
const MAX_FILES: usize = 1000;

/// Something that can be kept as lines of names and numbers.
pub(crate) trait Kept: Sized {
    /// Adds whole lines to `text`.
    fn write(&self, text: &mut String);

    /// Reads those lines again. `None` if they make no sense.
    fn read<'text>(lines: &mut impl Iterator<Item = &'text str>) -> Option<Self>;
}

/// Returns the kept index of a file, or builds and keeps a new one. `version`
/// names the program or code that builds it.
///
/// The cache only saves time: whatever goes wrong with it, building still
/// works, so its errors are not reported.
pub(crate) fn load_or_build<T: Kept, E>(
    file: &Path,
    metadata: &Metadata,
    settings: &SourceSettings,
    version: impl FnOnce() -> Result<String, E>,
    build: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    let Some(folder) = folder(&settings.index_cache) else {
        return build();
    };
    let Ok(key) = key(file, metadata, settings, &version()?) else {
        return build();
    };
    let path = folder.join(format!("{:016x}.index", hash(key.as_bytes())));
    if let Some(index) = load(&path, &key) {
        return Ok(index);
    }
    let index = build()?;
    // Not being able to keep it only costs time, see above.
    let _ = store(&folder, &path, &to_text(&key, &index));
    Ok(index)
}

fn folder(cache: &IndexCache) -> Option<PathBuf> {
    match cache {
        IndexCache::Off => None,
        IndexCache::Folder(folder) => Some(folder.clone()),
        IndexCache::UserFolder => {
            let base = env::var_os("XDG_CACHE_HOME")
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .or_else(|| Some(PathBuf::from(env::var_os("HOME")?).join(".cache")))?;
            Some(base.join("revontulet/index"))
        }
    }
}

/// Everything the index depends on, on one line.
fn key(
    file: &Path,
    metadata: &Metadata,
    settings: &SourceSettings,
    version: &str,
) -> io::Result<String> {
    let mut header = Vec::new();
    File::open(file)?
        .take(HEADER_BYTES)
        .read_to_end(&mut header)?;
    let modified = metadata.modified()?;
    // A time before 1970 is as good a key as any other.
    let modified = match modified.duration_since(UNIX_EPOCH) {
        Ok(after) => format!("{}", after.as_nanos()),
        Err(before) => format!("-{}", before.duration().as_nanos()),
    };
    Ok(format!(
        "{} {modified} {:016x} {:?} {version}",
        metadata.len(),
        hash(&header),
        settings.indexing
    ))
}

fn load<T: Kept>(path: &Path, key: &str) -> Option<T> {
    let file = File::open(path).ok()?;
    if file.metadata().ok()?.len() > MAX_FILE_BYTES {
        return None;
    }
    let mut text = String::new();
    file.take(MAX_FILE_BYTES).read_to_string(&mut text).ok()?;
    from_text(key, &text)
}

fn store(folder: &Path, path: &Path, text: &str) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    remove_oldest(folder)?;
    // Written under another name first, so that nobody reads half a file.
    let temporary = path.with_extension(format!("{}.tmp", process::id()));
    let written = fs::write(&temporary, text).and_then(|()| fs::rename(&temporary, path));
    if written.is_err() {
        // The first error matters more than a file left behind.
        let _ = fs::remove_file(&temporary);
    }
    written
}

/// Makes room for one more index.
fn remove_oldest(folder: &Path) -> io::Result<()> {
    let mut files = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        // Only our own files, whatever else is in the folder.
        if entry.path().extension().is_some_and(|name| name == "index") {
            files.push((entry.metadata()?.modified()?, entry.path()));
        }
    }
    files.sort_unstable();
    let surplus = (files.len() + 1).saturating_sub(MAX_FILES);
    for (_, path) in files.into_iter().take(surplus) {
        fs::remove_file(path)?;
    }
    Ok(())
}

fn to_text(key: &str, index: &impl Kept) -> String {
    let mut text = format!("{FORMAT}\n{key}\n");
    index.write(&mut text);
    let check = hash(text.as_bytes());
    format!("{text}{check:016x}\n")
}

/// `None` if the text is damaged or belongs to another key.
fn from_text<T: Kept>(key: &str, text: &str) -> Option<T> {
    let (content, check) = text.strip_suffix('\n')?.rsplit_once('\n')?;
    let content_with_end = text.get(..=content.len())?;
    if u64::from_str_radix(check, 16).ok()? != hash(content_with_end.as_bytes()) {
        return None;
    }
    let mut lines = content.lines();
    if lines.next()? != FORMAT || lines.next()? != key {
        return None;
    }
    T::read(&mut lines)
}

/// Adds one line: a name, then numbers.
pub(crate) fn write_line(text: &mut String, name: &str, numbers: impl Iterator<Item = i64>) {
    text.push_str(name);
    for number in numbers {
        write!(text, " {number}").expect("writing to a string cannot fail");
    }
    text.push('\n');
}

/// The numbers of the line with this name.
pub(crate) fn read_line(line: &str, name: &str) -> Option<Vec<i64>> {
    let fields = line.strip_prefix(name)?.split_whitespace();
    fields.map(|field| field.parse().ok()).collect()
}

impl Kept for FrameIndex {
    fn write(&self, text: &mut String) {
        let number = |frame: usize| i64::try_from(frame).expect("far fewer frames");
        write_line(text, "last", [self.last_duration.unwrap_or(0)].into_iter());
        let keyframes = self.keyframes.iter();
        write_line(text, "keyframes", keyframes.map(|&frame| number(frame)));
        match &self.frames {
            Frames::Timed(times) => write_line(text, "timed", times.iter().copied()),
            Frames::Counted(count) => write_line(text, "counted", [number(*count)].into_iter()),
        }
    }

    fn read<'text>(lines: &mut impl Iterator<Item = &'text str>) -> Option<Self> {
        let last = *read_line(lines.next()?, "last")?.first()?;
        let mut keyframes = Vec::new();
        for frame in read_line(lines.next()?, "keyframes")? {
            keyframes.push(usize::try_from(frame).ok()?);
        }
        let line = lines.next()?;
        let frames = if let Some(times) = read_line(line, "timed") {
            Frames::Timed(times)
        } else {
            Frames::Counted(usize::try_from(*read_line(line, "counted")?.first()?).ok()?)
        };
        Some(Self {
            frames,
            keyframes,
            last_duration: (last > 0).then_some(last),
        })
    }
}

/// 64-bit FNV-1a. Finds accidents, not attacks: whoever can write to the
/// user's cache folder can do worse.
fn hash(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325;
    for &byte in bytes {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    fn indexes() -> [FrameIndex; 2] {
        [
            FrameIndex {
                frames: Frames::Timed(vec![-40, 0, 42, 83]),
                keyframes: vec![0, 2],
                last_duration: Some(41),
            },
            FrameIndex {
                frames: Frames::Counted(48),
                keyframes: Vec::new(),
                last_duration: None,
            },
        ]
    }

    #[test]
    fn an_index_survives_being_kept() {
        for index in indexes() {
            let text = to_text("key", &index);
            assert_eq!(from_text("key", &text), Some(index), "{text}");
            assert_eq!(
                from_text::<FrameIndex>("other", &text),
                None,
                "another file's index"
            );
        }
    }

    #[test]
    fn damaged_files_are_ignored() {
        for index in indexes() {
            let text = to_text("key", &index);
            for length in 0..text.len() {
                assert_eq!(
                    from_text::<FrameIndex>("key", &text[..length]),
                    None,
                    "cut at {length}"
                );
            }
            for position in 0..text.len() {
                for bit in 0..7 {
                    let mut bytes = text.clone().into_bytes();
                    bytes[position] ^= 1 << bit;
                    let damaged = String::from_utf8(bytes).expect("still ASCII");
                    let loaded: Option<FrameIndex> = from_text("key", &damaged);
                    // A hexadecimal digit of the check may change its case.
                    assert!(
                        loaded.is_none() || loaded.as_ref() == Some(&index),
                        "byte {position}, bit {bit}: {loaded:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_hash_is_fnv_1a() {
        assert_eq!(hash(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(hash(b"a"), 0xaf63_dc4c_8601_ec8c);
    }
}
