//! The same on the GPU.
//!
//! X, Y and B are the first three numbers of a sample. Detail has only X and Y, so four numbers
//! hold it for two bands or both pictures.

use revontulet_api::GpuFrame;
use revontulet_api::GpuPass;
use revontulet_api::GpuPicture;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;

use crate::blur::Blur;
use crate::passes;
use crate::passes::CHECKED;
use crate::passes::Pictures;
use crate::passes::Total;

use super::lines::Lines;
use super::numbers;
use super::numbers::Blurs;
use super::numbers::LineWeights;
use super::numbers::MIXED;
use super::settings::ButteraugliResult;
use super::settings::ButteraugliSettings;

const SEE: &str = "
fn absorbed(light: vec3<f32>) -> vec3<f32> {
    return vec3(dot(LONG, light), dot(MEDIUM, light), dot(SHORT, light)) * BRIGHTNESS + DARK;
}

fn pixel(at: vec2<i32>) -> vec4<f32> {
    let around = max(absorbed(adapted(at).xyz), DARK);
    let response = RESPONSE.x * log(around + RESPONSE.y) + RESPONSE.z;
    let sensitivity = max(response / around, vec3(LEAST_SENSITIVITY));
    let cones = max(absorbed(source(at).xyz) * sensitivity, DARK);
    return vec4(cones.x - cones.y, cones.x + cones.y, cones.z, 0.0);
}
";

const SUBTRACT: &str = "
fn pixel(at: vec2<i32>) -> vec4<f32> { return source(at) - smoothed(at); }
";

/// X and Y of detail, of the original and then of the clip.
const DETAIL: &str = "
fn detail(all: vec4<f32>, smoothed: vec4<f32>) -> vec2<f32> {
    let rest = all.xy - smoothed.xy;
    let hidden = COLOUR_HALVES / (rest.y * rest.y + COLOUR_HALVES);
    return vec2(rest.x * (hidden * (1.0 - COLOUR_KEPT) + COLOUR_KEPT), rest.y);
}

fn pixel(at: vec2<i32>) -> vec4<f32> {
    return vec4(detail(original(at), original_smoothed(at)), detail(own(at), own_smoothed(at)));
}
";

/// X and Y of detail, and of the finest detail, of one picture. `PART` is `xy` or `zw`.
const SPLIT: &str = "
fn limited(number: f32, limit: f32) -> f32 {
    return number - sign(number) * max(abs(number) - limit, 0.0) * (1.0 - LIMIT_SLOPE);
}

fn pixel(at: vec2<i32>) -> vec4<f32> {
    let all = source(at).PART;
    let smooth_part = smoothed(at).PART;
    let high = limited(smooth_part.y, HIGH_LIMIT);
    return vec4(
        cut(smooth_part.x, HIGH_CUT),
        lifted(high * HIGH_GAIN, HIGH_LIFT),
        cut(all.x - smooth_part.x, FINEST_CUT),
        limited(all.y - high, FINEST_LIMIT) * FINEST_GAIN,
    );
}
";

/// Moving numbers towards 0, or away from it.
const MOVES: &str = "
fn cut(number: f32, by: f32) -> f32 {
    return sign(number) * max(abs(number) - by, 0.0);
}

fn lifted(number: f32, by: f32) -> f32 {
    return number + clamp(number, -by, by);
}

fn middle(smoothed: vec4<f32>) -> vec3<f32> {
    return vec3(cut(smoothed.x, MIDDLE_CUT), lifted(smoothed.y, MIDDLE_LIFT), smoothed.z);
}
";

/// Differences with their weights, for the lines. `original_value` and `own_value` have the
/// bands to compare.
const WEIGH: &str = "
fn pixel(at: vec2<i32>) -> vec4<f32> {
    let before = original_value(at);
    let size = abs(before);
    let signs = select(vec4(1.0), vec4(-1.0), before < vec4(0.0));
    let after = own_value(at) * signs;
    let excess = max(0.55 * size - after, vec4(0.0)) - max(after - 1.05 * size, vec4(0.0));
    let scale = signs / (LARGE + 0.5 * (size + abs(after)));
    return scale * (DIFFERENCE * (size - after) + EXCESS * excess);
}
";

/// How much detail there is that can hide errors, in the original and the clip.
const HIDE: &str = "
fn amount(bands: vec4<f32>) -> f32 {
    let detail = (bands.xy + bands.zw) * HIDING_WEIGHTS;
    let bias = HIDING_ROOT.x * HIDING_ROOT.y;
    return sqrt(HIDING_ROOT.x * length(detail) + bias) - sqrt(bias);
}

