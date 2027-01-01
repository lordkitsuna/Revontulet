//! Smoothing the steps in colour gradients. After flash3kyuu_deband by
//! SAPikachu, in the version neo_f3kdb (GPL-2.0-or-later).

use std::sync::Arc;

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::PlaneLayout;
use revontulet_api::PlaneSize;
use revontulet_api::Result;

use crate::near::Near;
use crate::random;
use crate::step_filter;
use crate::step_filter::Parts;
use crate::step_filter::Rule;
use crate::step_filter::Source;
use crate::step_filter::Step;
use crate::step_filter::Target;

const NAME: &str = "deband";

/// How far away samples can be.
const MAX_RADIUS: usize = 255;
/// In steps of 8-bit video.
const MAX_THRESHOLD: f32 = 128.0;

/// See [`random::seed`].
const PURPOSE: u32 = 0xdeba_4d00;

/// How far from a place to measure how the picture rises there, in samples.
const SLOPE_REACH: i32 = 20;

/// Smaller sums of differences are flat, in steps of 8-bit video. They are 0 in integers.
const FLAT: f32 = 1.0 / 256.0;

/// Smoothing fades out over one part in so many of each limit.
const FADE: f32 = 3.0;

/// The curve of that: nearly all is smoothed until shortly before the limit.
const FADE_CURVE: f32 = 0.1;

/// Columns and rows after which the dither pattern repeats.
const PATTERN: usize = 16;

/// What banding is, and how to smooth it.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct DebandSettings {
    /// How far away to look at most in each direction, in luma samples, from 1 to 255. 15 by
    /// default.
    pub radius: usize,
    /// Differences below this are banding, in steps of 8-bit video, from 0 to 128. In floats a step
    /// is 1/255. f3kdb's `y` is 64 times this. In RGB it is for all planes. 0 leaves the plane
    /// alone. 1 by default.
    pub threshold: f32,
    /// The same for U and V. 1 by default.
    pub chroma_threshold: f32,
    /// Which samples to look at. [`DebandSamples::Square`] by default.
    pub samples: DebandSamples,
    /// Whether the mean of the samples has to be close, rather than each of them. That smooths
    /// more, and loses more detail. On by default.
    pub compares_mean: bool,
    /// More conditions that keep detail. With them all samples are averaged at once, and
    /// `compares_mean` does nothing. In 8 bits it needs thresholds above 1. `None` by default.
    pub detail: Option<DebandDetail>,
    /// Another number picks other samples. 0 by default.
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

/// What else has to hold for [`deband`](crate::GrainExt::deband) to take the mean of the samples,
/// besides that the mean is closer than the threshold of the plane. With [`DebandSamples::Cross`]
/// these are modes 5 to 7 of f3kdb.
///
/// In 8 bits a step of banding differs by 1. So with a threshold of 1, nothing is smoothed but what
/// `slopes` boosts. Take 2 or more there.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct DebandDetail {
    /// Each sample has to differ by less, in thresholds of the plane, from 0.01 to 100. Smaller
    /// keeps more edges. 1 by default.
    pub most_difference: f32,
    /// How much a line may bend that goes from a sample through the middle to the one across: the
    /// sum of the two less twice the middle has to be smaller, in thresholds of the plane, from
    /// 0.01 to 100. Smaller keeps more texture. 1 by default.
    pub most_bend: f32,
    /// Whether smoothing fades out over the last third of each limit, instead of stopping at once at
    /// the limit. On by default, which is mode 6. Off is mode 5.
    pub is_gradual: bool,
    /// Whether to smooth even slopes more, which is mode 7. `None` by default.
    pub slopes: Option<DebandSlopes>,
}

/// Multiplies all limits where the picture rises in the same direction in the middle and at the samples
/// around, or is flat in all these places. The direction is measured over 40 samples.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct DebandSlopes {
    /// What to multiply the limits by, from 0 to 100. 1.5 by default. With 0 nothing is smoothed
    /// there.
    pub boost: f32,
    /// By how much the directions may differ, in degrees from 0 to 90. Up and down along the same
    /// line count as one direction. 27 by default, which is 0.15 for f3kdb's `max_angle`.
    pub most_angle: f32,
}

