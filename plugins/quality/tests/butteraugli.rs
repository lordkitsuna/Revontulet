//! Butteraugli against the original program.

mod common;

use common::Change;
use revontulet_api::Clip;
use revontulet_api::FrameProperties;
use revontulet_api::TransferFunction;
use revontulet_quality::ButteraugliResult;
use revontulet_quality::ButteraugliSettings;
use revontulet_quality::QualityExt;

fn settings(result: ButteraugliResult) -> ButteraugliSettings {
    let mut settings = ButteraugliSettings::default();
    settings.result = result;
    settings
}

fn compared(change: Change, size: [usize; 2], settings: ButteraugliSettings) -> Clip {
    let original = common::picture(Change::Same, size, common::stated());
    let clip = common::picture(change, size, common::stated());
    clip.butteraugli(original, &settings).expect("valid")
}

/// The expected numbers are those of `butteraugli_main` in libjxl 0.13, for the same pictures
/// as PNG files: the largest difference, and the 3-norm.
#[test]
fn scores_are_those_of_the_original() {
    for (size, change, worst, mean) in [
        ([150, 111], Change::Same, 0.0, 0.0),
        ([150, 111], Change::Noise, 3.456_314, 1.921_448),
        ([150, 111], Change::Blocks, 45.508_823, 21.254_27),
        ([150, 111], Change::Colour, 8.006_33, 5.989_843),
        ([333, 240], Change::Blocks, 54.538_273, 22.363_928),
        // Too small for a second size, and just large enough.
        ([8, 9], Change::Noise, 2.793_145, 2.122_855),
        ([8, 9], Change::Colour, 2.781_906, 2.649_59),
        ([14, 40], Change::Blocks, 23.070_683, 14.812_466),
        ([17, 15], Change::Noise, 3.442_229, 2.368_194),
        ([17, 15], Change::Blocks, 20.882_034, 15.123_406),
    ] {
        for (result, expected) in [
            (ButteraugliResult::Worst, worst),
            (ButteraugliResult::Mean, mean),
        ] {
            let clip = compared(change, size, settings(result));
            let found = common::score(&clip, 0.002);
            // Nothing at all differs if 0 is expected.
            assert!(
                (found - expected).abs() <= expected * 1e-5,
                "{size:?}, {change:?}, {result:?}: {found}, and not {expected}"
            );
        }
    }
}

/// The expected numbers are those of the same program.
#[test]
fn brighter_screens_show_more() {
    for (brightness, expected) in [(30.0, 1.560414), (250.0, 2.405995), (4000.0, 3.489148)] {
        let mut settings = settings(ButteraugliResult::Mean);
        settings.white_brightness = brightness;
        let found = common::score(&compared(Change::Noise, [150, 111], settings), 0.002);
        assert!(
            (found - expected).abs() <= expected * 1e-5,
            "{brightness}: {found}, and not {expected}"
        );
    }
}

#[test]
fn a_map_shows_where_the_differences_are() {
    let size = [96, 61];
    let info = common::info(size);
    let clip = revontulet_testkit::painted_clip(info.clone(), common::stated(), |at| {
        if at.x >= 70 && at.y < 12 { 0.7 } else { 0.5 }
    });
    let original = revontulet_testkit::painted_clip(info, common::stated(), |_| 0.5);
    let map = clip
        .butteraugli(original, &settings(ButteraugliResult::Map))
        .expect("valid");
    assert_eq!([map.info().width, map.info().height], size);
    revontulet_testkit::check_gpu(&map, 0.02);
    let frame = revontulet_testkit::render_frame(&map, 0).expect("it renders");
    let rows: Vec<&[f32]> = frame.rows::<f32>(0).expect("floats").collect();
    // From a separate version of the formulas in Python, which agrees with the original program.
    for (x, y, expected) in [(84, 4, 38.861_77), (30, 4, 0.066_358), (84, 50, 0.121_485)] {
        let found = rows[y][x];
        assert!(
            (found - expected).abs() <= expected * 1e-3,
            "{x}, {y}: {found}, and not {expected}"
        );
    }
}

