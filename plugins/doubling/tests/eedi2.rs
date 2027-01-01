//! `eedi2`, against numbers that the original's own C++ code gives, and on the GPU.
//!
//! For these the original's code got the differences that `docs/filters.md` lists: it reads all
//! directions before it replaces any, shifts samples before it adds them up, repeats the last
//! sample beyond the sides, and checks corners with the directions used.

mod common;

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;
use revontulet_doubling::DoublingExt;
use revontulet_doubling::Eedi2Settings;
use revontulet_doubling::FilledRows;
use revontulet_doubling::KeptField;
use revontulet_testkit::Position;

const SIZE: (usize, usize) = (128, 64);

type Change = fn(&mut Eedi2Settings);

struct Case {
    picture: Picture,
    sample: SampleFormat,
    kept: KeptField,
    /// The last plane counts, which is 128 by 64 samples large.
    layout: PlaneLayout,
    change: Change,
    /// Of the samples made, each times a number that depends on its place.
    sum: u64,
}

#[derive(Clone, Copy)]
enum Picture {
    /// A checkerboard on its corner.
    Board,
    /// Soft circles that get closer and closer.
    Rings,
    /// Stripes that rise by one row in twelve columns, with more noise.
    Flat,
    /// Blocks of many shades.
    Blocks,
}

impl Picture {
    /// In steps of 8-bit video. All planes are the same.
    fn sample(self, at: Position) -> f32 {
        let (x, y) = (at.x, at.y);
        let random = |x: usize, y: usize| (x * 7919 + y * 104_729) * (x + y * 31 + 17) % 1009;
        let noise = random(x, y) / 80;
        let sample = match self {
            Self::Board if ((x + y) / 14 + (x + 1400 - y) / 14) % 2 == 1 => 180 + noise,
            Self::Board => 60 + noise,
            Self::Rings => {
                let place = (x * x + y * y) / 37 % 64;
                60 + 4 * place.min(63 - place) + noise / 4
            }
            Self::Flat if (y * 12 + x) % 288 < 144 => 70 + 2 * noise,
            Self::Flat => 160 + 2 * noise,
            Self::Blocks => random(x / 9, y / 10) / 5 + noise / 4,
        };
        sample as f32
    }
}

fn clip(picture: Picture, sample: SampleFormat, layout: PlaneLayout, size: (usize, usize)) -> Clip {
    let shape = FrameShape::new(sample, layout, size.0, size.1);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let paint = move |at: Position| picture.sample(at) * common::step(sample);
    revontulet_testkit::painted_clip(info, FrameProperties::default(), paint)
}

/// Keeps one field in all planes, and makes the other one.
fn replaced(kept: KeptField) -> FilledRows {
    FilledRows::replaced(kept, [true; 3])
}

fn sum(frame: &Frame, kept: KeptField) -> u64 {
    let plane = frame.shape().layout.plane_count() - 1;
    let rows: Vec<Vec<u64>> = if frame.shape().sample == SampleFormat::U8 {
        let rows = frame.rows::<u8>(plane).expect("the right type");
        rows.map(|row| row.iter().map(|&sample| sample.into()).collect())
            .collect()
    } else {
        let rows = frame.rows::<u16>(plane).expect("the right type");
        rows.map(|row| row.iter().map(|&sample| sample.into()).collect())
            .collect()
    };
    let first = usize::from(kept == KeptField::Top);
    let mut sum = 0;
    for (y, row) in rows.iter().enumerate().skip(first).step_by(2) {
        for (x, sample) in row.iter().enumerate() {
            sum += sample * (1 + (x * 31 + y * 17) % 101) as u64;
        }
    }
    sum
}

