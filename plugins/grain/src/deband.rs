//! Smoothing the steps in colour gradients. After flash3kyuu_deband by
//! SAPikachu, in the version neo_f3kdb (GPL-2.0-or-later).

use std::sync::Arc;

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::PlaneLayout;
use revontulet_api::PlaneSize;
use revontulet_api::Result;
use revontulet_api::SampleFormat;

use crate::near::Near;
use crate::random;
use crate::step_filter;
use crate::step_filter::Parts;
use crate::step_filter::Rule;
use crate::step_filter::Source;
use crate::step_filter::Step;
use crate::step_filter::Target;

const NAME: &str = "deband";

/// In steps of 8-bit video.
const MAX_THRESHOLD: f32 = 128.0;

/// See [`random::seed`].
const PURPOSE: u32 = 0xdeba_4d00;

/// Columns and rows after which the dither pattern repeats.
const PATTERN: usize = 16;

/// What banding is, and how to smooth it.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct DebandSettings {
    /// How far away to look at most in each direction, in luma samples, from 1 to
    /// 255.
    pub range: u8,
    /// Differences below this are banding, in steps of 8-bit video, from 0 to
    /// 128. In floats a step is 1/255. f3kdb's `y` is 64 times this. In RGB it is for all planes. 0 leaves
    /// the plane alone.
    pub luma_threshold: f32,
    /// The same for U and V.
    pub chroma_threshold: f32,
    /// Which samples to look at.
    pub samples: DebandSamples,
    /// Whether the mean of the samples has to be close, rather than each of
    /// them. That smooths more, and loses more detail.
    pub compares_mean: bool,
    /// Another number picks other samples.
    pub seed: u32,
}

/// Which samples [`deband`](crate::GrainExt::deband) looks at, at a random
/// distance.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum DebandSamples {
    /// The corners of a tilted square: mode 2 of f3kdb.
    #[default]
    Square,
    /// Above, below, left and right, each pair on its own: mode 4.
    Cross,
    /// Above and below: mode 1.
    Column,
    /// Left and right: mode 3.
    Row,
}

impl Default for DebandSettings {
    fn default() -> Self {
        Self {
            range: 15,
            luma_threshold: 1.0,
            chroma_threshold: 1.0,
            samples: DebandSamples::default(),
            compares_mean: true,
            seed: 0,
        }
    }
}

pub(crate) fn deband(clip: Clip, settings: &DebandSettings) -> Result<Clip> {
    let invalid = |argument, reason| Error::InvalidArgument {
        filter: NAME,
        argument,
        reason,
    };
    if settings.range == 0 {
        return Err(invalid("range", "it must be at least 1".to_owned()));
    }
    for (argument, threshold) in [
        ("luma_threshold", settings.luma_threshold),
        ("chroma_threshold", settings.chroma_threshold),
    ] {
        if !(0.0..=MAX_THRESHOLD).contains(&threshold) {
            let reason = format!("it is {threshold}, but must be from 0 to {MAX_THRESHOLD}");
            return Err(invalid(argument, reason));
        }
    }
    let info = clip.info().clone();
    info.validate()?;
    let mut steps = Vec::with_capacity(info.plane_count());
    for plane in 0..info.plane_count() {
        let threshold = if plane == 0 || info.layout == PlaneLayout::Rgb {
            settings.luma_threshold
        } else {
            settings.chroma_threshold
        };
        if threshold > 0.0 {
            steps.push(Step {
                rule: Box::new(Deband::new(&info, plane, settings, threshold)),
                sources: vec![Source::Plane(plane)],
                target: Target::Plane(plane),
            });
        }
    }
    let parts = Parts {
        name: NAME,
        output: info,
        refuses_interlaced: true,
        scratch: Vec::new(),
        steps,
    };
    Ok(step_filter::apply(clip, parts))
}

struct Deband {
    settings: DebandSettings,
    /// For [`random::random`].
    seed: u32,
    /// In numbers of the sample format.
    threshold: f32,
    /// The size of the first plane.
    luma: PlaneSize,
    /// Luma samples that one sample of this plane covers.
    columns: i32,
    rows: i32,
    /// What to add before cutting off fractions. `None` for floats.
    dither: Option<Arc<[f32]>>,
}

/// Numbers from 0 to 1, spread evenly: a Bayer matrix.
fn dither_pattern() -> Vec<f32> {
    let mut pattern = Vec::with_capacity(PATTERN * PATTERN);
    for y in 0..PATTERN {
        for x in 0..PATTERN {
            let mut value = 0;
            for bit in 0..PATTERN.ilog2() {
                let (x, y) = (x >> bit & 1, y >> bit & 1);
                value = value << 2 | (x ^ y) << 1 | y;
            }
            pattern.push(value as f32 / (PATTERN * PATTERN) as f32);
        }
    }
    pattern
}

impl Deband {
    fn new(info: &ClipInfo, plane: usize, settings: &DebandSettings, threshold: f32) -> Self {
        let luma = info.plane_size(0).expect("every clip has a first plane");
        let size = info.plane_size(plane).expect("the plane exists");
        let step = match info.sample.max_value() {
            Some(most) => (f32::from(most) + 1.0) / 256.0,
            None => 1.0 / 255.0,
        };
        let is_integer = info.sample != SampleFormat::F32;
        Self {
            settings: *settings,
            seed: random::seed(PURPOSE, settings.seed),
            threshold: threshold * step,
            luma,
            columns: luma.width.div_ceil(size.width) as i32,
            rows: luma.height.div_ceil(size.height) as i32,
            dither: is_integer.then(|| dither_pattern().into()),
        }
    }

