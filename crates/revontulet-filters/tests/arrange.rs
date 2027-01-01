//! Putting frames in another order, and pictures in other places.

use revontulet_api::ChromaLocation;
use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FieldOrder;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::Rational;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;
use revontulet_filters::Borders;
use revontulet_filters::FiltersExt;
use revontulet_filters::FramePick;
use revontulet_filters::StackDirection;
use revontulet_filters::Turn;
use revontulet_testkit::Position;

fn info(layout: PlaneLayout, size: [usize; 2], frame_count: usize) -> ClipInfo {
    let shape = FrameShape::new(SampleFormat::U8, layout, size[0], size[1]);
    let mut info = ClipInfo::try_new(shape, frame_count).expect("a valid clip");
    info.frame_rate = Some(Rational::new(25, 1));
    info
}

/// Each sample tells where it is, and `seed` which clip it is of.
fn sample(seed: usize, at: Position) -> f32 {
    ((at.x * 7 + at.y * 31 + at.plane * 50 + at.frame * 3 + seed * 90) % 253) as f32
}

fn clip(seed: usize, layout: PlaneLayout, size: [usize; 2], frame_count: usize) -> Clip {
    let info = info(layout, size, frame_count);
    let paint = move |at| sample(seed, at);
    revontulet_testkit::painted_clip(info, FrameProperties::default(), paint)
}

fn grey(seed: usize, frame_count: usize) -> Clip {
    clip(seed, PlaneLayout::Grey, [16, 16], frame_count)
}

fn rendered(clip: &Clip, n: usize) -> Frame {
    revontulet_testkit::render_frame(clip, n).expect("it renders")
}

fn rows(frame: &Frame, plane: usize) -> Vec<Vec<u8>> {
    let rows = frame.rows::<u8>(plane).expect("8 bits");
    rows.map(<[u8]>::to_vec).collect()
}

fn failure(clip: revontulet_api::Result<Clip>) -> String {
    clip.expect_err("not possible").to_string()
}

/// Checks from which clip and frame each frame is, and when it is shown at `rate`.
fn check_frames(clip: &Clip, rate: Rational, expected: &[(usize, usize)]) {
    assert_eq!(clip.info().frame_count, expected.len(), "the length");
    assert_eq!(clip.info().frame_rate, Some(rate), "the rate");
    for (n, &(seed, frame)) in expected.iter().enumerate() {
        let found = rendered(clip, n);
        let source = rendered(&grey(seed, frame + 1), frame);
        assert_eq!(rows(&found, 0), rows(&source, 0), "frame {n}");
        let time = |n: usize| Rational::new(n as i64 * rate.denominator, rate.numerator).reduced();
        assert_eq!(found.properties().timestamp, time(n), "frame {n}");
        assert_eq!(found.properties().duration, time(1), "frame {n}");
    }
}

#[test]
fn frames_play_in_the_order_asked_for() {
    let rate = Rational::new(25, 1);
    let picks = [(1, 2), (0, 0), (0, 0), (2, 4)];
    let made = grey(0, 3).rearrange([grey(1, 3), grey(2, 5)], 4, move |n| {
        FramePick::new(picks[n].0, picks[n].1)
    });
    check_frames(&made.expect("valid"), rate, &picks);
    let backwards = grey(0, 3).reverse().expect("valid");
    check_frames(&backwards, rate, &[(0, 2), (0, 1), (0, 0)]);
    let mixed = grey(0, 2).interleave([grey(1, 2), grey(2, 2)]);
    let expected = [(0, 0), (1, 0), (2, 0), (0, 1), (1, 1), (2, 1)];
    check_frames(&mixed.expect("valid"), Rational::new(75, 1), &expected);
    let slower = grey(0, 2).set_frame_rate(Rational::new(24000, 1001));
    let expected = [(0, 0), (0, 1)];
    check_frames(
        &slower.expect("valid"),
        Rational::new(24000, 1001),
        &expected,
    );
}

