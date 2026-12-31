//! Where the picture is over some frames, and where it would be without shaking.

use super::fit::Movement;

/// How to move a frame to where a steady camera would have it. `before` has the movements that led
/// here from the frame before, from the one before that and so on, and `after` those to the next
/// frame and the ones after it. Both end where a movement is not known.
///
/// A straight line through the positions, by least squares, is the path without shaking. So a
/// camera that shifts evenly keeps moving, also at the ends of a scene.
pub(super) fn steadied(before: &[Movement], after: &[Movement]) -> Movement {
    // Where the current frame's things are in each frame around it, with its distance in time.
    let mut positions = vec![(0.0, Movement::default())];
    let mut position = Movement::default();
    for (at, movement) in after.iter().enumerate() {
        position = movement.after(&position);
        positions.push(((at + 1) as f64, position));
    }
    position = Movement::default();
    for (at, movement) in before.iter().enumerate() {
        position = movement.inverse().after(&position);
        positions.push((-((at + 1) as f64), position));
    }
    let count = positions.len() as f64;
    let middle = positions.iter().map(|(time, _)| time).sum::<f64>() / count;
    let spread: f64 = positions
        .iter()
        .map(|(time, _)| (time - middle) * (time - middle))
        .sum();
    let mut line = Movement::default();
    for (time, position) in &positions {
        let slope = if spread > 0.0 {
            -middle * (time - middle) / spread
        } else {
            0.0
        };
        line = line.plus(position, 1.0 / count + slope);
    }
    // The line says where things should be shown, and what is needed is where to take them from.
    line.inverse()
}

/// Movements that differ from the usual one by less than this many samples are never sudden.
const SUDDEN: f64 = 16.0;

/// Ends both paths before a movement that differs from the usual one by more than `most` and
/// [`SUDDEN`], as at the end of a scene. The camera starts or stops there, or a large thing passed
/// and was taken for the picture. No movement of a frame could make up for it.
pub(super) fn end_at_sudden(
    before: &mut Vec<Movement>,
    after: &mut Vec<Movement>,
    size: [usize; 2],
    most: f64,
) {
    let usual = |number: fn(&Movement) -> f64| {
        let mut all: Vec<f64> = before.iter().chain(&*after).map(number).collect();
        all.sort_by(f64::total_cmp);
        all.get(all.len() / 2).copied().unwrap_or(0.0)
    };
    let usual = Movement {
        shift: [
            usual(|movement| movement.shift[0]),
            usual(|movement| movement.shift[1]),
        ],
        along: usual(|movement| movement.along),
        across: usual(|movement| movement.across),
    };
    for path in [before, after] {
        let is_sudden =
            |movement: &Movement| farthest(&movement.plus(&usual, -1.0), size) > most.max(SUDDEN);
        let end = path.iter().position(is_sudden).unwrap_or(path.len());
        path.truncate(end);
    }
}

/// How far a corner of the picture moves at most.
fn farthest(movement: &Movement, size: [usize; 2]) -> f64 {
    let corner = (size[0] as f64 / 2.0).hypot(size[1] as f64 / 2.0);
    movement.shift[0].hypot(movement.shift[1]) + movement.along.hypot(movement.across) * corner
}