    /// The mean if it counts as the same colour, or the sample itself.
    fn smoothed(&self, middle: f32, others: &[f32]) -> f32 {
        let mean = others.iter().sum::<f32>() / others.len() as f32;
        let is_near = |other: f32| (other - middle).abs() < self.threshold;
        let is_banding = if self.settings.compares_mean {
            is_near(mean)
        } else {
            others.iter().all(|&other| is_near(other))
        };
        if is_banding { mean } else { middle }
    }
}

impl Rule for Deband {
    fn made(&self, near: &Near<'_>) -> f32 {
        // Distances are in luma samples, so U and V look at the same places.
        let (x, y) = (near.x as i32 * self.columns, near.y as i32 * self.rows);
        let room = |place: i32, length: usize| place.min(length as i32 - place - 1);
        let across = room(x, self.luma.width);
        let down = room(y, self.luma.height);
        let room = match self.settings.samples {
            DebandSamples::Column => down,
            DebandSamples::Row => across,
            _ => across.min(down),
        };
        let range = room.clamp(0, i32::from(self.settings.range));
        let bits = random::random(x, y, self.seed);
        let distance = |bits: u32| {
            let choices = 2 * range.cast_unsigned() + 1;
            (((bits * choices) >> 16).cast_signed() - range).abs()
        };
        let (first, second) = (distance(bits & 0xffff), distance(bits >> 16));
        let at = |x: i32, y: i32| near.at(0, x as isize, y as isize);
        let middle = at(0, 0);
        let column = || {
            let away = first / self.rows;
            self.smoothed(middle, &[at(0, away), at(0, -away)])
        };
        let row = || {
            let away = first / self.columns;
            self.smoothed(middle, &[at(away, 0), at(-away, 0)])
        };
        let made = match self.settings.samples {
            DebandSamples::Square => {
                let (x, y) = (first / self.columns, second / self.rows);
                let (turned_x, turned_y) = (second / self.columns, -(first / self.rows));
                let corners = [
                    at(x, y),
                    at(turned_x, turned_y),
                    at(-x, -y),
                    at(-turned_x, -turned_y),
                ];
                self.smoothed(middle, &corners)
            }
            DebandSamples::Cross => 0.5 * (column() + row()),
            DebandSamples::Column => column(),
            DebandSamples::Row => row(),
        };
        if self.dither.is_some() {
            let place = near.y % PATTERN * PATTERN + near.x % PATTERN;
            (made + near.table[place]).floor()
        } else {
            made
        }
    }

    fn text(&self) -> String {
        let room = match self.settings.samples {
            DebandSamples::Column => "room.y",
            DebandSamples::Row => "room.x",
            _ => "min(room.x, room.y)",
        };
        let pair_test = if self.settings.compares_mean {
            "is_near(mean, middle)"
        } else {
            "is_near(one, middle) && is_near(other, middle)"
        };
        let corner_test = if self.settings.compares_mean {
            "is_near(mean, middle)"
        } else {
            "is_near(a, middle) && is_near(b, middle) && is_near(c, middle) && is_near(d, middle)"
        };
        let made = match self.settings.samples {
            DebandSamples::Square => "square(at, first, second)",
            DebandSamples::Cross => "0.5 * (column(at, first) + row(at, first))",
            DebandSamples::Column => "column(at, first)",
            DebandSamples::Row => "row(at, first)",
        };
        let result = if self.dither.is_some() {
            format!("floor(made + table(at.y % {PATTERN} * {PATTERN} + at.x % {PATTERN}))")
        } else {
            "made".to_owned()
        };
        format!(
            "{}
const SAMPLE = vec2({}, {});

fn is_near(one: f32, other: f32) -> bool {{ return abs(one - other) < {:?}; }}

fn pair(at: vec2<i32>, away: vec2<i32>) -> f32 {{
    let middle = source0(at);
    let one = source0(at + away);
    let other = source0(at - away);
    let mean = 0.5 * (one + other);
    return select(middle, mean, {pair_test});
}}

fn column(at: vec2<i32>, first: i32) -> f32 {{ return pair(at, vec2(0, first / SAMPLE.y)); }}
fn row(at: vec2<i32>, first: i32) -> f32 {{ return pair(at, vec2(first / SAMPLE.x, 0)); }}

fn square(at: vec2<i32>, first: i32, second: i32) -> f32 {{
    let away = vec2(first, second) / SAMPLE;
    let turned = vec2(second / SAMPLE.x, -(first / SAMPLE.y));
    let middle = source0(at);
    let a = source0(at + away);
    let b = source0(at + turned);
    let c = source0(at - away);
    let d = source0(at - turned);
    let mean = 0.25 * (a + b + c + d);
    return select(middle, mean, {corner_test});
}}

fn distance_for(bits: u32, range: i32) -> i32 {{
    return abs(i32((bits * u32(2 * range + 1)) >> 16u) - range);
}}

fn pixel(at: vec2<i32>) -> f32 {{
    let place = at * SAMPLE;
    let room = min(place, vec2({}, {}) - place - 1);
    let range = clamp({room}, 0, {});
    let bits = random(place.x, place.y, {}u);
    let first = distance_for(bits & 0xffffu, range);
    let second = distance_for(bits >> 16u, range);
    let made = {made};
    return {result};
}}
",
            random::TEXT,
            self.columns,
            self.rows,
            self.threshold,
            self.luma.width,
            self.luma.height,
            self.settings.range,
            self.seed,
        )
    }

    fn table(&self) -> Option<Arc<[f32]>> {
        self.dither.clone()
    }
}
