//! Steps of plugins in workflow files. These need FFmpeg.

use std::fs;
use std::ops::ControlFlow;
use std::path::Path;
use std::path::PathBuf;
use std::process;
use std::process::Command;
use std::sync::Once;

use revontulet::Clip;
use revontulet::FiltersExt;
use revontulet::Plugin;
use revontulet::PluginStep;
use revontulet::Result;
use revontulet::StepSetting;
use revontulet::StepValues;
use revontulet_workflow::Files;
use revontulet_workflow::Graph;
use revontulet_workflow::Input;
use revontulet_workflow::Problem;
use revontulet_workflow::Workflow;

const SIDES: &[(&str, &str)] = &[("left", "The left side."), ("top_edge", "The top.")];

/// Cuts off so many samples, which shows in the clip's size.
fn cut(clip: Clip, values: &StepValues) -> Result<Clip> {
    let count: usize = values.whole_number("count")?;
    let times = if values.yes_no("twice")? { 2 } else { 1 };
    let (left, top) = match values.text("side")? {
        "left" => (count * times, 0),
        _ => (0, count * times),
    };
    let share = values.number("share")?;
    assert!((0.0..=1.0).contains(&share), "the limits let {share} pass");
    if values.has("notes") {
        let notes = values.file("notes")?;
        fs::read(notes).expect("it is a true place that can be read");
    }
    let clip = clip.crop(left.., top..)?;
    if values.has("after") {
        return clip.splice([values.clip("after")?.clone()]);
    }
    Ok(clip)
}

/// Adds the plugin to this program, whichever test comes first.
fn with_plugin() {
    static ADDED: Once = Once::new();
    ADDED.call_once(|| {
        let cut = PluginStep::new("cut", "Cuts off a side.", cut)
            .setting(StepSetting::whole_number("count", "How many.", 2..=64))
            .setting(StepSetting::choice("side", "Where.", SIDES).default_to("left"))
            .setting(StepSetting::number("share", "For its limits.", 0.0..=1.0).default_to(0.5))
            .setting(StepSetting::yes_no("twice", "Twice as many.").default_to(false))
            .setting(StepSetting::clip("after", "What follows.").optional())
            .setting(StepSetting::file("notes", "A file.").optional());
        let turn = PluginStep::new("turn", "From the end to the start.", |clip, _| {
            clip.reverse()
        });
        let plugin = Plugin::new("test").step(cut).step(turn.moves_frames());
        revontulet_workflow::add_plugins(&[plugin]).expect("it is right");
    });
}

/// A folder of its own for each test, which goes with it.
struct Folder(PathBuf);