/// The last cycle is not complete.
#[test]
fn some_of_every_few_frames_are_kept() {
    let selected = grey(0, 9).select_every(5, &[4, 0, 2]).expect("valid");
    let expected = [(0, 4), (0, 0), (0, 2), (0, 5), (0, 7)];
    check_frames(&selected, Rational::new(15, 1), &expected);
    let repeated = grey(0, 2).select_every(1, &[0, 0]).expect("valid");
    let expected = [(0, 0), (0, 0), (0, 1), (0, 1)];
    check_frames(&repeated, Rational::new(50, 1), &expected);

    assert!(failure(grey(0, 5).select_every(0, &[])).contains("cycle"));
    assert!(failure(grey(0, 5).select_every(2, &[2])).contains("2 is not below"));
    assert!(failure(grey(0, 5).select_every(2, &[])).contains("no frame"));
    assert!(failure(grey(0, 1).select_every(5, &[3])).contains("no frame"));
}

#[test]
fn frames_that_cannot_be_arranged_are_refused() {
    let small = || clip(1, PlaneLayout::Grey, [16, 8], 3);
    assert!(failure(grey(0, 3).interleave([small()])).contains("clip 1"));
    assert!(failure(grey(0, 3).interleave([grey(1, 4)])).contains("4 frames"));
    assert!(
        failure(grey(0, 3).rearrange([small()], 3, |n| FramePick::new(0, n))).contains("clip 1")
    );
    assert!(
        grey(0, 3)
            .rearrange([], 0, |n| FramePick::new(0, n))
            .is_err()
    );
    let error = failure(grey(0, 3).set_frame_rate(Rational::new(0, 1)));
    assert!(
        error.contains("set_frame_rate") && error.contains("0/1"),
        "{error}"
    );
    // This can only be seen when it is rendered.
    let made = grey(0, 3)
        .rearrange([], 4, |n| FramePick::new(0, n))
        .expect("valid");
    assert!(revontulet_testkit::render_frame(&made, 3).is_err());
    let made = grey(0, 3)
        .rearrange([], 1, |_| FramePick::new(1, 0))
        .expect("valid");
    assert!(revontulet_testkit::render_frame(&made, 0).is_err());
}

#[test]
fn frames_without_a_rate_have_no_times() {
    let mut info = info(PlaneLayout::Grey, [16, 16], 3);
    info.frame_rate = None;
    let mut properties = FrameProperties::default();
    properties.timestamp = Some(Rational::new(7, 1));
    properties.duration = Some(Rational::new(1, 9));
    let clip = revontulet_testkit::painted_clip(info, properties, |at| sample(0, at));
    let made = clip.reverse().expect("valid");
    let stated = rendered(&made, 0).properties().clone();
    assert_eq!(
        (stated.timestamp, stated.duration),
        (None, Some(Rational::new(1, 9)))
    );
}

/// The filter before works on the GPU, so the frames are there when they are rearranged.
#[test]
fn frames_rearranged_on_the_gpu_are_the_right_ones() {
    let changed = |seed| {
        let clip = grey(seed, 6);
        clip.turn(Turn::Half).expect("valid")
    };
    for made in [
        changed(0).reverse(),
        changed(0).interleave([changed(1)]),
        changed(0).select_every(3, &[2, 1]),
        changed(0).rearrange([changed(1)], 3, |n| FramePick::new(1, 5 - n)),
    ] {
        revontulet_testkit::check_gpu(&made.expect("valid"), 0.0);
    }
}

#[test]
fn clips_of_different_rates_have_none_together() {
    let slower = grey(1, 3)
        .set_frame_rate(Rational::new(24, 1))
        .expect("valid");
    let mixed = grey(0, 3).interleave([slower]).expect("valid");
    assert_eq!(mixed.info().frame_rate, None);
}

#[test]
fn fields_play_backwards_too() {
    for (before, after) in [
        (FieldOrder::TopFirst, FieldOrder::BottomFirst),
        (FieldOrder::BottomFirst, FieldOrder::TopFirst),
        (FieldOrder::Progressive, FieldOrder::Progressive),
    ] {
        let clip = stating(|stated| stated.field_order = before, PlaneLayout::Grey);
        let same = clip.clone().select_every(1, &[0]).expect("valid");
        assert_eq!(rendered(&same, 0).properties().field_order, before);
        let clip = clip.turn(Turn::FlipAcross).expect("valid");
        let made = clip.reverse().expect("valid");
        assert_eq!(rendered(&made, 0).properties().field_order, after);
        revontulet_testkit::check_gpu(&made, 0.0);
    }
}

