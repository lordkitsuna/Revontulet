//! The curves that weigh neighbouring samples when scaling.

use std::f64::consts::PI;

use revontulet_api::Error;
use revontulet_api::Result;

/// How neighbouring samples are weighed when scaling. When scaling down, all
/// but `Point` cover more samples, so that detail too fine for the new size
/// turns into its average, not into false patterns.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum ResizeKernel {
    /// The nearest sample. For pixel art, or doubling each sample.
    Point,
    /// The mean of what a new sample covers, for scaling down. The same as `Bilinear` for scaling
    /// up. For the mean of a whole plane, take it out with `plane` first and scale that to 1x1:
    /// a sample of U or V in 4:2:0 covers more than such a picture.
    Mean,
    /// A straight line between two samples. Soft.
    Bilinear,
    /// Two cubic curves over four samples, as Mitchell and Netravali describe
    /// them, both from -1 to 2. `b` 0 with `c` 0.5 is sharp (Catmull-Rom), 1/3 with 1/3 a balance.
    #[non_exhaustive]
    Bicubic {
        /// The amount of blur.
        b: f32,
        /// The amount of ringing.
        c: f32,
    },
    /// A windowed sinc over twice `taps` samples. Sharp, with some ringing.
    /// `taps` goes from 1 to 16; 3 is common.
    #[non_exhaustive]
    Lanczos {
        /// Samples used on each side.
        taps: u8,
    },
    /// Cubic splines over six samples. Nearly as sharp as Lanczos with 3 taps,
    /// with less ringing.
    Spline36,
}

impl ResizeKernel {
    /// [`ResizeKernel::Bicubic`] with this blur and this ringing.
    #[must_use]
    pub const fn bicubic(b: f32, c: f32) -> Self {
        Self::Bicubic { b, c }
    }

    /// [`ResizeKernel::Lanczos`] with this many samples on each side.
    #[must_use]
    pub const fn lanczos(taps: u8) -> Self {
        Self::Lanczos { taps }
    }

    /// Fails if the kernel's own numbers make no sense.
    pub(crate) fn check(self, filter: &'static str, argument: &'static str) -> Result<()> {
        let reason = match self {
            Self::Lanczos { taps } if !(1..=16).contains(&taps) => {
                format!("Lanczos needs from 1 to 16 taps, not {taps}")
            }
            Self::Bicubic { b, c } if !(-1.0..=2.0).contains(&b) || !(-1.0..=2.0).contains(&c) => {
                // Far beyond, the weights can cancel each other out.
                format!("bicubic needs b and c from -1 to 2, not {b} and {c}")
            }
            _ => return Ok(()),
        };
        Err(Error::invalid_argument(filter, argument, reason))
    }

    /// The distance in samples from which on the weight is zero. For scaling down, `stretch` is
    /// by how much. Otherwise it is 1.
    pub(crate) fn reach(self, stretch: f64) -> f64 {
        match self {
            // Samples have a width too, and may be covered in part.
            Self::Mean => 0.5 * stretch + 0.5,
            _ => self.support() * stretch,
        }
    }

    /// The weight of a sample `distance` samples away, not yet normalised.
    pub(crate) fn stretched_weight(self, distance: f64, stretch: f64) -> f64 {
        match self {
            Self::Mean => (self.reach(stretch) - distance.abs()).clamp(0.0, 1.0),
            _ => self.weight(distance / stretch),
        }
    }

    /// The distance from which on the weight is zero, without stretching.
    fn support(self) -> f64 {
        match self {
            Self::Point => 0.5,
            Self::Mean | Self::Bilinear => 1.0,
            Self::Bicubic { .. } => 2.0,
            Self::Lanczos { taps } => f64::from(taps),
            Self::Spline36 => 3.0,
        }
    }

    /// The same without stretching.
    fn weight(self, distance: f64) -> f64 {
        let x = distance.abs();
        if x >= self.support() {
            return 0.0;
        }
        match self {
            Self::Point => 1.0,
            Self::Mean | Self::Bilinear => 1.0 - x,
            Self::Bicubic { b, c } => bicubic(x, f64::from(b), f64::from(c)),
            Self::Lanczos { taps } => sinc(x) * sinc(x / f64::from(taps)),
            Self::Spline36 => spline36(x),
        }
    }
}