fn pixel(at: vec2<i32>) -> vec4<f32> {
    return vec4(amount(original(at)), amount(own(at)), 0.0, 0.0);
}
";

/// The map of one size.
const MAP: &str = "
fn low(slow: vec4<f32>) -> vec3<f32> {
    return vec3(slow.xy, slow.z + LOW_Y_IN_B * slow.y) * LOW_GAINS;
}

fn least_nearby(at: vec2<i32>) -> f32 {
    let own_amount = hiding(at).x;
    var smallest = vec3(own_amount, 2.0 * own_amount, 2.0 * own_amount);
    for (var y = -3; y <= 3; y += 3) {
        for (var x = -3; x <= 3; x += 3) {
            let place = at + vec2(x, y);
            let is_outside = any(place < vec2(0)) || any(place >= target_size());
            if is_outside || (x == 0 && y == 0) {
                continue;
            }
            let amount = hiding(place).x;
            if amount < smallest.x {
                smallest = vec3(amount, smallest.xy);
            } else if amount < smallest.y {
                smallest = vec3(smallest.x, amount, smallest.y);
            } else if amount < smallest.z {
                smallest.z = amount;
            }
        }
    }
    return dot(smallest, SMALLEST_WEIGHTS);
}

fn visible(amount: f32, curve: vec3<f32>) -> f32 {
    let root = OVERALL * (1.0 + curve.x / (curve.y * amount + curve.z));
    return root * root;
}

fn detail_error(before: vec2<f32>, own: vec2<f32>) -> vec2<f32> {
    let size = abs(before);
    let after = select(own, -own, before < vec2(0.0));
    let excess = max(0.4 * size - after, vec2(0.0)) + max(after - size, vec2(0.0));
    return 0.8 * ((size - after) * (size - after) + excess * excess);
}

fn pixel(at: vec2<i32>) -> vec4<f32> {
    let slow = low(original_low(at)) - low(own_low(at));
    let middling = middle(original_middle(at)) - middle(own_middle(at));
    let hidden = hiding(at);
    var rest = coarse(at).x + fine(at).x;
    rest += dot(HIGH_WEIGHTS, detail_error(original_bands(at).xy, own_bands(at).xy));
    rest += dot(MIDDLE_WEIGHTS, middling * middling);
    rest += HIDING_WEIGHT * (hidden.x - hidden.y) * (hidden.x - hidden.y);
    let least = least_nearby(at);
    let slow_part = dot(LOW_WEIGHTS, slow * slow) * visible(least, HIDING_LOW);
    return vec4(sqrt(slow_part + rest * visible(least, HIDING_REST)), 0.0, 0.0, 0.0);
}
";

/// The third, sixth and twelfth powers of a difference. It is divided by the largest one first,
/// so that they stay far from the limits of floats.
const POWERS: &str = "
fn value(at: vec2<i32>) -> vec4<f32> {
    let difference = source(at).x / max(largest(vec2(0)).x, 1e-30);
    let third = difference * difference * difference;
    return vec4(third, third * third, third * third * third * third, 0.0);
}
";

const MEAN: &str = "
fn pixel(at: vec2<i32>) -> f32 {
    let means = sums(at) / count();
    let roots = pow(means.xyz, 1.0 / vec3(3.0, 6.0, 12.0));
    return checked(largest(at).x * (roots.x + roots.y + roots.z) / 3.0);
}
";

const WORST: &str = "
fn pixel(at: vec2<i32>) -> f32 { return checked(largest(at).x); }
";

/// Blurs across and then down.
struct BlurShaders {
    across: GpuShader,
    down: GpuShader,
}

impl BlurShaders {
    fn new(blur: &Blur) -> Self {
        let shader = |direction| {
            GpuShader::new(blur.shader("source(at)", direction)).vector_source("source")
        };
        Self {
            across: shader("vec2(1, 0)"),
            down: shader("vec2(0, 1)"),
        }
    }

    fn run(&self, work: &mut GpuWork, size: [usize; 2], picture: &GpuPicture) -> GpuPicture {
        let across = passes::run(work, &self.across, size, &[picture]);
        passes::run(work, &self.down, size, &[&across])
    }
}

/// What becomes of the map.
enum Ending {
    Map,
    Worst(GpuShader),
    Mean { powers: Total, shader: GpuShader },
}

