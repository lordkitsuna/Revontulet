//! Formulas.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FieldOrder;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::SampleRead;
use revontulet_testkit::Position;

const SIZE: [usize; 2] = [150, 20];

fn info(sample: SampleFormat, layout: PlaneLayout) -> ClipInfo {
    let shape = FrameShape::new(sample, layout, SIZE[0], SIZE[1]);
    ClipInfo::try_new(shape, 4).expect("a valid clip")
}

fn painted(
    sample: SampleFormat,
    layout: PlaneLayout,
    paint: impl Fn(Position) -> f32 + Send + Sync + 'static,
) -> Clip {
    revontulet_testkit::painted_clip(info(sample, layout), FrameProperties::default(), paint)
}

/// Rows of a plane, after checking that the GPU makes the same.
fn made(clip: &Clip, n: usize, plane: usize) -> Vec<Vec<f32>> {
    let tolerance = match clip.info().sample {
        SampleFormat::F32 => 1e-4,
        _ => 1.0,
    };
    revontulet_testkit::check_gpu(clip, tolerance);
    let frame = revontulet_testkit::render_frame(clip, n).expect("it renders");
    match clip.info().sample {
        SampleFormat::U8 => rows::<u8>(&frame, plane),
        SampleFormat::F32 => rows::<f32>(&frame, plane),
        _ => rows::<u16>(&frame, plane),
    }
}

fn rows<T: revontulet_api::Sample + Into<f32>>(frame: &Frame, plane: usize) -> Vec<Vec<f32>> {
    let rows = frame.rows::<T>(plane).expect("the plane has this type");
    rows.map(|row| row.iter().map(|&at| at.into()).collect())
        .collect()
}

/// What a formula gives for the column 0 to 149, as a float.
fn curve(formula: impl Into<Formula>) -> Vec<f32> {
    let clip = painted(SampleFormat::F32, PlaneLayout::Grey, |_| 0.0);
    let formula = formula.into() / 255.0 * 255.0;
    let clip = clip.calculate([], &PlaneFormulas::all(formula));
    made(&clip.expect("a valid formula"), 0, 0)[3]
        .iter()
        .map(|at| at * 255.0)
        .collect()
}

fn check(formula: impl Into<Formula>, expected: impl Fn(f32) -> f32) {
    for (x, found) in curve(formula).into_iter().enumerate() {
        let expected = expected(x as f32);
        let most = 1e-3_f32.max(expected.abs() * 1e-4);
        assert!((found - expected).abs() <= most, "{x}: {found}, {expected}");
    }
}

#[test]
fn operations_do_what_they_say() {
    let x = Formula::column;
    check(x() * 2.0 - 7.0, |x| x * 2.0 - 7.0);
    check(300.0 - &x(), |x| 300.0 - x);
    check(300.0 - x(), |x| 300.0 - x);
    check(300.0 / (x() + 1.0), |x| 300.0 / (x + 1.0));
    check(&x() + x() / 4.0, |x| x * 1.25);
    check(-(x() - 60.0), |x| 60.0 - x);
    check(-&x(), |x| -x);
    check((x() - 60.0).abs(), |x| (x - 60.0).abs());
    check(x().sqrt(), f32::sqrt);
    check((x() / 50.0).exp(), |x| (x / 50.0).exp());
    check((x() + 1.0).ln(), |x| (x + 1.0).ln());
    check((x() / 20.0).sin() * 100.0, |x| (x / 20.0).sin() * 100.0);
    check((x() / 20.0).cos() * 100.0, |x| (x / 20.0).cos() * 100.0);
    check(((x() - 60.0) / 8.0).floor(), |x| ((x - 60.0) / 8.0).floor());
    check(((x() - 60.0) / 8.0).round(), |x| {
        ((x - 60.0) / 8.0).round_ties_even()
    });
    check(((x() - 60.0) / 8.0).trunc(), |x| ((x - 60.0) / 8.0).trunc());
    check((x() - 60.0) % 8.0, |x| (x - 60.0) % 8.0);
    check((x() - 60.0) % -7.0, |x| (x - 60.0) % -7.0);
    check(1000.0 % (x() + 1.0), |x| 1000.0 % (x + 1.0));
    check((x() * 0.5) % &(x() / x() * 2.5), |x| {
        if x == 0.0 { 0.0 } else { (x * 0.5) % 2.5 }
    });
    // Far more than a division could tell.
    check((x() * 1e7) % 7.0, |x| (x * 1e7) % 7.0);
    check((x() * 1.1e12) % 7.7, |x| (x * 1.1e12) % 7.7);
    // No sum before it: some GPUs round a product and a sum only once, and then these numbers differ.
    check((x() * 1e36) % 3e-30 * 1e30, |x| (x * 1e36) % 3e-30 * 1e30);
    check(Formula::from(16_777_215.0) % (x() / x()), |_| 0.0);
    check(x().min(50.0).max(20.0), |x| x.clamp(20.0, 50.0));
    check(x().clamp(20.0, 50.0), |x| x.clamp(20.0, 50.0));
    // The smaller limit counts.
    check(x().clamp(50.0, 20.0), |_| 20.0);
    check((x() / 100.0).pow(2.2), |x| (x / 100.0).powf(2.2));
    check(Formula::row() + Formula::width(), |_| 153.0);
    check(Formula::height(), |_| 20.0);
}