#[test]
fn all_settings_equal_the_original() {
    let cases = [
        Case {
            picture: Picture::Board,
            sample: SampleFormat::U8,
            kept: KeptField::Top,
            layout: PlaneLayout::Grey,
            change: |_| (),
            sum: 26308688,
        },
        Case {
            picture: Picture::Board,
            sample: SampleFormat::U10,
            kept: KeptField::Bottom,
            layout: PlaneLayout::Grey,
            change: |_| (),
            sum: 106171940,
        },
        Case {
            picture: Picture::Board,
            sample: SampleFormat::U16,
            kept: KeptField::Top,
            layout: PlaneLayout::Grey,
            change: |_| (),
            sum: 6720396928,
        },
        Case {
            picture: Picture::Board,
            sample: SampleFormat::U8,
            kept: KeptField::Top,
            layout: PlaneLayout::Grey,
            change: |settings| settings.checks_directions = false,
            sum: 26093005,
        },
        Case {
            picture: Picture::Board,
            sample: SampleFormat::U16,
            kept: KeptField::Bottom,
            layout: PlaneLayout::Grey,
            change: |settings| settings.checks_corners = true,
            sum: 6770493696,
        },
        Case {
            picture: Picture::Board,
            sample: SampleFormat::U8,
            kept: KeptField::Bottom,
            layout: PlaneLayout::Grey,
            change: |settings| {
                settings.checks_directions = false;
                settings.checks_corners = true;
            },
            sum: 26550695,
        },
        Case {
            picture: Picture::Board,
            sample: SampleFormat::U8,
            kept: KeptField::Top,
            layout: PlaneLayout::Grey,
            change: |settings| settings.steepness = 40,
            sum: 26310325,
        },
        Case {
            picture: Picture::Board,
            sample: SampleFormat::U8,
            kept: KeptField::Top,
            layout: PlaneLayout::Grey,
            change: |settings| {
                settings.steepness = 400;
                settings.line_contrast = 60;
            },
            sum: 26298477,
        },
        Case {
            picture: Picture::Board,
            sample: SampleFormat::U8,
            kept: KeptField::Top,
            layout: PlaneLayout::Grey,
            change: |settings| settings.variance = 1500,
            sum: 26306680,
        },
        Case {
            picture: Picture::Board,
            sample: SampleFormat::U8,
            kept: KeptField::Top,
            layout: PlaneLayout::Grey,
            change: |settings| settings.erode_below = 5,
            sum: 26356304,
        },
        Case {
            picture: Picture::Board,
            sample: SampleFormat::U8,
            kept: KeptField::Top,
            layout: PlaneLayout::Grey,
            change: |settings| settings.dilate_from = 7,
            sum: 26282138,
        },
        Case {
            picture: Picture::Board,
            sample: SampleFormat::U8,
            kept: KeptField::Top,
            layout: PlaneLayout::Grey,
            change: |settings| settings.most_reach = 5,
            sum: 26253920,
        },
        Case {
            picture: Picture::Board,
            sample: SampleFormat::U10,
            kept: KeptField::Top,
            layout: PlaneLayout::Grey,
            change: |settings| settings.tolerance = 12,
            sum: 105914370,
        },
        Case {
            picture: Picture::Board,
            sample: SampleFormat::U8,
            kept: KeptField::Top,
            layout: PlaneLayout::Yuv420,
            change: |_| (),
            sum: 26249397,
        },
        Case {
            picture: Picture::Rings,
            sample: SampleFormat::U8,
            kept: KeptField::Top,
            layout: PlaneLayout::Grey,
            change: |_| (),
            sum: 25867797,
        },
        Case {
            picture: Picture::Rings,
            sample: SampleFormat::U16,
            kept: KeptField::Bottom,
            layout: PlaneLayout::Grey,
            change: |settings| settings.checks_corners = true,
            sum: 6572667648,
        },
        Case {
            picture: Picture::Flat,
            sample: SampleFormat::U8,
            kept: KeptField::Top,
            layout: PlaneLayout::Grey,
            change: |_| (),
            sum: 26813991,
        },
        Case {
            picture: Picture::Flat,
            sample: SampleFormat::U10,
            kept: KeptField::Bottom,
            layout: PlaneLayout::Grey,
            change: |settings| settings.tolerance = 120,
            sum: 105700952,
        },
        Case {
            picture: Picture::Flat,
            sample: SampleFormat::U8,
            kept: KeptField::Bottom,
            layout: PlaneLayout::Grey,
            change: |settings| {
                settings.most_reach = 29;
                settings.tolerance = 256;
                settings.checks_directions = false;
            },
            sum: 26443848,
        },
        Case {
            picture: Picture::Blocks,
            sample: SampleFormat::U8,
            kept: KeptField::Top,
            layout: PlaneLayout::Grey,
            change: |settings| settings.checks_corners = true,
            sum: 19396993,
        },
        Case {
            picture: Picture::Blocks,
            sample: SampleFormat::U10,
            kept: KeptField::Bottom,
            layout: PlaneLayout::Grey,
            change: |settings| {
                settings.tolerance = 200;
                settings.checks_directions = false;
                settings.checks_corners = true;
            },
            sum: 75728111,
        },
    ];
    for (number, case) in cases.into_iter().enumerate() {
        let mut settings = Eedi2Settings::default();
        (case.change)(&mut settings);
        let is_halved = case.layout == PlaneLayout::Yuv420;
        let scale = if is_halved { 2 } else { 1 };
        let size = (SIZE.0 * scale, SIZE.1 * scale);
        let clip = clip(case.picture, case.sample, case.layout, size);
        let made = clip.eedi2(replaced(case.kept), &settings).expect("valid");
        let frame = revontulet_testkit::render_frame(&made, 0).expect("it renders");
        assert_eq!(sum(&frame, case.kept), case.sum, "case {number}");
        revontulet_testkit::check_gpu(&made, 0.0);
    }
}