impl Folder {
    fn new(test: &str) -> Self {
        with_plugin();
        let name = format!("revontulet-plugins-{test}-{}", process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(&folder).expect("a temporary folder");
        let clip = "h264_bframes.mkv";
        let clips = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/video");
        fs::copy(clips.join(clip), folder.join(clip)).expect("the test clip is there");
        Self(folder)
    }

    /// Checks these lines between one that opens a clip and one that saves it.
    fn check(&self, lines: &str) -> std::result::Result<(), Problem> {
        let files = Files::within(std::slice::from_ref(&self.0)).expect("it is there");
        revontulet_workflow::check(&whole(lines), &self.0, &files)
    }

    fn mistake(&self, lines: &str) -> String {
        self.check(lines).expect_err("it is wrong").to_string()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        // A folder left behind in the temporary folder does no harm.
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn whole(lines: &str) -> Workflow {
    let text = format!("open h264_bframes.mkv\n{lines}\nsave out.mkv codec=ffv1\n");
    text.parse().expect("the text is right")
}

#[test]
fn a_step_of_a_plugin_makes_frames() {
    let folder = Folder::new("frames");
    let run = |lines: &str, name: &str| {
        let text = format!("open h264_bframes.mkv\n{lines}\nsave {name} codec=ffv1\n");
        let workflow: Workflow = text.parse().expect("the text is right");
        revontulet_workflow::run(&workflow, &folder.0, &Files::all(), |_| {
            ControlFlow::Continue(())
        })
        .expect("it runs");
        revontulet::source::open(folder.0.join(name)).expect("it was saved")
    };
    let all = run("", "all.mkv");
    let (width, height) = (all.info().shape().width, all.info().shape().height);
    let left = run("test.cut 8", "left.mkv");
    assert_eq!(left.info().shape().width, width - 8, "the usual side");
    let top = run("test.cut 8 side=Top-Edge twice=yes", "top.mkv");
    assert_eq!(top.info().shape().width, width, "the other side");
    assert_eq!(top.info().shape().height, height - 16, "twice as many");
    let longer = run(
        "as first\ntest.cut 8\nas second\ntest.cut 2 after=none",
        "a.mkv",
    );
    assert_eq!(longer.info().shape().width, width - 10, "no clip follows");
    let twice = run(
        "test.cut 8\nas cut\nuse cut\nuse none\nopen h264_bframes.mkv\ntest.cut 8 after=cut",
        "b.mkv",
    );
    assert_eq!(
        twice.info().frame_count,
        all.info().frame_count * 2,
        "a clip follows"
    );
}

#[test]
fn mistakes_are_explained() {
    let folder = Folder::new("mistakes");
    for (line, parts) in [
        ("test.cut", vec!["`count` is missing"]),
        ("test.cut 65", vec!["count", "it is 65", "from 2 to 64"]),
        ("test.cut 2.5", vec!["`2.5`", "whole number"]),
        ("test.cut 8 share=nan", vec!["share", "from 0 to 1"]),
        ("test.cut 8 side=right", vec!["right", "left, top_edge"]),
        ("test.cut 8 cuont=3", vec!["no setting `cuont`", "count"]),
        ("test.cut 8 after=gone", vec!["no clip above", "`gone`"]),
        ("test.cutt 8", vec!["no step `test.cutt`", "`test.cut`"]),
        ("other.cut 8", vec!["without a plugin `other`"]),
    ] {
        let mistake = folder.mistake(line);
        assert!(mistake.starts_with("line 2"), "{line}: {mistake}");
        for part in parts {
            assert!(mistake.contains(part), "{line}: no {part} in {mistake}");
        }
    }
}

#[test]
fn plugins_get_only_files_that_may_be_used() {
    let folder = Folder::new("files");
    fs::write(folder.0.join("notes.txt"), "a note").expect("it can be written");
    folder
        .check("test.cut 8 notes=notes.txt")
        .expect("it is in the folder");
    let mistake = folder.mistake("test.cut 8 notes=/etc/hostname");
    assert!(mistake.contains("no folder that may be used"), "{mistake}");
}

/// What a plugin reads is not to be overwritten either.
#[test]
fn a_file_that_a_plugin_reads_is_kept() {
    let folder = Folder::new("kept");
    fs::write(folder.0.join("out.mkv"), "a note").expect("it can be written");
    let text = "open h264_bframes.mkv\ntest.cut 8 notes=out.mkv\n\
                save out.mkv codec=ffv1 overwrite=yes";
    let workflow: Workflow = text.parse().expect("the text is right");
    let mistake = revontulet_workflow::check(&workflow, &folder.0, &Files::all());
    let mistake = mistake.expect_err("it would be lost").to_string();
    assert!(mistake.contains("which this workflow reads"), "{mistake}");
}

#[test]
fn moved_frames_do_not_fit_the_sound() {
    let folder = Folder::new("sound");
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(folder.0.join("h264_bframes.mkv"))
        .args(["-f", "lavfi", "-i", "sine=duration=2", "-shortest"])
        .args(["-c:v", "copy", "-c:a", "flac"])
        .arg(folder.0.join("sounding.mkv"))
        .status()
        .expect("ffmpeg runs");
    assert!(status.success(), "a clip with sound");
    let text = "open sounding.mkv\ntest.turn\nsave out.mkv codec=ffv1";
    let workflow: Workflow = text.parse().expect("the text is right");
    let mistake = revontulet_workflow::check(&workflow, &folder.0, &Files::all());
    let mistake = mistake.expect_err("the sound is not turned").to_string();
    assert!(mistake.contains("a step of a plugin moved"), "{mistake}");
}

#[test]
fn interfaces_see_the_steps() {
    with_plugin();
    let mut steps = revontulet_workflow::steps();
    let step = steps.find(|step| step.name == "test.cut");
    let step = step.expect("it is in the list");
    assert_eq!(step.group, "plugin test", "its group");
    let takes: Vec<String> = step.settings().iter().map(|one| one.takes()).collect();
    assert_eq!(takes[0], "a whole number from 2 to 64", "its limits");
    let defaults: Vec<Option<String>> = step
        .settings()
        .into_iter()
        .map(|setting| setting.default)
        .collect();
    let defaults: Vec<Option<&str>> = defaults.iter().map(Option::as_deref).collect();
    let expected = [
        None,
        Some("left"),
        Some("0.5"),
        Some("no"),
        Some("none"),
        Some("none"),
    ];
    assert_eq!(defaults, expected, "what is left out");
    let is_choice =
        matches!(step.settings()[1].input, Input::Choice(choices) if choices.len() == 2);
    assert!(is_choice, "the sides can be chosen");

    let workflow = whole("as first\ntest.cut 8 after=first");
    let graph = Graph::from_workflow(&workflow).expect("it can be drawn");
    let node = graph.nodes.values().find(|node| node.step == "test.cut");
    assert_eq!(node.expect("it is there").clips["after"], [1], "a wire");
    let again = graph.to_workflow().expect("it can be written");
    assert!(
        again.to_string().contains("test.cut 8 after=first"),
        "{again}"
    );
}

#[test]
fn plugins_are_added_once() {
    with_plugin();
    let again = revontulet_workflow::add_plugins(&[Plugin::new("late")]);
    assert!(again.is_err(), "lists that were shown would be wrong");
    let twins = [Plugin::new("twin"), Plugin::new("twin")];
    let mistake = revontulet_workflow::add_plugins(&twins).expect_err("one name");
    assert!(mistake.contains("two plugins"), "{mistake}");
}
