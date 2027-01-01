//! Which rows are filled in, and what frames then state. All filters share this.

mod common;

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::FieldOrder;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::PlaneLayout;
use revontulet_api::Rational;
use revontulet_api::SampleFormat;
use revontulet_doubling::DoublingExt;
use revontulet_doubling::FilledRows;
use revontulet_doubling::KeptField;
use revontulet_doubling::SangnomSettings;
use revontulet_testkit::Position;

fn stating(order: FieldOrder) -> FrameProperties {
    let mut properties = FrameProperties::default();
    properties.field_order = order;
    properties.timestamp = Some(Rational::new(3, 1));
    properties.duration = Some(Rational::new(1, 25));
    properties
}

fn clip(order: FieldOrder) -> Clip {
    common::clip(
        SampleFormat::U8,
        PlaneLayout::Yuv420,
        (30, 24),
        stating(order),
    )
}

fn filled(clip: &Clip, rows: FilledRows) -> Result<Clip, Error> {
    clip.clone().sangnom(rows, &SangnomSettings::default())
}

fn render(clip: &Clip, n: usize) -> Frame {
    revontulet_testkit::render_frame(clip, n).expect("it renders")
}

fn rows(frame: &Frame, plane: usize) -> Vec<&[u8]> {
    frame.rows(plane).expect("the right type").collect()
}

/// Whether all samples are the same, whatever the frames state.
fn assert_same(one: &Frame, other: &Frame, name: &str) {
    for plane in 0..3 {
        assert_eq!(
            rows(one, plane),
            rows(other, plane),
            "{name}, plane {plane}"
        );
    }
}

fn replaced(kept: KeptField) -> FilledRows {
    FilledRows::replaced(kept, [true; 3])
}

/// Every second row of the clip, from this one on.
fn field_of(clip: &Clip, first: usize) -> Clip {
    let mut info = clip.info().clone();
    info.height /= 2;
    let paint = move |mut at: Position| {
        at.y = 2 * at.y + first;
        common::edge(at)
    };
    revontulet_testkit::painted_clip(info, FrameProperties::default(), paint)
}

fn deinterlaced(order: FieldOrder, both_fields: bool) -> FilledRows {
    if both_fields {
        FilledRows::of_both_fields(order)
    } else {
        FilledRows::of_first_fields(order)
    }
}

#[test]
fn doubling_keeps_the_rows_of_the_clip() {
    let clip = clip(FieldOrder::Unspecified);
    for (field, first) in [(KeptField::Top, 0), (KeptField::Bottom, 1)] {
        let made = filled(&clip, FilledRows::Doubled(field)).expect("valid");
        assert_eq!((made.info().width, made.info().height), (30, 48));
        let (before, after) = (render(&clip, 1), render(&made, 1));
        for plane in 0..3 {
            let kept: Vec<&[u8]> = rows(&after, plane)
                .into_iter()
                .skip(first)
                .step_by(2)
                .collect();
            assert_eq!(kept, rows(&before, plane), "{field:?}, plane {plane}");
        }
        assert_eq!(after.properties(), &stating(FieldOrder::Progressive));
        revontulet_testkit::check_gpu(&made, 0.0);
    }
}

#[test]
fn doubled_pictures_keep_their_proportions() {
    let mut properties = stating(FieldOrder::Progressive);
    properties.pixel_aspect = Some(Rational::new(4, 3));
    let clip = common::clip(SampleFormat::U8, PlaneLayout::Grey, (30, 24), properties);
    for (rows, expected) in [
        (FilledRows::Doubled(KeptField::Top), [8, 3]),
        (FilledRows::DoubledWidth(KeptField::Top), [2, 3]),
        (replaced(KeptField::Top), [4, 3]),
    ] {
        let made = filled(&clip, rows.clone()).expect("valid");
        let found = render(&made, 0).properties().pixel_aspect;
        let [width, height] = expected;
        assert_eq!(found, Some(Rational::new(width, height)), "{rows:?}");
        revontulet_testkit::check_gpu(&made, 1.0);
    }
}