pub(super) struct Shaders {
    pictures: Pictures,
    adapted: BlurShaders,
    see: GpuShader,
    low: BlurShaders,
    subtract: GpuShader,
    middle: BlurShaders,
    detail: GpuShader,
    high: BlurShaders,
    /// Those of the original, and those of the clip.
    split: [GpuShader; 2],
    weigh_coarse: GpuShader,
    weigh_fine: GpuShader,
    coarse: GpuShader,
    fine: GpuShader,
    hide: GpuShader,
    hiding: BlurShaders,
    map: GpuShader,
    /// Writes the output from the map, or that and the map of half the size.
    single: GpuShader,
    mix: GpuShader,
    largest: Total,
    ending: Ending,
}

fn shader(text: &str, sources: &[&str]) -> GpuShader {
    let text = format!("{}\n{MOVES}\n{text}", numbers::declared());
    let shader = GpuShader::new(text);
    sources
        .iter()
        .fold(shader, |shader, name| shader.vector_source(name))
}

fn weigh<const COUNT: usize>(values: &str, weights: [LineWeights; COUNT]) -> GpuShader {
    let listed = |number: fn(&LineWeights) -> f32, rest: f32| {
        let mut numbers = weights.iter().map(number).collect::<Vec<f32>>();
        numbers.resize(4, rest);
        numbers::vector(&numbers)
    };
    let text = format!(
        "const LARGE = {};\nconst DIFFERENCE = {};\nconst EXCESS = {};\n{values}\n{WEIGH}",
        listed(|weights| weights.large, 1.0),
        listed(|weights| weights.difference, 0.0),
        listed(|weights| weights.excess, 0.0),
    );
    let sources = ["original_bands", "own_bands"];
    if COUNT == 4 {
        let [original, own] = sources;
        shader(&text, &[original, own, "original_middle", "own_middle"])
    } else {
        shader(&text, &sources)
    }
}

impl Shaders {
    pub(super) fn new(settings: &ButteraugliSettings) -> Self {
        let blurs = Blurs::new();
        let ending = match settings.result {
            ButteraugliResult::Map => Ending::Map,
            ButteraugliResult::Worst => {
                let shader = GpuShader::new(format!("{CHECKED}{WORST}"));
                Ending::Worst(shader.vector_source("largest").vector_source("unusable"))
            }
            ButteraugliResult::Mean => {
                let shader = GpuShader::new(format!("{CHECKED}{MEAN}"));
                let shader = shader.vector_source("largest").vector_source("unusable");
                Ending::Mean {
                    powers: Total::new("one + other", POWERS, &["source", "largest"]),
                    shader: shader.vector_source("sums").number("count"),
                }
            }
        };
        let see = format!("const BRIGHTNESS = {:?};\n{SEE}", settings.white_brightness);
        let coarse = "
fn original_value(at: vec2<i32>) -> vec4<f32> {
    return vec4(original_bands(at).xy, middle(original_middle(at)).xy);
}
fn own_value(at: vec2<i32>) -> vec4<f32> {
    return vec4(own_bands(at).xy, middle(own_middle(at)).xy);
}";
        let fine = "
fn original_value(at: vec2<i32>) -> vec4<f32> { return vec4(original_bands(at).zw, 0.0, 0.0); }
fn own_value(at: vec2<i32>) -> vec4<f32> { return vec4(own_bands(at).zw, 0.0, 0.0); }";
        let [kept, added] = MIXED;
        let last = |value: String, sources: &[&str]| {
            if settings.result == ButteraugliResult::Map {
                let text = format!(
                    "{CHECKED}\nfn pixel(at: vec2<i32>) -> f32 {{ return checked({value}); }}"
                );
                return shader(&text, sources).vector_source("unusable");
            }
            let text = format!("fn pixel(at: vec2<i32>) -> vec4<f32> {{ return vec4({value}); }}");
            shader(&text, sources)
        };
        Self {
            pictures: Pictures::new(),
            adapted: BlurShaders::new(&blurs.adapted),
            see: shader(&see, &["source", "adapted"]),
            low: BlurShaders::new(&blurs.low),
            subtract: shader(SUBTRACT, &["source", "smoothed"]),
            middle: BlurShaders::new(&blurs.middle),
            detail: shader(
                DETAIL,
                &["original", "original_smoothed", "own", "own_smoothed"],
            ),
            high: BlurShaders::new(&blurs.high),
            split: ["xy", "zw"]
                .map(|part| shader(&SPLIT.replace("PART", part), &["source", "smoothed"])),
            weigh_coarse: weigh(coarse, LineWeights::coarse()),
            weigh_fine: weigh(fine, LineWeights::fine()),
            coarse: shader(&Lines::Coarse.shader(), &["source"]),
            fine: shader(&Lines::Fine.shader(), &["source"]),
            hide: shader(HIDE, &["original", "own"]),
            hiding: BlurShaders::new(&blurs.hiding),
            map: shader(
                MAP,
                &[
                    "original_low",
                    "own_low",
                    "original_middle",
                    "own_middle",
                    "original_bands",
                    "own_bands",
                    "hiding",
                    "coarse",
                    "fine",
                ],
            ),
            single: last("source(at).x".to_owned(), &["source"]),
            mix: last(
                format!("source(at).x * {kept:?} + half_size(at / 2).x * {added:?}"),
                &["source", "half_size"],
            ),
            largest: Total::new(
                "max(one, other)",
                "fn value(at: vec2<i32>) -> vec4<f32> { return source(at); }",
                &["source"],
            ),
            ending,
        }
    }