/// Numbers that change if anything is calculated with them.
#[test]
fn moved_samples_stay_exact_in_all_formats() {
    for (sample, most) in [
        (SampleFormat::U8, 255.0),
        (SampleFormat::U10, 1023.0),
        (SampleFormat::U16, 65535.0),
        (SampleFormat::F32, 0.1),
    ] {
        let shape = FrameShape::new(sample, PlaneLayout::Yuv422, 18, 9);
        let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
        let whole = sample != SampleFormat::F32;
        let paint = move |at: Position| {
            let part = ((at.x * 37 + at.y * 101 + at.plane * 7) % 97) as f32 / 96.0;
            let number = part * most;
            if whole { number.round() } else { number }
        };
        let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
        let mut borders = Borders::default();
        (borders.left, borders.top, borders.right) = (4, 3, 2);
        let colour = [16.0, 128.0, 128.0];
        let bordered = clip.clone().add_borders(borders, colour).expect("valid");
        let stacked = clip.clone().stack([clip.clone()], StackDirection::Down);
        let stacked = stacked.expect("valid");
        let flipped = clip.clone().turn(Turn::FlipDown).expect("valid");
        for made in [&bordered, &stacked, &flipped] {
            revontulet_testkit::check_gpu(made, 0.0);
        }
        for plane in 0..3 {
            let numbers = |clip: &Clip| numbers(clip, plane);
            let source = numbers(&clip);
            let left = if plane == 0 { 4 } else { 2 };
            for (y, row) in source.iter().enumerate() {
                let inside = &numbers(&bordered)[y + 3][left..][..row.len()];
                assert_eq!(inside, row, "{sample:?}, {plane}: {y}");
                assert_eq!(numbers(&stacked)[y + 9], *row, "{sample:?}, {plane}: {y}");
                assert_eq!(numbers(&flipped)[8 - y], *row, "{sample:?}, {plane}: {y}");
            }
        }
    }
}

/// The samples of a plane of the first frame.
fn numbers(clip: &Clip, plane: usize) -> Vec<Vec<f32>> {
    fn all<T: Sample + Into<f32>>(frame: &Frame, plane: usize) -> Vec<Vec<f32>> {
        let rows = frame.rows::<T>(plane).expect("the type fits");
        rows.map(|row| row.iter().map(|&at| at.into()).collect())
            .collect()
    }
    let frame = rendered(clip, 0);
    match clip.info().sample {
        SampleFormat::U8 => all::<u8>(&frame, plane),
        SampleFormat::F32 => all::<f32>(&frame, plane),
        _ => all::<u16>(&frame, plane),
    }
}

/// Black is 0 in floats, whatever the range.
#[test]
fn borders_of_floats_can_be_black() {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Yuv420, 16, 16);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), |_| 0.25);
    let mut borders = Borders::default();
    borders.left = 2;
    let colour = [0.0, 128.0, 128.0];
    let made = clip.clone().add_borders(borders, colour).expect("valid");
    for plane in 0..3 {
        assert_eq!(numbers(&made, plane)[0][..1], [0.0], "plane {plane}");
    }
    let error = failure(clip.add_borders(borders, [f32::NAN, 0.0, 0.0]));
    assert!(error.contains("colour"), "{error}");
}