/// Filling in the other field of a frame is the same as doubling the one that stays.
#[test]
fn replacing_only_looks_at_the_field_that_stays() {
    let clip = clip(FieldOrder::TopFirst);
    for (field, first) in [(KeptField::Top, 0), (KeptField::Bottom, 1)] {
        let made = filled(&clip, replaced(field)).expect("valid");
        let (before, after) = (render(&clip, 0), render(&made, 0));
        let alone = field_of(&clip, first);
        let doubled = filled(&alone, FilledRows::Doubled(field)).expect("valid");
        for plane in 0..3 {
            let kept = |frame: &Frame| -> Vec<Vec<u8>> {
                let rows = rows(frame, plane).into_iter();
                rows.skip(first).step_by(2).map(<[u8]>::to_vec).collect()
            };
            assert_eq!(kept(&before), kept(&after));
        }
        assert_same(&after, &render(&doubled, 0), &format!("{field:?}"));
        assert_eq!(after.properties(), &stating(FieldOrder::Progressive));
        revontulet_testkit::check_gpu(&made, 0.0);
    }
}

#[test]
fn planes_can_stay_as_they_are() {
    let clip = clip(FieldOrder::Progressive);
    let planes = [false, true, false];
    let kept = KeptField::Bottom;
    let made = filled(&clip, FilledRows::replaced(kept, planes)).expect("valid");
    let (before, after) = (render(&clip, 0), render(&made, 0));
    let changed = [0, 1, 2].map(|plane| rows(&before, plane) != rows(&after, plane));
    assert_eq!(changed, planes);
    revontulet_testkit::check_gpu(&made, 0.0);
}

#[test]
fn each_field_becomes_a_frame() {
    let orders = [
        (FieldOrder::TopFirst, [KeptField::Top, KeptField::Bottom]),
        (FieldOrder::BottomFirst, [KeptField::Bottom, KeptField::Top]),
    ];
    for (order, fields) in orders {
        // What frames state counts unless an order is given.
        for (stated, given) in [
            (order, FieldOrder::Unspecified),
            (FieldOrder::Unspecified, order),
            (FieldOrder::Progressive, order),
        ] {
            let clip = clip(stated);
            let both = filled(&clip, deinterlaced(given, true)).expect("valid");
            let first = filled(&clip, deinterlaced(given, false)).expect("valid");
            assert_eq!([both.info().frame_count, first.info().frame_count], [4, 2]);
            for (n, field) in fields.into_iter().enumerate() {
                let alone = filled(&clip, replaced(field)).expect("valid");
                let (made, expected) = (render(&both, 2 + n), render(&alone, 1));
                assert_same(&made, &expected, &format!("{order:?}, frame {n}"));
                if n == 0 {
                    assert_same(&render(&first, 1), &expected, &format!("{order:?}"));
                }
                let mut properties = stating(FieldOrder::Progressive);
                properties.duration = Some(Rational::new(1, 50));
                if n == 1 {
                    properties.timestamp = Some(Rational::new(151, 50));
                }
                assert_eq!(made.properties(), &properties);
            }
            let properties = stating(FieldOrder::Progressive);
            assert_eq!(render(&first, 1).properties(), &properties);
            revontulet_testkit::check_gpu(&both, 0.0);
        }
    }
}

#[test]
fn both_fields_double_the_frame_rate() {
    let mut info = clip(FieldOrder::TopFirst).info().clone();
    info.frame_rate = Some(Rational::new(30_000, 1001));
    let clip = revontulet_testkit::painted_clip(info, stating(FieldOrder::TopFirst), common::edge);
    let made = filled(&clip, deinterlaced(FieldOrder::Unspecified, true)).expect("valid");
    assert_eq!(made.info().frame_rate, Some(Rational::new(60_000, 1001)));
    let made = filled(&clip, deinterlaced(FieldOrder::Unspecified, false)).expect("valid");
    assert_eq!(made.info().frame_rate, Some(Rational::new(30_000, 1001)));
}

/// Half the time of a frame comes from the clip's rate if the frame does not state it.
#[test]
fn second_fields_are_shown_later_without_a_duration() {
    let mut info = clip(FieldOrder::TopFirst).info().clone();
    info.frame_rate = Some(Rational::new(25, 1));
    let mut properties = stating(FieldOrder::TopFirst);
    properties.duration = None;
    let clip = revontulet_testkit::painted_clip(info, properties, common::edge);
    let made = filled(&clip, deinterlaced(FieldOrder::Unspecified, true)).expect("valid");
    let frame = render(&made, 1);
    let found = (frame.properties().timestamp, frame.properties().duration);
    assert_eq!(found, (Some(Rational::new(151, 50)), None));
}

