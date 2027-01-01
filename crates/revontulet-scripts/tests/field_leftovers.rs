//! `remove_field_leftovers`, against vs-jetpack's results in `data`. There, a fault was
//! repaired first: `BWDIF` forgot the clip with the guesses of `nnedi3`.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;
use revontulet_filters::FiltersExt;
use revontulet_scripts::FieldLeftoversSettings;
use revontulet_scripts::ScriptsExt;
use revontulet_testkit::Position;

const WIDTH: usize = 96;
const HEIGHT: usize = 64;
const FRAMES: usize = 5;

/// So many rows and columns at the edges are not compared with the original.
const EDGE: usize = 8;

/// A moving picture in which every second row is off by a number for each block.
const DAMAGED: &[u8] = include_bytes!("data/stinx_src.u8");

fn damaged(sample: SampleFormat, layout: PlaneLayout) -> Clip {
    let scale = if sample == SampleFormat::F32 {
        1.0 / 255.0
    } else {
        1.0
    };
    let shape = FrameShape::new(sample, layout, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, FRAMES).expect("a valid clip");
    revontulet_testkit::painted_clip(info, FrameProperties::default(), move |at| {
        f32::from(DAMAGED[(at.frame * HEIGHT + at.y) * WIDTH + at.x]) * scale
    })
}

/// The frame in the middle alone, as each takes long on a CPU.
fn middle(clip: &Clip) -> Clip {
    clip.clone().trim(2..3).expect("there are five")
}

fn floats(clip: &Clip, n: usize) -> Vec<f32> {
    let frame = revontulet_testkit::render_frame(clip, n).expect("it renders");
    let rows = frame.rows::<f32>(0).expect("floats");
    rows.flatten().map(|sample| sample * 255.0).collect()
}

#[test]
fn it_matches_the_original() {
    let mut bottom_first = FieldLeftoversSettings::default();
    bottom_first.order = FieldOrder::BottomFirst;
    let mut plain = FieldLeftoversSettings::default();
    plain.compares_frames = false;
    plain.most_change_factor = None;
    let mut small = FieldLeftoversSettings::default();
    small.radius = 1;
    small.most_change_factor = Some(1.0);
    let cases: [(FieldLeftoversSettings, &[u8]); 4] = [
        (
            FieldLeftoversSettings::default(),
            include_bytes!("data/stinx_default.f32"),
        ),
        (bottom_first, include_bytes!("data/stinx_bff.f32")),
        (plain, include_bytes!("data/stinx_plain.f32")),
        (small, include_bytes!("data/stinx_small.f32")),
    ];
    for (settings, expected) in cases {
        let (expected, _) = expected.as_chunks::<4>();
        let made = damaged(SampleFormat::F32, PlaneLayout::Grey);
        let made = made
            .remove_field_leftovers(&settings)
            .expect("valid settings");
        let found = floats(&made, 2);
        let mut most = 0.0_f32;
        // At the edges of the picture the original mirrors, and here the last sample repeats.
        for y in EDGE..HEIGHT - EDGE {
            for x in EDGE..WIDTH - EDGE {
                let at = y * WIDTH + x;
                let expected = f32::from_le_bytes(expected[at]) * 255.0;
                most = most.max((found[at] - expected).abs());
            }
        }
        assert!(most < 0.001, "{settings:?}: {most}");
        revontulet_testkit::check_gpu(&middle(&made), 0.0001);
    }
}

/// The frame before or after is missing there, so nothing is known to move.
#[test]
fn the_first_and_last_frame_stay_with_a_limit() {
    let clip = damaged(SampleFormat::F32, PlaneLayout::Grey);
    let mut settings = FieldLeftoversSettings::default();
    for (limit, stay) in [(Some(2.0), true), (None, false)] {
        settings.most_change_factor = limit;
        let made = clip.clone().remove_field_leftovers(&settings);
        let made = made.expect("valid settings");
        for n in [0, FRAMES - 1] {
            let pairs = floats(&made, n).into_iter().zip(floats(&clip, n));
            let most = pairs.fold(0.0_f32, |most, (one, other)| most.max((one - other).abs()));
            assert_eq!(most < 0.001, stay, "{limit:?}, frame {n}: {most}");
        }
    }
}

