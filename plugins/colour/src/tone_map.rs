//! Fitting bright light into the range of a screen. After tonemap by ifb
//! (GPL-2.0-or-later).

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::FrameProperties;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;
use revontulet_api::SampleFormat;
use revontulet_api::TransferFunction;

use crate::near::Near;
use crate::step_filter;
use crate::step_filter::Parts;
use crate::step_filter::Rule;
use crate::step_filter::Source;
use crate::step_filter::Step;
use crate::step_filter::Target;

const NAME: &str = "tone_map";

/// Which curve to squeeze light with. `peak` is the light that becomes white, after
/// `exposure`, from 1 to 10000. 1 is the white of ordinary video, or 203 candela per
/// square metre: HDR made for 1000 has its peak at 4.9.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum ToneCurve {
    /// The curve that John Hable made for a game. Looks like film, and is darker
    /// than the others. An exposure of 2 and a peak of 11.2 are usual.
    #[non_exhaustive]
    Hable {
        /// The light that becomes white.
        peak: f32,
    },
    /// Leaves dark places as they are and squeezes only the rest. Keeps most of the
    /// contrast.
    #[non_exhaustive]
    Mobius {
        /// The light that becomes white.
        peak: f32,
        /// Up to here nothing changes, from 0 to 0.99. 0.3 is usual.
        linear_until: f32,
    },
    /// The simplest curve. Squeezes everything.
    #[non_exhaustive]
    Reinhard {
        /// The light that becomes white.
        peak: f32,
        /// How bright the middle gets, from 0.01 to 0.99. 0.5 is usual.
        contrast: f32,
    },
}

impl ToneCurve {
    /// Hable's curve.
    #[must_use]
    pub const fn hable(peak: f32) -> Self {
        Self::Hable { peak }
    }

    /// The Möbius curve that starts at `linear_until`.
    #[must_use]
    pub const fn mobius(peak: f32, linear_until: f32) -> Self {
        Self::Mobius { peak, linear_until }
    }

    /// Reinhard's curve.
    #[must_use]
    pub const fn reinhard(peak: f32, contrast: f32) -> Self {
        Self::Reinhard { peak, contrast }
    }

    fn check(self) -> Result<()> {
        let within = |argument, value: f32, least: f32, most: f32| {
            if (least..=most).contains(&value) {
                return Ok(());
            }
            let reason = format!("it is {value}, but must be from {least} to {most}");
            Err(invalid(argument, reason))
        };
        let (Self::Hable { peak } | Self::Mobius { peak, .. } | Self::Reinhard { peak, .. }) = self;
        within("peak", peak, 1.0, 10_000.0)?;
        match self {
            Self::Hable { .. } => Ok(()),
            Self::Mobius { linear_until, .. } => within("linear_until", linear_until, 0.0, 0.99),
            Self::Reinhard { contrast, .. } => within("contrast", contrast, 0.01, 0.99),
        }
    }
}

/// All three curves are fractions: `scale * (x * (a x + b) + c) / (x * (d x + e) + f)`
/// for light above `linear_until`.
#[derive(Clone, Copy, Debug)]
struct Fraction {
    exposure: f32,
    peak: f32,
    linear_until: f32,
    scale: f32,
    above: [f32; 3],
    below: [f32; 3],
}

impl Fraction {
    fn new(curve: ToneCurve, exposure: f32) -> Self {
        let (ToneCurve::Hable { peak }
        | ToneCurve::Mobius { peak, .. }
        | ToneCurve::Reinhard { peak, .. }) = curve;
        let mut fraction = Self {
            exposure,
            peak,
            linear_until: 0.0,
            scale: 1.0,
            above: [0.0, 1.0, 0.0],
            below: [0.0, 0.0, 1.0],
        };
        match curve {
            ToneCurve::Hable { peak } => {
                // (x (A x + C B) + D E) / (x (A x + B) + D F) - E / F, on one
                // fraction bar.
                let [a, b, c, d, e, f] = [0.15, 0.5, 0.1, 0.2, 0.02, 0.3];
                let toe = e / f;
                fraction.above = [a * (1.0 - toe), b * (c - toe), 0.0];
                fraction.below = [a, b, d * f];
                fraction.scale = 1.0 / fraction.squeeze(peak);
            }
            // Nothing is brighter than white.
            ToneCurve::Mobius { peak, .. } if peak <= 1.0 => {}
            ToneCurve::Mobius { peak, linear_until } => {
                let j = linear_until;
                let a = -j * j * (peak - 1.0) / (j * j - 2.0 * j + peak);
                let b = (j * j - 2.0 * j * peak + peak) / (peak - 1.0);
                fraction.linear_until = j;
                fraction.scale = (b * b + 2.0 * b * j + j * j) / (b - a);
                fraction.above = [0.0, 1.0, a];
                fraction.below = [0.0, 1.0, b];
            }
            ToneCurve::Reinhard { peak, contrast } => {
                let offset = (1.0 - contrast) / contrast;
                fraction.scale = (peak + offset) / peak;
                fraction.below = [0.0, 1.0, offset];
            }
        }
        fraction
    }

