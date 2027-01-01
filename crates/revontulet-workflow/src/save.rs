//! `Saving`: encoding with the user's FFmpeg.

use std::ffi::OsString;
use std::fs;
use std::fs::File;
use std::io;
use std::io::Read;
use std::io::Write;
use std::ops::ControlFlow;
use std::path::Path;
use std::path::PathBuf;
use std::process;
use std::process::Child;
use std::process::ChildStderr;
use std::process::Command;
use std::process::ExitStatus;
use std::process::Stdio;
use std::thread;
use std::time::Duration;

use revontulet::Clip;
use revontulet::ClipInfo;
use revontulet::FieldOrder;
use revontulet::FrameProperties;
use revontulet::HdrMetadata;
use revontulet::PlaneLayout;
use revontulet::RenderExt;
use revontulet::SampleFormat;
use revontulet::TransferFunction;
use revontulet::WriteY4mExt;

use crate::save_settings::Codec;
use crate::save_settings::SaveSettings;
use crate::stream_words;

/// How much of FFmpeg's messages is kept.
const MOST_MESSAGES: u64 = 16 * 1024;

/// Where the sound comes from.
#[derive(Clone, Debug)]
pub(crate) enum Sound {
    Without,
    /// The opened file, whose picture starts so many seconds after the file does.
    Opened {
        file: PathBuf,
        delay: f64,
    },
    Other(PathBuf),
}

/// One file to make.
pub(crate) struct Saving {
    clip: Clip,
    /// What its first frame states, as all others are taken to.
    first: FrameProperties,
    /// In a folder by its true name, so that two names of one file are the same.
    file: PathBuf,
    settings: SaveSettings,
    sound: Sound,
}

impl Saving {
    /// `opened` is the file whose sound still fits the clip, or why there is none. Makes the
    /// first frame, as much of what can go wrong shows there.
    pub(crate) fn new(
        clip: Clip,
        folder: &Path,
        (file, settings): (PathBuf, SaveSettings),
        opened: Result<Opened<'_>, &str>,
    ) -> Result<Self, String> {
        let file = true_name(&folder.join(file))?;
        if !settings.overwrite && file.exists() {
            return Err(format!(
                "{} is there already. Write overwrite=yes to replace it",
                file.display()
            ));
        }
        let sound = match settings.audio.as_str() {
            "none" => Sound::Without,
            "copy" => {
                let opened = opened.map_err(|reason| {
                    format!(
                        "the sound of the opened file does not fit any more: {reason}. Write \
                         audio=none, or audio= and a file with the right sound"
                    )
                })?;
                Sound::Opened {
                    delay: opened.delay()?,
                    file: opened.file.to_owned(),
                }
            }
            other => Sound::Other(folder.join(other)),
        };
        if let Sound::Other(from) = &sound {
            fs::metadata(from).map_err(|error| format!("{}: {error}", from.display()))?;
        }
        if clip.info().frame_rate.is_none() {
            let reason =
                "the clip has no constant frame rate. A line `set_frame_rate` gives it one";
            return Err(reason.to_owned());
        }
        check_format(clip.info(), settings.codec)?;
        let first = clip.frame(0).map_err(|error| error.to_string())?;
        let first = first.properties().clone();
        if is_interlaced(&first) && matches!(settings.codec, Codec::X265 | Codec::Av1) {
            let reason = "the clip is interlaced, and only x264 and ffv1 can keep that. \
                          Deinterlace it with `qtgmc`, or undo telecine with `match_fields` and \
                          `decimate`";
            return Err(reason.to_owned());
        }
        Ok(Self {
            clip,
            first,
            file,
            settings,
            sound,
        })
    }

    pub(crate) fn file(&self) -> &Path {
        &self.file
    }

    /// Where the sound comes from, if there is to be any.
    pub(crate) fn sound_file(&self) -> Option<&Path> {
        match &self.sound {
            Sound::Without => None,
            Sound::Opened { file, .. } | Sound::Other(file) => Some(file),
        }
    }

    pub(crate) fn frame_count(&self) -> usize {
        self.clip.info().frame_count
    }

