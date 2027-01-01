//! QTGMC on generated clips, whose true frames are known.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::ColourRange;
use revontulet_api::FieldOrder;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::Rational;
use revontulet_api::SampleFormat;
use revontulet_doubling::DoublingExt;
use revontulet_doubling::FilledRows;
use revontulet_doubling::Nnedi3Neurons;
use revontulet_doubling::Nnedi3Window;
use revontulet_fields::FieldsExt;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::MaskShape;
use revontulet_filters::PlaneFormulas;
use revontulet_scripts::QtgmcBackBlend;
use revontulet_scripts::QtgmcLossless;
use revontulet_scripts::QtgmcNoise;
use revontulet_scripts::QtgmcNoiseRows;
use revontulet_scripts::QtgmcSettings;
use revontulet_scripts::QtgmcSharpenLimit;
use revontulet_scripts::QtgmcSourceMatch;
use revontulet_scripts::RepairDeinterlacedSettings;
use revontulet_scripts::ScriptsExt;
use revontulet_testkit::Position;

const WIDTH: usize = 64;
const HEIGHT: usize = 48;

type Change = fn(&mut QtgmcSettings);

fn repair(qtgmc: &QtgmcSettings) -> RepairDeinterlacedSettings {
    let mut settings = RepairDeinterlacedSettings::default();
    settings.qtgmc = qtgmc.clone();
    settings
}

/// With a small network, as the default one takes long on the CPU.
fn settings(change: Change) -> QtgmcSettings {
    let mut settings = QtgmcSettings::default();
    settings.interpolation.neurons = Nnedi3Neurons::N16;
    settings.interpolation.window = Nnedi3Window::W8H4;
    settings.interpolation.both_networks = false;
    change(&mut settings);
    settings
}

fn noise(settings: &mut QtgmcSettings, change: fn(&mut QtgmcNoise)) {
    let mut noise = QtgmcNoise::default();
    change(&mut noise);
    settings.noise = Some(noise);
}

/// Slanted lines that move to the right by `speed` samples in each frame, from 0 to 1.
fn lines(at: Position, speed: f32) -> f32 {
    let x = at.x as f32 - at.frame as f32 * speed;
    let y = at.y as f32;
    let wave = (x * 0.45 + y * 0.8).sin() + (x * 0.21 - y * 0.37).cos();
    let part = if at.plane == 0 { 0.2 } else { 0.1 };
    0.5 + part * wave
}

fn clip(sample: SampleFormat, layout: PlaneLayout, frames: usize, speed: f32) -> Clip {
    let shape = FrameShape::new(sample, layout, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, frames).expect("a valid clip");
    let mut properties = FrameProperties::default();
    properties.colour.range = ColourRange::Limited;
    properties.duration = Some(Rational::new(1, 50));
    let is_float = sample == SampleFormat::F32;
    revontulet_testkit::painted_clip(info, properties, move |at| {
        let part = lines(at, speed);
        match at.plane {
            _ if !is_float => (16.0 + 219.0 * part).round(),
            0 => part,
            _ => part - 0.5,
        }
    })
}

/// Moving lines with grain that is another one in each frame.
fn grainy(frames: usize) -> Clip {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, frames).expect("a valid clip");
    revontulet_testkit::painted_clip(info, FrameProperties::default(), |at| {
        let grain = (at.x * 7919 + at.y * 104_729 + at.frame * 1_299_709) % 211 % 13;
        (lines(at, 1.0) * 219.0 + 10.0 + grain as f32).round()
    })
}

/// Takes one field of each frame.
fn interlaced(clip: Clip, order: FieldOrder) -> Clip {
    let fields = clip.separate_fields(order).expect("two fields fit");
    let fields = fields.select_every(4, &[0, 3]).expect("valid");
    fields.weave_fields(order).expect("two fields for each")
}

fn render(clip: &Clip, n: usize) -> Frame {
    revontulet_testkit::render_frame(clip, n).expect("it renders")
}

/// The mean difference of the brightness, without the edges.
fn distance(a: &Frame, b: &Frame) -> f32 {
    let (mut sum, mut count) = (0.0, 0.0);
    let rows = a.rows::<u8>(0).expect("8 bits");
    let rows = rows.zip(b.rows::<u8>(0).expect("8 bits"));
    for (a, b) in rows.skip(8).take(HEIGHT - 16) {
        for (&a, &b) in a.iter().zip(b).skip(8).take(WIDTH - 16) {
            sum += f32::from(a.abs_diff(b));
            count += 1.0;
        }
    }
    sum / count
}

fn bobbed(clip: Clip, order: FieldOrder) -> Clip {
    let settings = settings(|_| ()).interpolation;
    let rows = FilledRows::of_both_fields(order);
    let bobbed = clip.set_field_order(order).nnedi3(rows, &settings);
    bobbed.expect("valid settings")
}