/// Only one field moves, so the other one has to stay, also next to the edges.
#[test]
fn a_field_that_stands_still_stays() {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, 24, 24);
    let info = ClipInfo::try_new(shape, 3).expect("a valid clip");
    for moving in [0, 1] {
        let picture = move |frame: usize, y: usize, x: usize| {
            let moment = if y % 2 == moving { frame } else { 0 };
            ((moment * 7919 + y * 104_729 + x * 1301) % 251) as f32 / 255.0
        };
        let paint = move |at: Position| picture(at.frame, at.y, at.x);
        let clip =
            revontulet_testkit::painted_clip(info.clone(), FrameProperties::default(), paint);
        let made = clip.remove_field_leftovers(&FieldLeftoversSettings::default());
        let made = floats(&made.expect("valid settings"), 1);
        let mut changed = 0;
        for (at, found) in made.into_iter().enumerate() {
            let (y, x) = (at / 24, at % 24);
            let off = (found - picture(1, y, x) * 255.0).abs();
            if y % 2 == moving {
                changed += usize::from(off > 1.0);
            } else {
                assert!(off < 0.001, "row {y}, column {x}: {off}");
            }
        }
        assert!(changed > 20, "the other field changes: {changed}");
    }
}

#[test]
fn whole_numbers_and_all_planes_work() {
    let made = |sample, layout| {
        let made = damaged(sample, layout);
        let made = made.remove_field_leftovers(&FieldLeftoversSettings::default());
        made.expect("valid settings")
    };
    let expected = floats(&made(SampleFormat::F32, PlaneLayout::Grey), 2);
    let found = made(SampleFormat::U8, PlaneLayout::Yuv444);
    revontulet_testkit::check_gpu(&middle(&found), 1.0);
    let frame = revontulet_testkit::render_frame(&found, 2).expect("it renders");
    for plane in 0..3 {
        let rows = frame.rows::<u8>(plane).expect("8 bits");
        let pairs = rows.flatten().zip(&expected);
        let off = pairs.filter(|&(&found, expected)| (f32::from(found) - expected).abs() > 0.52);
        // `bwdif` decides by exact limits, and floats of U and V are rounded otherwise.
        let most = if plane == 0 { 0 } else { 2 };
        let off = off.count();
        assert!(off <= most, "plane {plane}: {off} samples");
    }
    let made = made(SampleFormat::U10, PlaneLayout::Yuv420);
    revontulet_testkit::check_gpu(&middle(&made), 1.0);
}

#[test]
fn what_cannot_be_done_is_refused() {
    let clip = damaged(SampleFormat::U8, PlaneLayout::Grey);
    for (name, change) in [
        (
            "order",
            (|to| to.order = FieldOrder::Progressive) as fn(&mut FieldLeftoversSettings),
        ),
        ("radius", |to| to.radius = 0),
        ("radius", |to| to.radius = 4),
        ("most_change_factor", |to| {
            to.most_change_factor = Some(-1.0)
        }),
        ("most_change_factor", |to| {
            to.most_change_factor = Some(f32::NAN)
        }),
    ] {
        let mut settings = FieldLeftoversSettings::default();
        change(&mut settings);
        let made = clip.clone().remove_field_leftovers(&settings);
        let error = made.expect_err("out of range");
        assert!(error.to_string().contains(name), "{error}");
    }
    let odd = clip.clone().crop(.., 0..63).expect("a smaller picture");
    let made = odd.remove_field_leftovers(&FieldLeftoversSettings::default());
    let error = made.expect_err("one field has fewer rows").to_string();
    assert!(error.contains("remove_field_leftovers"), "{error}");
    let woven = clip.set_field_order(FieldOrder::TopFirst);
    let mut unlimited = FieldLeftoversSettings::default();
    unlimited.most_change_factor = None;
    unlimited.compares_frames = false;
    for settings in [FieldLeftoversSettings::default(), unlimited] {
        let made = woven.clone().remove_field_leftovers(&settings);
        let made = made.expect("only the frames say so");
        let error = revontulet_testkit::render_frame(&made, 2).expect_err("two moments");
        assert!(error.to_string().contains("interlaced"), "{error}");
    }
}