/// The same movement, or a part of it if it moves a corner of the picture farther than `most`.
pub(super) fn limited(movement: Movement, size: [usize; 2], most: f64) -> Movement {
    let farthest = farthest(&movement, size);
    if farthest <= most {
        return movement;
    }
    Movement::default().plus(&movement, most / farthest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shift(right: f64, down: f64) -> Movement {
        Movement {
            shift: [right, down],
            ..Movement::default()
        }
    }

    fn assert_near(found: Movement, expected: Movement) {
        for place in [[0.0, 0.0], [300.0, -200.0]] {
            let [found, expected] = [found.at(place), expected.at(place)];
            for side in 0..2 {
                assert!(
                    (found[side] - expected[side]).abs() < 1e-9,
                    "{found:?}, {expected:?}"
                );
            }
        }
    }

    #[test]
    fn an_even_movement_stays() {
        let even = shift(3.0, -1.0);
        for (before, after) in [(7, 7), (0, 7), (3, 7), (7, 1), (0, 1), (0, 0)] {
            let found = steadied(&vec![even; before], &vec![even; after]);
            assert_near(found, Movement::default());
        }
    }

    #[test]
    fn a_single_jump_goes() {
        // The frame is 5 to the right of all others.
        let still = shift(0.0, 0.0);
        let before = [shift(5.0, 0.0), still, still];
        let after = [shift(-5.0, 0.0), still, still];
        // It counts itself, as one of seven.
        assert_near(steadied(&before, &after), shift(5.0 * 6.0 / 7.0, 0.0));
    }

    #[test]
    fn turns_and_sizes_are_undone() {
        let jump = Movement {
            shift: [4.0, 2.0],
            along: 0.02,
            across: -0.03,
        };
        let still = Movement::default();
        let mut before = vec![still; 200];
        let mut after = vec![still; 200];
        (before[0], after[0]) = (jump, jump.inverse());
        let found = steadied(&before, &after);
        for place in [[0.0, 0.0], [300.0, -200.0]] {
            let [found, expected] = [found.at(place), jump.at(place)];
            // All others are where they were, but the frame counts itself.
            assert!(
                (found[0] - expected[0]).abs() < 0.1,
                "{found:?}, {expected:?}"
            );
            assert!(
                (found[1] - expected[1]).abs() < 0.1,
                "{found:?}, {expected:?}"
            );
        }
    }

    /// Each position is known, so what the chain of movements gives has to be the same.
    #[test]
    fn movements_are_combined_in_their_order() {
        // Where the picture is in frames -3 to 3, each with its own turn and size.
        let position = |time: i32| {
            let time = f64::from(time);
            Movement {
                shift: [9.0 * (time * 2.1).sin(), 7.0 * (time * 1.3).cos()],
                along: 0.1 * (time * 1.7).sin(),
                across: 0.2 * (time * 0.9).cos(),
            }
        };
        let from_to = |from, to| position(to).after(&position(from).inverse());
        let before: Vec<_> = (1..=3).map(|back| from_to(-back, 1 - back)).collect();
        let after: Vec<_> = (0..3).map(|on| from_to(on, on + 1)).collect();
        // With as many frames on both sides, the line is at the mean.
        let mut mean = Movement::default();
        for time in -3..=3 {
            mean = mean.plus(&from_to(0, time), 1.0 / 7.0);
        }
        assert_near(steadied(&before, &after), mean.inverse());
    }

    #[test]
    fn a_path_ends_at_a_sudden_movement() {
        const SIZE: [usize; 2] = [640, 480];
        let ends = |sudden: Movement, most| {
            let mut before = vec![shift(2.0, 0.0), shift(-3.0, 1.0), sudden, shift(1.0, 0.0)];
            let mut after = vec![shift(0.0, 3.0); 5];
            end_at_sudden(&mut before, &mut after, SIZE, most);
            assert_eq!(after.len(), 5, "nothing is sudden there");
            before.len()
        };
        assert_eq!(ends(shift(12.0, 0.0), 8.0), 4, "that is shaking");
        assert_eq!(ends(shift(24.0, 0.0), 8.0), 2, "that is too much");
        assert_eq!(ends(shift(24.0, 0.0), 30.0), 4, "it can be made up for");
        let turn = Movement {
            across: 0.1,
            ..Movement::default()
        };
        assert_eq!(ends(turn, 8.0), 2, "corners move by 40");
        // An even movement is usual, however fast.
        let (mut before, mut after) = (vec![shift(50.0, 0.0); 3], vec![shift(50.0, 0.0); 3]);
        end_at_sudden(&mut before, &mut after, SIZE, 8.0);
        assert_eq!((before.len(), after.len()), (3, 3));
    }

    #[test]
    fn a_large_correction_is_cut_short() {
        assert_near(limited(shift(3.0, 4.0), [640, 480], 5.0), shift(3.0, 4.0));
        assert_near(limited(shift(6.0, 8.0), [640, 480], 5.0), shift(3.0, 4.0));
        let turn = Movement {
            across: 0.1,
            ..Movement::default()
        };
        let half = Movement {
            across: 0.05,
            ..Movement::default()
        };
        // Its corners are 400 from the middle.
        assert_near(limited(turn, [640, 480], 20.0), half);
    }
}