/// The rows that are filled in change from frame to frame, though nothing moves.
#[test]
fn shimmer_goes() {
    for order in [FieldOrder::TopFirst, FieldOrder::BottomFirst] {
        let truth = clip(SampleFormat::U8, PlaneLayout::Grey, 12, 0.0);
        let source = interlaced(truth.clone(), order);
        let shimmer = |clip: &Clip| distance(&render(clip, 5), &render(clip, 6));
        let bobbed = bobbed(source.clone(), order);
        let before = shimmer(&bobbed);
        let made = source.qtgmc(order, &settings(|_| ()));
        let made = made.expect("valid settings");
        let after = shimmer(&made);
        assert!(after < before / 3.0, "{order:?}: {after}, {before} before");
        let truth = render(&truth, 5);
        // Sharpening goes beyond the truth, but not far.
        let error = distance(&render(&made, 5), &truth);
        let error_before = distance(&render(&bobbed, 5), &truth);
        assert!(
            error < 2.0 * error_before,
            "{order:?}: {error}, {error_before} before"
        );
    }
}

#[test]
fn moving_things_stay_in_their_place() {
    let truth = clip(SampleFormat::U8, PlaneLayout::Yuv420, 12, 1.0);
    let order = FieldOrder::TopFirst;
    let source = interlaced(truth.clone(), order);
    let changes: [Change; 3] = [
        |_| (),
        |settings| settings.source_match = QtgmcSourceMatch::Twice,
        |settings| settings.lossless = QtgmcLossless::AtTheEnd,
    ];
    for change in changes {
        let settings = settings(change);
        let made = source.clone().qtgmc(order, &settings);
        let made = render(&made.expect("valid settings"), 5);
        let error = distance(&made, &render(&truth, 5));
        let moved = distance(&made, &render(&truth, 6));
        assert!(error < 4.0, "{error} from the truth with {settings:?}");
        assert!(
            error < moved / 2.0,
            "{error}, and {moved} from the next frame"
        );
    }
}

#[test]
fn every_field_becomes_a_frame() {
    let source = interlaced(
        clip(SampleFormat::U8, PlaneLayout::Yuv420, 8, 1.0),
        FieldOrder::TopFirst,
    );
    assert_eq!(source.info().frame_count, 4);
    let made = source
        .clone()
        .qtgmc(FieldOrder::TopFirst, &settings(|_| ()));
    let made = made.expect("valid settings");
    assert_eq!(made.info().frame_count, 8);
    let (before, after) = (render(&source, 1), render(&made, 2));
    assert_eq!(after.properties().field_order, FieldOrder::Progressive);
    assert_eq!(before.properties().duration, Some(Rational::new(1, 50)));
    assert_eq!(after.properties().duration, Some(Rational::new(1, 100)));
    assert_eq!(after.properties().colour, before.properties().colour);
}

#[test]
fn lossless_keeps_the_rows_of_the_source() {
    let changes: [Change; 2] = [
        |settings| settings.lossless = QtgmcLossless::AtTheEnd,
        |settings| {
            settings.lossless = QtgmcLossless::AtTheEnd;
            noise(settings, |noise| noise.part_at_the_end = 1.0);
        },
    ];
    for (order, change) in [
        (FieldOrder::TopFirst, changes[0]),
        (FieldOrder::BottomFirst, changes[0]),
        (FieldOrder::BottomFirst, changes[1]),
    ] {
        let truth = clip(SampleFormat::U8, PlaneLayout::Yuv420, 8, 1.0);
        let settings = settings(change);
        let made = interlaced(truth.clone(), order).qtgmc(order, &settings);
        let made = made.expect("valid settings");
        for n in [2, 3] {
            let (made, truth) = (render(&made, n), render(&truth, n));
            let own = (n + usize::from(order == FieldOrder::BottomFirst)) % 2;
            for plane in 0..3 {
                let made: Vec<_> = made.rows::<u8>(plane).expect("8 bits").collect();
                let truth: Vec<_> = truth.rows::<u8>(plane).expect("8 bits").collect();
                for row in (own..made.len()).step_by(2) {
                    assert_eq!(
                        made[row], truth[row],
                        "{order:?}, frame {n}, plane {plane}, row {row}"
                    );
                }
            }
        }
    }
}

/// Each scene has to look as if the other one were not there.
#[test]
fn another_scene_changes_nothing() {
    let order = FieldOrder::TopFirst;
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, WIDTH, HEIGHT);
    let scene = |offset: usize| {
        let info = ClipInfo::try_new(shape, 6).expect("a valid clip");
        let clip =
            revontulet_testkit::painted_clip(info, FrameProperties::default(), move |mut at| {
                at.x += offset;
                let sample = lines(at, 1.0) * 100.0;
                if offset == 0 { sample } else { sample + 140.0 }
            });
        interlaced(clip, order)
    };
    let (first, second) = (scene(0), scene(31));
    let joined = first.clone().splice([second.clone()]).expect("one format");
    let [first, second, joined] = [first, second, joined].map(|clip| {
        let made = clip.qtgmc(order, &settings(|_| ()));
        made.expect("valid settings")
    });
    for n in 0..12 {
        let alone = if n < 6 {
            render(&first, n)
        } else {
            render(&second, n - 6)
        };
        let difference = distance(&render(&joined, n), &alone);
        assert!(difference < 0.05, "frame {n} differs by {difference}");
    }
}

