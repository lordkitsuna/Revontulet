//! From one set of primaries to another.

use revontulet_api::ColourPrimaries;

use crate::convert::matrix::Matrix;

/// The CIE 1931 x and y of red, green, blue and white.
type Coordinates = [[f64; 2]; 4];

const D65: [f64; 2] = [0.3127, 0.3290];
const ILLUMINANT_C: [f64; 2] = [0.310, 0.316];
const DCI_WHITE: [f64; 2] = [0.314, 0.351];

/// ITU-T H.273, table 2. `None` if not supported.
fn coordinates(primaries: ColourPrimaries) -> Option<Coordinates> {
    Some(match primaries {
        ColourPrimaries::Bt709 => [[0.640, 0.330], [0.300, 0.600], [0.150, 0.060], D65],
        ColourPrimaries::Bt470M => [[0.67, 0.33], [0.21, 0.71], [0.14, 0.08], ILLUMINANT_C],
        ColourPrimaries::Bt470Bg => [[0.64, 0.33], [0.29, 0.60], [0.15, 0.06], D65],
        ColourPrimaries::Smpte170M | ColourPrimaries::Smpte240M => {
            [[0.630, 0.340], [0.310, 0.595], [0.155, 0.070], D65]
        }
        ColourPrimaries::Film => [[0.681, 0.319], [0.243, 0.692], [0.145, 0.049], ILLUMINANT_C],
        ColourPrimaries::Bt2020 => [[0.708, 0.292], [0.170, 0.797], [0.131, 0.046], D65],
        ColourPrimaries::DciP3 => [[0.680, 0.320], [0.265, 0.690], [0.150, 0.060], DCI_WHITE],
        ColourPrimaries::DisplayP3 => [[0.680, 0.320], [0.265, 0.690], [0.150, 0.060], D65],
        ColourPrimaries::Ebu3213 => [[0.630, 0.340], [0.295, 0.605], [0.155, 0.077], D65],
        _ => return None,
    })
}

/// From linear red, green and blue of one set to those of another. White stays
/// white. `None` if either set is not supported.
pub(crate) fn between(from: ColourPrimaries, to: ColourPrimaries) -> Option<Matrix> {
    let (from, to) = (coordinates(from)?, coordinates(to)?);
    if from == to {
        return Some(Matrix::IDENTITY);
    }
    let adapted = adaptation(from[3], to[3]).after(to_xyz(from));
    Some(to_xyz(to).inverse().after(adapted))
}

/// The XYZ of a colour with brightness 1.
fn xyz([x, y]: [f64; 2]) -> [f64; 3] {
    [x / y, 1.0, (1.0 - x - y) / y]
}

fn to_xyz([red, green, blue, white]: Coordinates) -> Matrix {
    let [red, green, blue] = [xyz(red), xyz(green), xyz(blue)];
    let mut columns = [[0.0; 3]; 3];
    for (n, row) in columns.iter_mut().enumerate() {
        *row = [red[n], green[n], blue[n]];
    }
    let columns = Matrix(columns);
    // The brightness of each primary, so that together they make white.
    let brightness = columns.inverse().apply(xyz(white));
    columns.after(Matrix::diagonal(brightness))
}

/// Bradford's method for moving from one white to another.
fn adaptation(from: [f64; 2], to: [f64; 2]) -> Matrix {
    const CONES: Matrix = Matrix([
        [0.8951, 0.2664, -0.1614],
        [-0.7502, 1.7135, 0.0367],
        [0.0389, -0.0685, 1.0296],
    ]);
    let (from, to) = (CONES.apply(xyz(from)), CONES.apply(xyz(to)));
    let scale = Matrix::diagonal([to[0] / from[0], to[1] / from[1], to[2] / from[2]]);
    CONES.inverse().after(scale.after(CONES))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bt709_to_bt2020_matches_the_published_matrix() {
        // ITU-R BT.2087, rounded there to four digits.
        let expected = [
            [0.6274, 0.3293, 0.0433],
            [0.0691, 0.9195, 0.0114],
            [0.0164, 0.0880, 0.8956],
        ];
        let found = between(ColourPrimaries::Bt709, ColourPrimaries::Bt2020);
        let Matrix(found) = found.expect("both are supported");
        for (found, expected) in found.iter().flatten().zip(expected.iter().flatten()) {
            assert!((found - expected).abs() < 1e-4, "{found} is not {expected}");
        }
    }

    #[test]
    fn white_stays_white() {
        for from in [ColourPrimaries::Bt470M, ColourPrimaries::DciP3] {
            let matrix = between(from, ColourPrimaries::Bt709).expect("both are supported");
            for value in matrix.apply([1.0, 1.0, 1.0]) {
                assert!((value - 1.0).abs() < 1e-9, "{from:?}: {value}");
            }
        }
    }
}