    /// Adds the passes that compare two frames of RGB, the original first. `half` is half the
    /// size, if the pictures are large enough.
    pub(super) fn run(
        &self,
        work: &mut GpuWork,
        frames: [&GpuFrame; 2],
        size: [usize; 2],
        half: Option<[usize; 2]>,
    ) {
        let pictures = self.pictures.read(work, frames, size);
        let unusable = self.pictures.unusable(work, &pictures, size);
        let mut maps = vec![self.one_map(work, &pictures, size)];
        let shader = if let Some(half) = half {
            let halves = self.pictures.halved(work, &pictures, half);
            maps.push(self.one_map(work, &halves, half));
            &self.mix
        } else {
            &self.single
        };
        let maps: Vec<&GpuPicture> = maps.iter().collect();
        let (score, powers) = match &self.ending {
            Ending::Map => {
                let pass = GpuPass::new(shader, &GpuWork::output(0));
                work.run(maps.into_iter().fold(pass, GpuPass::read).read(&unusable));
                return;
            }
            Ending::Worst(shader) => (shader, None),
            Ending::Mean { powers, shader } => (shader, Some(powers)),
        };
        let mixed = passes::run(work, shader, size, &maps);
        let largest = self.largest.run(work, size, &[&mixed]);
        let sums = powers.map(|powers| powers.run(work, size, &[&mixed, &largest]));
        let pass = GpuPass::new(score, &GpuWork::output(0)).read(&largest);
        let mut pass = pass.read(&unusable);
        if let Some(sums) = &sums {
            pass = pass.read(sums).number((size[0] * size[1]) as f32);
        }
        work.run(pass);
    }

    /// The map of pictures of one size. The original comes first in all arrays.
    fn one_map(
        &self,
        work: &mut GpuWork,
        pictures: &[GpuPicture; 2],
        size: [usize; 2],
    ) -> GpuPicture {
        let split = pictures.each_ref().map(|picture| {
            let adapted = self.adapted.run(work, size, picture);
            let seen = passes::run(work, &self.see, size, &[picture, &adapted]);
            let low = self.low.run(work, size, &seen);
            let rest = passes::run(work, &self.subtract, size, &[&seen, &low]);
            let middle = self.middle.run(work, size, &rest);
            (low, middle, rest)
        });
        let [(low, middle, rest), (own_low, own_middle, own_rest)] = &split;
        let sources = [rest, middle, own_rest, own_middle];
        let detail = passes::run(work, &self.detail, size, &sources);
        let smoothed = self.high.run(work, size, &detail);
        let [bands, own_bands] = self
            .split
            .each_ref()
            .map(|shader| passes::run(work, shader, size, &[&detail, &smoothed]));
        let sources = [&bands, &own_bands, middle, own_middle];
        let coarse = passes::run(work, &self.weigh_coarse, size, &sources);
        let coarse = passes::run(work, &self.coarse, size, &[&coarse]);
        let fine = passes::run(work, &self.weigh_fine, size, &[&bands, &own_bands]);
        let fine = passes::run(work, &self.fine, size, &[&fine]);
        let hiding = passes::run(work, &self.hide, size, &[&bands, &own_bands]);
        let hiding = self.hiding.run(work, size, &hiding);
        let sources = [
            low, own_low, middle, own_middle, &bands, &own_bands, &hiding, &coarse, &fine,
        ];
        passes::run(work, &self.map, size, &sources)
    }
}