/// Things as large as this are no shimmer.
#[test]
fn flicker_of_whole_areas_stays() {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, 8).expect("a valid clip");
    let truth = revontulet_testkit::painted_clip(info, FrameProperties::default(), |at| {
        if at.frame / 2 % 2 == 0 { 100.0 } else { 103.0 }
    });
    let made = interlaced(truth.clone(), FieldOrder::TopFirst);
    let made = made.qtgmc(
        FieldOrder::TopFirst,
        &settings(|settings| settings.smooth_difference = 5000.0),
    );
    let made = made.expect("valid settings");
    for n in 2..6 {
        let error = distance(&render(&made, n), &render(&truth, n));
        assert!(error < 0.1, "frame {n} is {error} from the truth");
    }
}

#[test]
fn the_last_limit_holds_the_result() {
    let order = FieldOrder::TopFirst;
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, 8).expect("a valid clip");
    let bars = revontulet_testkit::painted_clip(info, FrameProperties::default(), |at| {
        if at.y / 4 % 2 == 0 { 100.0 } else { 140.0 }
    });
    let source = interlaced(bars, order);
    let made = source.clone().qtgmc(
        order,
        &settings(|settings| {
            settings.sharpness = Some(2.0);
            settings.limit = Some(QtgmcSharpenLimit::Around);
            settings.limits_last = true;
            settings.back_blend = QtgmcBackBlend::Off;
        }),
    );
    let made = render(&made.expect("valid settings"), 4);
    let bobbed = bobbed(source, order);
    let least = bobbed
        .clone()
        .shrink(1, MaskShape::Square)
        .expect("a valid radius");
    let most = bobbed.grow(1, MaskShape::Square).expect("a valid radius");
    let [least, most] = [least, most].map(|clip| render(&clip, 4));
    let rows = made.rows::<u8>(0).expect("8 bits");
    let least = least.rows::<u8>(0).expect("8 bits");
    let most = most.rows::<u8>(0).expect("8 bits");
    for (y, ((row, least), most)) in rows.zip(least).zip(most).enumerate() {
        for (x, sample) in row.iter().enumerate() {
            let limits = least[x]..=most[x];
            assert!(limits.contains(sample), "{x}, {y}: {sample}, {limits:?}");
        }
    }
}

#[test]
fn every_setting_does_something() {
    let changes: [(&str, Change, Change); 22] = [
        (
            "range",
            |_| (),
            |settings| settings.range = ColourRange::Full,
        ),
        (
            "smooth_frames",
            |_| (),
            |settings| settings.smooth_frames = 1,
        ),
        (
            "smooth_difference",
            |_| (),
            |settings| settings.smooth_difference = 50.0,
        ),
        (
            "sharpness",
            |_| (),
            |settings| settings.sharpness = Some(0.5),
        ),
        (
            "margin",
            |_| (),
            |settings| settings.sharpness_margin = None,
        ),
        ("thinning", |_| (), |settings| settings.thinning = 0.5),
        (
            "back_blend",
            |_| (),
            |settings| settings.back_blend = QtgmcBackBlend::Off,
        ),
        (
            "limit",
            |_| (),
            |settings| settings.limit = Some(QtgmcSharpenLimit::Off),
        ),
        (
            "limits_last",
            |_| (),
            |settings| settings.limits_last = true,
        ),
        ("limit_radius", |_| (), |settings| settings.limit_radius = 2),
        ("final_frames", |_| (), |settings| settings.final_frames = 0),
        (
            "final_difference",
            |_| (),
            |settings| settings.final_difference = 1000.0,
        ),
        ("noise", |_| (), |settings| noise(settings, |_| ())),
        (
            "is_along_motion",
            |settings| noise(settings, |_| ()),
            |settings| noise(settings, |noise| noise.is_along_motion = false),
        ),
        (
            "cleans_source",
            |settings| noise(settings, |_| ()),
            |settings| noise(settings, |noise| noise.cleans_source = true),
        ),
        (
            "from the next field",
            |settings| noise(settings, |_| ()),
            |settings| noise(settings, |noise| noise.rows = QtgmcNoiseRows::FromNextField),
        ),
        (
            "interpolated",
            |settings| noise(settings, |_| ()),
            |settings| noise(settings, |noise| noise.rows = QtgmcNoiseRows::Interpolated),
        ),
        (
            "is_steady",
            |settings| noise(settings, |_| ()),
            |settings| noise(settings, |noise| noise.is_steady = false),
        ),
        (
            "part_before_last_mean",
            |settings| noise(settings, |_| ()),
            |settings| noise(settings, |noise| noise.part_before_last_mean = 0.5),
        ),
        (
            "matched",
            |_| (),
            |settings| settings.source_match = QtgmcSourceMatch::Once,
        ),
        (
            "matched twice",
            |settings| settings.source_match = QtgmcSourceMatch::Once,
            |settings| settings.source_match = QtgmcSourceMatch::Twice,
        ),
        (
            "matched three times",
            |settings| settings.source_match = QtgmcSourceMatch::Twice,
            |settings| settings.source_match = QtgmcSourceMatch::ThreeTimes,
        ),
    ];
    let order = FieldOrder::TopFirst;
    let source = interlaced(grainy(8), order);
    for (name, before, after) in changes {
        let [before, after] = [before, after].map(|change| {
            let made = source.clone().qtgmc(order, &settings(change));
            render(&made.expect("valid settings"), 4)
        });
        assert!(distance(&before, &after) > 0.001, "{name} does nothing");
    }
}