#[test]
fn pictures_are_turned() {
    let size = [24, 10];
    for layout in [PlaneLayout::Yuv420, PlaneLayout::Yuv444] {
        for turn in [
            Turn::FlipAcross,
            Turn::FlipDown,
            Turn::Right,
            Turn::Left,
            Turn::Half,
            Turn::Transpose,
        ] {
            let source = clip(0, layout, size, 1);
            let made = source.clone().turn(turn).expect("valid");
            revontulet_testkit::check_gpu(&made, 0.0);
            let (source, made) = (rendered(&source, 0), rendered(&made, 0));
            for plane in 0..3 {
                let (from, to) = (rows(&source, plane), rows(&made, plane));
                let (width, height) = (from[0].len(), from.len());
                for (y, row) in from.iter().enumerate() {
                    for (x, sample) in row.iter().enumerate() {
                        let (right, down) = (width - 1 - x, height - 1 - y);
                        let (x, y) = match turn {
                            Turn::FlipAcross => (right, y),
                            Turn::FlipDown => (x, down),
                            Turn::Right => (down, x),
                            Turn::Left => (y, right),
                            Turn::Half => (right, down),
                            _ => (y, x),
                        };
                        assert_eq!(to[y][x], *sample, "{turn:?}, {plane}: {x}, {y}");
                    }
                }
            }
        }
    }
    let wide = || clip(0, PlaneLayout::Yuv422, size, 1);
    assert!(failure(wide().turn(Turn::Left)).contains("4:2:2"));
}

fn stating(change: impl Fn(&mut FrameProperties), layout: PlaneLayout) -> Clip {
    sized(change, layout, [16, 16])
}

fn sized(change: impl Fn(&mut FrameProperties), layout: PlaneLayout, size: [usize; 2]) -> Clip {
    let mut properties = FrameProperties::default();
    change(&mut properties);
    revontulet_testkit::painted_clip(info(layout, size, 1), properties, |at| sample(0, at))
}

#[test]
fn colours_state_where_they_lie_after_turning() {
    use ChromaLocation::Bottom;
    use ChromaLocation::BottomLeft;
    use ChromaLocation::Center;
    use ChromaLocation::Left;
    use ChromaLocation::Top;
    use ChromaLocation::TopLeft;
    use ChromaLocation::Unspecified;
    use PlaneLayout::Yuv420;
    use PlaneLayout::Yuv422;
    use PlaneLayout::Yuv444;
    // `None` where there is no name for it.
    for (layout, size, before, turn, after) in [
        (Yuv420, [16, 16], Left, Turn::FlipDown, Some(Left)),
        (Yuv420, [16, 16], Left, Turn::FlipAcross, None),
        (Yuv420, [16, 16], TopLeft, Turn::FlipDown, Some(BottomLeft)),
        (Yuv420, [16, 16], Left, Turn::Right, Some(Top)),
        (Yuv420, [16, 16], Top, Turn::Left, Some(Left)),
        (Yuv420, [16, 16], Top, Turn::FlipDown, Some(Bottom)),
        (Yuv420, [16, 16], Bottom, Turn::FlipDown, Some(Top)),
        (Yuv420, [16, 16], BottomLeft, Turn::Right, Some(TopLeft)),
        (Yuv420, [16, 16], TopLeft, Turn::Transpose, Some(TopLeft)),
        (Yuv420, [16, 16], TopLeft, Turn::Half, None),
        (Yuv420, [16, 16], Center, Turn::Half, Some(Center)),
        (Yuv420, [16, 16], Unspecified, Turn::Half, Some(Unspecified)),
        // The last column of an odd width has colours of its own.
        (Yuv420, [15, 16], Left, Turn::FlipAcross, Some(Left)),
        (Yuv420, [15, 16], Center, Turn::FlipAcross, None),
        (Yuv420, [16, 15], Center, Turn::FlipAcross, Some(Center)),
        (Yuv420, [16, 15], TopLeft, Turn::FlipDown, Some(TopLeft)),
        (Yuv420, [16, 15], TopLeft, Turn::Right, Some(TopLeft)),
        // As many rows of colours as of brightness, so those do not matter.
        (Yuv422, [16, 16], Left, Turn::FlipAcross, None),
        (Yuv422, [16, 16], Unspecified, Turn::FlipAcross, None),
        (
            Yuv422,
            [16, 16],
            Unspecified,
            Turn::FlipDown,
            Some(Unspecified),
        ),
        (Yuv422, [16, 16], TopLeft, Turn::FlipDown, Some(TopLeft)),
        (Yuv422, [15, 16], Left, Turn::Half, Some(Left)),
        (Yuv422, [16, 16], Center, Turn::Half, Some(Center)),
        (Yuv444, [16, 16], Left, Turn::FlipAcross, Some(Left)),
    ] {
        let clip = sized(
            |stated| stated.colour.chroma_location = before,
            layout,
            size,
        );
        let made = clip.turn(turn).expect("valid");
        let what = format!("{layout:?}, {size:?}, {before:?}, {turn:?}");
        let Some(after) = after else {
            let error = revontulet_testkit::render_frame(&made, 0).expect_err(&what);
            assert!(error.to_string().contains("4:4:4"), "{what}: {error}");
            revontulet_testkit::check_gpu_refuses(&made, 0, "4:4:4");
            continue;
        };
        let found = rendered(&made, 0).properties().colour.chroma_location;
        assert_eq!(found, after, "{what}");
        revontulet_testkit::check_gpu(&made, 0.0);
    }
}

