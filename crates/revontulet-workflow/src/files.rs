//! `Files`: where the files of a workflow are, and which ones it may use.

use std::collections::VecDeque;
use std::ffi::OsStr;
use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;
use std::time::SystemTime;

use revontulet::Clip;
use revontulet::source;

use crate::child;

/// FFmpeg's names of the kinds of files that refer to no others. Not among them: `dash`, `hls`,
/// `concat`, `imf` and `svg_pipe`.
const SELF_CONTAINED: [&str; 67] = [
    "aac",
    "ac3",
    "aiff",
    "amr",
    "apng",
    "asf",
    "au",
    "av1",
    "avi",
    "bmp_pipe",
    "caf",
    "dnxhd",
    "dpx_pipe",
    "dts",
    "dtshd",
    "dv",
    "eac3",
    "exr_pipe",
    "flac",
    "flv",
    "gif",
    "gif_pipe",
    "gxf",
    "h261",
    "h263",
    "h264",
    "hevc",
    "image2",
    "ivf",
    "j2k_pipe",
    "jpeg_pipe",
    "jpegxl_pipe",
    "lxf",
    "m4v",
    "matroska",
    "mjpeg",
    "mlp",
    "mov",
    "mp3",
    "mpeg",
    "mpegts",
    "mpegvideo",
    "mxf",
    "nut",
    "obu",
    "ogg",
    "pam_pipe",
    "pcx_pipe",
    "pgm_pipe",
    "png_pipe",
    "ppm_pipe",
    "psd_pipe",
    "qoi_pipe",
    "rm",
    "sgi_pipe",
    "swf",
    "tiff_pipe",
    "truehd",
    "tta",
    "vc1",
    "voc",
    "vvc",
    "w64",
    "wav",
    "webp_pipe",
    "wv",
    "yuv4mpegpipe",
];

/// What the names of workflow files end in.
pub const ENDING: &str = "workflow";

/// How many clips stay open.
const MOST_OPEN: usize = 8;

/// Opens files for workflows, and keeps the last ones open, as finding the frames of a long video
/// takes a while.
#[derive(Default)]
pub struct Files {
    /// Where it may read and write. `None` if anywhere.
    allowed: Option<Vec<PathBuf>>,
    open: Mutex<VecDeque<OpenFile>>,
}

struct OpenFile {
    file: PathBuf,
    /// When it was written and how long it is, to notice another one of the same name.
    state: (Option<SystemTime>, u64),
    clip: Clip,
}

impl Files {
    /// All files that the user of this program may use.
    #[must_use]
    pub fn all() -> Self {
        Self::default()
    }

    /// Only what is in these folders and the folders inside of them. Links that lead out of them
    /// count as being outside.
    ///
    /// # Errors
    /// If a folder is not there.
    pub fn within(folders: &[PathBuf]) -> Result<Self, String> {
        let folders: Result<Vec<PathBuf>, String> =
            folders.iter().map(|folder| true_path(folder)).collect();
        Ok(Self {
            allowed: Some(folders?),
            open: Mutex::default(),
        })
    }

    /// The true place of a file or folder that is there, if it may be used.
    ///
    /// # Errors
    /// If it is not there or not allowed. That says the same for both outside of the folders, as
    /// what is there is nobody's business.
    pub fn existing(&self, file: &Path) -> Result<PathBuf, String> {
        match true_path(file) {
            Ok(path) if self.allows(&path) => Ok(path),
            Err(reason) if self.allowed.is_none() => Err(reason),
            Err(reason) if self.allows_parent(file) => Err(reason),
            _ => Err(format!(
                "{} is in no folder that may be used",
                file.display()
            )),
        }
    }

    /// The same for a video, picture or sound. Within folders, it has to be of a kind that holds
    /// all there is by itself: some are lists of other files, which may lie anywhere.
    ///
    /// # Errors
    /// Also if it is of no such kind.
    pub(crate) fn media(&self, file: &Path) -> Result<PathBuf, String> {
        let path = self.existing(file)?;
        if self.allowed.is_none() {
            return Ok(path);
        }
        // Who may only write those could turn one into a list of other files after this check.
        if path.extension() == Some(OsStr::new(ENDING)) {
            return Err(format!(
                "{} cannot be used here: it is a workflow",
                file.display()
            ));
        }
        let mut name = OsString::from("file:");
        name.push(&path);
        let mut command = Command::new("ffprobe");
        // FFmpeg compares the kind with this list before it reads what a file refers to.
        command
            .args(["-v", "error", "-protocol_whitelist", "file"])
            .args(["-format_whitelist", &SELF_CONTAINED.join(",")])
            .args(["-show_entries", "format=format_name", "-of", "csv=p=0"])
            .arg(name);
        let output = child::output(&mut command, Vec::new())?;
        if output.status.success() {
            return Ok(path);
        }
        Err(format!(
            "{} cannot be used here. Playlists and lists of files are refused, and FFmpeg says: {}",
            file.display(),
            output.stderr
        ))
    }

    /// The true place of a file that may not be there yet, if it may be written.
    ///
    /// # Errors
    /// If its folder is not there or not allowed.
    pub fn new_file(&self, file: &Path) -> Result<PathBuf, String> {
        let name = file.file_name().ok_or("that is no name of a file")?;
        let folder = file
            .parent()
            .filter(|folder| !folder.as_os_str().is_empty());
        let folder = self.existing(folder.unwrap_or(Path::new(".")));
        let folder = folder.map_err(|reason| format!("the folder {reason}"))?;
        Ok(folder.join(name))
    }

    /// Opens a video or picture, or gives the clip from when it was opened before.
    pub(crate) fn open(&self, file: &Path) -> Result<Clip, String> {
        let path = self.existing(file)?;
        let about = fs::metadata(&path).map_err(|error| format!("{}: {error}", file.display()))?;
        let state = (about.modified().ok(), about.len());
        let is_it = |open: &OpenFile| open.file == path && open.state == state;
        {
            let open = self.open.lock().expect("nothing panics while it is locked");
            if let Some(found) = open.iter().find(|open| is_it(open)) {
                return Ok(found.clip.clone());
            }
        }
        self.media(&path)?;
        // Without the lock, as this may take long. Two may open the same one, which does no harm.
        let clip = source::open(&path).map_err(|error| error.to_string())?;
        let mut open = self.open.lock().expect("nothing panics while it is locked");
        open.retain(|open| open.file != path);
        open.truncate(MOST_OPEN - 1);
        open.push_front(OpenFile {
            file: path,
            state,
            clip: clip.clone(),
        });
        Ok(clip)
    }

    fn allows(&self, path: &Path) -> bool {
        match &self.allowed {
            Some(folders) => folders.iter().any(|folder| path.starts_with(folder)),
            None => true,
        }
    }

    fn allows_parent(&self, file: &Path) -> bool {
        let parent = file.parent().and_then(|parent| true_path(parent).ok());
        parent.is_some_and(|parent| self.allows(&parent))
    }
}

fn true_path(path: &Path) -> Result<PathBuf, String> {
    path.canonicalize()
        .map_err(|error| format!("{}: {error}", path.display()))
}