/// Without a logarithm, which would lose the sign and the last digits.
#[test]
fn whole_powers_are_exact() {
    let x = Formula::column;
    check((x() - 60.0).pow(2.0), |x| (x - 60.0) * (x - 60.0));
    for exponent in 1..=8 {
        let expected = |x: f32| ((x - 60.0) / 32.0).powi(exponent);
        check(((x() - 60.0) / 32.0).pow(exponent as f32), expected);
    }
    let is_square = x().pow(2.0).floor().is_equal_to(x() * x());
    check(is_square.choose(1.0, 0.0), |_| 1.0);
}

#[test]
fn reads_can_be_calculated_with() {
    let clip = painted(SampleFormat::F32, PlaneLayout::Grey, |at| {
        at.x as f32 / 255.0
    });
    let read = SampleRead::clip(0);
    let formula = (2.0 * read.shifted(1, 0) - read) / 2.0 + -read;
    let clip = clip.calculate([], &PlaneFormulas::all(formula));
    let found = made(&clip.expect("valid"), 0, 0)[2][40] * 255.0;
    assert!((found - (82.0 - 40.0) / 2.0 + 40.0).abs() < 1e-3, "{found}");
}

/// Shared parts are only made once, or this would never end.
#[test]
fn parts_can_be_used_many_times() {
    let mut formula = Formula::column();
    for _ in 0..40 {
        formula = (&formula + &formula) * 0.5;
    }
    assert!(format!("{formula:?}").len() < 200, "{formula:?}");
    check(formula, |x| x);
}

#[test]
fn conditions_choose() {
    let x = Formula::column;
    let choose = |is_true: bool| if is_true { 200.0 } else { 10.0 };
    check(x().is_above(60.0).choose(200.0, 10.0), |x| choose(x > 60.0));
    check(x().is_below(60.0).choose(200.0, 10.0), |x| choose(x < 60.0));
    check(x().is_at_least(60.0).choose(200.0, 10.0), |x| {
        choose(x >= 60.0)
    });
    check(x().is_at_most(60.0).choose(200.0, 10.0), |x| {
        choose(x <= 60.0)
    });
    check(x().is_equal_to(60.0).choose(200.0, 10.0), |x| {
        choose(x == 60.0)
    });
    check((x() / 4.0).is_equal_to(15.0).choose(200.0, 10.0), |x| {
        choose(x == 60.0)
    });
    let (low, high) = (x().is_above(20.0), x().is_above(90.0));
    let within = (&low & !&high).choose(200.0, 10.0);
    check(within, |x| choose(x > 20.0 && x <= 90.0));
    let outside = (!&low | &high).choose(200.0, 10.0);
    check(outside, |x| choose(x <= 20.0 || x > 90.0));
    // Both are true above 90.
    let neither = (!(&low | &high)).choose(200.0, 10.0);
    check(neither, |x| choose(x <= 20.0));
    let one_of_them = ((&low | &high) & !(&low & &high)).choose(200.0, 10.0);
    check(one_of_them, |x| choose(x > 20.0 && x <= 90.0));
    // Known before it runs.
    let always = Formula::from(2.0).is_above(1.0);
    check((always | low).choose(200.0, 10.0), |_| 200.0);
}