    /// Renders and encodes. Calls `tell` with the number of frames that are done, and stops if
    /// that says so.
    ///
    /// Until all is done, the file has another name, so that nobody takes half a video for a
    /// whole one. If the program is killed, that file stays.
    pub(crate) fn run(self, tell: &mut Tell<'_>) -> Result<(), String> {
        let unfinished = new_unfinished(&self.file)?;
        let overwrite = self.settings.overwrite;
        let file = self.file.clone();
        let result = self.encode(&unfinished, tell);
        if result.is_err() {
            // What is left of it is of no use. The reason of the failure counts more than this.
            let _ = fs::remove_file(&unfinished);
            return result;
        }
        put_in_place(&unfinished, &file, overwrite)
    }

    fn encode(self, unfinished: &Path, tell: &mut Tell<'_>) -> Result<(), String> {
        let arguments = self.arguments(unfinished);
        let mut child = Command::new("ffmpeg")
            .args(arguments)
            .env("SVT_LOG", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| format!("FFmpeg does not start. Is it installed? {error}"))?;
        let messages = child.stderr.take().expect("it was asked for");
        let messages = thread::spawn(move || read_messages(messages));
        let pipe = child.stdin.take().expect("it was asked for");
        let mut state = State::default();
        let counting = Counting {
            pipe,
            bytes: 0,
            frame_bytes: frame_bytes(self.clip.info()),
            state: &mut state,
            tell,
        };
        let written = self.clip.write_y4m(counting);
        let status = wait(&mut child, &mut state, tell)?;
        let messages = messages.join().unwrap_or_default();
        if state.is_stopped {
            return Err("it was stopped".to_owned());
        }
        match written {
            // Then FFmpeg can only complain about what it did not get.
            Err(error) if !state.is_pipe_broken => Err(error.to_string()),
            _ if !status.success() && messages.contains("matches no streams") => {
                Err("the file for `audio` has no sound".to_owned())
            }
            _ if !status.success() => Err(format!("FFmpeg failed: {}", beginning(&messages))),
            Err(error) => Err(error.to_string()),
            Ok(()) => Ok(()),
        }
    }

    fn arguments(&self, output: &Path) -> Vec<OsString> {
        let mut all = Words::default();
        all.add(&["-hide_banner", "-loglevel", "error", "-y"]);
        if let Sound::Opened { delay, .. } = &self.sound {
            // FFmpeg takes the earliest moment of a file for 0, which may be that of its sound.
            all.add(&["-itsoffset", &format!("{delay:.6}")]);
        }
        all.add(&["-f", "yuv4mpegpipe", "-i", "pipe:0"]);
        match &self.sound {
            Sound::Without => {}
            Sound::Opened { file, .. } => {
                all.add(&["-i"]);
                all.add_file(file);
                // The question mark allows for files without sound.
                all.add(&["-map", "0:v", "-map", "1:a?", "-c:a", "copy"]);
            }
            Sound::Other(file) => {
                all.add(&["-i"]);
                all.add_file(file);
                all.add(&["-map", "0:v", "-map", "1:a", "-c:a", "copy"]);
            }
        }
        // Or a late start would be filled with frames.
        all.add(&["-fps_mode", "passthrough"]);
        let is_hdr = matches!(
            self.first.colour.transfer,
            TransferFunction::Pq | TransferFunction::Hlg
        );
        let hdr = if is_hdr {
            self.first.hdr.clone()
        } else {
            HdrMetadata::default()
        };
        match self.settings.codec {
            Codec::X264 => {
                all.add(&["-c:v", "libx264"]);
                if is_interlaced(&self.first) {
                    all.add(&["-flags", "+ilme+ildct"]);
                }
            }
            Codec::X265 => {
                let mut settings = vec!["log-level=error".to_owned()];
                settings.extend(stream_words::hdr_for_x265(&hdr));
                all.add(&["-c:v", "libx265", "-x265-params", &settings.join(":")]);
            }
            Codec::Av1 => {
                all.add(&["-c:v", "libsvtav1"]);
                let settings = stream_words::hdr_for_av1(&hdr);
                if !settings.is_empty() {
                    all.add(&["-svtav1-params", &settings.join(":")]);
                }
            }
            Codec::Ffv1 => all.add(&["-c:v", "ffv1", "-level", "3"]),
        }
        if let Some(quality) = self.settings.quality {
            all.add(&["-crf", &quality.to_string()]);
        }
        if let Some(speed) = &self.settings.speed {
            all.add(&["-preset", speed]);
        }
        let colours = stream_words::colour_words(self.first.colour);
        if !colours.is_empty() {
            all.add(&["-vf", &format!("setparams={}", colours.join(":"))]);
        }
        let location = self.first.colour.chroma_location;
        if let Some(location) = stream_words::chroma_location_word(location) {
            all.add(&["-chroma_sample_location", location]);
        }
        all.add_file(output);
        all.words
    }
}

