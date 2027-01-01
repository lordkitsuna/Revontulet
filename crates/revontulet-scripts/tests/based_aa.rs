//! `based_aa` against results of vs-jetpack, which are in `data`, and on the GPU.

use revontulet_api::ChromaLocation;
use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::ColourRange;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;
use revontulet_api::SampleFormat;
use revontulet_filters::Conversion;
use revontulet_filters::FiltersExt;
use revontulet_networks::NetworkWeights;
use revontulet_scripts::BasedAaSettings;
use revontulet_scripts::Doubler;
use revontulet_scripts::ScriptsExt;
use revontulet_testkit::Position;

const WIDTH: usize = 120;
const HEIGHT: usize = 88;

/// Soft lines at half the size.
fn small([x, y]: [usize; 2]) -> usize {
    if x < 30 {
        180 - 9_usize.saturating_sub(((x * 3 + y * 7) % 60).abs_diff(9)) * 16
    } else {
        70 + 14_usize.saturating_sub(((x * 5 + 300 - y * 2) % 70).abs_diff(14)) * 9
    }
}

/// These enlarged, so that they have steps, in a flat frame: the original mirrors pictures at
/// their edges.
fn picture(at: Position) -> f32 {
    let Position { x, y, .. } = at;
    if !(12..108).contains(&x) || !(12..76).contains(&y) {
        return 110.0;
    }
    let [left, right, top, bottom] = [x / 2, x.div_ceil(2), y / 2, y.div_ceil(2)];
    let sum = small([left, top]) + small([right, top]) + small([left, bottom]);
    ((sum + small([right, bottom])) / 4 + (x * 7 + y * 13) % 3) as f32
}