/// The rows of a cleaned source are in the same places, and its frames state the same.
#[test]
fn a_cleaned_source_keeps_its_rows_and_times() {
    for order in [FieldOrder::TopFirst, FieldOrder::BottomFirst] {
        // Lines so thin that a row in the place of another shows.
        let info = clip(SampleFormat::U8, PlaneLayout::Grey, 8, 0.0);
        let info = info.info().clone();
        let mut properties = FrameProperties::default();
        properties.duration = Some(Rational::new(1, 50));
        let truth = revontulet_testkit::painted_clip(info, properties, |at| {
            100.0 + 25.0 * (at.y * 5 % 7) as f32
        });
        let source = interlaced(truth, order);
        let [plain, cleaned] = [false, true].map(|cleans| {
            let mut settings = settings(|settings| settings.lossless = QtgmcLossless::AtTheEnd);
            if cleans {
                noise(&mut settings, |noise| noise.cleans_source = true);
            }
            let made = source.clone().qtgmc(order, &settings);
            render(&made.expect("valid settings"), 5)
        });
        let difference = distance(&plain, &cleaned);
        assert!(difference < 1.0, "{order:?}: {difference}");
        assert_eq!(plain.properties(), cleaned.properties(), "{order:?}");
    }
}

/// The noise that is left: how much a clip differs from the same scene without any.
#[test]
fn noise_comes_back_or_goes() {
    let order = FieldOrder::TopFirst;
    let clean = clip(SampleFormat::U8, PlaneLayout::Grey, 12, 0.0);
    let grain = |at: Position| {
        // The bits of a number that has little to do with those next to it.
        let mut bits = (at.x + at.y * 251 + at.frame * 65_537) as u32;
        for _ in 0..3 {
            bits = (bits ^ bits >> 15).wrapping_mul(0x2c1b_3c6d);
        }
        (bits >> 16) as f32 / 65_536.0 * 12.0 - 6.0
    };
    let noisy = revontulet_testkit::painted_clip(
        clean.info().clone(),
        FrameProperties::default(),
        move |at| (16.0 + 219.0 * lines(at, 0.0) + grain(at)).round(),
    );
    let noise_left = |change: Change| {
        let made = |clip: &Clip| {
            let made = interlaced(clip.clone(), order).qtgmc(order, &settings(change));
            render(&made.expect("valid settings"), 6)
        };
        // Both are as sharp, so only the noise is left.
        distance(&made(&noisy), &made(&clean))
    };
    let usual = noise_left(|_| ());
    let with_all = noise_left(|settings| {
        noise(settings, |noise| {
            noise.part_at_the_end = 1.0;
        });
    });
    let early = noise_left(|settings| {
        noise(settings, |noise| {
            noise.part_at_the_end = 0.0;
            noise.part_before_last_mean = 1.0;
        });
    });
    let cleaned = noise_left(|settings| {
        noise(settings, |noise| {
            noise.part_at_the_end = 0.0;
            noise.cleans_source = true;
        });
    });
    println!("{usual}, all back {with_all}, early {early}, cleaned {cleaned}");
    assert!(with_all > 1.2 * usual, "{with_all}, {usual} without");
    assert!(early > 1.1 * usual, "{early}, {usual} without");
    assert!(cleaned < 0.8 * usual, "{cleaned}, {usual} without");
}

/// Without smoothing there are no combs to remove.
#[test]
fn lossless_changes_nothing_if_nothing_was_smoothed() {
    let order = FieldOrder::TopFirst;
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, 6).expect("a valid clip");
    // Between them, two filled in rows in a row go beyond those around.
    let bars = revontulet_testkit::painted_clip(info, FrameProperties::default(), |at| {
        if at.y / 6 % 2 == 0 { 60.0 } else { 200.0 }
    });
    let source = interlaced(bars, order);
    let made = source.clone().qtgmc(
        order,
        &settings(|settings| {
            settings.smooth_frames = 0;
            settings.final_frames = 0;
            settings.lossless = QtgmcLossless::AtTheEnd;
        }),
    );
    let made = render(&made.expect("valid settings"), 3);
    assert!(
        distance(&made, &render(&bobbed(source, order), 3)) == 0.0,
        "it differs"
    );
}