/// Shaders may do anything there otherwise.
#[test]
fn what_has_no_result_is_defined() {
    let below = || Formula::column() - 1000.0;
    let zero = || Formula::column() * 0.0;
    check(below().sqrt() + 1.0, |_| 1.0);
    check(below().pow(2.5) + 1.0, |_| 1.0);
    check(below().pow(0.0) + 1.0, |_| 1.0);
    check(zero().pow(0.0) + 1.0, |_| 1.0);
    check(5.0 / zero() + 1.0, |_| 1.0);
    check(Formula::from(5.0) / 0.0 + 1.0, |_| 1.0);
    check(5.0 % zero() + 1.0, |_| 1.0);
    check(Formula::from(5.0) % 0.0 + 1.0, |_| 1.0);
    check(below().ln(), |_| f32::MIN_POSITIVE.ln());
    check((zero() + 500.0).exp() * 1e-37, |_| 88.0_f32.exp() * 1e-37);
    check(Formula::from(1e30).pow(50.0) * 1e-37, |_| {
        88.0_f32.exp() * 1e-37
    });
}

#[test]
fn a_formula_means_the_same_in_all_formats() {
    let formula = Formula::clip(0) + 16.0;
    for (sample, step) in [
        (SampleFormat::U8, 1.0),
        (SampleFormat::U10, 4.0),
        (SampleFormat::U12, 16.0),
        (SampleFormat::U16, 256.0),
    ] {
        let clip = painted(sample, PlaneLayout::Yuv422, move |at| at.x as f32 * step);
        let clip = clip.calculate([], &PlaneFormulas::all(&formula));
        let clip = clip.expect("valid");
        for plane in 0..3 {
            for (x, found) in made(&clip, 1, plane)[2].iter().enumerate() {
                assert_eq!(*found, (x as f32 + 16.0) * step, "{sample:?}, {plane}");
            }
        }
    }
    let clip = painted(SampleFormat::F32, PlaneLayout::Yuv422, |at| {
        if at.plane == 0 { 0.5 } else { -0.25 }
    });
    // 128 has no colour, also in floats.
    let formulas = PlaneFormulas::new([Some(formula), Some(Formula::clip(0) * 0.5 + 64.0), None]);
    let clip = clip.calculate([], &formulas).expect("valid");
    for (plane, expected) in [(0, 0.5 + 16.0 / 255.0), (1, -0.125), (2, -0.25)] {
        let found = made(&clip, 0, plane)[0][0];
        assert!((found - expected).abs() < 1e-5, "{plane}: {found}");
    }
}

/// Integers are rounded and held to their range.
#[test]
fn results_fit_the_format() {
    for (sample, most) in [(SampleFormat::U8, 255.0), (SampleFormat::U10, 1023.0)] {
        let clip = painted(sample, PlaneLayout::Grey, |_| 0.0);
        let formula = Formula::column() * 3.0 - 40.0;
        let clip = clip.calculate([], &PlaneFormulas::all(formula));
        let found = made(&clip.expect("valid"), 0, 0);
        assert_eq!((found[0][0], found[0][149]), (0.0, most));
        // Halves are rounded up, on the GPU too.
        let step = (most + 1.0) / 256.0;
        let clip = painted(sample, PlaneLayout::Grey, |_| 0.0);
        let clip = clip.calculate([], &PlaneFormulas::all(Formula::column() / (2.0 * step)));
        let clip = clip.expect("valid");
        revontulet_testkit::check_gpu(&clip, 0.0);
        for (x, found) in made(&clip, 0, 0)[0].iter().enumerate() {
            assert_eq!(*found, x.div_ceil(2) as f32, "{sample:?}, {x}");
        }
    }
}

