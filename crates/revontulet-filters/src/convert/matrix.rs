//! Matrices of three by three.

use revontulet_api::MatrixCoefficients;

/// Three rows of three. Multiplied with a colour on its right.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Matrix(pub [[f64; 3]; 3]);

impl Matrix {
    pub(crate) const IDENTITY: Self = Self::diagonal([1.0, 1.0, 1.0]);

    pub(crate) const fn diagonal(values: [f64; 3]) -> Self {
        let [a, b, c] = values;
        Self([[a, 0.0, 0.0], [0.0, b, 0.0], [0.0, 0.0, c]])
    }

    /// From red, green and blue to Y, U and V. `None` if the coefficients are
    /// not supported, or not a matrix.
    pub(crate) fn rgb_to_yuv(coefficients: MatrixCoefficients) -> Option<Self> {
        // The share of red and blue in Y (ITU-T H.273, table 4).
        let (red, blue) = match coefficients {
            MatrixCoefficients::Bt709 => (0.2126, 0.0722),
            MatrixCoefficients::Fcc => (0.30, 0.11),
            MatrixCoefficients::Bt470Bg | MatrixCoefficients::Smpte170M => (0.299, 0.114),
            MatrixCoefficients::Smpte240M => (0.212, 0.087),
            MatrixCoefficients::Bt2020NonConstant => (0.2627, 0.0593),
            _ => return None,
        };
        let green = 1.0 - red - blue;
        let (u, v) = (0.5 / (1.0 - blue), 0.5 / (1.0 - red));
        Some(Self([
            [red, green, blue],
            [-red * u, -green * u, 0.5],
            [0.5, -green * v, -blue * v],
        ]))
    }

    /// The matrix that applies `first`, then `self`.
    pub(crate) fn after(self, first: Self) -> Self {
        let mut product = [[0.0; 3]; 3];
        for (row, left) in product.iter_mut().zip(self.0) {
            for (column, value) in row.iter_mut().enumerate() {
                for (factor, right) in left.iter().zip(first.0) {
                    *value += factor * right[column];
                }
            }
        }
        Self(product)
    }

    pub(crate) fn apply(self, colour: [f64; 3]) -> [f64; 3] {
        self.0
            .map(|[a, b, c]| a * colour[0] + b * colour[1] + c * colour[2])
    }

    /// The matrix that undoes this one. Every matrix made here has one.
    pub(crate) fn inverse(self) -> Self {
        let [[a, b, c], [d, e, f], [g, h, i]] = self.0;
        let (first, second, third) = (e * i - f * h, f * g - d * i, d * h - e * g);
        let scale = 1.0 / (a * first + b * second + c * third);
        Self([
            [
                first * scale,
                (c * h - b * i) * scale,
                (b * f - c * e) * scale,
            ],
            [
                second * scale,
                (a * i - c * g) * scale,
                (c * d - a * f) * scale,
            ],
            [
                third * scale,
                (b * g - a * h) * scale,
                (a * e - b * d) * scale,
            ],
        ])
    }
}