/// Brings the rows of the source closer, as they are in its place before sharpening.
#[test]
fn lossless_before_sharpening_is_closer_to_the_source() {
    let order = FieldOrder::TopFirst;
    let truth = grainy(8);
    let source = interlaced(truth.clone(), order);
    let [before, after] = [QtgmcLossless::Off, QtgmcLossless::BeforeSharpening].map(|lossless| {
        let mut settings = settings(|_| ());
        settings.lossless = lossless;
        let made = source.clone().qtgmc(order, &settings);
        distance(
            &render(&made.expect("valid settings"), 4),
            &render(&truth, 4),
        )
    });
    assert!(after < 0.97 * before, "{after}, {before} without");
}

/// Every row of the first field twice in the first frame, and so on: the worst deinterlacer.
fn doubled_rows(clip: Clip, order: FieldOrder) -> Clip {
    let first = if order == FieldOrder::TopFirst { 0 } else { 1 };
    let info = clip.info().clone();
    let sources: Vec<Frame> = (0..info.frame_count).map(|n| render(&clip, n)).collect();
    let is_float = info.sample == SampleFormat::F32;
    let properties = sources[0].properties().clone();
    revontulet_testkit::painted_clip(info, properties, move |at| {
        let row = at.y / 2 * 2 + (at.frame + first) % 2;
        if is_float {
            sources[at.frame]
                .rows::<f32>(at.plane)
                .expect("floats")
                .nth(row)
                .expect("a row")[at.x]
        } else {
            f32::from(
                sources[at.frame]
                    .rows::<u8>(at.plane)
                    .expect("8 bits")
                    .nth(row)
                    .expect("a row")[at.x],
            )
        }
    })
}

#[test]
fn bad_deinterlacing_is_repaired() {
    for (order, wrong) in [
        (FieldOrder::TopFirst, FieldOrder::BottomFirst),
        (FieldOrder::BottomFirst, FieldOrder::TopFirst),
    ] {
        // An odd number of frames, whose last one has no partner.
        // Faster, the search mistakes the doubled rows of such fine lines for motion.
        let truth = clip(SampleFormat::U8, PlaneLayout::Yuv420, 9, 0.5);
        let bad = doubled_rows(truth.clone(), order);
        // Many such clips still state that they are interlaced.
        let source = bad.clone().set_field_order(FieldOrder::TopFirst);
        let repaired = |order| {
            let made = source
                .clone()
                .repair_deinterlaced(order, &repair(&settings(|_| ())));
            made.expect("valid settings")
        };
        let made = repaired(order);
        assert_eq!(made.info(), truth.info(), "it stays the same kind of clip");
        for n in [0, 4, 5, 8] {
            let expected = render(&truth, n);
            let found = render(&made, n);
            let [before, after, wrong] =
                [&bad, &made, &repaired(wrong)].map(|clip| distance(&render(clip, n), &expected));
            assert!(
                after < 0.65 * before,
                "{order:?}, frame {n}: {after}, {before} before"
            );
            // The last frame has too little around it to tell.
            assert!(
                n == 8 || wrong > 1.3 * after,
                "{order:?}, frame {n}: {after}, but {wrong} with the wrong order"
            );
            let properties = found.properties();
            assert_eq!(
                properties.duration,
                Some(Rational::new(1, 50)),
                "its time stays"
            );
            assert_eq!(
                properties.field_order,
                FieldOrder::Progressive,
                "full frames"
            );
        }
    }
}

#[test]
fn a_single_frame_is_repaired() {
    let order = FieldOrder::TopFirst;
    let truth = clip(SampleFormat::U8, PlaneLayout::Yuv420, 1, 1.0);
    let bad = doubled_rows(truth, order);
    let made = bad.repair_deinterlaced(order, &repair(&settings(|_| ())));
    let made = made.expect("valid settings");
    assert_eq!(made.info().frame_count, 1, "as many frames as before");
    render(&made, 0);
}

/// Frames from different fields have combs against each other, which must not look like motion.
#[test]
fn a_still_picture_is_repaired() {
    let order = FieldOrder::TopFirst;
    let truth = clip(SampleFormat::U8, PlaneLayout::Grey, 8, 0.0);
    let bad = doubled_rows(truth.clone(), order);
    let made = bad
        .clone()
        .repair_deinterlaced(order, &repair(&settings(|_| ())));
    let made = made.expect("valid settings");
    let [before, after] = [&bad, &made].map(|clip| distance(&render(clip, 4), &render(&truth, 4)));
    assert!(after < 0.6 * before, "{after}, {before} before");
}

#[test]
fn matching_brings_full_frames_closer_to_the_source() {
    let source = grainy(8);
    let far = |change: Change| {
        let made = source.clone().remove_shimmer(&settings(change));
        let made = made.expect("valid settings");
        distance(&render(&made, 4), &render(&source, 4))
    };
    let without = far(|settings| settings.sharpness = Some(0.0));
    let once = far(|settings| settings.source_match = QtgmcSourceMatch::Once);
    let twice = far(|settings| settings.source_match = QtgmcSourceMatch::Twice);
    // Grain that is new in each frame only comes back in part.
    assert!(once < 0.99 * without, "{once}, {without} without");
    assert!(twice < 0.98 * once, "{twice}, {once} the first time");
}