fn flat(sample: f32, properties: FrameProperties) -> Clip {
    revontulet_testkit::painted_clip(common::info([64, 64]), properties, move |_| sample)
}

/// Their twelfth powers are below the limits of floats.
#[test]
fn tiny_differences_have_a_mean() {
    let [clip, original] = [0.50001, 0.5].map(|sample| flat(sample, common::stated()));
    let means = [ButteraugliResult::Mean, ButteraugliResult::Worst].map(|result| {
        let compared = clip
            .clone()
            .butteraugli(original.clone(), &settings(result));
        // Floats hold such a difference of the pictures to a tenth.
        common::score(&compared.expect("valid"), 1e-3)
    });
    // It is nearly the same everywhere.
    assert!(
        means[0] > 0.002 && means[0] <= means[1] * 1.001,
        "{means:?}"
    );
    assert!(means[0] > means[1] * 0.9, "{means:?}");
}

#[test]
fn unusable_samples_have_no_result() {
    for result in [
        ButteraugliResult::Mean,
        ButteraugliResult::Worst,
        ButteraugliResult::Map,
    ] {
        common::check_unusable(|clip, original| clip.butteraugli(original, &settings(result)));
    }
}

#[test]
fn negative_light_is_the_same_on_the_gpu() {
    let [clip, original] = common::negative_light();
    for result in [ButteraugliResult::Mean, ButteraugliResult::Map] {
        let compared = clip
            .clone()
            .butteraugli(original.clone(), &settings(result));
        let found = common::score(&compared.expect("valid"), 0.002);
        assert!(found > 0.1, "{found}");
    }
}

#[test]
fn a_result_has_the_time_of_its_frame() {
    let [properties, expected] = common::times();
    for result in [ButteraugliResult::Mean, ButteraugliResult::Map] {
        let clip = flat(0.4, properties.clone());
        let compared = clip.butteraugli(flat(0.5, common::stated()), &settings(result));
        let compared = compared.expect("valid");
        let frame = revontulet_testkit::render_frame(&compared, 0).expect("it renders");
        assert_eq!(*frame.properties(), expected, "{result:?}");
        revontulet_testkit::check_gpu(&compared, 0.01);
    }
}

/// Differences this large have twelfth powers near the limits of floats.
#[test]
fn black_against_white_is_in_range() {
    let mut settings = settings(ButteraugliResult::Mean);
    settings.white_brightness = 10_000.0;
    let clip = flat(0.0, common::stated()).butteraugli(flat(1.0, common::stated()), &settings);
    let clip = clip.expect("valid");
    let found = common::score(&clip, 0.5);
    assert!((1100.0..1250.0).contains(&found), "{found}");
}

#[test]
fn what_cannot_be_compared_is_refused() {
    let clip = |properties: FrameProperties| common::picture(Change::Same, [16, 16], properties);
    for brightness in [0.0, 10_001.0, f32::NAN] {
        let mut settings = ButteraugliSettings::default();
        settings.white_brightness = brightness;
        let error = clip(common::stated()).butteraugli(clip(common::stated()), &settings);
        let error = error.expect_err("out of range").to_string();
        assert!(error.contains("white_brightness"), "{error}");
    }
    let mut other = common::stated();
    other.colour.transfer = TransferFunction::Srgb;
    let compared = clip(common::stated()).butteraugli(clip(other), &ButteraugliSettings::default());
    let compared = compared.expect("only seen later");
    let error = revontulet_testkit::render_frame(&compared, 0).expect_err("refused");
    let error = error.to_string();
    assert!(
        error.contains("butteraugli") && error.contains("original"),
        "{error}"
    );
    revontulet_testkit::check_gpu_refuses(&compared, 0, "linear light");
}
