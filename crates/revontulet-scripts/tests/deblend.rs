//! `deblend`, on blends of known pictures.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;
use revontulet_filters::FiltersExt;
use revontulet_scripts::BlendedSource;
use revontulet_scripts::DeblendSettings;
use revontulet_scripts::ScriptsExt;
use revontulet_scripts::VinverseSettings;
use revontulet_testkit::Position;

const FRAMES: usize = 15;

/// Which two pictures each frame of a cycle of 5 shows, half of each.
const CYCLE: [[usize; 2]; 5] = [[0, 0], [0, 0], [0, 1], [1, 2], [2, 2]];

/// A sample of a picture, a multiple of 4, so that a blend in quarters is whole.
fn picture(number: usize, at: Position) -> f32 {
    let mixed = number * 7919 + at.y * 104_729 + at.x * 1301 + at.plane * 31;
    (mixed % 51) as f32 * 4.0 + 20.0
}

/// Three pictures for each cycle.
fn numbers(frame: usize) -> [usize; 2] {
    CYCLE[frame % 5].map(|number| frame / 5 * 3 + number)
}

fn is_blend(frame: usize) -> bool {
    let [one, other] = numbers(frame);
    one != other
}

fn painted(
    layout: PlaneLayout,
    frames: usize,
    paint: impl Fn(Position) -> f32 + Send + Sync + 'static,
) -> Clip {
    let shape = FrameShape::new(SampleFormat::U8, layout, 16, 8);
    let info = ClipInfo::try_new(shape, frames).expect("a valid clip");
    revontulet_testkit::painted_clip(info, FrameProperties::default(), paint)
}

fn blended(layout: PlaneLayout) -> Clip {
    painted(layout, FRAMES, |at| {
        let [one, other] = numbers(at.frame);
        (picture(one, at) + picture(other, at)) / 2.0
    })
}

/// The clip with matched fields. Its blends have nothing to do with the source, as only the source
/// counts there.
fn matched(layout: PlaneLayout) -> Clip {
    painted(layout, FRAMES, |at| {
        if is_blend(at.frame) {
            3.0
        } else {
            picture(numbers(at.frame)[0], at)
        }
    })
}

/// White for the frames that are chosen. Only the first plane tells.
fn marked(is_chosen: impl Fn(usize) -> bool + Send + Sync + 'static) -> Clip {
    painted(PlaneLayout::Yuv420, FRAMES, move |at| {
        if at.plane > 0 {
            128.0
        } else if is_chosen(at.frame) {
            255.0
        } else {
            0.0
        }
    })
}

fn without_vinverse() -> DeblendSettings {
    let mut settings = DeblendSettings::default();
    settings.vinverse = None;
    settings
}

/// Checks which picture each frame shows, in all planes.
fn check(clip: &Clip, expected: impl Fn(usize) -> usize) {
    for n in 0..FRAMES {
        let frame = revontulet_testkit::render_frame(clip, n).expect("it renders");
        for plane in 0..clip.info().plane_count() {
            let rows = frame.rows::<u8>(plane).expect("8 bits");
            for (y, row) in rows.enumerate() {
                for (x, &found) in row.iter().enumerate() {
                    let at = Position {
                        frame: n,
                        plane,
                        x,
                        y,
                    };
                    let wanted = picture(expected(n), at);
                    assert_eq!(
                        f32::from(found),
                        wanted,
                        "frame {n}, plane {plane}, {x}, {y}"
                    );
                }
            }
        }
    }
    revontulet_testkit::check_gpu(clip, 0.0);
}

/// Blends show the later one of their pictures.
fn later_picture(frame: usize) -> usize {
    numbers(frame)[1]
}

#[test]
fn blends_become_the_pictures_they_were_made_of() {
    for layout in [PlaneLayout::Grey, PlaneLayout::Yuv420] {
        let source = BlendedSource::Frames(blended(layout));
        let made = matched(layout).deblend(source, marked(is_blend), &without_vinverse());
        check(&made.expect("all fit"), later_picture);
    }
}

/// The first field of a blend has a quarter of the later picture and the second three. Next to the
/// blends, the first field after them and the second before them are clean, and nothing else counts.
#[test]
fn fields_that_are_blended_differently_come_apart() {
    let bobbed = painted(PlaneLayout::Yuv420, FRAMES * 2, |at| {
        let (frame, field) = (at.frame / 2, at.frame % 2);
        if [(1, 0), (4, 1)].contains(&(frame % 5, field)) {
            return 3.0;
        }
        let [one, other] = numbers(frame);
        let part = [0.25, 0.75][field];
        picture(one, at) * (1.0 - part) + picture(other, at) * part
    });
    let source = BlendedSource::Bobbed(bobbed);
    let clip = matched(PlaneLayout::Yuv420);
    let made = clip.deblend(source, marked(is_blend), &without_vinverse());
    check(&made.expect("all fit"), later_picture);
}

