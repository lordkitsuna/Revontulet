//! The errors of one size, on the CPU.
//!
//! The original blurs the squares of both pictures, and subtracts large numbers that are nearly
//! the same. With floats of 32 bits, two equal pictures would not get 100 that way. The squared
//! difference of both says the same, and is 0 for them.

use crate::blur::Blur;
use crate::picture::Picture;

use super::weights;
use super::weights::CONE_BIAS;
use super::weights::CONES;
use super::weights::STABILISER;
use super::weights::ScaleWeights;

/// How one sample of one plane differs.
pub(super) struct Errors {
    /// How much less alike the patterns around it are.
    structure: f64,
    /// How much more it stands out than in the original, as with noise and edges of blocks.
    added: f64,
    /// How much less it does, as after blurring.
    lost: f64,
}

/// What is known about one plane of both pictures at one place. The measured clip comes first.
struct Samples {
    own: [f32; 2],
    /// After blurring.
    means: [f32; 2],
    /// The blurred square of the difference.
    differences: f32,
    /// The blurred product.
    products: f32,
}

impl Errors {
    fn new(samples: &Samples) -> Self {
        let [mean, original_mean] = samples.means;
        let difference = mean - original_mean;
        let shared = 2.0 * (samples.products - mean * original_mean) + STABILISER;
        let square = difference * difference;
        // How much both vary, without what they share.
        let apart = samples.differences - square;
        let structure = (apart + square * shared) / (shared + apart);
        let edge = (samples.own[0] - mean).abs();
        let original_edge = (samples.own[1] - original_mean).abs();
        let change = (1.0 + f64::from(edge)) / (1.0 + f64::from(original_edge)) - 1.0;
        Self {
            structure: f64::from(structure).max(0.0),
            added: change.max(0.0),
            lost: (-change).max(0.0),
        }
    }
}

/// From linear light to X, Y and B, each from about 0 to 1.
pub(super) fn seen(picture: &Picture) -> Picture {
    let [red, green, blue] = &picture.planes;
    let mut planes = [const { Vec::new() }; 3];
    for plane in &mut planes {
        plane.reserve(red.len());
    }
    for at in 0..red.len() {
        let [long, medium, short] = CONES.map(|[from_red, from_green, from_blue]| {
            let light = from_red * red[at] + from_green * green[at] + from_blue * blue[at];
            (light + CONE_BIAS).max(0.0).cbrt() - CONE_BIAS.cbrt()
        });
        let brightness = 0.5 * (long + medium);
        planes[0].push(0.5 * (long - medium) * 14.0 + 0.42);
        planes[1].push(brightness + 0.01);
        planes[2].push(short - brightness + 0.55);
    }
    picture.with(planes)
}

/// Makes each sample from those of two pictures, and blurs the result.
fn blurred(
    blur: &Blur,
    [one, other]: [&Picture; 2],
    combine: impl Fn(f32, f32) -> f32,
) -> [Vec<f32>; 3] {
    [0, 1, 2].map(|plane| {
        let pairs = one.planes[plane].iter().zip(&other.planes[plane]);
        let combined: Vec<f32> = pairs.map(|(&one, &other)| combine(one, other)).collect();
        blur.apply(&combined, one.width)
    })
}

/// All weighted errors of two pictures as the eye sees them.
pub(super) fn weighted_errors(picture: &Picture, original: &Picture, scale: &ScaleWeights) -> f64 {
    let blur = weights::blur();
    let both = [picture, original];
    let mean = blurred(&blur, [picture, picture], |one, _| one);
    let original_mean = blurred(&blur, [original, original], |one, _| one);
    let products = blurred(&blur, both, |one, other| one * other);
    let differences = blurred(&blur, both, |one, other| (one - other) * (one - other));
    let count = (picture.width * picture.height) as f64;
    let mut weighted = 0.0;
    for plane in 0..3 {
        let mut sums = [0.0; 3];
        let mut fourths = [0.0; 3];
        for at in 0..picture.planes[plane].len() {
            let errors = Errors::new(&Samples {
                own: [picture.planes[plane][at], original.planes[plane][at]],
                means: [mean[plane][at], original_mean[plane][at]],
                differences: differences[plane][at],
                products: products[plane][at],
            });
            let errors = [errors.structure, errors.added, errors.lost];
            for (kind, error) in errors.into_iter().enumerate() {
                sums[kind] += error;
                fourths[kind] += error * error * error * error;
            }
        }
        for kind in 0..3 {
            weighted += scale.means[kind][plane] * sums[kind] / count;
            weighted += scale.fourths[kind][plane] * (fourths[kind] / count).sqrt().sqrt();
        }
    }
    weighted
}
