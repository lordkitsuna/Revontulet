//! The arithmetic that turns one colour into another.

use crate::convert::curve::Curve;
use crate::convert::matrix::Matrix;

/// Turns colours of the input into those of the output, both as floats.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ColourStep {
    /// One matrix is enough.
    Matrix(Matrix),
    /// Through linear light.
    Light {
        to_rgb: Matrix,
        from_curve: Curve,
        primaries: Matrix,
        to_curve: Curve,
        from_rgb: Matrix,
    },
}

impl ColourStep {
    /// Converts one row, given as three planes of the same width.
    pub(crate) fn apply(&self, [first, second, third]: &mut [Vec<f32>; 3]) {
        let pixels = first.iter_mut().zip(second).zip(third);
        match *self {
            Self::Matrix(matrix) => {
                let matrix = Rows::new(matrix);
                for ((a, b), c) in pixels {
                    [*a, *b, *c] = matrix.apply([*a, *b, *c]);
                }
            }
            Self::Light {
                to_rgb,
                from_curve,
                primaries,
                to_curve,
                from_rgb,
            } => {
                let [to_rgb, primaries, from_rgb] = [to_rgb, primaries, from_rgb].map(Rows::new);
                for ((a, b), c) in pixels {
                    let rgb = to_rgb.apply([*a, *b, *c]);
                    let light = primaries.apply(rgb.map(|value| from_curve.to_light(value)));
                    [*a, *b, *c] = from_rgb.apply(light.map(|light| to_curve.to_value(light)));
                }
            }
        }
    }
}

/// A matrix in the precision of the samples.
struct Rows([[f32; 3]; 3]);

impl Rows {
    fn new(matrix: Matrix) -> Self {
        Self(matrix.0.map(|row| row.map(|value| value as f32)))
    }

    fn apply(&self, colour: [f32; 3]) -> [f32; 3] {
        self.0
            .map(|[a, b, c]| a * colour[0] + b * colour[1] + c * colour[2])
    }
}
