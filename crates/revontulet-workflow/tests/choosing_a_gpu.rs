//! The environment variable `REVONTULET_GPU`. Most of it is skipped without a GPU.

use std::fs;
use std::path::Path;
use std::process::Command;
use std::process::Output;

/// Runs the program, with `gpu` as the choice.
fn revontulet(arguments: &[&str], gpu: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_revontulet"))
        .args(arguments)
        .env("REVONTULET_GPU", gpu)
        .output()
        .expect("the program runs")
}

#[test]
fn the_list_marks_the_chosen_one() {
    let gpus = revontulet::gpus().expect("the driver works");
    let listed = |gpu| {
        let output = revontulet(&["gpus"], gpu);
        assert!(output.status.success(), "it lists them: {output:?}");
        String::from_utf8(output.stdout).expect("text")
    };
    let Some(first) = gpus.first() else {
        assert!(listed("").contains("the CPU does all the work"), "none");
        return;
    };
    let loud = first.name.to_uppercase();
    for wanted in ["1", &loud] {
        let text = listed(wanted);
        let line = format!("1. {} (in use)", first.name);
        assert!(text.contains(&line), "{wanted}: {text}");
    }
    let text = listed("no such GPU");
    assert!(!text.contains("(in use)"), "none fits: {text}");
    assert!(text.contains("asks for one that is not there"), "{text}");
}

/// Vulkan can be installed without a driver for any GPU.
#[test]
fn a_computer_without_a_driver_has_an_empty_list() {
    let output = Command::new(env!("CARGO_BIN_EXE_revontulet"))
        .arg("gpus")
        .env("VK_DRIVER_FILES", "/there/is/no/such/file.json")
        .env("VK_ICD_FILENAMES", "/there/is/no/such/file.json")
        .output()
        .expect("the program runs");
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "that is no error: {output:?}");
    assert!(text.contains("the CPU does all the work"), "{text}");
}

/// The CPU could do the work, but that is not what the user asked for.
#[test]
fn a_wrong_choice_is_an_error() {
    if revontulet::gpus().expect("the driver works").is_empty() {
        return;
    }
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("choosing_a_gpu");
    fs::create_dir_all(&folder).expect("the folder can be made");
    let video = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/video/h264_cropped.mp4");
    let file = folder.join("small.workflow");
    let text = format!(
        "open \"{}\"\nresize 64 48\nsave small.mkv codec=ffv1 overwrite=yes\n",
        video.display()
    );
    fs::write(&file, text).expect("the file can be written");
    let file = file.to_str().expect("a plain path");
    let wrong = revontulet(&["run", file], "no such GPU");
    let message = String::from_utf8_lossy(&wrong.stderr);
    assert!(!wrong.status.success(), "it must not use the CPU");
    assert!(message.contains("asks for `no such GPU`"), "{message}");
    let right = revontulet(&["run", file], "1");
    let message = String::from_utf8_lossy(&right.stderr);
    assert!(right.status.success(), "the first GPU works: {message}");
}