/// Without any mean, only the mask chooses between the frames and the rows that are filled in.
#[test]
fn only_what_differs_is_filled_in_anew() {
    let order = FieldOrder::BottomFirst;
    let only_mask: Change = |settings| {
        settings.smooth_frames = 0;
        settings.final_frames = 0;
    };
    let check = |source: &Clip, n: usize, difference: f32, expected: &Clip| {
        let mut settings = repair(&settings(only_mask));
        settings.difference = difference;
        let made = source.clone().repair_deinterlaced(order, &settings);
        let made = render(&made.expect("valid settings"), n);
        let mut properties = render(source, n).properties().clone();
        properties.field_order = FieldOrder::Progressive;
        assert_eq!(
            made.properties(),
            &properties,
            "a frame states what it did before"
        );
        let found = distance(&made, &render(expected, n));
        assert!(
            found == 0.0,
            "frame {n}, {difference}: {found} from what it should be"
        );
    };
    let still = clip(SampleFormat::U8, PlaneLayout::Grey, 6, 0.0);
    let filled = bobbed(interlaced(still.clone(), order), order);
    assert!(
        distance(&render(&still, 3), &render(&filled, 3)) > 0.05,
        "it tells them apart"
    );
    check(&still, 3, 80.0, &still);
    check(&still, 3, 0.0, &filled);
    // The last frame does not differ from the one before.
    check(&still, 5, 80.0, &still);
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, 6).expect("a valid clip");
    let changing =
        revontulet_testkit::painted_clip(info.clone(), FrameProperties::default(), |at| {
            let step = if at.frame < 4 { 0.0 } else { 3.0 };
            (100.0 + 60.0 * lines(at, 0.0) + step).round()
        });
    // Only the next frame differs, by 3 steps in each sample.
    check(
        &changing,
        3,
        80.0,
        &bobbed(interlaced(changing.clone(), order), order),
    );
    // A frame that is a scene of its own, with nothing to compare it with.
    let alone = revontulet_testkit::painted_clip(info, FrameProperties::default(), |at| {
        let part = lines(at, 0.0) * 60.0;
        (if at.frame == 3 {
            30.0 + part
        } else {
            230.0 - part
        })
        .round()
    });
    check(
        &alone,
        3,
        80.0,
        &bobbed(interlaced(alone.clone(), order), order),
    );
}

/// The last frame of a scene has no next one to tell what is wrong with it.
#[test]
fn the_ends_of_scenes_are_repaired() {
    let order = FieldOrder::TopFirst;
    let scene = || clip(SampleFormat::U8, PlaneLayout::Grey, 6, 0.5);
    let dark = Formula::clip(0) * 0.4;
    let dark = scene().calculate([], &PlaneFormulas::all(dark));
    let truth = scene().splice([dark.expect("a valid formula")]);
    let truth = truth.expect("clips of one kind");
    let bad = doubled_rows(truth.clone(), order);
    // Only the mask chooses.
    let settings = settings(|settings| {
        settings.smooth_frames = 0;
        settings.final_frames = 0;
    });
    let made = bad.clone().repair_deinterlaced(order, &repair(&settings));
    let made = made.expect("valid settings");
    for n in [4, 5, 6, 10, 11] {
        let [before, after] =
            [&bad, &made].map(|clip| distance(&render(clip, n), &render(&truth, n)));
        assert!(after < 0.6 * before, "frame {n}: {after}, {before} before");
    }
}

#[test]
fn repair_keeps_the_good_rows() {
    let order = FieldOrder::BottomFirst;
    let bad = doubled_rows(clip(SampleFormat::U8, PlaneLayout::Grey, 8, 1.0), order);
    let changes: [(&str, Change); 2] = [
        ("lossless", |settings| {
            settings.lossless = QtgmcLossless::AtTheEnd
        }),
        ("matched as well", |settings| {
            settings.lossless = QtgmcLossless::AtTheEnd;
            settings.source_match = QtgmcSourceMatch::Twice;
        }),
    ];
    for (name, change) in changes {
        let made = bad
            .clone()
            .repair_deinterlaced(order, &repair(&settings(change)));
        let made = made.expect("valid settings");
        for n in [3, 4] {
            let (made, source) = (render(&made, n), render(&bad, n));
            let rows = made.rows::<u8>(0).expect("8 bits");
            let rows = rows.zip(source.rows::<u8>(0).expect("8 bits")).enumerate();
            let mut changed = [0, 0];
            for (y, (made, source)) in rows {
                changed[(y + n + 1) % 2] += usize::from(made != source);
            }
            assert_eq!(changed[0], 0, "{name}, frame {n}: the good rows stay");
            assert!(changed[1] > 20, "{name}, frame {n}: {changed:?}");
        }
    }
}

