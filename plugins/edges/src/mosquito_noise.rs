//! Removing mosquito noise. After MosquitoNR by Wataru Inariba (GPL-2.0-or-later), in the version of
//! vszip (MIT, Julek).

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::PlaneLayout;
use revontulet_api::PlaneSize;
use revontulet_api::Result;

use crate::blur;
use crate::blur::Along;
use crate::near::Near;
use crate::step_filter;
use crate::step_filter::Parts;
use crate::step_filter::Rule;
use crate::step_filter::Source;
use crate::step_filter::Step;
use crate::step_filter::Target;

const NAME: &str = "remove_mosquito_noise";

/// How `remove_mosquito_noise` works.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct MosquitoNoiseSettings {
    /// How far each sample goes towards the mean of the line through it, from 0 to 1. 0.5 by
    /// default.
    pub strength: f32,
    /// How much of the coarse picture comes back afterwards, from 0 to 1. 1 by default, so that only
    /// fine details are smoothed.
    pub restore: f32,
    /// How many samples the line has to each side, 1 or 2. 2 by default.
    pub radius: usize,
    /// Whether to filter U and V too. False by default.
    pub filters_chroma: bool,
}

impl Default for MosquitoNoiseSettings {
    fn default() -> Self {
        Self {
            strength: 0.5,
            restore: 1.0,
            radius: 2,
            filters_chroma: false,
        }
    }
}

/// One side of a line through a sample: columns to the right and rows down. The other side is
/// opposite.
struct Line {
    /// Two places next to the sample, of which the mean counts. They may be the same.
    first: [[i32; 2]; 2],
    /// The place after that.
    second: [i32; 2],
}

/// Lines that differ by more are not used.
const MOST: f32 = 1e30;

/// Of lines that are equally good, the first counts.
const LINES: [Line; 8] = [
    Line {
        first: [[-1, 0], [-1, 0]],
        second: [-2, 0],
    },
    Line {
        first: [[-1, -1], [-1, -1]],
        second: [-2, -2],
    },
    Line {
        first: [[0, -1], [0, -1]],
        second: [0, -2],
    },
    Line {
        first: [[1, -1], [1, -1]],
        second: [2, -2],
    },
    Line {
        first: [[-1, 0], [-1, -1]],
        second: [-2, -1],
    },
    Line {
        first: [[-1, -1], [0, -1]],
        second: [-1, -2],
    },
    Line {
        first: [[0, -1], [1, -1]],
        second: [1, -2],
    },
    Line {
        first: [[1, -1], [1, 0]],
        second: [2, -1],
    },
];

/// Moves each sample towards the mean of the line whose samples are most like it.
struct SmoothAlongLines {
    strength: f32,
    radius: usize,
}

/// Halves the size along one direction, leaving out what is too fine for that. This is the coarse
/// part of the 5/3 wavelet of JPEG 2000. With two sources, it takes the first less the second.
struct Halve {
    along: Along,
    sources: usize,
}

/// What the two samples to each side count in `Halve`, and the one in the middle.
const HALVE_WEIGHTS: [f32; 5] = [-0.125, 0.25, 0.75, 0.25, -0.125];

/// Adds a picture of half the size to another.
struct AddCoarse {
    amount: f32,
}

pub(crate) fn remove_mosquito_noise(clip: Clip, settings: &MosquitoNoiseSettings) -> Result<Clip> {
    let invalid = |argument, reason| {
        Err(Error::InvalidArgument {
            filter: NAME,
            argument,
            reason,
        })
    };
    for (argument, value) in [
        ("strength", settings.strength),
        ("restore", settings.restore),
    ] {
        if !(0.0..=1.0).contains(&value) {
            return invalid(argument, format!("it is {value}, but must be from 0 to 1"));
        }
    }
    if !(1..=2).contains(&settings.radius) {
        let reason = format!("it is {}, but must be 1 or 2", settings.radius);
        return invalid("radius", reason);
    }
    let mut parts = Parts {
        name: NAME,
        output: clip.info().clone(),
        scratch: Vec::new(),
        steps: Vec::new(),
    };
    for plane in 0..parts.output.plane_count() {
        if settings.strength > 0.0 && (settings.filters_chroma || !is_chroma(&parts.output, plane))
        {
            add_steps(&mut parts, plane, settings);
        }
    }
    Ok(step_filter::apply(clip, parts))
}

fn is_chroma(info: &ClipInfo, plane: usize) -> bool {
    plane > 0 && !matches!(info.layout, PlaneLayout::Rgb)
}

fn add_steps(parts: &mut Parts, plane: usize, settings: &MosquitoNoiseSettings) {
    let size = parts.output.plane_size(plane).expect("the plane exists");
    let mut add = |rule: Box<dyn Rule>, sources: Vec<Source>, target: Option<PlaneSize>| {
        let target = match target {
            Some(size) => {
                parts.scratch.push(size);
                Target::Scratch(parts.scratch.len() - 1)
            }
            None => Target::Plane(plane),
        };
        parts.steps.push(Step {
            rule,
            sources,
            target,
        });
        Source::Scratch(parts.scratch.len().saturating_sub(1))
    };
    let smooth = Box::new(SmoothAlongLines {
        strength: settings.strength,
        radius: settings.radius,
    });
    if settings.restore == 0.0 {
        add(smooth, vec![Source::Plane(plane)], None);
        return;
    }
    let smoothed = add(smooth, vec![Source::Plane(plane)], Some(size));
    let mut low = size;
    low.height = size.height.div_ceil(2);
    let halve = Box::new(Halve {
        along: Along::Columns,
        sources: 2,
    });
    let lost = add(halve, vec![Source::Plane(plane), smoothed], Some(low));
    let mut small = low;
    small.width = size.width.div_ceil(2);
    let halve = Box::new(Halve {
        along: Along::Rows,
        sources: 1,
    });
    let coarse = add(halve, vec![lost], Some(small));
    let add_coarse = Box::new(AddCoarse {
        amount: settings.restore,
    });
    add(add_coarse, vec![smoothed, coarse], None);
}