/// Each sample tells where it is.
#[test]
fn reads_find_their_samples() {
    let paint = |at: Position| (at.x + 7 * at.y + 40 * at.frame + 13 * at.plane) as f32 % 251.0;
    let first = painted(SampleFormat::U8, PlaneLayout::Yuv444, paint);
    let mask = painted(SampleFormat::U16, PlaneLayout::Grey, |at| {
        (at.y * 256 + 100 * 256) as f32
    });
    let place = |x: i32, y: i32, frame, plane| Position {
        x: x.clamp(0, 149) as usize,
        y: y.clamp(0, 19) as usize,
        frame,
        plane,
    };
    for (right, down, later) in [
        (0, 0, 0),
        (-3, 0, 0),
        (5, -2, 0),
        (0, 1, 1),
        (70, 30, -1),
        (-200, 0, 2),
        (i32::MAX, i32::MIN, 0),
    ] {
        let read = SampleRead::clip(0).shifted(right, down).later(later);
        let formulas = PlaneFormulas::new([Some(read.into()), Some(read.plane(2).into()), None]);
        let clip = first.clone().calculate([], &formulas).expect("valid");
        for n in 0..4 {
            let from = n + later;
            let from = if (0..4).contains(&from) { from } else { n };
            for (plane, source) in [(0, 0), (1, 2)] {
                for (y, row) in made(&clip, n as usize, plane).iter().enumerate() {
                    for (x, found) in row.iter().enumerate() {
                        let x = (x as i32).saturating_add(right);
                        let y = (y as i32).saturating_add(down);
                        let expected = paint(place(x, y, from as usize, source));
                        assert_eq!(*found, expected, "{x}, {y}, {n}, {plane}: {read:?}");
                    }
                }
            }
        }
    }
    // A plane of floats without colour is grey in the first one.
    let float = painted(SampleFormat::F32, PlaneLayout::Yuv444, |_| 0.0);
    let grey = float.calculate([], &PlaneFormulas::first(SampleRead::clip(0).plane(1)));
    let found = made(&grey.expect("valid"), 0, 0)[0][0];
    assert!((found - 128.0 / 255.0).abs() < 1e-5, "{found}");
    // Another clip with another format.
    let masked = first.calculate([mask], &PlaneFormulas::first(SampleRead::clip(1).later(1)));
    let found = made(&masked.expect("valid"), 2, 0);
    assert_eq!((found[0][0], found[11][149]), (100.0, 111.0));
}

/// Numbers that are out of order, with some twice.
fn shuffled<const COUNT: usize>() {
    let number = |place: usize, x: f32| (x * (place * 7 + 3) as f32 + place as f32 * 11.0) % 19.0;
    for wanted in 0..COUNT {
        let numbers = std::array::from_fn::<Formula, COUNT, _>(|place| {
            let factor = (place * 7 + 3) as f32;
            (Formula::column() * factor + place as f32 * 11.0) % 19.0
        });
        check(Formula::sorted(numbers)[wanted].clone(), |x| {
            let mut numbers = std::array::from_fn::<f32, COUNT, _>(|place| number(place, x));
            numbers.sort_by(f32::total_cmp);
            numbers[wanted]
        });
    }
}

#[test]
fn formulas_can_be_sorted() {
    shuffled::<1>();
    shuffled::<2>();
    shuffled::<3>();
    shuffled::<5>();
    shuffled::<6>();
    shuffled::<8>();
    shuffled::<11>();
    let none: [Formula; 0] = Formula::sorted([0.0; 0]);
    assert!(none.is_empty());
}

#[test]
fn lists_are_sorted_like_arrays() {
    for count in [0, 1, 2, 3, 7, 12] {
        let numbers = (0..count).map(|number| (number * 5 % 13) as f32);
        let mut expected: Vec<f32> = numbers.clone().collect();
        expected.sort_by(f32::total_cmp);
        let sorted = Formula::sorted_list(numbers.map(Formula::from));
        assert_eq!(sorted.len(), expected.len(), "{count} formulas");
        for (place, (formula, expected)) in sorted.into_iter().zip(expected).enumerate() {
            let clip = painted(SampleFormat::U8, PlaneLayout::Grey, |_| 0.0);
            let clip = clip.calculate([], &PlaneFormulas::all(formula));
            let found = made(&clip.expect("valid"), 0, 0)[0][0];
            assert_eq!(found, expected, "place {place} of {count}");
        }
    }
}

/// Each row has its own middle: the first adds the sample to the left and the one itself, and
/// the last that and both neighbours. The one between adds nothing.
#[test]
fn weights_can_be_lists_of_any_length() {
    let paint = |at: Position| (at.x * 3 + at.y * 7) as f32;
    let clip = painted(SampleFormat::F32, PlaneLayout::Grey, paint);
    let weights: Vec<Vec<f32>> = vec![vec![1.0, 2.0], vec![], vec![4.0, 8.0, 16.0]];
    let formula = SampleRead::clip(0).weighted(&weights);
    let clip = clip.calculate([], &PlaneFormulas::all(formula));
    let found = made(&clip.expect("valid"), 0, 0)[6][10];
    let at = |x: usize, y: usize| (x * 3 + y * 7) as f32;
    let above = at(9, 5) + 2.0 * at(10, 5);
    let below = 4.0 * at(9, 7) + 8.0 * at(10, 7) + 16.0 * at(11, 7);
    let expected = above + below;
    assert!((found - expected).abs() < 0.001, "{found}, not {expected}");
}