#[test]
fn pictures_go_next_to_each_other() {
    for layout in [PlaneLayout::Yuv420, PlaneLayout::Grey] {
        for direction in [StackDirection::Across, StackDirection::Down] {
            // The last one can end inside of a chroma sample.
            let sizes = [8, 20, 11].map(|length| match direction {
                StackDirection::Across => [length, 10],
                _ => [10, length],
            });
            let mut seed = 0;
            let clips = sizes.map(|size| {
                seed += 1;
                clip(seed, layout, size, 2)
            });
            let [first, second, third] = clips.clone();
            let made = first.stack([second, third], direction).expect("they fit");
            revontulet_testkit::check_gpu(&made, 0.0);
            let made = rendered(&made, 1);
            for plane in 0..layout.plane_count() {
                let parts = clips.each_ref().map(|clip| rows(&rendered(clip, 1), plane));
                let expected: Vec<Vec<u8>> = match direction {
                    StackDirection::Across => (0..parts[0].len())
                        .map(|y| parts.iter().flat_map(|part| part[y].clone()).collect())
                        .collect(),
                    _ => parts.concat(),
                };
                assert_eq!(
                    rows(&made, plane),
                    expected,
                    "{layout:?}, {direction:?}, {plane}"
                );
            }
        }
    }
    let part = |size| clip(0, PlaneLayout::Yuv420, size, 2);
    let error = failure(part([8, 8]).stack([part([8, 10])], StackDirection::Across));
    assert!(error.contains("clip 1"), "{error}");
    let error = failure(part([9, 8]).stack([part([8, 8])], StackDirection::Across));
    assert!(error.contains("start at 9"), "{error}");
    let error = failure(part([8, 8]).stack(
        [clip(0, PlaneLayout::Yuv444, [8, 8], 2)],
        StackDirection::Down,
    ));
    assert!(error.contains("Yuv444"), "{error}");
    let deep = FrameShape::new(SampleFormat::U10, PlaneLayout::Yuv420, 8, 8);
    let deep = ClipInfo::try_new(deep, 2).expect("a valid clip");
    let deep = revontulet_testkit::generated_clip(deep);
    let error = failure(part([8, 8]).stack([deep], StackDirection::Down));
    assert!(error.contains("U10"), "{error}");
    let error = failure(part([8, 8]).stack(vec![part([8, 8]); 14], StackDirection::Down));
    assert!(error.contains("15 clips"), "{error}");
    let error = failure(part([8, 8]).stack(
        [clip(0, PlaneLayout::Yuv420, [8, 8], 3)],
        StackDirection::Down,
    ));
    assert!(
        error.contains("others") && error.contains("3 frames"),
        "{error}"
    );
}

