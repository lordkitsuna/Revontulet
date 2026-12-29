//! The curves that scalers weigh samples with.

/// How the picture was enlarged.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum DescaleKernel {
    /// Straight lines between samples.
    Bilinear,
    /// Cubic curves. Both numbers are from -10 to 10.
    #[non_exhaustive]
    Bicubic {
        /// Blurs. Catmull-Rom has 0, Mitchell-Netravali 1/3.
        b: f64,
        /// Sharpens. Catmull-Rom has 0.5, Mitchell-Netravali 1/3.
        c: f64,
    },
    /// A windowed sinc.
    #[non_exhaustive]
    Lanczos {
        /// How many samples it takes from each side, from 1 to 16.
        taps: u8,
    },
    /// A spline over four samples.
    Spline16,
    /// A spline over six samples.
    Spline36,
    /// A spline over eight samples.
    Spline64,
}

impl DescaleKernel {
    /// Cubic curves with these numbers.
    #[must_use]
    pub const fn bicubic(b: f64, c: f64) -> Self {
        Self::Bicubic { b, c }
    }

    /// A windowed sinc over `taps` samples on each side.
    #[must_use]
    pub const fn lanczos(taps: u8) -> Self {
        Self::Lanczos { taps }
    }

    /// Why it cannot be used, if so.
    pub(crate) fn fault(self) -> Option<String> {
        const RANGE: std::ops::RangeInclusive<f64> = -10.0..=10.0;
        match self {
            Self::Bicubic { b, c } if !(RANGE.contains(&b) && RANGE.contains(&c)) => Some(format!(
                "`b` is {b} and `c` is {c}, but both must be from -10 to 10"
            )),
            Self::Lanczos { taps } if !(1..=16).contains(&taps) => {
                Some(format!("`taps` is {taps}, but must be from 1 to 16"))
            }
            _ => None,
        }
    }

    /// Samples that it takes from each side.
    pub(crate) fn support(self) -> usize {
        match self {
            Self::Bilinear => 1,
            Self::Bicubic { .. } | Self::Spline16 => 2,
            Self::Lanczos { taps } => taps.into(),
            Self::Spline36 => 3,
            Self::Spline64 => 4,
        }
    }

    /// What a sample at this distance counts, before scaling the sum to 1.
    pub(crate) fn weight(self, distance: f64) -> f64 {
        let x = distance.abs();
        if x >= self.support() as f64 {
            return 0.0;
        }
        // Each piece has the factors of x, x^2 and x^3. Only the first has a
        // constant, which is 1.
        let spline = |divisor: f64, pieces: &[[f64; 3]]| {
            let piece = x.floor();
            let x = x - piece;
            let [first, second, third] = pieces[piece as usize];
            let constant = if piece == 0.0 { 1.0 } else { 0.0 };
            constant + x * (first + x * second) / divisor + x * x * x * third
        };
        match self {
            Self::Bilinear => 1.0 - x,
            Self::Bicubic { b, c } if x < 1.0 => {
                let square = -18.0 + 12.0 * b + 6.0 * c;
                let cube = 12.0 - 9.0 * b - 6.0 * c;
                (6.0 - 2.0 * b + x * x * (square + x * cube)) / 6.0
            }
            Self::Bicubic { b, c } => {
                let first = -12.0 * b - 48.0 * c;
                let square = 6.0 * b + 30.0 * c;
                let cube = -b - 6.0 * c;
                (8.0 * b + 24.0 * c + x * (first + x * (square + x * cube))) / 6.0
            }
            Self::Lanczos { taps } => {
                let sinc = |x: f64| {
                    let angle = x * std::f64::consts::PI;
                    if angle == 0.0 {
                        1.0
                    } else {
                        angle.sin() / angle
                    }
                };
                sinc(x) * sinc(x / f64::from(taps))
            }
            Self::Spline16 => spline(15.0, &[[-3.0, -27.0, 1.0], [-7.0, 12.0, -1.0 / 3.0]]),
            Self::Spline36 => spline(
                209.0,
                &[
                    [-3.0, -453.0, 13.0 / 11.0],
                    [-156.0, 270.0, -6.0 / 11.0],
                    [26.0, -45.0, 1.0 / 11.0],
                ],
            ),
            Self::Spline64 => spline(
                2911.0,
                &[
                    [-3.0, -6387.0, 49.0 / 41.0],
                    [-2328.0, 4032.0, -24.0 / 41.0],
                    [582.0, -1008.0, 6.0 / 41.0],
                    [-97.0, 168.0, -1.0 / 41.0],
                ],
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_are_1_at_their_sample_and_0_at_others() {
        for kernel in [
            DescaleKernel::Bilinear,
            DescaleKernel::bicubic(0.0, 0.5),
            DescaleKernel::lanczos(3),
            DescaleKernel::Spline16,
            DescaleKernel::Spline36,
            DescaleKernel::Spline64,
        ] {
            assert!((kernel.weight(0.0) - 1.0).abs() < 1e-12, "{kernel:?}");
            for place in 1..6 {
                // From both sides, where pieces meet.
                for x in [f64::from(place) - 1e-9, f64::from(place)] {
                    assert!(kernel.weight(x).abs() < 1e-7, "{kernel:?} at {x}");
                }
            }
        }
        // Mitchell-Netravali does not touch the samples, but adds up to 1.
        let kernel = DescaleKernel::bicubic(1.0 / 3.0, 1.0 / 3.0);
        let sum: f64 = (-2..2).map(|x| kernel.weight(f64::from(x) + 0.3)).sum();
        assert!((sum - 1.0).abs() < 1e-12);
    }
}