impl Rule for SmoothAlongLines {
    fn made(&self, near: &Near<'_>) -> f32 {
        let size = near.sources[0].size;
        let value = near.at(0, 0, 0);
        let (mut best, mut least) = (value, MOST);
        for line in &LINES {
            let (mut sum, mut difference) = (0.0, 0.0);
            for side in [1, -1] {
                let at = |[right, down]: [i32; 2]| {
                    let x = near.x.cast_signed() + (right * side) as isize;
                    let y = near.y.cast_signed() + (down * side) as isize;
                    let (x, y) = (
                        blur::mirrored(x, size.width),
                        blur::mirrored(y, size.height),
                    );
                    near.sample(0, x, y)
                };
                let first = (at(line.first[0]) + at(line.first[1])) * 0.5;
                sum += first;
                difference += (first - value).abs();
                if self.radius == 2 {
                    let second = at(line.second);
                    sum += second;
                    difference += (second - value).abs();
                }
            }
            if difference < least {
                least = difference;
                best = sum / (2 * self.radius) as f32;
            }
        }
        value + (best - value) * self.strength
    }

    fn text(&self) -> String {
        let mut lines = String::new();
        for line in &LINES {
            let [[a, b], [c, d]] = line.first;
            let [e, f] = line.second;
            lines.push_str(&format!(
                "    look(at, vec2({a}, {b}), vec2({c}, {d}), vec2({e}, {f}));\n"
            ));
        }
        format!(
            "{}
var<private> value: f32;
var<private> best: f32;
var<private> least: f32;

fn look(at: vec2<i32>, a: vec2<i32>, b: vec2<i32>, second: vec2<i32>) {{
        // In the same order as on the CPU: it decides between lines that are equally good.
    var sum = 0.0;
    var difference = 0.0;
    for (var side = 1; side >= -1; side -= 2) {{
        let first = (mirror(at + a * side) + mirror(at + b * side)) * 0.5;
        sum += first;
        difference += abs(first - value);
        if {radius} == 2 {{
            let far = mirror(at + second * side);
            sum += far;
            difference += abs(far - value);
        }}
    }}

    if difference < least {{
        least = difference;
        best = sum / {:?};
    }}
}}

fn pixel(at: vec2<i32>) -> f32 {{
    value = source0(at);
    best = value;
    least = {MOST:?};
{lines}    return value + (best - value) * {:?};
}}
",
            blur::MIRROR_TEXT,
            (2 * self.radius) as f32,
            self.strength,
            radius = self.radius,
        )
    }
}

impl Rule for Halve {
    fn made(&self, near: &Near<'_>) -> f32 {
        let size = near.sources[0].size;
        let (x, y) = (near.x.cast_signed(), near.y.cast_signed());
        let mut sum = 0.0;
        for (step, weight) in (-2..).zip(HALVE_WEIGHTS) {
            let (x, y) = match self.along {
                Along::Rows => (blur::mirrored(x * 2 + step, size.width), y),
                Along::Columns => (x, blur::mirrored(y * 2 + step, size.height)),
            };
            let mut value = near.sample(0, x, y);
            if self.sources == 2 {
                value -= near.sample(1, x, y);
            }
            sum += value * weight;
        }
        sum
    }

    fn text(&self) -> String {
        let (scale, step) = match self.along {
            Along::Rows => ("vec2(2, 1)", "vec2(1, 0)"),
            Along::Columns => ("vec2(1, 2)", "vec2(0, 1)"),
        };
        let mut sum = String::new();
        for (number, weight) in (-2..).zip(HALVE_WEIGHTS) {
            sum.push_str(&format!(
                "    sum += value(at * {scale} + {step} * {number}) * {weight:?};\n"
            ));
        }
        let second = if self.sources == 2 {
            " - source1(place)"
        } else {
            ""
        };
        format!(
            "
fn value(at: vec2<i32>) -> f32 {{
    let last = source0_size() - 1;
    let period = max(2 * last, vec2(1));
    let place = last - abs(last - (at % period + period) % period);
    return source0(place){second};
}}

fn pixel(at: vec2<i32>) -> f32 {{
    var sum = 0.0;
{sum}    return sum;
}}
"
        )
    }
}

impl Rule for AddCoarse {
    fn made(&self, near: &Near<'_>) -> f32 {
        let (x, y) = (near.x.cast_signed(), near.y.cast_signed());
        // Samples in between are the mean of those around them.
        let coarse = |right, down| near.sample(1, (x + right) / 2, (y + down) / 2);
        let mean = (coarse(0, 0) + coarse(1, 0) + coarse(0, 1) + coarse(1, 1)) * 0.25;
        near.at(0, 0, 0) + mean * self.amount
    }

    fn text(&self) -> String {
        format!(
            "
fn pixel(at: vec2<i32>) -> f32 {{
    let sum = source1(at / 2) + source1((at + vec2(1, 0)) / 2)
        + source1((at + vec2(0, 1)) / 2) + source1((at + 1) / 2);
    return source0(at) + sum * 0.25 * {:?};
}}
",
            self.amount
        )
    }
}