#[test]
fn full_frames_stop_shimmering() {
    let order = FieldOrder::TopFirst;
    let truth = clip(SampleFormat::U8, PlaneLayout::Yuv420, 12, 0.0);
    let source = bobbed(interlaced(truth.clone(), order), order);
    let source = source.set_field_order(FieldOrder::Progressive);
    let made = source.clone().remove_shimmer(&settings(|_| ()));
    let made = made.expect("valid settings");
    assert_eq!(made.info(), source.info(), "it stays the same kind of clip");
    let shimmer = |clip: &Clip| distance(&render(clip, 5), &render(clip, 6));
    let (before, after) = (shimmer(&source), shimmer(&made));
    assert!(after < 0.05 * before, "{after}, {before} before");
    // The same steps on the same frames as from the fields.
    let settings = settings(|_| ());
    let from_fields = interlaced(truth, order).qtgmc(order, &settings);
    let from_fields = from_fields.expect("valid settings");
    let found = distance(&render(&made, 5), &render(&from_fields, 5));
    assert!(found < 0.01, "{found} from what comes of the fields");

    let fields = source.set_field_order(FieldOrder::TopFirst);
    let made = fields.remove_shimmer(&settings).expect("valid settings");
    let error = revontulet_testkit::render_frame(&made, 5).expect_err("interlaced frames");
    let error = error.to_string();
    assert!(error.contains("interlaced"), "{error}");
}

/// Nothing is lost if noise is taken out, and all of it is put back.
#[test]
fn full_frames_keep_their_noise() {
    let source = grainy(6);
    let mut settings = settings(|settings| {
        settings.smooth_frames = 0;
        settings.final_frames = 0;
        noise(settings, |noise| {
            noise.cleans_source = true;
            noise.is_steady = false;
            noise.part_at_the_end = 1.0;
        });
    });
    let order = FieldOrder::TopFirst;
    let far = |settings: &QtgmcSettings| {
        let steady = source.clone().remove_shimmer(settings);
        let mut repairs = repair(settings);
        // So high that the mask takes nearly nothing from the filled in rows.
        repairs.difference = 16_384.0;
        let repaired = source.clone().repair_deinterlaced(order, &repairs);
        [steady, repaired].map(|clip| {
            let clip = clip.expect("valid settings");
            distance(&render(&clip, 3), &render(&source, 3))
        })
    };
    let kept = far(&settings);
    let noise = settings.noise.as_mut().expect("it has noise");
    noise.part_at_the_end = 0.0;
    let cleaned = far(&settings);
    assert!(kept.iter().all(|&far| far < 0.1), "all is back: {kept:?}");
    assert!(cleaned.iter().all(|&far| far > 0.4), "gone: {cleaned:?}");
}

#[test]
fn the_gpu_does_the_same() {
    let changes: [Change; 11] = [
        |_| (),
        |settings| noise(settings, |noise| noise.part_before_last_mean = 0.5),
        |settings| {
            noise(settings, |noise| {
                noise.cleans_source = true;
                noise.rows = QtgmcNoiseRows::FromNextField;
            });
        },
        |settings| {
            noise(settings, |noise| {
                noise.rows = QtgmcNoiseRows::Interpolated;
                noise.is_steady = false;
                noise.is_along_motion = false;
            });
        },
        |settings| settings.source_match = QtgmcSourceMatch::ThreeTimes,
        |settings| settings.lossless = QtgmcLossless::BeforeSharpening,
        |settings| settings.lossless = QtgmcLossless::AtTheEnd,
        |settings| {
            settings.limit = Some(QtgmcSharpenLimit::Around);
            settings.limit_radius = 2;
            settings.limit_margin = 1.0;
            settings.back_blend = QtgmcBackBlend::AfterLimit;
        },
        |settings| {
            settings.limits_last = true;
            settings.limit_radius = 3;
            settings.back_blend = QtgmcBackBlend::BeforeLimit;
        },
        |settings| {
            settings.thinning = 0.5;
            settings.sharpness_margin = None;
            settings.smooth_frames = 3;
            settings.final_frames = 3;
        },
        |settings| {
            settings.smooth_frames = 0;
            settings.final_frames = 0;
            settings.limit = Some(QtgmcSharpenLimit::Off);
            settings.back_blend = QtgmcBackBlend::Off;
        },
    ];
    let formats = [
        (SampleFormat::U8, PlaneLayout::Yuv420, 2.0, &changes[..]),
        (SampleFormat::F32, PlaneLayout::Yuv444, 5e-3, &changes[..2]),
    ];
    for (sample, layout, tolerance, changes) in formats {
        let source = interlaced(clip(sample, layout, 6, 1.5), FieldOrder::TopFirst);
        for change in changes {
            let made = source
                .clone()
                .qtgmc(FieldOrder::TopFirst, &settings(*change));
            revontulet_testkit::check_gpu(&made.expect("valid settings"), tolerance);
        }
        let source = doubled_rows(clip(sample, layout, 6, 1.5), FieldOrder::TopFirst);
        for change in &changes[..2] {
            let settings = settings(*change);
            let repaired = source
                .clone()
                .repair_deinterlaced(FieldOrder::TopFirst, &repair(&settings));
            revontulet_testkit::check_gpu(&repaired.expect("valid settings"), tolerance);
            let steady = source.clone().remove_shimmer(&settings);
            revontulet_testkit::check_gpu(&steady.expect("valid settings"), tolerance);
        }
    }
}

