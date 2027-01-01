//! What the program says about steps.

use std::process::Command;

fn help(step: &str) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_revontulet"))
        .args(["help", step])
        .output()
        .expect("the program runs");
    let text = String::from_utf8_lossy(&output.stdout);
    // Lines break wherever they are full.
    text.split_whitespace().collect::<Vec<&str>>().join(" ")
}

#[test]
fn help_says_which_numbers_a_setting_takes() {
    for (step, limits) in [
        ("bilateral", "Takes a number from 0.1 to 6."),
        ("edge_mask", "Takes a number above 0 and up to 1000."),
        ("enlarge", "Takes a whole number: 2, 4 or 8."),
        (
            "remove_grain",
            "Takes a whole number from 0 to 24, or several",
        ),
        (
            "crop",
            "Takes a whole number: 0 or more, and even for 4:2:0 video.",
        ),
        (
            "fine_dehalo",
            "Takes two numbers with .. between from 0 to 1000.",
        ),
        (
            "trim",
            "Takes a whole number from 0 to the number of the last frame.",
        ),
        ("set_frame_rate", "Limits: above 0"),
        ("hdr_to_sdr", "`measured:0` to `measured:120`"),
    ] {
        let text = help(step);
        assert!(text.contains(limits), "{step} lacks `{limits}`: {text}");
    }
}