fn bicubic(x: f64, b: f64, c: f64) -> f64 {
    let sum = if x < 1.0 {
        ((12.0 - 9.0 * b - 6.0 * c) * x + (-18.0 + 12.0 * b + 6.0 * c)) * x * x + (6.0 - 2.0 * b)
    } else {
        (((-b - 6.0 * c) * x + (6.0 * b + 30.0 * c)) * x + (-12.0 * b - 48.0 * c)) * x
            + (8.0 * b + 24.0 * c)
    };
    sum / 6.0
}

fn sinc(x: f64) -> f64 {
    if x == 0.0 {
        return 1.0;
    }
    (PI * x).sin() / (PI * x)
}

fn spline36(x: f64) -> f64 {
    if x < 1.0 {
        ((13.0 / 11.0 * x - 453.0 / 209.0) * x - 3.0 / 209.0) * x + 1.0
    } else if x < 2.0 {
        let x = x - 1.0;
        ((-6.0 / 11.0 * x + 270.0 / 209.0) * x - 156.0 / 209.0) * x
    } else {
        let x = x - 2.0;
        ((1.0 / 11.0 * x - 45.0 / 209.0) * x + 26.0 / 209.0) * x
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [ResizeKernel; 7] = [
        ResizeKernel::Point,
        ResizeKernel::Mean,
        ResizeKernel::Bilinear,
        ResizeKernel::bicubic(0.0, 0.5),
        ResizeKernel::bicubic(1.0 / 3.0, 1.0 / 3.0),
        ResizeKernel::lanczos(3),
        ResizeKernel::Spline36,
    ];

    #[test]
    fn weights_of_neighbours_add_up_to_about_one() {
        for kernel in ALL {
            for shift in [0.0, 0.1, 0.25, 0.49] {
                let mut sum = 0.0;
                for sample in -8..=8 {
                    sum += kernel.weight(f64::from(sample) + shift);
                }
                assert!((sum - 1.0).abs() < 0.02, "{kernel:?} at {shift}: {sum}");
            }
        }
    }

    /// Weights are divided by their sum, which must not come near zero.
    #[test]
    fn stretched_weights_do_not_cancel_out() {
        let sum = |kernel: ResizeKernel, stretch: f64, shift: f64| {
            let mut sum = 0.0;
            for sample in -40..=40 {
                sum += kernel.stretched_weight(f64::from(sample) + shift, stretch) / stretch;
            }
            sum
        };
        let mut kernels = ALL[1..].to_vec();
        for b in [-1.0, 0.0, 1.0, 2.0] {
            for c in [-1.0, 0.0, 1.0, 2.0] {
                kernels.push(ResizeKernel::bicubic(b, c));
            }
        }
        for taps in [1, 2, 16] {
            kernels.push(ResizeKernel::lanczos(taps));
        }
        for kernel in kernels {
            for percent in (100_i16..=240).step_by(2) {
                for shift in [0.0, 0.125, 0.25, 0.375, 0.5] {
                    let sum = sum(kernel, f64::from(percent) / 100.0, shift);
                    assert!(
                        (0.5..1.5).contains(&sum),
                        "{kernel:?}, {percent}%, shift {shift}: {sum}"
                    );
                }
            }
        }
    }

    #[test]
    fn curves_have_no_jumps() {
        for kernel in &ALL[1..] {
            for knot in [1.0, 2.0, 3.0] {
                let (before, after) = (kernel.weight(knot - 1e-9), kernel.weight(knot + 1e-9));
                assert!((before - after).abs() < 1e-6, "{kernel:?} at {knot}");
            }
        }
    }

    #[test]
    fn impossible_kernels_are_refused() {
        for kernel in [
            ResizeKernel::lanczos(0),
            ResizeKernel::lanczos(17),
            ResizeKernel::bicubic(f32::NAN, 0.0),
            ResizeKernel::bicubic(0.0, 2.1),
        ] {
            assert!(kernel.check("test", "kernel").is_err(), "{kernel:?}");
        }
    }
}