#[test]
fn frames_state_what_the_matched_ones_do() {
    let source = blended(PlaneLayout::Grey).set_field_order(FieldOrder::TopFirst);
    let clip = matched(PlaneLayout::Grey).set_field_order(FieldOrder::Progressive);
    let source = BlendedSource::Frames(source);
    let made = clip
        .clone()
        .deblend(source, marked(is_blend), &DeblendSettings::default());
    let made = made.expect("all fit");
    for n in 0..5 {
        let [made, clip] = [&made, &clip]
            .map(|clip| revontulet_testkit::render_frame(clip, n).expect("it renders"));
        assert_eq!(made.properties(), clip.properties(), "frame {n}");
    }
}

#[test]
fn blends_between_scenes_show_a_frame_beside_them() {
    // Both 2 and 3 begin a scene, so 2 shows the frame before it. The others show the one after.
    // Frame 9 is clean, so it stays.
    let mut settings = without_vinverse();
    settings.scene_starts = Some(marked(|n| [2, 3, 7, 9].contains(&n)));
    let clip = blended(PlaneLayout::Grey);
    let source = BlendedSource::Frames(clip.clone());
    let made = clip.deblend(source, marked(is_blend), &settings);
    check(&made.expect("all fit"), |n| match n {
        2 => later_picture(1),
        3 => later_picture(4),
        7 => later_picture(8),
        _ => later_picture(n),
    });
}

/// The last two frames are blends, so one after them is missing. The last frame takes its place.
#[test]
fn a_clip_can_end_with_blends() {
    let value = |frame: usize| [10.0, 20.0, 40.0, 90.0][frame];
    let clip = |paint: fn(usize) -> f32| {
        let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 4, 4);
        let info = ClipInfo::try_new(shape, 4).expect("a valid clip");
        revontulet_testkit::painted_clip(info, FrameProperties::default(), move |at| {
            paint(at.frame)
        })
    };
    let source = clip(value);
    let combed = clip(|frame| if frame >= 2 { 1.0 } else { 0.0 });
    let made = source
        .clone()
        .deblend(BlendedSource::Frames(source), combed, &without_vinverse())
        .expect("all fit");
    let expected = [
        value(0),
        value(1),
        value(2) + value(3) - (value(1) + value(3)) / 2.0,
        // Nothing comes after the last one: 90 + 90 - (40 + 90) / 2.
        value(3) * 2.0 - (value(2) + value(3)) / 2.0,
    ];
    for (n, expected) in expected.into_iter().enumerate() {
        let frame = revontulet_testkit::render_frame(&made, n).expect("it renders");
        let rows = frame.rows::<u8>(0).expect("8 bits");
        let found = rows.flatten().next().copied().expect("a sample");
        assert_eq!(f32::from(found), expected, "frame {n}");
    }
}

#[test]
fn only_calculated_frames_get_vinverse() {
    let clip = blended(PlaneLayout::Grey);
    let combed = marked(is_blend);
    let made = |settings: &DeblendSettings| {
        let source = BlendedSource::Frames(clip.clone());
        let made = clip.clone().deblend(source, combed.clone(), settings);
        made.expect("all fit")
    };
    let plain = made(&without_vinverse());
    let default = made(&DeblendSettings::default());
    let calm = plain.clone().vinverse(&VinverseSettings::default());
    let calm = calm.expect("valid settings");
    for n in 0..FRAMES {
        let expected = if n % 5 == 2 { &calm } else { &plain };
        let [found, expected] = [&default, expected]
            .map(|clip| revontulet_testkit::render_frame(clip, n).expect("it renders"));
        let [found, expected] = [&found, &expected].map(|frame| {
            frame
                .rows::<u8>(0)
                .expect("8 bits")
                .flatten()
                .copied()
                .collect()
        });
        let (found, expected): (Vec<u8>, Vec<u8>) = (found, expected);
        assert_eq!(found, expected, "frame {n}");
    }
}

#[test]
fn a_source_of_another_format_is_refused() {
    let clip = matched(PlaneLayout::Yuv444);
    for source in [blended(PlaneLayout::Rgb), blended(PlaneLayout::Grey)] {
        let source = BlendedSource::Frames(source);
        let made = clip
            .clone()
            .deblend(source, marked(is_blend), &DeblendSettings::default());
        let error = made.expect_err("the colours differ").to_string();
        assert!(
            error.contains("deblend") && error.contains("source"),
            "{error}"
        );
    }
}

#[test]
fn clips_of_another_length_are_refused() {
    let clip = blended(PlaneLayout::Grey);
    let short = || painted(PlaneLayout::Grey, FRAMES - 1, |_| 0.0);
    let same = || BlendedSource::Frames(clip.clone());
    let mut with_scenes = DeblendSettings::default();
    with_scenes.scene_starts = Some(short());
    let plain = DeblendSettings::default();
    for (name, source, combed, settings) in [
        (
            "source",
            BlendedSource::Frames(short()),
            marked(is_blend),
            &plain,
        ),
        (
            "source",
            BlendedSource::Bobbed(clip.clone()),
            marked(is_blend),
            &plain,
        ),
        ("combed", same(), short(), &plain),
        ("scene_starts", same(), marked(is_blend), &with_scenes),
    ] {
        let error = clip
            .clone()
            .deblend(source, combed, settings)
            .expect_err("too short");
        assert!(error.to_string().contains(name), "{name}: {error}");
    }
}