/// An edge with other directions than those of the board, and frames twice as high.
#[test]
fn flat_edges_are_the_same_on_the_gpu() {
    for sample in [SampleFormat::U8, SampleFormat::U12] {
        let mut settings = Eedi2Settings::default();
        let rows = FilledRows::Doubled(KeptField::Bottom);
        settings.checks_corners = true;
        let properties = FrameProperties::default();
        let clip = common::clip(sample, PlaneLayout::Yuv422, (160, 48), properties);
        let made = clip.eedi2(rows, &settings).expect("valid");
        revontulet_testkit::check_gpu(&made, 0.0);
    }
}

/// Smaller than what most steps look at.
#[test]
fn tiny_frames_can_be_filled_in() {
    for size in [(1, 2), (2, 4), (5, 6), (9, 14)] {
        let mut settings = Eedi2Settings::default();
        settings.checks_corners = true;
        let made = clip(Picture::Board, SampleFormat::U8, PlaneLayout::Grey, size)
            .eedi2(replaced(KeptField::Top), &settings);
        revontulet_testkit::check_gpu(&made.expect("valid"), 0.0);
    }
}

/// They count as the largest there is.
#[test]
fn samples_beyond_the_format_do_no_harm() {
    let shape = FrameShape::new(SampleFormat::U10, PlaneLayout::Grey, 32, 24);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let paint = |at: Position| {
        if (at.x + at.y) / 6 % 2 == 0 {
            65_535.0
        } else {
            0.0
        }
    };
    let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
    let mut settings = Eedi2Settings::default();
    settings.checks_corners = true;
    let made = clip
        .eedi2(replaced(KeptField::Top), &settings)
        .expect("valid");
    let frame = revontulet_testkit::render_frame(&made, 0).expect("it renders");
    let rows = frame.rows::<u16>(0).expect("the right type");
    for row in rows.skip(1).step_by(2).take(11) {
        assert!(row.iter().all(|&sample| sample <= 1023), "{row:?}");
    }
}

#[test]
fn wrong_settings_are_refused() {
    let changes: [(&str, Change); 6] = [
        ("steepness", |settings| settings.steepness = 511),
        ("line_contrast", |settings| settings.line_contrast = 1021),
        ("variance", |settings| settings.variance = 20_001),
        ("most_reach", |settings| settings.most_reach = 0),
        ("most_reach", |settings| settings.most_reach = 30),
        ("tolerance", |settings| settings.tolerance = 257),
    ];
    for (name, change) in changes {
        let mut settings = Eedi2Settings::default();
        change(&mut settings);
        let made = clip(
            Picture::Board,
            SampleFormat::U8,
            PlaneLayout::Grey,
            (16, 16),
        )
        .eedi2(replaced(KeptField::Top), &settings);
        let error = made.expect_err("out of range").to_string();
        assert!(error.contains(name), "{error}");
    }
}

#[test]
fn floats_are_refused() {
    let clip = clip(
        Picture::Board,
        SampleFormat::F32,
        PlaneLayout::Grey,
        (16, 16),
    );
    let error = clip
        .eedi2(replaced(KeptField::Top), &Eedi2Settings::default())
        .expect_err("floats");
    assert!(error.to_string().contains("floats"), "{error}");
}
