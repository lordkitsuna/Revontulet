//! Workflow files from their text to the files they make. These need FFmpeg.

use std::fs;
use std::ops::ControlFlow;
use std::path::Path;
use std::path::PathBuf;
use std::process;
use std::process::Command;

use revontulet_workflow::Problem;
use revontulet_workflow::Progress;
use revontulet_workflow::Workflow;

/// A folder of its own for each test, which goes with it.
struct Folder(PathBuf);

impl Folder {
    fn new(test: &str) -> Self {
        let name = format!("revontulet-workflow-{test}-{}", process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(&folder).expect("a temporary folder");
        for clip in ["h264_bframes.mkv", "h264_wide_pixels.mkv"] {
            let clips = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/video");
            fs::copy(clips.join(clip), folder.join(clip)).expect("the test clips are there");
        }
        Self(folder)
    }

    fn run(&self, text: &str) -> Result<Vec<(usize, usize)>, Problem> {
        let mut told = Vec::new();
        revontulet_workflow::run(&parsed(text), &self.0, |progress| {
            told.push((progress.done, progress.frame_count));
            ControlFlow::Continue(())
        })?;
        Ok(told)
    }

    /// What ffprobe says about the streams of a file, one a line.
    fn streams(&self, file: &str, entries: &str) -> String {
        let output = Command::new("ffprobe")
            .args(["-v", "error", "-count_packets", "-of", "csv=p=0"])
            .args(["-show_entries", &format!("stream={entries}")])
            .arg(self.0.join(file))
            .output()
            .expect("ffprobe runs");
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    fn files(&self) -> usize {
        fs::read_dir(&self.0).expect("it is there").count()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        // A folder left behind in the temporary folder does no harm.
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn parsed(text: &str) -> Workflow {
    text.parse().expect("the text is right")
}

#[test]
fn a_file_is_made_with_its_colours_and_shape() {
    let folder = Folder::new("colours");
    let told = folder.run(
        "open h264_wide_pixels.mkv\n\
         set_colour matrix=bt709 primaries=bt709 transfer=bt709\n\
         trim to=20\n\
         convert bits=10\n\
         save out.mkv codec=ffv1 audio=none",
    );
    let told = told.expect("it runs");
    assert_eq!(told.last(), Some(&(20, 20)), "all frames are told");
    let found = folder.streams(
        "out.mkv",
        "codec_name,sample_aspect_ratio,pix_fmt,color_space,color_transfer,color_primaries,\
         nb_read_packets",
    );
    let found: Vec<&str> = found.split(',').collect();
    for part in ["ffv1", "40:33", "yuv420p10le", "bt709", "20"] {
        assert!(found.contains(&part), "{part} is not in {found:?}");
    }
}

#[test]
fn the_sound_comes_along_while_it_fits() {
    let folder = Folder::new("sound");
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(folder.0.join("h264_bframes.mkv"))
        .args([
            "-f",
            "lavfi",
            "-i",
            "sine=duration=2",
            "-c:v",
            "copy",
            "-shortest",
        ])
        .arg(folder.0.join("sounding.mkv"))
        .status()
        .expect("ffmpeg runs");
    assert!(status.success(), "a clip with sound");
    folder
        .run("open sounding.mkv\nsave out.mkv speed=ultrafast")
        .expect("it runs");
    assert_eq!(
        folder.streams("out.mkv", "codec_type"),
        "video\naudio",
        "both"
    );
    for cut in ["trim from=3", "reverse", "set_frame_rate 50"] {
        let problem = folder
            .run(&format!("open sounding.mkv\n{cut}\nsave cut.mkv"))
            .expect_err("the sound does not fit");
        assert_eq!(problem.line, 3, "{problem}");
        assert!(problem.text.contains("sound"), "{problem}");
    }
    folder
        .run("open sounding.mkv\ntrim from=3\nsave cut.mkv audio=none speed=ultrafast")
        .expect("it runs without");
    assert_eq!(folder.streams("cut.mkv", "codec_type"), "video", "no sound");
}

#[test]
fn clips_have_names() {
    let folder = Folder::new("names");
    folder
        .run(
            "open h264_bframes.mkv\n\
             as film\n\
             resize 32 24\n\
             as small\n\
             save small.mkv speed=ultrafast\n\
             use film\n\
             overlay small column=8 row=8\n\
             save both.mkv speed=ultrafast",
        )
        .expect("it runs");
    assert_eq!(
        folder.streams("small.mkv", "width,height"),
        "32,24",
        "the small one"
    );
    let film = folder.streams("h264_bframes.mkv", "width,height");
    assert_eq!(folder.streams("both.mkv", "width,height"), film, "the film");
}

#[test]
fn nothing_is_left_or_replaced_by_mistake() {
    let folder = Folder::new("left");
    let before = folder.files();
    // WebM cannot hold H.264.
    let problem = folder
        .run("open h264_bframes.mkv\nsave out.webm")
        .expect_err("FFmpeg refuses");
    assert!(problem.text.contains("FFmpeg failed"), "{problem}");
    assert_eq!(folder.files(), before, "no half of a file");
    let original = fs::read(folder.0.join("h264_bframes.mkv")).expect("it is there");
    for text in [
        "open h264_bframes.mkv\nsave h264_bframes.mkv",
        "open h264_bframes.mkv\nsave h264_bframes.mkv overwrite=yes",
    ] {
        let problem = folder.run(text).expect_err("it is what is read");
        assert_eq!(problem.line, 2, "{problem}");
    }
    let after = fs::read(folder.0.join("h264_bframes.mkv")).expect("it is still there");
    assert!(original == after, "the original is as it was");
}

#[test]
fn mistakes_are_found_before_anything_is_saved() {
    let folder = Folder::new("mistakes");
    for (text, line, part) in [
        ("", 1, "nothing is saved"),
        ("open h264_bframes.mkv", 1, "nothing is saved"),
        ("crop left=2\nsave a.mkv", 1, "no clip yet"),
        (
            "open h264_bframes.mkv\nresise 2 2\nsave a.mkv",
            2,
            "`resize`",
        ),
        (
            "open h264_bframes.mkv\nsave a.mkv\nnl_means strenth=2",
            3,
            "`strength`",
        ),
        (
            "open h264_bframes.mkv\nsave a.mkv\nnl_means strength=x",
            3,
            "a number",
        ),
        (
            "open h264_bframes.mkv\nsave a.mkv\nnl_means frames=-1",
            3,
            "not negative",
        ),
        (
            "open h264_bframes.mkv\nsave a.mkv\nnl_means frames=1 frames=2",
            3,
            "twice",
        ),
        (
            "open h264_bframes.mkv\nsave a.mkv\nnl_means 2",
            3,
            "too much",
        ),
        (
            "open h264_bframes.mkv\nsave a.mkv\nresize 64",
            3,
            "`height` is missing",
        ),
        (
            "open h264_bframes.mkv\nsave a.mkv\nresize 64 48 kernel=spline",
            3,
            "`spline36`",
        ),
        (
            "open h264_bframes.mkv\nsave a.mkv\ncrop left=9999",
            3,
            "nothing would be left",
        ),
        (
            "open h264_bframes.mkv\nsave a.mkv\nas a-b",
            3,
            "cannot be a name",
        ),
        (
            "open h264_bframes.mkv\nas film\nsave a.mkv\nuse flim",
            4,
            "`film`",
        ),
        (
            "open h264_bframes.mkv\nsave a.mkv\nmerge a b",
            3,
            "no clip above",
        ),
        (
            "open h264_bframes.mkv\nsave a.mkv\nsave a.mkv",
            3,
            "the same file",
        ),
        ("open h264_bframes.mkv\nsave a", 2, "ending"),
        (
            "open h264_bframes.mkv\nsave a.mkv\nsave ./a.mkv",
            3,
            "the same file",
        ),
        ("open h264_bframes.mkv\nsave no/a.mkv", 2, "the folder"),
        ("open h264_bframes.mkv\nsave a.png", 2, "`.png`"),
        ("open h264_bframes.mkv\nsave a.mkv speed=sloow", 2, "`slow`"),
        (
            "open h264_bframes.mkv\nsave a.mkv codec=av1 quality=70",
            2,
            "63",
        ),
        ("open h264_bframes.mkv\nsave a.mkv quality = 18", 2, "space"),
        ("open h264_bframes.mkv\nsave a.mkv 18", 2, "`codec=18`"),
        ("open a=b.mkv\nsave a.mkv", 1, "quotes"),
        (
            "open h264_bframes.mkv\nsave a.mkv codec=ffv1 quality=3",
            2,
            "no `quality`",
        ),
        ("open missing.mkv\nsave a.mkv", 1, "missing.mkv"),
    ] {
        let problem = match text.parse::<Workflow>() {
            Ok(workflow) => revontulet_workflow::check(&workflow, &folder.0),
            Err(problem) => Err(problem),
        };
        let problem = problem.expect_err(text);
        assert_eq!(problem.line, line, "{text}: {problem}");
        assert!(problem.text.contains(part), "{text}: {problem}");
        let workflow: Workflow = match text.parse() {
            Ok(workflow) => workflow,
            Err(_) => continue,
        };
        let go_on = |_: Progress<'_>| ControlFlow::Continue(());
        revontulet_workflow::run(&workflow, &folder.0, go_on).expect_err(text);
        assert!(!folder.0.join("a.mkv").exists(), "{text}: it was saved");
    }
}

#[test]
fn other_files_stay_unless_told() {
    let folder = Folder::new("stay");
    let there = folder.0.join("there.mkv");
    fs::write(&there, "mine").expect("it can be written");
    let problem = folder
        .run("open h264_bframes.mkv\nsave there.mkv")
        .expect_err("it is there");
    assert!(problem.text.contains("overwrite=yes"), "{problem}");
    assert_eq!(fs::read(&there).expect("it is there"), b"mine", "untouched");
    folder
        .run("open h264_bframes.mkv\nsave there.mkv overwrite=yes speed=ultrafast")
        .expect("now it may");
    assert_eq!(
        folder.streams("there.mkv", "codec_type"),
        "video",
        "replaced"
    );

    // One that appears while this one is made.
    let late = folder.0.join("late.mkv");
    let text = "open h264_bframes.mkv\nsave late.mkv speed=ultrafast";
    let problem = revontulet_workflow::run(&parsed(text), &folder.0, |_| {
        fs::write(&late, "mine").expect("it can be written");
        ControlFlow::Continue(())
    });
    let problem = problem.expect_err("the name is taken by now");
    assert_eq!(fs::read(&late).expect("it is there"), b"mine", "untouched");
    let (_, kept) = problem
        .text
        .rsplit_once("video is ")
        .expect("it says where");
    assert!(
        fs::metadata(kept).expect("it is kept").len() > 100,
        "{problem}"
    );
}

#[test]
fn stopping_leaves_nothing() {
    let folder = Folder::new("stop");
    let before = folder.files();
    let text = "open h264_bframes.mkv\nsave out.mkv";
    for most in [3, usize::MAX] {
        let problem = revontulet_workflow::run(&parsed(text), &folder.0, |progress| {
            if progress.done >= most.min(progress.frame_count) {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        });
        let problem = problem.expect_err("it was stopped");
        assert!(problem.text.contains("stopped"), "{problem}");
        assert_eq!(folder.files(), before, "after {most} frames");
    }
}

#[test]
fn borders_are_black() {
    let folder = Folder::new("borders");
    let text = "open h264_bframes.mkv\nadd_borders top=16\nsave out.mkv codec=ffv1 audio=none";
    folder.run(text).expect("it runs");
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(folder.0.join("out.mkv"))
        .args([
            "-frames:v",
            "1",
            "-vf",
            "crop=16:16:0:0",
            "-pix_fmt",
            "yuv420p",
        ])
        .args(["-f", "rawvideo", "-"])
        .output()
        .expect("ffmpeg runs");
    let (luma, chroma) = output.stdout.split_at(256);
    assert!(luma.iter().all(|sample| *sample == 16), "black: {luma:?}");
    assert_eq!(chroma, [128; 128], "without a colour");
}

/// The picture starts a second after the sound, as in many recordings.
#[test]
fn sound_stays_in_step_with_a_late_picture() {
    let folder = Folder::new("late");
    for late in ["late.mkv", "late.mp4", "late.ts"] {
        let status = Command::new("ffmpeg")
            .args(["-v", "error", "-r", "24", "-i"])
            .arg(folder.0.join("h264_bframes.mkv"))
            .args([
                "-f",
                "lavfi",
                "-i",
                "sine=duration=2",
                "-map",
                "0:v",
                "-map",
                "1:a",
            ])
            .args(["-vf", "setpts=PTS+1/TB", "-fps_mode", "passthrough"])
            .args(["-c:v", "libx264", "-preset", "ultrafast", "-bf", "2"])
            .arg(folder.0.join(late))
            .status()
            .expect("ffmpeg runs");
        assert!(status.success(), "{late}");
        folder
            .run(&format!(
                "open {late}\nsave out.mkv speed=ultrafast overwrite=yes"
            ))
            .expect(late);
        let gap = |file: &str| {
            let starts = folder.streams(file, "start_time");
            let starts: Vec<f64> = starts.lines().filter_map(|one| one.parse().ok()).collect();
            // ffprobe lists those of a transport stream twice.
            assert!([2, 4].contains(&starts.len()), "{file}: {starts:?}");
            starts[0] - starts[1]
        };
        let (before, after) = (gap(late), gap("out.mkv"));
        assert!(
            (before - after).abs() < 0.03,
            "{late}: {before} and then {after}"
        );
        assert!(after > 0.9, "{late}: {after}");
    }
}

/// Encoders would change these without a word.
#[test]
fn what_an_encoder_cannot_keep_is_refused() {
    let folder = Folder::new("refused");
    for (steps, save, part) in [
        ("convert bits=12", "codec=x264", "convert bits=10"),
        ("convert bits=float", "codec=ffv1", "floats"),
        ("convert layout=yuv444", "codec=av1", "4:2:0"),
        ("set_field_order top_first", "codec=x265", "interlaced"),
        ("convert layout=rgb matrix=identity range=full", "", "RGB"),
    ] {
        let colours = "set_colour matrix=bt709 primaries=bt709 transfer=bt709 range=limited";
        let text = format!("open h264_bframes.mkv\n{colours}\n{steps}\nsave a.mkv {save}");
        let problem = revontulet_workflow::check(&parsed(&text), &folder.0).expect_err(&text);
        assert!(problem.text.contains(part), "{text}: {problem}");
    }
}
