//! Workflow files from their text to the files they make. These need FFmpeg.

use std::fs;
use std::ops::ControlFlow;
use std::path::Path;
use std::path::PathBuf;
use std::process;
use std::process::Command;

use revontulet_workflow::Files;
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
        revontulet_workflow::run(&parsed(text), &self.0, &Files::all(), |progress| {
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

/// The samples are the same in both, and only what they stand for differs.
#[test]
fn the_full_range_stays_as_it_is() {
    let folder = Folder::new("range");
    for steps in ["", "convert bits=10\n"] {
        let limited = frame_sums(&folder, &format!("{steps}set_colour range=limited"));
        let full = frame_sums(&folder, &format!("{steps}set_colour range=full"));
        assert_eq!(full, limited, "{steps}: no sample changes");
        let range = folder.streams("made.mkv", "color_range");
        assert_eq!(range, "pc", "{steps}: the file says so");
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

/// A picture of one colour, of 16 by 16 pixels.
fn picture(folder: &Folder, colour: &str, file: &str) {
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-f", "lavfi", "-i"])
        .arg(format!("color={colour}:s=16x16,format=rgb24"))
        .args(["-frames:v", "1"])
        .arg(folder.0.join(file))
        .status()
        .expect("ffmpeg runs");
    assert!(status.success(), "a picture");
}

#[test]
fn a_file_without_sound_needs_no_words_about_it() {
    let folder = Folder::new("silent");
    for cut in ["trim from=3", "reverse", "set_frame_rate 50"] {
        folder
            .run(&format!(
                "open h264_bframes.mkv\n{cut}\nsave cut.mkv speed=ultrafast overwrite=yes"
            ))
            .unwrap_or_else(|problem| panic!("{cut}: {problem}"));
    }
}

/// The mean of Y, U and V in 12 by 12 pixels of the last frame.
fn last_means(folder: &Folder, file: &str, column: usize, row: usize) -> Vec<f64> {
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(folder.0.join(file))
        .arg("-vf")
        .arg(format!("crop=12:12:{column}:{row},format=yuv444p"))
        .args(["-f", "rawvideo", "-"])
        .output()
        .expect("ffmpeg runs");
    let planes = output.stdout.rchunks(144).take(3);
    let mut means: Vec<f64> = planes
        .map(|plane| plane.iter().copied().map(f64::from).sum::<f64>() / 144.0)
        .collect();
    means.reverse();
    means
}

#[test]
fn a_picture_lies_on_every_frame() {
    let folder = Folder::new("overlay");
    picture(&folder, "red", "logo.png");
    picture(&folder, "gray", "shape.png");
    let laid = |more: &str| {
        let text = format!(
            "open logo.png\nas logo\nopen shape.png\nas shape\nopen h264_bframes.mkv\n\
             set_colour matrix=bt709 range=limited chroma_location=left\nconvert bits=10\n\
             save plain.mkv codec=ffv1 overwrite=yes\noverlay logo column=8 row=8{more}\n\
             save laid.mkv codec=ffv1 overwrite=yes"
        );
        folder
            .run(&text)
            .unwrap_or_else(|problem| panic!("{problem}"));
        last_means(&folder, "laid.mkv", 10, 10)
    };
    let is_near = |found: &[f64], wanted: [f64; 3]| {
        found.len() == 3 && found.iter().zip(wanted).all(|(a, b)| (a - b).abs() < 1.5)
    };
    // Red in BT.709, in limited range.
    let red = [63.0, 102.0, 240.0];
    let found = laid("");
    assert!(is_near(&found, red), "red, but {found:?}");
    let below = last_means(&folder, "plain.mkv", 10, 10);
    let half = [0, 1, 2].map(|plane| {
        let share = 128.0 / 255.0;
        red[plane] * share + below[plane] * (1.0 - share)
    });
    let found = laid(" mask=shape");
    assert!(is_near(&found, half), "half of {half:?}, but {found:?}");
    let beside = last_means(&folder, "laid.mkv", 30, 30);
    let plain = last_means(&folder, "plain.mkv", 30, 30);
    assert_eq!(beside, plain, "beside the picture nothing changes");
}

#[test]
fn a_picture_does_not_glare_on_hdr() {
    let folder = Folder::new("overlay-hdr");
    picture(&folder, "white", "logo.png");
    let problem = folder
        .run(
            "open logo.png\nas logo\nopen h264_bframes.mkv\nset_colour transfer=pq\n\
             overlay logo\nsave out.mkv",
        )
        .expect_err("white of SDR is the brightest white in HDR");
    assert_eq!(problem.line, 5, "{problem}");
    assert!(problem.text.contains("HDR"), "{problem}");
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
            Ok(workflow) => revontulet_workflow::check(&workflow, &folder.0, &Files::all()),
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
        revontulet_workflow::run(&workflow, &folder.0, &Files::all(), go_on).expect_err(text);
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
    let problem = revontulet_workflow::run(&parsed(text), &folder.0, &Files::all(), |_| {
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
        let problem =
            revontulet_workflow::run(&parsed(text), &folder.0, &Files::all(), |progress| {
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
        let problem =
            revontulet_workflow::check(&parsed(&text), &folder.0, &Files::all()).expect_err(&text);
        assert!(problem.text.contains(part), "{text}: {problem}");
    }
}

/// Who uses a page elsewhere is not to see the whole machine.
#[test]
fn files_outside_of_the_folders_are_refused() {
    let (inside, outside) = (Folder::new("inside"), Folder::new("outside"));
    let files = Files::within(std::slice::from_ref(&inside.0)).expect("it is there");
    let elsewhere = outside.0.join("h264_bframes.mkv");
    let elsewhere = elsewhere.display();
    let hidden = outside.0.join("h264_wide_pixels.mkv");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&hidden, inside.0.join("link.mkv")).expect("a link");
    let mut wrong = vec![
        (format!("open {elsewhere}\nsave a.mkv"), 1),
        (format!("open {elsewhere}.no\nsave a.mkv"), 1),
        ("open h264_bframes.mkv\nsave ../a.mkv".to_owned(), 2),
        (
            format!("open h264_bframes.mkv\nsave a.mkv audio={elsewhere}"),
            2,
        ),
    ];
    if cfg!(unix) {
        wrong.push(("open link.mkv\nsave a.mkv".to_owned(), 1));
    }
    for (text, line) in wrong {
        let problem = revontulet_workflow::check(&parsed(&text), &inside.0, &files);
        let problem = problem.expect_err(&text);
        assert_eq!(problem.line, line, "{text}: {problem}");
        assert!(
            problem.text.contains("no folder that may be used"),
            "{text}: {problem}"
        );
    }
    let fine = parsed("open h264_bframes.mkv\nsave a.mkv");
    revontulet_workflow::check(&fine, &inside.0, &files).expect("that is inside");
}

/// FFmpeg would follow what such a file says to anywhere.
#[test]
fn lists_of_other_files_are_refused() {
    let (inside, outside) = (Folder::new("lists"), Folder::new("listed"));
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(outside.0.join("h264_bframes.mkv"))
        .args(["-c", "copy"])
        .arg(outside.0.join("secret.mp4"))
        .status()
        .expect("ffmpeg runs");
    assert!(status.success(), "a file that DASH takes");
    let secret = outside.0.join("secret.mp4");
    let manifest = format!(
        "<?xml version=\"1.0\"?><MPD xmlns=\"urn:mpeg:dash:schema:mpd:2011\" type=\"static\" \
         mediaPresentationDuration=\"PT1S\" \
         profiles=\"urn:mpeg:dash:profile:isoff-on-demand:2011\"><Period><AdaptationSet mimeType=\"video/mp4\">\
         <Representation id=\"1\" bandwidth=\"1\"><BaseURL>{}</BaseURL></Representation>\
         </AdaptationSet></Period></MPD>",
        secret.display()
    );
    fs::write(inside.0.join("a.xml"), manifest).expect("it can be written");
    let list = format!("ffconcat version 1.0\nfile '{}'\n", secret.display());
    fs::write(inside.0.join("b.txt"), list).expect("it can be written");
    // Without limits FFmpeg does follow it, or this test would show nothing.
    fs::copy(
        inside.0.join("h264_bframes.mkv"),
        inside.0.join("c.workflow"),
    )
    .expect("a copy");
    let text = "open a.xml\nsave a.mkv audio=none";
    let preview = revontulet_workflow::preview(&parsed(text), &inside.0, &Files::all(), 1, 0);
    preview.expect("it leads to the other folder");
    let files = Files::within(std::slice::from_ref(&inside.0)).expect("it is there");
    for (text, line) in [
        (text, 1),
        ("open b.txt\nsave a.mkv audio=none", 1),
        ("open h264_bframes.mkv\nsave a.mkv audio=a.xml", 2),
        // Now it is a video, but the page could make it anything.
        ("open c.workflow\nsave a.mkv audio=none", 1),
    ] {
        let problem = revontulet_workflow::check(&parsed(text), &inside.0, &files);
        let problem = problem.expect_err(text);
        assert_eq!(problem.line, line, "{problem}");
        assert!(problem.text.contains("cannot be used here"), "{problem}");
    }
}

#[test]
fn interlaced_clips_get_advice() {
    let folder = Folder::new("advice");
    let text = "open h264_bframes.mkv\nset_field_order top_first\nnl_means\nsave a.mkv";
    let problem = revontulet_workflow::check(&parsed(text), &folder.0, &Files::all());
    let problem = problem.expect_err("rows of two moments");
    assert!(problem.text.contains("`match_fields`"), "{problem}");
}

#[test]
fn steps_can_be_looked_at() {
    let folder = Folder::new("preview");
    let workflow = parsed("open h264_bframes.mkv\nresize 64 48\ncrop left=9999\nsave a.mkv");
    let files = Files::all();
    let shown = revontulet_workflow::preview(&workflow, &folder.0, &files, 2, usize::MAX);
    let shown = shown.expect("what is below does not count");
    assert!(shown.jpeg.starts_with(&[0xFF, 0xD8]), "a JPEG picture");
    assert_eq!((shown.width, shown.height), (64, 48), "after that step");
    assert_eq!(shown.frame + 1, shown.frame_count, "the last frame");
    let problem = revontulet_workflow::preview(&workflow, &folder.0, &files, 3, 0);
    assert_eq!(problem.expect_err("that step is wrong").line, 3, "where");
}

/// The size and the number of frames that the steps make of 6 frames of a clip.
fn made(folder: &Folder, steps: &str) -> String {
    let text = format!(
        "open h264_bframes.mkv\ntrim to=6\n{steps}\n\
         save made.mkv codec=ffv1 audio=none overwrite=yes"
    );
    if let Err(problem) = folder.run(&text) {
        panic!("{steps}: {problem}");
    }
    folder.streams("made.mkv", "width,height,nb_read_packets")
}

/// The sums of what they make. The file itself has a number of its own each time.
fn sums(folder: &Folder, steps: &str) -> String {
    made(folder, steps);
    let sums = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(folder.0.join("made.mkv"))
        .args(["-f", "framemd5", "-"])
        .output()
        .expect("ffmpeg runs");
    assert!(sums.status.success() && !sums.stdout.is_empty(), "{steps}");
    String::from_utf8_lossy(&sums.stdout).into_owned()
}

/// The sum of each frame that the steps make of 6 frames of a clip.
fn frame_sums(folder: &Folder, steps: &str) -> Vec<String> {
    let sums = sums(folder, steps);
    let frames = sums.lines().filter(|line| !line.starts_with('#'));
    frames
        .filter_map(|line| line.rsplit(',').next())
        .map(|sum| sum.trim().to_owned())
        .collect()
}

/// Every one of these makes another picture, so no setting is lost on the way.
fn all_differ(folder: &Folder, all: &[&str]) {
    let mut seen: Vec<(String, &str)> = vec![(sums(folder, ""), "the clip")];
    for steps in all {
        let sums = sums(folder, steps);
        if let Some((_, other)) = seen.iter().find(|(known, _)| *known == sums) {
            panic!("the same: {steps} and {other}");
        }
        seen.push((sums, steps));
    }
}

#[test]
fn steps_that_follow_motion_find_it_themselves() {
    let folder = Folder::new("motion");
    let same = made(&folder, "");
    for steps in [
        "degrain frames=2 block_size=16 overlap=8",
        "as film\nblur gaussian:1 gaussian:1\nas calm\nuse film\ndegrain search_in=calm",
        "compensate offset=-2",
        "rebuild_frames numbers=2,3",
        "motion_blur shutter=0.5",
        "motion_mask kind=difference:300",
        "steady_camera frames=3 moves=shift",
    ] {
        assert_eq!(made(&folder, steps), same, "{steps}");
    }
    let calm = |search: &str| {
        format!("as film\nblur mean:8 mean:8\nas calm\nuse film\ndegrain frames=1 {search}")
    };
    all_differ(
        &folder,
        &[
            &calm(""),
            &calm("search_in=calm"),
            "degrain frames=2",
            "degrain frames=1 smoothness=0",
            "compensate offset=-1",
            "compensate offset=2",
            "rebuild_frames numbers=2,3",
            "rebuild_frames numbers=0,1",
            "motion_blur shutter=0.5",
            "motion_blur shutter=1",
            "motion_mask kind=difference:300",
            "motion_mask kind=length:3",
            "steady_camera frames=3 moves=shift",
            "steady_camera frames=3",
        ],
    );
    let text = "open h264_bframes.mkv\ncompensate offset=-7\nsave o.mkv";
    let problem = folder.run(text).expect_err("too far");
    assert!(
        problem.text.contains("compensate: invalid offset"),
        "{problem}"
    );
    let size = same.strip_suffix(",6").expect("6 frames");
    assert_eq!(
        made(&folder, "interpolate"),
        format!("{size},12"),
        "twice as many"
    );
}

/// Each of them has to do something, and another thing than the others.
#[test]
fn words_reach_the_filters() {
    let folder = Folder::new("reach");
    all_differ(
        &folder,
        &[
            "dfttest",
            "dfttest rule=wiener:0.5",
            "dfttest rule=threshold sigma=100",
            "dfttest rule=multiply sigma=0.5",
            "dfttest rule=multiply_range:10:500:1 sigma=0.5",
            "dfttest rule=enhance:10:500 sigma=2",
            "dfttest sigma=0:2,0.5:8,1:12",
            "compress_blocks",
            "compress_blocks codec=mpeg2:8:10",
            "compress_blocks codec=jpeg:30",
            "fix_edge_lines rows=0:10,-1:-5",
            "fix_edge_lines columns=0:10,-1:-5",
            "based_aa",
            "based_aa doubler=eedi2",
            "based_aa doubler=sangnom",
        ],
    );
    all_differ(
        &folder,
        &[
            "enlarge",
            "enlarge doubler=eedi2",
            "enlarge doubler=sangnom",
        ],
    );
    all_differ(
        &folder,
        &[
            // Large and smooth, as it only changes what is nearly even. With `detail`, 8 bits need more than 1.
            "resize 768 512\nblur mean:20 mean:20",
            "resize 768 512\nblur mean:20 mean:20\ndeband threshold=2 detail=yes",
            "resize 768 512\nblur mean:20 mean:20\ndeband threshold=2 detail_slopes=3:90",
            "plane 0\ndescale 72 48",
            "plane 0\ndescale 72 48 area=0.5:0:71:48",
        ],
    );
    let light = |setting: &str| {
        format!(
            "set_colour matrix=bt2020_non_constant primaries=bt2020 transfer=pq range=limited\n\
             convert layout=rgb bits=float\nhdr_to_sdr {setting}\n\
             convert layout=yuv420 bits=8 matrix=bt709 range=limited chroma_location=left"
        )
    };
    let settings = [
        "",
        "curve=bt2390:1",
        "curve=bt2446a",
        "curve=st2094_10",
        "curve=reinhard:0.5",
        "curve=mobius:0.3",
        "curve=gamma:0.3",
        "curve=hable",
        "curve=linear:1",
        "curve=clip",
        "brightness=fixed:1000",
    ];
    let steps = settings.map(light);
    all_differ(&folder, &steps.each_ref().map(String::as_str));
}

#[test]
fn words_can_have_numbers() {
    let folder = Folder::new("words");
    let same = made(&folder, "");
    let size: Vec<usize> = same
        .split(',')
        .map(|number| number.parse().expect("a number"))
        .collect();
    let high = format!("{},{},6", size[0], 2 * size[1]);
    assert_eq!(made(&folder, "nnedi3 twice_height"), high, "nnedi3");
    assert_eq!(made(&folder, "eedi3 keep_top"), same, "eedi3");
    assert_eq!(made(&folder, "blur mean:2 none"), same, "blur");
    all_differ(
        &folder,
        &[
            "blur mean:2 none",
            "blur none mean:2",
            "blur gaussian:2 none",
            "nnedi3 keep_top",
            "nnedi3 keep_bottom",
            "eedi3 keep_top",
        ],
    );
    let text = "open h264_bframes.mkv\nblur gaussian none\nsave o.mkv";
    let problem = folder.run(text).expect_err("no number");
    assert_eq!(problem.line, 2, "{problem}");
    assert!(problem.text.contains("gaussian:1.5"), "{problem}");
}

/// One that is named, or has settings, is on.
#[test]
fn settings_can_have_settings() {
    let folder = Folder::new("nested");
    let picture = |steps: &str| sums(&folder, steps);
    let without = picture("deband threshold=20");
    let with = picture("deband threshold=20 detail=yes");
    assert!(with != without, "it changes the picture");
    let set = "deband threshold=20 detail_most_difference=1";
    assert!(picture(set) == with, "setting a part turns it on");
    let off = "deband threshold=20 detail=no detail_most_difference=1";
    assert!(picture(off) == without, "no is no");
}

#[test]
fn networks_read_their_weights_from_the_folder() {
    let folder = Folder::new("networks");
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/networks/tests/data");
    fs::copy(data.join("ffdnet_color.pth"), folder.0.join("w.pth"))
        .expect("the test data is there");
    let before = "set_colour matrix=bt709 primaries=bt709 transfer=bt709 range=limited\n\
                  convert layout=rgb bits=float";
    let after = "convert layout=yuv420 bits=8 matrix=bt709 range=limited chroma_location=left";
    let same = made(&folder, "");
    let steps = format!("{before}\nffdnet w.pth strength=3\n{after}");
    assert_eq!(made(&folder, &steps), same, "it runs");
    let plain = format!("{before}\n{after}");
    let strong = format!("{before}\nffdnet w.pth strength=30\n{after}");
    all_differ(&folder, &[&plain, &steps, &strong]);
    let many = format!(
        "open h264_bframes.mkv\n{before}\n{}",
        "ffdnet w.pth\n".repeat(9)
    );
    let problem = folder.run(&many).expect_err("too many");
    assert!(problem.text.contains("more than 8"), "{problem}");

    let inside = folder.0.join("inside");
    fs::create_dir(&inside).expect("a folder");
    fs::copy(folder.0.join("h264_bframes.mkv"), inside.join("a.mkv")).expect("a copy");
    let files = Files::within(std::slice::from_ref(&inside)).expect("it is there");
    // Under a name that videos have, or it would be refused for that.
    let weights = folder.0.join("w.mkv");
    fs::copy(data.join("ffdnet_color.pth"), &weights).expect("the test data is there");
    let text = format!("open a.mkv\n{before}\nffdnet ../w.pth\nsave b.mkv");
    let refused = revontulet_workflow::check(&parsed(&text), &inside, &files);
    let problem = refused.expect_err("it lies outside");
    assert!(
        problem.text.contains("no folder that may be used"),
        "{problem}"
    );

    let text =
        format!("open h264_bframes.mkv\n{before}\nffdnet w.mkv\n{after}\nsave w.mkv overwrite=yes");
    let problem = folder.run(&text).expect_err("it would destroy the weights");
    assert!(
        problem.text.contains("which this workflow reads"),
        "{problem}"
    );
    assert!(weights.exists(), "they are still there");
}

#[test]
fn formulas_read_clips_by_their_names() {
    let folder = Folder::new("formulas");
    folder
        .run(
            "open h264_bframes.mkv\n\
             trim to=5\n\
             as film\n\
             formula \"film / 2\" planes=first\n\
             as half\n\
             formula \"clip + half - film + if(frame < 0, 9, 0)\" planes=first\n\
             save out.mkv codec=ffv1 audio=none",
        )
        .expect("it runs");
    assert_eq!(folder.streams("out.mkv", "nb_read_packets"), "5", "frames");
    for (line, expected) in [
        ("formula \"clip + grey\"", "`planes=first`"),
        ("formula \"clip + small\"", "Use `resize`"),
        ("formula \"clip + short\"", "3 frames"),
        ("formula \"clip + shrot\"", "Did you mean `short`?"),
        ("formula clip + grey", "`+` is too much"),
        ("formula \"clip +\"", "`clip +`"),
    ] {
        let text = format!(
            "open h264_bframes.mkv\nas film\nplane 0\nas grey\nuse film\nresize 32 32\nas small\n\
             use film\ntrim to=3\nas short\nuse film\n{line}\nsave no.mkv codec=ffv1 audio=none"
        );
        let problem = folder.run(&text).expect_err("it cannot be calculated");
        assert_eq!(problem.line, 12, "{line}: {problem}");
        assert!(problem.text.contains(expected), "{line}: {problem}");
    }
    let picture = "open h264_bframes.mkv\ntrim to=1\nas still\nopen h264_bframes.mkv\n\
                   formula \"(clip + still) / 2\"\nsave held.mkv codec=ffv1 audio=none";
    folder.run(picture).expect("one frame stays for all");
}

#[test]
fn listed_frames_are_replaced_removed_and_frozen() {
    let folder = Folder::new("frames");
    let film = frame_sums(&folder, "");
    let blurred = "blur across=mean:2 down=mean:2";
    let soft = frame_sums(&folder, blurred);
    assert!(
        film.iter().zip(&soft).all(|(film, soft)| film != soft),
        "the blur shows in every frame"
    );
    let other = format!("as film\n{blurred}\nas soft\nuse film\n");
    let replaced = frame_sums(&folder, &format!("{other}replace_frames soft 4,0..2,1..3"));
    let from = |picks: &[(&[String], usize)]| -> Vec<String> {
        let sums = picks.iter().map(|&(clip, number)| clip[number].clone());
        sums.collect()
    };
    let (film, soft) = (film.as_slice(), soft.as_slice());
    assert_eq!(
        replaced,
        from(&[
            (soft, 0),
            (soft, 1),
            (soft, 2),
            (film, 3),
            (soft, 4),
            (film, 5)
        ]),
        "frames 0 to 2 and 4 are the other clip's"
    );
    assert_eq!(
        frame_sums(&folder, "remove_frames 4,0,2"),
        from(&[(film, 1), (film, 3), (film, 5)]),
        "the others are left"
    );
    assert_eq!(
        frame_sums(&folder, "freeze_frames 2..4 show=1"),
        from(&[
            (film, 0),
            (film, 1),
            (film, 1),
            (film, 1),
            (film, 4),
            (film, 5)
        ]),
        "frame 1 shows three times"
    );
}

#[test]
fn listed_frames_have_to_be_there() {
    let folder = Folder::new("not-there");
    for (steps, told) in [
        ("remove_frames 6", "no frame 6"),
        ("remove_frames 0..6", "no frame would be left"),
        ("freeze_frames 0 show=6", "no frame 6"),
        (
            "as film\ntrim to=3\nas short\nuse film\nreplace_frames short 3",
            "no frame 3: the clip has 3",
        ),
    ] {
        let text = format!("open h264_bframes.mkv\ntrim to=6\n{steps}\nsave a.mkv");
        let problem = folder.run(&text).expect_err("the frame is not there");
        let said = problem.to_string();
        assert!(said.contains(told), "{steps}: {said}");
    }
}

/// Floats have no range, and 4:4:4 has no place for its colours to be.
#[test]
fn formats_for_further_steps_lead_back() {
    let folder = Folder::new("back");
    let stated = "range=limited chroma_location=left";
    for between in ["bits=float", "bits=float layout=yuv444", "layout=yuv444"] {
        let steps =
            format!("set_colour {stated}\nconvert {between}\nconvert bits=10 layout=yuv420");
        assert_eq!(
            frame_sums(&folder, &steps),
            frame_sums(&folder, &format!("{steps} {stated}")),
            "{between}: what is left out is what is usual"
        );
    }
    let streams = folder.streams("made.mkv", "pix_fmt,color_range");
    assert_eq!(streams, "yuv420p10le,tv", "the file states the range");
}
