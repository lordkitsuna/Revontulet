//! `fine_dehalo2` against that of vs-jetpack, changed in two places as `docs/filters.md` says. Its
//! results are in `data`, in steps of 8-bit video.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;
use revontulet_scripts::FineDehalo2Settings;
use revontulet_scripts::ScriptsExt;

type Change = fn(&mut FineDehalo2Settings);

const WIDTH: usize = 96;
const HEIGHT: usize = 72;

/// How far from an edge of the picture samples are compared: the original mirrors it there.
const MARGIN: usize = 10;

/// Two pictures with an upright line, and a level one from column 45 on. All have a dark second
/// ring. The lines of the second picture are so strong that the mask reaches white.
const SOURCE: &[u8] = include_bytes!("data/fine2_src.u8");

fn clip(sample: SampleFormat, layout: PlaneLayout, scale: f32) -> Clip {
    clip_with(sample, layout, scale, FrameProperties::default())
}

fn clip_with(
    sample: SampleFormat,
    layout: PlaneLayout,
    scale: f32,
    properties: FrameProperties,
) -> Clip {
    let shape = FrameShape::new(sample, layout, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, 2).expect("a valid clip");
    revontulet_testkit::painted_clip(info, properties, move |at| {
        f32::from(SOURCE[(at.frame * HEIGHT + at.y) * WIDTH + at.x]) * scale
    })
}

fn grey() -> Clip {
    clip(SampleFormat::F32, PlaneLayout::Grey, 1.0 / 255.0)
}

/// In steps of 8-bit video.
fn samples(clip: &Clip, n: usize) -> Vec<f32> {
    let frame = revontulet_testkit::render_frame(clip, n).expect("it renders");
    let rows = frame.rows::<f32>(0).expect("floats");
    rows.flatten().map(|sample| 255.0 * sample).collect()
}

fn changed() -> FineDehalo2Settings {
    let mut settings = FineDehalo2Settings::default();
    settings.radius = 1;
    (settings.bright, settings.dark) = (0.5, 0.8);
    settings
}

#[test]
fn it_matches_the_original() {
    let results: [(_, &[u8]); 2] = [
        (
            FineDehalo2Settings::default(),
            include_bytes!("data/fine2_default.f32"),
        ),
        (changed(), include_bytes!("data/fine2_changed.f32")),
    ];
    for (settings, expected) in results {
        let made = grey().fine_dehalo2(&settings).expect("valid");
        let both = [samples(&made, 0), samples(&made, 1)].concat();
        let (numbers, _) = expected.as_chunks::<4>();
        for (n, (found, expected)) in both.iter().zip(numbers).enumerate() {
            let (x, y) = (n % WIDTH, n / WIDTH % HEIGHT);
            let is_inside = (MARGIN..WIDTH - MARGIN).contains(&x);
            if is_inside && (MARGIN..HEIGHT - MARGIN).contains(&y) {
                let expected = f32::from_le_bytes(*expected);
                // The original worked in 16 bits.
                let is_close = (found - expected).abs() < 0.03;
                assert!(is_close, "{settings:?}, {n}: {found}, {expected}");
            }
        }
        revontulet_testkit::check_gpu(&made, 0.0001);
    }
}

/// Beside the upright line, the ring is at 3 to 5 samples from column 30, on 150.
#[test]
fn the_second_ring_gets_weaker_and_the_line_stays() {
    let made = grey().fine_dehalo2(&FineDehalo2Settings::default());
    let made = samples(&made.expect("valid"), 0);
    let before = samples(&grey(), 0);
    let ring = |picture: &[f32]| {
        let rows = 12..20;
        let columns = [25, 26, 27, 33, 34, 35];
        let all = rows.flat_map(|y| columns.map(|x| (picture[y * WIDTH + x] - 150.0).abs()));
        all.sum::<f32>() / 48.0
    };
    assert!(
        ring(&made) < 0.8 * ring(&before),
        "{}, {}",
        ring(&made),
        ring(&before)
    );
    for y in 12..20 {
        let (made, before) = (made[y * WIDTH + 30], before[y * WIDTH + 30]);
        assert!((made - before).abs() < 1.0, "{y}: {made}, {before}");
    }
}

