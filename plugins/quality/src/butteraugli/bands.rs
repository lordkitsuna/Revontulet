//! Splitting a picture into bands on the CPU.

use crate::blur::Blur;
use crate::picture::Picture;

use super::numbers::Blurs;
use super::numbers::COLOUR_HALVES;
use super::numbers::COLOUR_KEPT;
use super::numbers::CONES;
use super::numbers::DARK;
use super::numbers::FINEST_CUT;
use super::numbers::FINEST_GAIN;
use super::numbers::FINEST_LIMIT;
use super::numbers::HIGH_CUT;
use super::numbers::HIGH_GAIN;
use super::numbers::HIGH_LIFT;
use super::numbers::HIGH_LIMIT;
use super::numbers::LEAST_SENSITIVITY;
use super::numbers::LIMIT_SLOPE;
use super::numbers::LOW_GAINS;
use super::numbers::LOW_Y_IN_B;
use super::numbers::MIDDLE_CUT;
use super::numbers::MIDDLE_LIFT;
use super::numbers::RESPONSE;

/// A picture as the eye sees it, by how fast it changes from place to place.
pub(super) struct Bands {
    pub low: Picture,
    pub middle: Picture,
    /// X and Y.
    pub high: [Vec<f32>; 2],
    pub finest: [Vec<f32>; 2],
}

impl Bands {
    /// `light` is linear.
    pub(super) fn new(light: &Picture, brightness: f32, blurs: &Blurs) -> Self {
        let seen = seen(light, &blurred(light, &blurs.adapted), brightness);
        let slow = blurred(&seen, &blurs.low);
        let rest = seen.mixed(&slow, subtracted);
        let low = slow.mixed(&slow, |[x, y, b], _| {
            let [x_gain, y_gain, b_gain] = LOW_GAINS;
            [x * x_gain, y * y_gain, (b + LOW_Y_IN_B * y) * b_gain]
        });
        let smooth = blurred(&rest, &blurs.middle);
        let detail = rest.mixed(&smooth, |rest, smooth| {
            let [x, y, b] = subtracted(rest, smooth);
            let hidden = COLOUR_HALVES / (y * y + COLOUR_HALVES);
            [x * (hidden * (1.0 - COLOUR_KEPT) + COLOUR_KEPT), y, b]
        });
        let middle = smooth.mixed(&smooth, |[x, y, b], _| {
            [cut(x, MIDDLE_CUT), lifted(y, MIDDLE_LIFT), b]
        });
        let [detail_x, detail_y, _] = &detail.planes;
        let smooth_x = blurs.high.apply(detail_x, light.width);
        let smooth_y = blurs.high.apply(detail_y, light.width);
        let limited: Vec<f32> = smooth_y.iter().map(|&y| limited(y, HIGH_LIMIT)).collect();
        let finest_x = detail_x.iter().zip(&smooth_x);
        let finest_y = detail_y.iter().zip(&limited);
        Self {
            low,
            middle,
            finest: [
                finest_x
                    .map(|(all, smooth)| cut(all - smooth, FINEST_CUT))
                    .collect(),
                finest_y
                    .map(|(all, smooth)| self::limited(all - smooth, FINEST_LIMIT) * FINEST_GAIN)
                    .collect(),
            ],
            high: [
                smooth_x.iter().map(|&x| cut(x, HIGH_CUT)).collect(),
                limited
                    .iter()
                    .map(|y| lifted(y * HIGH_GAIN, HIGH_LIFT))
                    .collect(),
            ],
        }
    }
}

fn blurred(picture: &Picture, blur: &Blur) -> Picture {
    let planes = picture.planes.each_ref();
    picture.with(planes.map(|plane| blur.apply(plane, picture.width)))
}

fn subtracted(one: [f32; 3], other: [f32; 3]) -> [f32; 3] {
    [0, 1, 2].map(|plane| one[plane] - other[plane])
}

/// What the cones report for `light`. The eye adapts to the light around, which is `adapted`.
fn seen(light: &Picture, adapted: &Picture, brightness: f32) -> Picture {
    light.mixed(adapted, |light, adapted| {
        let [long, medium, short] = [0, 1, 2].map(|cone| {
            let absorbed = |light: [f32; 3]| {
                let shares = CONES[cone].iter().zip(light);
                DARK[cone]
                    + shares
                        .map(|(share, light)| share * light * brightness)
                        .sum::<f32>()
            };
            let around = absorbed(adapted).max(DARK[cone]);
            let [gain, before, after] = RESPONSE;
            let sensitivity = (gain * (around + before).ln() + after) / around;
            (absorbed(light) * sensitivity.max(LEAST_SENSITIVITY)).max(DARK[cone])
        });
        [long - medium, long + medium, short]
    })
}

/// Moves a number towards 0 by `by`, but not beyond.
fn cut(number: f32, by: f32) -> f32 {
    (number.abs() - by).max(0.0).copysign(number)
}

/// Moves a number away from 0 by `by`, but to no more than its double.
fn lifted(number: f32, by: f32) -> f32 {
    number + number.clamp(-by, by)
}

fn limited(number: f32, limit: f32) -> f32 {
    let beyond = (number.abs() - limit).max(0.0);
    number - (beyond * (1.0 - LIMIT_SLOPE)).copysign(number)
}