#[test]
fn places_can_be_calculated() {
    let number = |x: usize, y: usize, frame: usize| (x * 3 + y * 29 + frame * 50) % 251;
    let (x, y) = (Formula::column, Formula::row);
    let last = [SIZE[0] as isize - 1, SIZE[1] as isize - 1];
    type Expected = fn(isize, isize) -> [isize; 2];
    let from = SampleRead::clip(0);
    let cases: [(Formula, Expected); 7] = [
        (from.at(149.0 - x(), 19.0 - y()), |x, y| [149 - x, 19 - y]),
        // Mirrored at the left and the top.
        (from.at((x() - 9.0).abs(), (y() - 5.0).abs()), |x, y| {
            [(x - 9).abs(), (y - 5).abs()]
        }),
        // Halves go to the even one.
        (from.at(x() * 0.5, y() * 1.5), |x, y| {
            let even = |twice: isize| (twice + (twice / 2) % 2) / 2;
            [even(x), even(3 * y)]
        }),
        // Beyond all edges, and farther than whole numbers go.
        (
            from.at((x() - 75.0) * 1e30, (y() - 10.0) * 100.0),
            |x, y| [(x - 75) * 1000, (y - 10) * 100],
        ),
        (from.shifted(4, -2).at(x() * 2.0, y()), |x, y| {
            [2 * x + 4, y - 2]
        }),
        (from.at(y(), x()), |x, y| [y, x]),
        (
            from.shifted(5, -3)
                .at((x() - 75.0) * 1e30, (y() + 1.0) * 1e30),
            |x, _| [(x - 75) * 1000 + 5, 1000],
        ),
    ];
    for sample in [SampleFormat::U8, SampleFormat::U10, SampleFormat::F32] {
        let white = match sample {
            SampleFormat::U10 => 4.0,
            SampleFormat::F32 => 1.0 / 255.0,
            _ => 1.0,
        };
        let clip = painted(sample, PlaneLayout::Grey, move |at| {
            number(at.x, at.y, at.frame) as f32 * white
        });
        for (case, (formula, expected)) in cases.iter().enumerate() {
            let clip = clip.clone().calculate([], &PlaneFormulas::all(formula));
            let made = made(&clip.expect("a valid formula"), 1, 0);
            for (y, row) in made.iter().enumerate() {
                for (x, found) in row.iter().enumerate() {
                    let places = expected(x as isize, y as isize);
                    let [x_read, y_read] = [0, 1].map(|n| places[n].clamp(0, last[n]) as usize);
                    let expected = number(x_read, y_read, 1) as f32 * white;
                    let is_right = (found - expected).abs() < 0.001;
                    assert!(
                        is_right,
                        "{sample:?}, {case}, {x}, {y}: {found}, {expected}"
                    );
                }
            }
        }
    }
}

/// As 0, and it is shifted then.
#[test]
fn a_place_that_is_no_number_is_the_first() {
    let clip = painted(SampleFormat::F32, PlaneLayout::Grey, |at| {
        if at.y == 3 {
            f32::NAN
        } else {
            at.x as f32 / 255.0
        }
    });
    let formula = SampleRead::clip(0).shifted(5, 4).at(Formula::clip(0), 0.0);
    let clip = clip.calculate([], &PlaneFormulas::all(formula));
    let made = made(&clip.expect("a valid formula"), 0, 0);
    assert!(
        made[3]
            .iter()
            .all(|found| (found * 255.0 - 5.0).abs() < 0.001)
    );
}

/// Other planes, frames and clips, in one formula with a plain read of the same.
#[test]
fn calculated_places_are_in_the_right_plane() {
    let paint = |at: Position| (at.x + 20 * at.plane + 40 * at.frame) as f32 / 255.0;
    let clip = painted(SampleFormat::F32, PlaneLayout::Yuv444, paint);
    let other = painted(SampleFormat::F32, PlaneLayout::Yuv444, move |at| {
        paint(at) + 100.0 / 255.0
    });
    let first = || Formula::from(0.0);
    let read = SampleRead::clip(1).later(1).plane(0);
    let formula = read.at(first() + 7.0, Formula::row()) + read - Formula::column();
    let made_clip = clip.calculate([other], &PlaneFormulas::new([None, None, Some(formula)]));
    let made = made(&made_clip.expect("valid"), 2, 2);
    // Frame 3 of the other clip, plane 0: 7 + 120 + 100, and the plain one without its column.
    let expected = (227.0 + 220.0 - 128.0) / 255.0;
    for found in made.iter().flatten() {
        assert!((found - expected).abs() < 1e-4, "{found}, {expected}");
    }
}