/// Then there are more frames than can be counted.
#[test]
fn a_very_long_clip_cannot_get_twice_as_many_frames() {
    let mut info = clip(FieldOrder::TopFirst).info().clone();
    info.frame_count = usize::MAX / 2 + 2;
    let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), common::edge);
    let error = filled(&clip, deinterlaced(FieldOrder::TopFirst, true)).expect_err("too long");
    assert!(error.to_string().contains("too long"), "{error}");
}

#[test]
fn progressive_frames_are_not_deinterlaced() {
    let clip = clip(FieldOrder::Progressive);
    let made = filled(&clip, deinterlaced(FieldOrder::Unspecified, true)).expect("valid");
    for n in 0..4 {
        let (before, after) = (render(&clip, n / 2), render(&made, n));
        assert_same(&before, &after, &format!("frame {n}"));
    }
    revontulet_testkit::check_gpu(&made, 0.0);
}

/// Down to a single row or column.
#[test]
fn small_planes_work() {
    for size in [(1, 1), (1, 2), (3, 1), (2, 3), (5, 4)] {
        let properties = FrameProperties::default();
        let clip = common::clip(SampleFormat::U8, PlaneLayout::Grey, size, properties);
        for field in [KeptField::Top, KeptField::Bottom] {
            let made = filled(&clip, FilledRows::Doubled(field)).expect("valid");
            let (before, after) = (render(&clip, 0), render(&made, 0));
            // The row at the edge repeats the one beside it.
            let edge = if field == KeptField::Top {
                size.1 - 1
            } else {
                0
            };
            let place = if field == KeptField::Top {
                2 * size.1 - 1
            } else {
                0
            };
            assert_eq!(rows(&after, 0)[place], rows(&before, 0)[edge], "{size:?}");
            revontulet_testkit::check_gpu(&made, 0.0);
        }
    }
}

#[test]
fn what_does_not_fit_is_refused() {
    let grey = |height, layout| {
        let properties = FrameProperties::default();
        common::clip(SampleFormat::U8, layout, (8, height), properties)
    };
    let interlaced = deinterlaced(FieldOrder::TopFirst, true);
    let cases = [
        (
            grey(7, PlaneLayout::Grey),
            replaced(KeptField::Top),
            "multiple of 2",
        ),
        (
            grey(6, PlaneLayout::Yuv420),
            interlaced.clone(),
            "multiple of 4",
        ),
        (
            grey(7, PlaneLayout::Yuv420),
            FilledRows::Doubled(KeptField::Top),
            "odd in 4:2:0",
        ),
        (
            grey(40_000, PlaneLayout::Grey),
            FilledRows::Doubled(KeptField::Top),
            "65536",
        ),
        (
            grey(8, PlaneLayout::Grey),
            deinterlaced(FieldOrder::Progressive, false),
            "no fields",
        ),
    ];
    for (clip, rows, part) in cases {
        let error = filled(&clip, rows).expect_err(part);
        assert!(error.to_string().contains(part), "{error}");
    }
    assert!(filled(&grey(6, PlaneLayout::Yuv422), interlaced).is_ok());
    // The chroma with its 3 rows stays as it is.
    let luma = FilledRows::replaced(KeptField::Top, [true, false, false]);
    let made = filled(&grey(6, PlaneLayout::Yuv420), luma).expect("valid");
    revontulet_testkit::check_gpu(&made, 0.0);
    assert!(
        filled(
            &grey(6, PlaneLayout::Yuv420),
            FilledRows::Doubled(KeptField::Top)
        )
        .is_ok()
    );
}

/// These only show when a frame is there.
#[test]
fn frames_that_do_not_fit_are_refused() {
    let cases = [
        (
            FieldOrder::BottomFirst,
            FilledRows::Doubled(KeptField::Top),
            "interlaced",
        ),
        (
            FieldOrder::Unspecified,
            deinterlaced(FieldOrder::Unspecified, true),
            "field_order",
        ),
    ];
    for (stated, rows, part) in cases {
        let made = filled(&clip(stated), rows).expect("only frames can tell");
        let error = revontulet_testkit::render_frame(&made, 1).expect_err(part);
        assert!(error.to_string().contains(part), "{error}");
        revontulet_testkit::check_gpu_refuses(&made, 1, part);
    }
}