#[test]
fn borders_go_around() {
    let mut borders = Borders::default();
    (borders.left, borders.right, borders.top, borders.bottom) = (4, 2, 6, 8);
    let colour = [16.0, 100.0, 200.0];
    for layout in [PlaneLayout::Yuv420, PlaneLayout::Rgb] {
        let made = clip(0, layout, [20, 12], 1).add_borders(borders, colour);
        let made = made.expect("valid");
        revontulet_testkit::check_gpu(&made, 0.0);
        let made = rendered(&made, 0);
        for (plane, colour) in colour.iter().enumerate() {
            let part = if plane > 0 && layout == PlaneLayout::Yuv420 {
                2
            } else {
                1
            };
            let rows = rows(&made, plane);
            assert_eq!((rows[0].len(), rows.len()), (26 / part, 26 / part));
            for (y, row) in rows.iter().enumerate() {
                for (x, found) in row.iter().enumerate() {
                    let place = (x.checked_sub(4 / part), y.checked_sub(6 / part));
                    let expected = match place {
                        (Some(x), Some(y)) if x < 20 / part && y < 12 / part => {
                            let frame = 0;
                            sample(0, Position { frame, plane, x, y })
                        }
                        _ => *colour,
                    };
                    assert_eq!(f32::from(*found), expected, "{layout:?}, {plane}: {x}, {y}");
                }
            }
        }
    }
    let refused = |change: fn(&mut Borders), size| {
        let mut borders = Borders::default();
        change(&mut borders);
        failure(clip(0, PlaneLayout::Yuv420, size, 1).add_borders(borders, colour))
    };
    assert!(refused(|borders| borders.left = 3, [16, 16]).contains("3 at the left"));
    assert!(refused(|borders| borders.top = 1, [16, 16]).contains("1 at the top"));
    assert!(refused(|borders| borders.right = 1, [15, 16]).contains("right edge at 15"));
    assert!(refused(|borders| borders.bottom = 1, [16, 15]).contains("bottom edge at 15"));
    // Only the sides that get a border matter.
    borders = Borders::default();
    borders.left = 2;
    let made = clip(0, PlaneLayout::Yuv420, [15, 15], 1).add_borders(borders, colour);
    assert_eq!(made.expect("valid").info().width, 17);
    assert!(refused(|borders| borders.right = usize::MAX, [16, 16]).contains("too large"));
}

#[test]
fn rows_of_interlaced_frames_stay_where_they_are() {
    let interlaced = || {
        stating(
            |stated| stated.field_order = FieldOrder::TopFirst,
            PlaneLayout::Grey,
        )
    };
    let mut top = Borders::default();
    top.top = 3;
    let mut two = Borders::default();
    two.top = 2;
    let mut four = Borders::default();
    four.top = 4;
    let colours = || {
        stating(
            |stated| stated.field_order = FieldOrder::TopFirst,
            PlaneLayout::Yuv420,
        )
    };
    let below = |height, order| {
        let state = move |stated: &mut FrameProperties| stated.field_order = order;
        sized(state, PlaneLayout::Grey, [16, height])
    };
    for refused in [
        interlaced().turn(Turn::FlipDown),
        interlaced().turn(Turn::Left),
        below(15, FieldOrder::Progressive).stack([interlaced()], StackDirection::Down),
        interlaced().add_borders(top, [0.0; 3]),
        // The colours would move by one row.
        colours().add_borders(two, [0.0; 3]),
    ] {
        let refused = refused.expect("frames are only looked at later");
        let error = revontulet_testkit::render_frame(&refused, 0).expect_err("interlaced");
        assert!(error.to_string().contains("interlaced"), "{error}");
        revontulet_testkit::check_gpu_refuses(&refused, 0, "interlaced");
    }
    let mut bottom = Borders::default();
    bottom.bottom = 3;
    for made in [
        interlaced().turn(Turn::FlipAcross),
        interlaced().stack([interlaced()], StackDirection::Across),
        interlaced().add_borders(bottom, [0.0; 3]),
        // An even number of rows leaves each in its field.
        interlaced().stack([interlaced()], StackDirection::Down),
        interlaced().add_borders(two, [0.0; 3]),
        colours().add_borders(four, [0.0; 3]),
    ] {
        let made = made.expect("valid");
        revontulet_testkit::check_gpu(&made, 0.0);
        let order = rendered(&made, 0).properties().field_order;
        assert_eq!(order, FieldOrder::TopFirst, "it stays interlaced");
    }
}