/// The weights are placed around the sample, also if it is moved itself.
#[test]
fn weighted_sums_have_their_weights_in_place() {
    let paint = |at: Position| ((at.x * at.x + 3 * at.y * at.y + at.x * at.y) % 97) as f32;
    let clip = painted(SampleFormat::U8, PlaneLayout::Grey, paint);
    let weights = [[1.0, -2.0, 3.0], [0.0, 5.0, 0.0]];
    let formula = SampleRead::clip(0).shifted(2, 1).weighted(weights) / 8.0 + 60.0;
    let made = made(
        &clip
            .calculate([], &PlaneFormulas::all(formula))
            .expect("valid"),
        0,
        0,
    );
    for (x, y) in [(5, 5), (80, 12)] {
        let at = |right: usize, down: usize| {
            paint(Position {
                x: x + right,
                y: y + down,
                frame: 0,
                plane: 0,
            })
        };
        let sum = at(1, 0) - 2.0 * at(2, 0) + 3.0 * at(3, 0) + 5.0 * at(2, 1);
        let expected = sum / 8.0 + 60.0;
        assert!((made[y][x] - expected).abs() <= 0.5, "{x}, {y}");
    }
    let nothing = PlaneFormulas::all(SampleRead::clip(0).weighted([[0.0]]));
    let clip = painted(SampleFormat::U8, PlaneLayout::Grey, |_| 9.0);
    assert_eq!(
        self::made(&clip.calculate([], &nothing).expect("valid"), 0, 0)[0][0],
        0.0
    );
}

#[test]
fn a_formula_can_know_the_frame() {
    let clip = painted(SampleFormat::U8, PlaneLayout::Grey, |_| 0.0);
    let formula = Formula::frame() * 10.0 + 5.0;
    let clip = clip
        .calculate([], &PlaneFormulas::all(formula))
        .expect("valid");
    for n in 0..4 {
        assert_eq!(made(&clip, n, 0)[4][4], n as f32 * 10.0 + 5.0);
    }
}

#[test]
fn rows_of_interlaced_frames_stay_apart() {
    for order in [FieldOrder::TopFirst, FieldOrder::BottomFirst] {
        let mut properties = FrameProperties::default();
        properties.field_order = order;
        let info = info(SampleFormat::U8, PlaneLayout::Grey);
        let clip = revontulet_testkit::painted_clip(info, properties, |_| 50.0);
        let whole = painted(SampleFormat::U8, PlaneLayout::Grey, |_| 7.0);
        let calculated = |formula: Formula| {
            let others = [whole.clone()];
            let made = clip.clone().calculate(others, &PlaneFormulas::all(formula));
            made.expect("valid")
        };
        // The other clip is not interlaced.
        let read = SampleRead::clip(0).shifted(3, 0) + SampleRead::clip(1).shifted(0, 1);
        let fine = calculated(read);
        assert_eq!(made(&fine, 0, 0)[0][0], 57.0);
        let (right, row) = (|| Formula::column() + 3.0, Formula::row);
        let read = SampleRead::clip(0).at(right(), row()) + SampleRead::clip(1).at(right(), 0.0);
        assert_eq!(made(&calculated(read), 0, 0)[0][0], 57.0);
        let frame = revontulet_testkit::render_frame(&fine, 0).expect("it renders");
        assert_eq!(frame.properties().field_order, order, "it states the same");
        for mixed in [
            SampleRead::clip(0).shifted(0, 1) + 1.0,
            SampleRead::clip(0).shifted(0, -1) + SampleRead::clip(0),
            SampleRead::clip(0) + SampleRead::clip(0).shifted(0, 2),
            SampleRead::clip(0).at(0.0, row() + 2.0),
            SampleRead::clip(0).at(0.0, Formula::column()),
            SampleRead::clip(0).shifted(0, 1).at(0.0, row()),
        ] {
            let mixed = calculated(mixed);
            let error = revontulet_testkit::render_frame(&mixed, 0).expect_err("interlaced");
            assert!(error.to_string().contains("interlaced"), "{error}");
            revontulet_testkit::check_gpu_refuses(&mixed, 0, "interlaced");
        }
    }
}