/// What FFmpeg is called with.
#[derive(Default)]
struct Words {
    words: Vec<OsString>,
}

impl Words {
    fn add(&mut self, words: &[&str]) {
        self.words.extend(words.iter().map(OsString::from));
    }

    fn add_file(&mut self, file: &Path) {
        // Without `file:`, FFmpeg takes some names for addresses or options.
        let mut name = OsString::from("file:");
        name.push(file);
        self.words.push(name);
    }
}

/// A file that was opened, with its clip as it was then.
pub(crate) struct Opened<'run> {
    pub(crate) file: &'run Path,
    pub(crate) clip: &'run Clip,
}

impl Opened<'_> {
    /// How many seconds after the beginning of the file its first frame is shown.
    fn delay(&self) -> Result<f64, String> {
        let first = self.clip.frame(0).map_err(|error| error.to_string())?;
        let Some(shown) = first.properties().timestamp else {
            return Ok(0.0);
        };
        let mut name = OsString::from("file:");
        name.push(self.file);
        let output = Command::new("ffprobe")
            .args(["-v", "error", "-show_entries", "format=start_time"])
            .args(["-of", "default=noprint_wrappers=1:nokey=1"])
            .arg(name)
            .stdin(Stdio::null())
            .output()
            .map_err(|error| format!("ffprobe does not start. Is FFmpeg installed? {error}"))?;
        // Pictures have no time, and no sound either.
        let begins: Option<f64> = String::from_utf8_lossy(&output.stdout).trim().parse().ok();
        Ok(begins.map_or(0.0, |begins| {
            (stream_words::number(shown) - begins).max(0.0)
        }))
    }
}

/// Refuses what the encoder would store with fewer bits or colours without a word.
fn check_format(info: &ClipInfo, codec: Codec) -> Result<(), String> {
    if info.layout == PlaneLayout::Rgb {
        let reason = "files hold YUV, and the clip is RGB. Add a line such as `convert \
                      layout=yuv420 matrix=bt709 range=limited bits=10`";
        return Err(reason.to_owned());
    }
    let (is_kept, most) = match codec {
        Codec::X264 => (
            matches!(info.sample, SampleFormat::U8 | SampleFormat::U10),
            "x264 stores 8 or 10 bits",
        ),
        Codec::X265 => (
            matches!(
                info.sample,
                SampleFormat::U8 | SampleFormat::U10 | SampleFormat::U12
            ),
            "x265 stores 8, 10 or 12 bits",
        ),
        Codec::Av1 => (
            matches!(info.sample, SampleFormat::U8 | SampleFormat::U10),
            "av1 stores 8 or 10 bits",
        ),
        Codec::Ffv1 => (
            info.sample != SampleFormat::F32,
            "ffv1 stores up to 16 bits",
        ),
    };
    if !is_kept {
        let now = match info.sample {
            SampleFormat::U12 => "12 bits",
            SampleFormat::U16 => "16 bits",
            _ => "floats",
        };
        return Err(format!(
            "{most}, and the clip has {now}. Add a line `convert bits=10`"
        ));
    }
    if codec == Codec::Av1 && info.layout != PlaneLayout::Yuv420 {
        let reason = "av1 stores only 4:2:0. Add a line `convert layout=yuv420`";
        return Err(reason.to_owned());
    }
    Ok(())
}

fn is_interlaced(properties: &FrameProperties) -> bool {
    matches!(
        properties.field_order,
        FieldOrder::TopFirst | FieldOrder::BottomFirst
    )
}

/// The file in its folder without links and detours.
fn true_name(file: &Path) -> Result<PathBuf, String> {
    let name = file.file_name().ok_or("that is no name of a file")?;
    let folder = file
        .parent()
        .filter(|folder| !folder.as_os_str().is_empty());
    let folder = folder.unwrap_or(Path::new("."));
    let folder = folder
        .canonicalize()
        .map_err(|error| format!("the folder {}: {error}", folder.display()))?;
    Ok(folder.join(name))
}