#[test]
fn settings_that_would_do_nothing_are_refused() {
    let source = clip(SampleFormat::U8, PlaneLayout::Grey, 2, 0.0);
    let order = FieldOrder::TopFirst;
    let other_rows = settings(|settings| {
        noise(settings, |noise| noise.rows = QtgmcNoiseRows::FromNextField);
    });
    let lossless = settings(|settings| settings.lossless = QtgmcLossless::AtTheEnd);
    assert!(
        source.clone().qtgmc(order, &other_rows).is_ok(),
        "it has use"
    );
    for (name, made) in [
        ("lossless", source.clone().remove_shimmer(&lossless)),
        ("noise.rows", source.clone().remove_shimmer(&other_rows)),
        (
            "noise.rows",
            source
                .clone()
                .repair_deinterlaced(order, &repair(&other_rows)),
        ),
    ] {
        let error = made.expect_err(name).to_string();
        assert!(error.contains(name), "{error}");
    }
    for difference in [-1.0, 0.0005, 16_385.0, f32::NAN] {
        let mut settings = RepairDeinterlacedSettings::default();
        settings.difference = difference;
        let error = source.clone().repair_deinterlaced(order, &settings);
        let error = error.expect_err("out of range").to_string();
        assert!(error.contains("invalid difference"), "{error}");
    }
}

#[test]
fn what_cannot_be_done_is_refused() {
    let source = clip(SampleFormat::U8, PlaneLayout::Yuv420, 2, 0.0);
    let changes: [(&str, Change); 16] = [
        ("smooth_frames", |settings| settings.smooth_frames = 4),
        ("final_frames", |settings| settings.final_frames = 4),
        ("limit_radius", |settings| settings.limit_radius = 0),
        ("limit_margin", |settings| settings.limit_margin = -1.0),
        ("sharpness", |settings| settings.sharpness = Some(f32::NAN)),
        ("sharpness_margin", |settings| {
            settings.sharpness_margin = Some(256.0)
        }),
        ("thinning", |settings| settings.thinning = 1.5),
        ("smooth_difference", |settings| {
            settings.smooth_difference = -1.0
        }),
        ("final_difference", |settings| {
            settings.final_difference = f32::NAN
        }),
        ("range", |settings| {
            settings.range = ColourRange::Unspecified;
        }),
        ("source_match", |settings| {
            settings.source_match = QtgmcSourceMatch::Once;
            settings.smooth_frames = 0;
        }),
        ("part_before_last_mean", |settings| {
            noise(settings, |noise| noise.part_before_last_mean = 2.5);
        }),
        ("part_at_the_end", |settings| {
            noise(settings, |noise| noise.part_at_the_end = f32::NAN);
        }),
        ("noise", |settings| {
            noise(settings, |noise| noise.part_at_the_end = 0.0);
        }),
        ("overlap", |settings| {
            noise(settings, |noise| noise.denoiser.overlap = 16);
        }),
        ("frames", |settings| {
            noise(settings, |noise| noise.denoiser.frames = 7);
        }),
    ];
    for (name, change) in changes {
        let error = source
            .clone()
            .qtgmc(FieldOrder::TopFirst, &settings(change));
        let error = error.expect_err(name).to_string();
        assert!(error.contains(name), "{error}");
    }
    let error = source
        .clone()
        .repair_deinterlaced(FieldOrder::Progressive, &repair(&settings(|_| ())));
    let error = error.expect_err("no fields").to_string();
    assert!(
        error.contains("repair_deinterlaced: invalid order"),
        "{error}"
    );
    let error = source.qtgmc(FieldOrder::Progressive, &settings(|_| ()));
    let error = error.expect_err("no fields").to_string();
    assert!(error.contains("order"), "{error}");
    for (layout, height) in [(PlaneLayout::Rgb, 48), (PlaneLayout::Yuv420, 46)] {
        let shape = FrameShape::new(SampleFormat::U8, layout, 64, height);
        let info = ClipInfo::try_new(shape, 2).expect("a valid clip");
        let source = revontulet_testkit::painted_clip(info, FrameProperties::default(), |_| 0.0);
        let made = source.qtgmc(FieldOrder::TopFirst, &settings(|_| ()));
        assert!(made.is_err(), "{layout:?} with {height} rows");
    }
    // Even if no step needs the motion.
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Rgb, 64, 48);
    let info = ClipInfo::try_new(shape, 2).expect("a valid clip");
    let source = revontulet_testkit::painted_clip(info, FrameProperties::default(), |_| 0.0);
    let settings = settings(|settings| {
        settings.smooth_frames = 0;
        settings.final_frames = 0;
    });
    assert!(source.remove_shimmer(&settings).is_err(), "it is RGB");
}