#[test]
fn only_the_brightness_changes() {
    for layout in [PlaneLayout::Yuv420, PlaneLayout::Yuv444] {
        let source = clip(SampleFormat::U8, layout, 1.0);
        let made = source
            .clone()
            .fine_dehalo2(&FineDehalo2Settings::default())
            .expect("valid");
        assert_eq!(made.info(), source.info(), "{layout:?}");
        let [made_frame, source] = [&made, &source]
            .map(|clip| revontulet_testkit::render_frame(clip, 0).expect("it renders"));
        for plane in 0..3 {
            let rows = made_frame.rows::<u8>(plane).expect("8 bits");
            let is_same = rows.eq(source.rows::<u8>(plane).expect("8 bits"));
            assert_eq!(is_same, plane > 0, "{layout:?}, {plane}");
        }
        revontulet_testkit::check_gpu(&made, 1.0);
    }
}

/// Between bars that are close together, masks add up. Whole numbers cannot go past white, and
/// floats must not.
#[test]
fn the_mask_ends_at_white() {
    let bars = [(8, 11), (15, 18), (23, 26), (32, 35), (42, 45), (53, 56)];
    let made =
        [(SampleFormat::F32, 1.0 / 255.0), (SampleFormat::U16, 257.0)].map(|(sample, scale)| {
            let shape = FrameShape::new(sample, PlaneLayout::Grey, WIDTH, HEIGHT);
            let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
            let clip =
                revontulet_testkit::painted_clip(info, FrameProperties::default(), move |at| {
                    let is_bar = bars
                        .iter()
                        .any(|(start, end)| (*start..*end).contains(&at.x));
                    if is_bar { 60.0 * scale } else { 200.0 * scale }
                });
            let made = clip
                .fine_dehalo2(&FineDehalo2Settings::default())
                .expect("valid");
            revontulet_testkit::render_frame(&made, 0).expect("it renders")
        });
    let floats = made[0].rows::<f32>(0).expect("floats").flatten();
    let whole = made[1].rows::<u16>(0).expect("16 bits").flatten();
    for (n, (float, whole)) in floats.zip(whole).enumerate() {
        let (float, whole) = (255.0 * float, f32::from(*whole) / 257.0);
        assert!((float - whole).abs() < 0.03, "{n}: {float}, {whole}");
    }
}

#[test]
fn interlaced_frames_are_refused() {
    let mut properties = FrameProperties::default();
    properties.field_order = FieldOrder::TopFirst;
    let clip = clip_with(SampleFormat::U8, PlaneLayout::Grey, 1.0, properties);
    let made = clip.fine_dehalo2(&changed()).expect("valid settings");
    let error = revontulet_testkit::render_frame(&made, 0).expect_err("two moments");
    assert!(error.to_string().contains("interlaced"), "{error}");
}

#[test]
fn what_cannot_be_done_is_refused() {
    let changes: [(Change, &str); 6] = [
        (|settings| settings.radius = 0, "invalid radius"),
        (|settings| settings.radius = 9, "invalid radius"),
        (|settings| settings.bright = -0.1, "invalid bright"),
        (|settings| settings.bright = 1.1, "invalid bright"),
        (|settings| settings.dark = f32::NAN, "invalid dark"),
        (|settings| settings.dark = 1.1, "invalid dark"),
    ];
    for (change, part) in changes {
        let mut settings = FineDehalo2Settings::default();
        change(&mut settings);
        let error = grey().fine_dehalo2(&settings).expect_err("out of range");
        assert!(error.to_string().contains(part), "{error}");
    }
    let rgb = clip(SampleFormat::U8, PlaneLayout::Rgb, 1.0);
    let error = rgb.fine_dehalo2(&changed()).expect_err("no brightness");
    assert!(error.to_string().contains("fine_dehalo2"), "{error}");
}