    fn squeeze(&self, x: f32) -> f32 {
        let part = |[square, first, constant]: [f32; 3]| x * (square * x + first) + constant;
        self.scale * part(self.above) / part(self.below)
    }
}

impl Rule for Fraction {
    fn made(&self, near: &Near<'_>) -> f32 {
        let mut light = near.at(0, 0, 0);
        if near.numbers[0] > 0.0 {
            light = pq_light(light);
        }
        let light = (light * self.exposure).clamp(0.0, self.peak);
        if light <= self.linear_until {
            return light;
        }
        self.squeeze(light).min(1.0)
    }

    fn number_count(&self) -> usize {
        1
    }

    fn numbers(&self, properties: &FrameProperties) -> Result<Vec<f32>> {
        match properties.colour.transfer {
            TransferFunction::Linear => Ok(vec![0.0]),
            TransferFunction::Pq => Ok(vec![1.0]),
            other => {
                let reason = format!("its transfer function is {other:?}, not Linear or Pq");
                Err(invalid("clip", reason))
            }
        }
    }

    fn text(&self) -> String {
        let part = |[square, first, constant]: [f32; 3]| {
            format!("(x * ({square:?} * x + {first:?}) + {constant:?})")
        };
        format!(
            "
fn pq_light(sample: f32) -> f32 {{
    let power = pow(clamp(sample, 0.0, 1.0), {:?});
    let base = max(power - {PQ_1:?}, 0.0) / ({PQ_2:?} - {PQ_3:?} * power);
    return pow(base, {:?}) * {PQ_WHITES:?};
}}
fn pixel(at: vec2<i32>) -> f32 {{
    var light = source0(at);
    if number0() > 0.0 {{ light = pq_light(light); }}
    let x = clamp(light * {:?}, 0.0, {:?});
    if x <= {:?} {{ return x; }}
    return min({:?} * {} / {}, 1.0);
}}
",
            1.0 / PQ_OUTER,
            1.0 / PQ_INNER,
            self.exposure,
            self.peak,
            self.linear_until,
            self.scale,
            part(self.above),
            part(self.below)
        )
    }
}

// The curve of PQ (SMPTE ST 2084).
const PQ_INNER: f32 = 2610.0 / 16_384.0;
const PQ_OUTER: f32 = 2523.0 / 32.0;
const PQ_1: f32 = 3424.0 / 4096.0;
const PQ_2: f32 = 2413.0 / 128.0;
const PQ_3: f32 = 2392.0 / 128.0;
/// How many times brighter its 1 is than the white of ordinary video, which has 203
/// candela per square metre in HDR (ITU-R BT.2408).
const PQ_WHITES: f32 = 10_000.0 / 203.0;

/// The light of a sample in PQ, where 1 is the white of ordinary video.
fn pq_light(sample: f32) -> f32 {
    let power = sample.clamp(0.0, 1.0).powf(1.0 / PQ_OUTER);
    let base = (power - PQ_1).max(0.0) / (PQ_2 - PQ_3 * power);
    base.powf(1.0 / PQ_INNER) * PQ_WHITES
}

/// What is true of the screen and the light before is not true any more.
fn relabel(properties: &mut FrameProperties) {
    properties.colour.transfer = TransferFunction::Linear;
    properties.mastering_display = None;
    properties.content_light = None;
}

fn invalid(argument: &'static str, reason: String) -> Error {
    Error::InvalidArgument {
        filter: NAME,
        argument,
        reason,
    }
}

pub(crate) fn tone_map(clip: Clip, curve: &ToneCurve, exposure: f32) -> Result<Clip> {
    let info = clip.info().clone();
    info.validate()?;
    if info.sample != SampleFormat::F32 || info.layout != PlaneLayout::Rgb {
        let reason = "it is not RGB in floats: convert it first".to_owned();
        return Err(invalid("clip", reason));
    }
    curve.check()?;
    if !(0.001..=1000.0).contains(&exposure) {
        let reason = format!("it is {exposure}, but must be from 0.001 to 1000");
        return Err(invalid("exposure", reason));
    }
    let fraction = Fraction::new(*curve, exposure);
    let step = |plane| Step {
        rule: Box::new(fraction),
        sources: vec![Source::Plane(plane)],
        target: Target::Plane(plane),
    };
    let parts = Parts {
        name: NAME,
        steps: (0..info.plane_count()).map(step).collect(),
        output: info,
        relabel,
        refuses_interlaced: false,
        scratch: Vec::new(),
    };
    Ok(step_filter::apply(clip, parts))
}