impl Default for DebandDetail {
    fn default() -> Self {
        Self {
            most_difference: 1.0,
            most_bend: 1.0,
            is_gradual: true,
            slopes: None,
        }
    }
}

impl Default for DebandSlopes {
    fn default() -> Self {
        Self {
            boost: 1.5,
            most_angle: 27.0,
        }
    }
}

impl Default for DebandSettings {
    fn default() -> Self {
        Self {
            radius: 15,
            threshold: 1.0,
            chroma_threshold: 1.0,
            samples: DebandSamples::default(),
            compares_mean: true,
            detail: None,
            seed: 0,
        }
    }
}

pub(crate) fn deband(clip: Clip, settings: &DebandSettings) -> Result<Clip> {
    let invalid = |argument, reason| Error::invalid_argument(NAME, argument, reason);
    if !(1..=MAX_RADIUS).contains(&settings.radius) {
        let found = settings.radius;
        let reason = format!("it is {found}, but must be from 1 to {MAX_RADIUS}");
        return Err(invalid("radius", reason));
    }
    for (argument, threshold) in [
        ("threshold", settings.threshold),
        ("chroma_threshold", settings.chroma_threshold),
    ] {
        if !(0.0..=MAX_THRESHOLD).contains(&threshold) {
            let reason = format!("it is {threshold}, but must be from 0 to {MAX_THRESHOLD}");
            return Err(invalid(argument, reason));
        }
    }
    if let Some(detail) = &settings.detail {
        let mut checks = vec![
            (
                "detail.most_difference",
                detail.most_difference,
                0.01,
                100.0,
            ),
            ("detail.most_bend", detail.most_bend, 0.01, 100.0),
        ];
        if let Some(slopes) = &detail.slopes {
            checks.push(("detail.slopes.boost", slopes.boost, 0.0, 100.0));
            checks.push(("detail.slopes.most_angle", slopes.most_angle, 0.0, 90.0));
        }
        for (argument, found, least, most) in checks {
            if !(least..=most).contains(&found) {
                let reason = format!("it is {found}, but must be from {least} to {most}");
                return Err(invalid(argument, reason));
            }
        }
    }
    let info = clip.info().clone();
    info.validate()?;
    let mut steps = Vec::with_capacity(info.plane_count());
    for plane in 0..info.plane_count() {
        let threshold = if plane == 0 || info.layout == PlaneLayout::Rgb {
            settings.threshold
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
    /// The square of [`FLAT`] in them.
    flat: f32,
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
        let is_integer = !info.sample.is_float();
        Self {
            settings: settings.clone(),
            seed: random::seed(PURPOSE, settings.seed),
            threshold: threshold * step,
            flat: (FLAT * step).powi(2),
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

/// How the picture rises to the right and upwards at so many columns and rows from the middle.
fn slope(near: &Near<'_>, x: i32, y: i32) -> [f32; 2] {
    let at = |right: i32, down: i32| {
        let (x, y) = (x + right * SLOPE_REACH, y + down * SLOPE_REACH);
        near.at(0, x as isize, y as isize)
    };
    let (left, right) = (
        at(-1, -1) + 2.0 * at(-1, 0) + at(-1, 1),
        at(1, -1) + 2.0 * at(1, 0) + at(1, 1),
    );
    let (above, below) = (
        at(-1, -1) + 2.0 * at(0, -1) + at(1, -1),
        at(-1, 1) + 2.0 * at(0, 1) + at(1, 1),
    );
    [right - left, above - below]
}

/// The sine and cosine of an angle from 0 to 90 degrees.
fn sine_and_cosine(degrees: f32) -> (f32, f32) {
    let (sine, cosine) = degrees.to_radians().sin_cos();
    // That of 90 degrees comes out just below 0.
    (sine, cosine.max(0.0))
}

impl DebandDetail {
    /// How much of the mean to take, from 0 to 1, for a difference and its limit.
    fn part(&self, difference: f32, limit: f32) -> f32 {
        if self.is_gradual && limit > 0.0 {
            ((limit - difference) * (FADE / limit)).clamp(0.0, 1.0)
        } else {
            f32::from(difference < limit)
        }
    }
}

impl Deband {
    /// Without [`DebandDetail`].
    fn plain(&self, near: &Near<'_>, first: i32, second: i32) -> f32 {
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
        match self.settings.samples {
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
        }
    }

    /// The mean of the samples at `places` and across from them, as far as `detail` lets it.
    fn careful(&self, near: &Near<'_>, detail: &DebandDetail, places: &[[i32; 2]]) -> f32 {
        let at = |x: i32, y: i32| near.at(0, x as isize, y as isize);
        let middle = at(0, 0);
        let boost = match &detail.slopes {
            Some(slopes) if self.is_even(near, slopes, places) => slopes.boost,
            _ => 1.0,
        };
        let limit = self.threshold * boost;
        let mut part = 1.0;
        let mut sum = 0.0;
        for &[x, y] in places {
            let (one, other) = (at(x, y), at(-x, -y));
            sum += one + other;
            let difference = (one - middle).abs().max((other - middle).abs());
            let bend = ((one - middle) + (other - middle)).abs();
            part *= detail.part(difference, limit * detail.most_difference)
                * detail.part(bend, limit * detail.most_bend);
        }
        let change = sum / (2 * places.len()) as f32 - middle;
        part *= detail.part(change.abs(), limit);
        if part > 0.0 {
            middle + change * part.powf(FADE_CURVE)
        } else {
            middle
        }
    }

    /// WGSL for the same.
    fn careful_text(&self, detail: &DebandDetail) -> String {
        let (below, beside) = ("vec2(0, first / SAMPLE.y)", "vec2(first / SAMPLE.x, 0)");
        let (corner, turned) = (
            "vec2(first, second) / SAMPLE",
            "vec2(second / SAMPLE.x, -(first / SAMPLE.y))",
        );
        let places = match self.settings.samples {
            DebandSamples::Square => vec![corner, turned],
            DebandSamples::Cross => vec![below, beside],
            DebandSamples::Column => vec![below],
            DebandSamples::Row => vec![beside],
        };
        let count = places.len();
        let part = if detail.is_gradual {
            format!(
                "if limit > 0.0 {{ return clamp((limit - difference) * ({FADE:?} / limit), 0.0, 1.0); }}
    return 0.0;"
            )
        } else {
            "return select(0.0, 1.0, difference < limit);".to_owned()
        };
        let mut text = format!(
            "
fn part(difference: f32, limit: f32) -> f32 {{
    {part}
}}
"
        );
        let mut limit = format!("{:?}", self.threshold);
        if let Some(slopes) = &detail.slopes {
            let (sine, cosine) = sine_and_cosine(slopes.most_angle);
            text += &format!(
                "
fn slope(at: vec2<i32>) -> vec2<f32> {{
    let far = {SLOPE_REACH};
    let a = source0(at + vec2(-far, -far));
    let b = source0(at + vec2(far, -far));
    let c = source0(at + vec2(-far, far));
    let d = source0(at + vec2(far, far));
    let left = a + 2.0 * source0(at + vec2(-far, 0)) + c;
    let right = b + 2.0 * source0(at + vec2(far, 0)) + d;
    let above = a + 2.0 * source0(at + vec2(0, -far)) + b;
    let below = c + 2.0 * source0(at + vec2(0, far)) + d;
    return vec2(right - left, above - below);
}}

fn is_alike(own: vec2<f32>, other: vec2<f32>) -> bool {{
    let is_flat = dot(own, own) < {:?};
    if is_flat != (dot(other, other) < {:?}) {{ return false; }}
    let across = abs(own.x * other.y - own.y * other.x);
    return is_flat || across * {cosine:?} <= abs(dot(own, other)) * {sine:?};
}}
",
                self.flat, self.flat
            );
            limit += &format!(" * select(1.0, {:?}, is_even)", slopes.boost);
        }
        let mut before = String::new();
        let mut steps = String::new();
        for (index, place) in places.iter().enumerate() {
            before += &format!("    let place{index} = {place};\n");
            if detail.slopes.is_some() {
                before += &format!(
                    "    is_even = is_even && is_alike(own, slope(at + place{index}))
        && is_alike(own, slope(at - place{index}));\n"
                );
            }
            steps += &format!(
                "    add_pair(source0(at + place{index}), source0(at - place{index}), middle, limit, &sum, &made);\n"
            );
        }
        let own = if detail.slopes.is_some() {
            "    let own = slope(at);\n    var is_even = true;\n"
        } else {
            ""
        };
        text += &format!(
            "
fn add_pair(
    one: f32, other: f32, middle: f32, limit: f32,
    sum: ptr<function, f32>, made: ptr<function, f32>,
) {{
    let difference = max(abs(one - middle), abs(other - middle));
    let bend = abs((one - middle) + (other - middle));
    *sum += one + other;
    *made *= part(difference, limit * {:?}) * part(bend, limit * {:?});
}}

fn careful(at: vec2<i32>, first: i32, second: i32) -> f32 {{
{own}{before}    let middle = source0(at);
    let limit = {limit};
    var sum = 0.0;
    var made = 1.0;
{steps}    let change = sum / {:?} - middle;
    made *= part(abs(change), limit);
    if made > 0.0 {{ return middle + change * pow(made, {FADE_CURVE:?}); }}
    return middle;
}}
",
            detail.most_difference,
            detail.most_bend,
            (2 * count) as f32,
        );
        text
    }

    /// Whether the picture rises alike in the middle and at all samples.
    fn is_even(&self, near: &Near<'_>, slopes: &DebandSlopes, places: &[[i32; 2]]) -> bool {
        let (sine, cosine) = sine_and_cosine(slopes.most_angle);
        let [x, y] = slope(near, 0, 0);
        let is_flat = |x: f32, y: f32| x * x + y * y < self.flat;
        let is_alike = |[other_x, other_y]: [f32; 2]| {
            let across = (x * other_y - y * other_x).abs();
            let along = (x * other_x + y * other_y).abs();
            if is_flat(x, y) {
                is_flat(other_x, other_y)
            } else {
                !is_flat(other_x, other_y) && across * cosine <= along * sine
            }
        };
        places
            .iter()
            .all(|&[x, y]| is_alike(slope(near, x, y)) && is_alike(slope(near, -x, -y)))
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
        let range = room.clamp(0, self.settings.radius as i32);
        let bits = random::random(x, y, self.seed);
        let distance = |bits: u32| {
            let choices = 2 * range.cast_unsigned() + 1;
            (((bits * choices) >> 16).cast_signed() - range).abs()
        };
        let (first, second) = (distance(bits & 0xffff), distance(bits >> 16));
        let made = if let Some(detail) = &self.settings.detail {
            let below = [0, first / self.rows];
            let beside = [first / self.columns, 0];
            let corner = [first / self.columns, second / self.rows];
            let turned = [second / self.columns, -(first / self.rows)];
            match self.settings.samples {
                DebandSamples::Square => self.careful(near, detail, &[corner, turned]),
                DebandSamples::Cross => self.careful(near, detail, &[below, beside]),
                DebandSamples::Column => self.careful(near, detail, &[below]),
                DebandSamples::Row => self.careful(near, detail, &[beside]),
            }
        } else {
            self.plain(near, first, second)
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
        let detail = self.settings.detail.as_ref();
        let careful = detail.map_or_else(String::new, |detail| self.careful_text(detail));
        let made = match self.settings.samples {
            _ if detail.is_some() => "careful(at, first, second)",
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

{careful}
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
            self.settings.radius,
            self.seed,
        )
    }

    fn table(&self) -> Option<Arc<[f32]>> {
        self.dither.clone()
    }
}