#[test]
fn what_cannot_be_calculated_is_refused() {
    let clip = || painted(SampleFormat::U8, PlaneLayout::Yuv420, |_| 0.0);
    let grey = painted(SampleFormat::U8, PlaneLayout::Grey, |_| 0.0);
    let failure = |formulas: PlaneFormulas| {
        let error = clip().calculate([grey.clone()], &formulas);
        error.expect_err("not possible").to_string()
    };
    let all = |formula: Formula| failure(PlaneFormulas::all(formula));
    assert!(all(Formula::clip(2)).contains("clip 2, but there are 2"));
    assert!(all(Formula::clip(1)).contains("clip 1 has no plane 1"));
    assert!(all(SampleRead::clip(0).plane(1).into()).contains("75 by 10"));
    assert!(all(Formula::clip(0) + f32::NAN).contains("NaN"));
    assert!(all(Formula::from(1e30) * 1e30).contains("inf"));
    let many = |count| {
        // Both name the same plane.
        let first = Formula::clip(0) + SampleRead::clip(0).plane(0);
        (1..count).fold(first, |sum, later| sum + SampleRead::clip(0).later(later))
    };
    assert!(failure(PlaneFormulas::first(many(15))).contains("15 different"));
    let most = grey.clone().calculate([], &PlaneFormulas::first(many(14)));
    revontulet_testkit::check_gpu(&most.expect("14 are possible"), 1.0);
    // The same plane by its number, and at a calculated place, is no other one.
    let again = SampleRead::clip(0).at(0.0, 0.0) + SampleRead::clip(0).plane(0).at(1.0, 0.0);
    let most = grey
        .clone()
        .calculate([], &PlaneFormulas::first(many(14) + again));
    assert!(most.is_ok(), "{most:?}");
    // It must not use up the stack, nor all memory.
    let long = |count| (0..count).fold(Formula::clip(0), |sum, number| sum + number as f32);
    assert!(all(long(100_000)).contains("1000 operations"));
    assert!(all(long(1001)).contains("1000 operations"));
    let longest = PlaneFormulas::first(long(1000));
    assert!(clip().calculate([], &longest).is_ok());
    let other_way = (0..100_000).fold(Formula::clip(0), |sum, number| number as f32 + sum);
    assert!(all(other_way).contains("1000 operations"));
    let wide = SampleRead::clip(0).weighted([[1.0; 65]; 65]);
    assert!(failure(PlaneFormulas::first(wide)).contains("4096 operations"));

    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 32, 32);
    let other = ClipInfo::try_new(shape, 5).expect("a valid clip");
    let other = revontulet_testkit::generated_clip(other);
    let error = clip().calculate([other], &PlaneFormulas::default());
    let error = error.expect_err("another length").to_string();
    assert!(error.contains("clip 1 has 5 frames"), "{error}");
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, SIZE[0], 32);
    let other = ClipInfo::try_new(shape, 4).expect("a valid clip");
    let other = revontulet_testkit::generated_clip(other);
    let formulas = PlaneFormulas::first(Formula::clip(1));
    let error = clip().calculate([other], &formulas);
    let error = error.expect_err("another height").to_string();
    assert!(error.contains("150 by 32"), "{error}");
}

/// A chain of so many sums would be too deep.
#[test]
fn many_weights_can_be_added_up() {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, 40, 36);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let paint = |at: revontulet_testkit::Position| (at.x * 5 + at.y) as f32 / 255.0;
    let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
    let mean = SampleRead::clip(0).weighted([[1.0; 33]; 33]) / 1089.0;
    let made = clip
        .calculate([], &PlaneFormulas::all(mean))
        .expect("valid");
    revontulet_testkit::check_gpu(&made, 1e-4);
    let frame = revontulet_testkit::render_frame(&made, 0).expect("it renders");
    let row = frame
        .rows::<f32>(0)
        .expect("floats")
        .nth(17)
        .expect("a row");
    // The mean of a slope is its middle.
    assert!(
        (row[20] * 255.0 - 117.0).abs() < 1e-2,
        "{}",
        row[20] * 255.0
    );
}