fn clip(sample: SampleFormat, layout: PlaneLayout, order: FieldOrder) -> Clip {
    let shape = FrameShape::new(sample, layout, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let step = sample
        .max_value()
        .map_or(1.0 / 255.0, |most| (f32::from(most) + 1.0) / 256.0);
    let mut properties = FrameProperties::default();
    properties.field_order = order;
    properties.colour.chroma_location = ChromaLocation::Left;
    revontulet_testkit::painted_clip(info, properties, move |at| picture(at) * step)
}

fn grey() -> Clip {
    clip(
        SampleFormat::F32,
        PlaneLayout::Grey,
        FieldOrder::Progressive,
    )
}

/// `most` is how far a sample may be off, in steps of 8-bit video. On average it is far less than
/// what the filter changes.
fn check(settings: &BasedAaSettings, expected: &[u8], most: f32) {
    let made = grey().based_aa(settings).expect("valid settings");
    let frame = revontulet_testkit::render_frame(&made, 0).expect("it renders");
    let rows = frame.rows::<f32>(0).expect("floats");
    let (expected, _) = expected.as_chunks::<4>();
    let (mut errors, mut changes) = (0.0, 0.0);
    for (y, row) in rows.enumerate() {
        for (x, found) in row.iter().enumerate() {
            let at = Position {
                frame: 0,
                plane: 0,
                x,
                y,
            };
            let expected = f32::from_le_bytes(expected[y * WIDTH + x]) * 255.0;
            let error = (found * 255.0 - expected).abs();
            assert!(error <= most, "{x}, {y}: {}, {expected}", found * 255.0);
            errors += error;
            changes += (expected - picture(at)).abs();
        }
    }
    assert!(changes > 800.0, "it hardly changes anything: {changes}");
    assert!(errors * 12.0 < changes, "{errors} of {changes}");
}

/// The original enlarged with the same network, order of steps and kernel.
#[test]
fn it_equals_the_original() {
    check(
        &BasedAaSettings::default(),
        include_bytes!("data/aa_default.f32"),
        0.3,
    );
}

#[test]
fn it_equals_the_original_in_its_own_size() {
    let mut settings = BasedAaSettings::default();
    settings.enlargement = 1.0;
    settings.edge_strength = None;
    settings.cleans_halos = false;
    check(&settings, include_bytes!("data/aa_plain.f32"), 0.01);
}

/// The original scales once where this scales twice, for sizes that are not whole multiples.
#[test]
fn it_equals_the_original_between_whole_sizes() {
    let mut settings = BasedAaSettings::default();
    settings.enlargement = 1.5;
    settings.edge_strength = Some(120.0);
    settings.scaling = 0.5;
    settings.cleans_halos = false;
    check(&settings, include_bytes!("data/aa_changed.f32"), 2.1);
}

#[test]
fn it_equals_the_original_with_everything_scaled() {
    let mut settings = BasedAaSettings::default();
    settings.edge_strength = None;
    settings.scaling = 1.0;
    check(&settings, include_bytes!("data/aa_whole.f32"), 1.0);
}

/// Rows of the first plane, or of another one.
fn rows(clip: &Clip, plane: usize) -> Vec<Vec<u8>> {
    let frame = revontulet_testkit::render_frame(clip, 0).expect("it renders");
    let rows = frame.rows::<u8>(plane).expect("8 bits");
    rows.map(<[u8]>::to_vec).collect()
}

#[test]
fn only_the_brightness_changes() {
    let order = FieldOrder::Progressive;
    let source = clip(SampleFormat::U8, PlaneLayout::Yuv420, order);
    let settings = BasedAaSettings::default();
    let made = source.clone().based_aa(&settings).expect("valid settings");
    let grey = clip(SampleFormat::U8, PlaneLayout::Grey, order);
    let grey = grey.based_aa(&settings).expect("valid settings");
    assert_eq!(rows(&made, 0), rows(&grey, 0), "the brightness differs");
    assert_ne!(rows(&made, 0), rows(&source, 0), "nothing changed");
    let mut everywhere = settings;
    everywhere.edge_strength = None;
    let all = source
        .clone()
        .based_aa(&everywhere)
        .expect("valid settings");
    for plane in [1, 2] {
        assert_eq!(rows(&made, plane), rows(&source, plane), "plane {plane}");
        assert_eq!(rows(&all, plane), rows(&source, plane), "plane {plane}");
    }
}

/// Edges count from exactly the strength that is set.
#[test]
fn weaker_edges_stay() {
    // With less contrast, as strengths end at 255.
    let info = grey().info().clone();
    let shape = FrameShape::new(SampleFormat::U8, info.layout, info.width, info.height);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let paint = |at: Position| 80.0 + picture(at) / 4.0;
    let source = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
    let before = rows(&source, 0);
    // By the operator of Prewitt.
    let mut strongest = 0.0_f32;
    for y in 1..HEIGHT - 1 {
        for x in 1..WIDTH - 1 {
            let at = |right: usize, down: usize| f32::from(before[y + down - 1][x + right - 1]);
            let across: f32 = (0..3).map(|down| at(2, down) - at(0, down)).sum();
            let down: f32 = (0..3).map(|right| at(right, 2) - at(right, 0)).sum();
            strongest = strongest.max(across.hypot(down));
        }
    }
    let strongest = strongest.round();
    let made = |strength| {
        let mut settings = BasedAaSettings::default();
        settings.edge_strength = Some(strength);
        settings.cleans_halos = false;
        rows(
            &source.clone().based_aa(&settings).expect("valid settings"),
            0,
        )
    };
    assert_ne!(made(strongest), before, "{strongest} counts");
    assert_eq!(made(strongest + 0.5), before, "nothing is that strong");
}

#[test]
fn it_is_the_same_on_the_gpu() {
    // At the same time, as each waits for its shaders.
    std::thread::scope(|scope| {
        for (sample, layout, enlargement) in [
            (SampleFormat::U8, PlaneLayout::Yuv420, 2.0),
            (SampleFormat::U10, PlaneLayout::Yuv444, 1.0),
            (SampleFormat::F32, PlaneLayout::Grey, 1.5),
        ] {
            scope.spawn(move || {
                let mut settings = BasedAaSettings::default();
                settings.enlargement = enlargement;
                let made = clip(sample, layout, FieldOrder::Progressive).based_aa(&settings);
                let is_float = sample == SampleFormat::F32;
                let tolerance = if is_float { 0.004 } else { 1.0 };
                revontulet_testkit::check_gpu(&made.expect("valid settings"), tolerance);
            });
        }
    });
}

/// The result depends on the network, and is all there.
#[test]
fn a_network_can_enlarge() -> Result<()> {
    let weights = NetworkWeights::open("../../plugins/networks/tests/data/artcnn_small.onnx")?;
    let clip = clip(
        SampleFormat::U8,
        PlaneLayout::Yuv420,
        FieldOrder::Progressive,
    );
    let mut floats = Conversion::default();
    floats.sample = Some(SampleFormat::F32);
    floats.colour.range = ColourRange::Full;
    let clip = clip.set_colour(floats.colour).convert(&floats)?;
    let samples = |clip: &Clip, plane: usize| -> Result<Vec<f32>> {
        let frame = revontulet_testkit::render_frame(clip, 0)?;
        Ok(frame.rows::<f32>(plane)?.flatten().copied().collect())
    };
    let mut plain = BasedAaSettings::default();
    let mut settings = BasedAaSettings::default();
    settings.doubler = Doubler::ArtCnn(weights);
    for enlargement in [1.5, 2.0, 3.0] {
        plain.enlargement = enlargement;
        settings.enlargement = enlargement;
        let plain = clip.clone().based_aa(&plain)?;
        let made = clip.clone().based_aa(&settings)?;
        assert_eq!(made.info(), clip.info(), "{enlargement}");
        assert_ne!(samples(&made, 0)?, samples(&plain, 0)?, "{enlargement}");
        assert_eq!(samples(&made, 1)?, samples(&clip, 1)?, "{enlargement}");
        revontulet_testkit::check_gpu(&made, 0.004);
    }
    Ok(())
}

#[test]
fn what_cannot_work_is_refused() {
    let changes: [fn(&mut BasedAaSettings); 6] = [
        |settings| settings.enlargement = 0.9,
        |settings| settings.enlargement = f32::NAN,
        |settings| settings.scaling = 1.1,
        |settings| settings.edge_strength = Some(256.0),
        |settings| settings.directions.most_reach = 0,
        |settings| settings.directions.fallback = Some(grey()),
    ];
    for (number, change) in changes.into_iter().enumerate() {
        let mut settings = BasedAaSettings::default();
        change(&mut settings);
        assert!(grey().based_aa(&settings).is_err(), "number {number}");
    }
    let mut plain = BasedAaSettings::default();
    let rgb = clip(SampleFormat::U8, PlaneLayout::Rgb, FieldOrder::Unspecified);
    assert!(rgb.based_aa(&plain).is_err(), "it is RGB");
    let odd = grey().crop(..WIDTH - 1, ..).expect("it fits");
    assert!(odd.clone().based_aa(&plain).is_ok(), "enlarged it is even");
    plain.enlargement = 1.0;
    let error = odd.based_aa(&plain).expect_err("the width is odd");
    assert!(error.to_string().contains("based_aa"), "{error}");
}

#[test]
fn interlaced_frames_are_refused_with_all_settings() {
    for enlargement in [1.0, 2.0] {
        let source = clip(SampleFormat::U8, PlaneLayout::Grey, FieldOrder::TopFirst);
        let mut settings = BasedAaSettings::default();
        settings.enlargement = enlargement;
        settings.edge_strength = None;
        settings.cleans_halos = false;
        let made = source.based_aa(&settings).expect("valid settings");
        let error = revontulet_testkit::render_frame(&made, 0).expect_err("it is interlaced");
        assert!(error.to_string().contains("interlaced"), "{error}");
    }
}