/// Makes an empty file beside the one to come, which no other program uses.
fn new_unfinished(file: &Path) -> Result<PathBuf, String> {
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
            Err(error) => return Err(format!("{}: {error}", unfinished.display())),
        }
    }
    Err("too many unfinished files are there already".to_owned())
}

/// Gives the finished file its name. Without `overwrite`, one that appeared since stays, and so
/// does the new one under its first name, as it may have taken hours.
fn put_in_place(unfinished: &Path, file: &Path, overwrite: bool) -> Result<(), String> {
    let failed = |reason: String| {
        let (file, kept) = (file.display(), unfinished.display());
        format!("{file}: {reason}. The finished video is {kept}")
    };
    if !overwrite {
        // Unlike renaming, this fails if the name is taken.
        match fs::hard_link(unfinished, file) {
            Ok(()) => {
                // Both names are the whole video, so that one too many does no harm.
                let _ = fs::remove_file(unfinished);
                return Ok(());
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                return Err(failed("another program made that meanwhile".to_owned()));
            }
            // Some drives have no links.
            Err(_) if file.exists() => {
                return Err(failed("another program made that meanwhile".to_owned()));
            }
            Err(_) => {}
        }
    }
    fs::rename(unfinished, file).map_err(|error| failed(error.to_string()))
}

/// Waits until FFmpeg is done with its last frames. That has no limit, as slow presets take
/// long; but it goes on telling, so that who gets told can stop it.
fn wait(child: &mut Child, state: &mut State, tell: &mut Tell<'_>) -> Result<ExitStatus, String> {
    const PAUSE: Duration = Duration::from_millis(50);
    loop {
        if state.is_stopped || tell(state.done).is_break() {
            state.is_stopped = true;
            // It may have ended by itself, which is as good.
            let _ = child.kill();
            return child.wait().map_err(|error| error.to_string());
        }
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            return Ok(status);
        }
        thread::sleep(PAUSE);
    }
}

fn read_messages(mut from: ChildStderr) -> String {
    let mut kept = Vec::new();
    // What does not fit is read all the same, or FFmpeg would wait for that.
    let is_read = from.by_ref().take(MOST_MESSAGES).read_to_end(&mut kept);
    let rest = io::copy(&mut from, &mut io::sink());
    if is_read.and(rest).is_err() {
        kept.extend(b" (its messages could not be read)");
    }
    String::from_utf8_lossy(&kept).into_owned()
}

/// The first lines. What follows is mostly about what the first mistake led to.
fn beginning(messages: &str) -> String {
    const LINES: usize = 2;
    let lines: Vec<&str> = messages.trim().lines().take(LINES).collect();
    lines.join("\n")
}

/// The size of a frame in the stream, with the line before it.
fn frame_bytes(info: &ClipInfo) -> usize {
    let samples: usize = (0..info.plane_count())
        .filter_map(|plane| info.plane_size(plane))
        .map(|size| size.width * size.height)
        .sum();
    samples * info.sample.bytes_per_sample() + b"FRAME\n".len()
}

/// Gets the number of frames that are done, and says whether to go on.
pub(crate) type Tell<'run> = dyn FnMut(usize) -> ControlFlow<()> + 'run;

/// What happened on the way to FFmpeg.
#[derive(Default)]
struct State {
    done: usize,
    is_stopped: bool,
    is_pipe_broken: bool,
}

/// Counts the frames on their way to FFmpeg.
struct Counting<'run, 'tell, W> {
    pipe: W,
    bytes: usize,
    frame_bytes: usize,
    state: &'run mut State,
    tell: &'run mut Tell<'tell>,
}

impl<W: Write> Write for Counting<'_, '_, W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let written = self.pipe.write(bytes).inspect_err(|error| {
            self.state.is_pipe_broken |= error.kind() == io::ErrorKind::BrokenPipe;
        })?;
        self.bytes += written;
        let now = self.bytes / self.frame_bytes;
        if now > self.state.done {
            self.state.done = now;
            if (self.tell)(now).is_break() {
                self.state.is_stopped = true;
                return Err(io::Error::other("it was stopped"));
            }
        }
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.pipe.flush()
    }
}
