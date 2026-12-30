//! SSIMULACRA2 against the original program.

mod common;

use common::Change;
use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::ColourPrimaries;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;
use revontulet_api::TransferFunction;
use revontulet_quality::QualityExt;

/// The expected scores are those of the program in libjxl, for the same pictures as PNG files.
/// It takes a faster cube root, so they are not quite the same.
#[test]
fn scores_are_those_of_the_original() {
    for (size, change, expected) in [
        ([150, 111], Change::Same, 100.0),
        ([150, 111], Change::Noise, 85.721_18),
        ([150, 111], Change::Blocks, -56.576_494),
        ([150, 111], Change::Colour, 76.0571),
        ([333, 240], Change::Noise, 70.690_73),
        ([333, 240], Change::Blocks, -68.325_41),
        ([333, 240], Change::Colour, 75.166_21),
        // Too small for all six sizes.
        ([8, 9], Change::Same, 100.0),
        ([8, 9], Change::Noise, 86.335_83),
        ([8, 9], Change::Blocks, 82.813_35),
        ([17, 8], Change::Noise, 86.549),
        ([17, 8], Change::Colour, 96.925_96),
    ] {
        let clip = common::picture(change, size, common::stated());
        let original = common::picture(Change::Same, size, common::stated());
        let measured = clip.ssimulacra2(original).expect("valid");
        let found = common::score(&measured, 0.01);
        // Nothing at all differs.
        let tolerance = if expected == 100.0 { 0.0 } else { 0.02 };
        assert!(
            (found - expected).abs() <= tolerance,
            "{size:?}, {change:?}: {found}, and not {expected}"
        );
    }
}

#[test]
fn a_score_has_the_time_of_its_frame() {
    let [properties, expected] = common::times();
    let clip = common::picture(Change::Noise, [16, 16], properties);
    let measured = clip.ssimulacra2(common::picture(Change::Same, [16, 16], common::stated()));
    let measured = measured.expect("valid");
    let frame = revontulet_testkit::render_frame(&measured, 0).expect("it renders");
    assert_eq!(*frame.properties(), expected, "the score is no colour");
    revontulet_testkit::check_gpu(&measured, 0.01);
}

#[test]
fn unusable_samples_have_no_score() {
    common::check_unusable(|clip, original| clip.ssimulacra2(original));
}

#[test]
fn negative_light_is_the_same_on_the_gpu() {
    let [clip, original] = common::negative_light();
    let found = common::score(&clip.ssimulacra2(original).expect("valid"), 0.01);
    assert!((-100.0..95.0).contains(&found), "{found}");
}

#[test]
fn clips_that_cannot_be_compared_are_refused() {
    let plain = |size| common::picture(Change::Same, size, common::stated());
    let failure = |clip: Clip, original: Clip| {
        let error = clip.ssimulacra2(original).expect_err("not possible");
        error.to_string()
    };
    let error = failure(plain([16, 16]), plain([16, 17]));
    assert!(
        error.contains("original") && error.contains("17"),
        "{error}"
    );
    let error = failure(plain([16, 7]), plain([16, 7]));
    assert!(error.contains("16 by 7"), "{error}");
    let clip_of = |sample, layout| {
        let info = ClipInfo::try_new(FrameShape::new(sample, layout, 16, 16), 1);
        revontulet_testkit::generated_clip(info.expect("a valid clip"))
    };
    for (sample, layout) in [
        (SampleFormat::F32, PlaneLayout::Yuv444),
        (SampleFormat::U16, PlaneLayout::Rgb),
    ] {
        let error = failure(clip_of(sample, layout), clip_of(sample, layout));
        assert!(error.contains("convert it first"), "{error}");
    }
}

#[test]
fn frames_have_to_state_linear_light() {
    type State = fn(&mut FrameProperties);
    let changes: [(State, &str); 3] = [
        (
            |stated| stated.colour.transfer = TransferFunction::Srgb,
            "Srgb",
        ),
        (
            |stated| stated.colour.primaries = ColourPrimaries::Unspecified,
            "Unspecified",
        ),
        (
            |stated| stated.field_order = FieldOrder::TopFirst,
            "interlaced",
        ),
    ];
    for (change, reason) in changes {
        let mut other = common::stated();
        change(&mut other);
        for (clip, original, argument) in [
            (other.clone(), common::stated(), "clip"),
            (common::stated(), other, "original"),
        ] {
            let clip = common::picture(Change::Same, [16, 16], clip);
            let original = common::picture(Change::Same, [16, 16], original);
            let measured = clip.ssimulacra2(original).expect("only seen later");
            let error = revontulet_testkit::render_frame(&measured, 0).expect_err("refused");
            let error = error.to_string();
            assert!(
                error.contains(reason) && error.contains(argument),
                "{error}"
            );
            revontulet_testkit::check_gpu_refuses(&measured, 0, reason);
        }
    }
}
