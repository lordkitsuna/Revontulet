//! Blurring with weights that depend on the distance, first across and then down.

/// What takes the place of samples beyond the edges.
#[derive(Clone, Copy)]
pub(crate) enum Edges {
    /// Zeros, so the picture gets darker there.
    Nothing,
    /// The samples inside, with the edge as a mirror. The one at the edge comes twice.
    Mirrored,
    /// The samples inside weigh more instead.
    LeftOut,
}

pub(crate) struct Blur {
    /// From the sample itself outwards.
    weights: Vec<f32>,
    edges: Edges,
}

impl Blur {
    /// The weights add up to 1, with all but the first counted twice.
    pub(crate) fn new(weights: &[f32], edges: Edges) -> Self {
        Self {
            weights: weights.to_vec(),
            edges,
        }
    }

    /// A bell curve, cut off at 2.25 times `deviation`.
    pub(crate) fn bell(deviation: f32, edges: Edges) -> Self {
        let reach = ((2.25 * deviation) as usize).max(1);
        let weight = |distance: usize| {
            let distance = distance as f32 / deviation;
            (-0.5 * distance * distance).exp()
        };
        let weights: Vec<f32> = (0..=reach).map(weight).collect();
        let sum = 2.0 * weights.iter().sum::<f32>() - weights[0];
        Self {
            weights: weights.iter().map(|weight| weight / sum).collect(),
            edges,
        }
    }

    /// Blurs rows of `width` samples.
    pub(crate) fn apply(&self, plane: &[f32], width: usize) -> Vec<f32> {
        let height = plane.len() / width;
        let reach = self.weights.len() - 1;
        let mut across = Vec::with_capacity(plane.len());
        let sources = self.sources(width);
        for row in plane.chunks_exact(width) {
            for (x, sources) in sources.iter().enumerate() {
                if x >= reach && x + reach < width {
                    let near = &row[x - reach..=x + reach];
                    let mut sum = near[reach] * self.weights[0];
                    for (distance, weight) in self.weights.iter().enumerate().skip(1) {
                        sum += (near[reach - distance] + near[reach + distance]) * weight;
                    }
                    across.push(sum);
                } else {
                    across.push(
                        sources
                            .iter()
                            .map(|source| row[source.at] * source.weight)
                            .sum(),
                    );
                }
            }
        }
        let mut down = vec![0.0; plane.len()];
        let rows = down.chunks_exact_mut(width);
        for (to, sources) in rows.zip(self.sources(height)) {
            for source in sources {
                let from = &across[source.at * width..][..width];
                for (to, from) in to.iter_mut().zip(from) {
                    *to += from * source.weight;
                }
            }
        }
        down
    }

    /// For each sample of a line of `length`, what it is made of.
    fn sources(&self, length: usize) -> Vec<Vec<Source>> {
        let reach = self.weights.len() - 1;
        let of = |at: usize| {
            let mut sources = Vec::with_capacity(2 * reach + 1);
            // Counted from `reach` samples before the line.
            for place in at..=at + 2 * reach {
                let weight = self.weights[place.abs_diff(at + reach)];
                let inside = place.checked_sub(reach).filter(|&place| place < length);
                let at = match (inside, self.edges) {
                    (Some(at), _) => at,
                    (None, Edges::Nothing | Edges::LeftOut) => continue,
                    (None, Edges::Mirrored) if place < reach => reach - 1 - place,
                    (None, Edges::Mirrored) => 2 * length - 1 - (place - reach),
                };
                sources.push(Source { at, weight });
            }
            if let Edges::LeftOut = self.edges {
                let sum: f32 = sources.iter().map(|source| source.weight).sum();
                for source in &mut sources {
                    source.weight /= sum;
                }
            }
            sources
        };
        (0..length).map(of).collect()
    }

    /// The shader that blurs in one `direction`: `vec2(1, 0)` or `vec2(0, 1)`. `value` is what
    /// to blur, for the place `at`.
    pub(crate) fn shader(&self, value: &str, direction: &str) -> String {
        let weights: Vec<String> = self
            .weights
            .iter()
            .map(|weight| format!("{weight:?}"))
            .collect();
        let count = weights.len();
        let edge = match self.edges {
            Edges::Nothing => NOTHING,
            Edges::Mirrored => MIRRORED,
            Edges::LeftOut => LEFT_OUT,
        };
        format!(
            "const COUNT = {count};\nconst DIRECTION = {direction};\n\
             const WEIGHTS = array<f32, {count}>({});\n\
             fn value(at: vec2<i32>) -> vec4<f32> {{ return {value}; }}\n{INSIDE}\n{edge}\n{BLUR}",
            weights.join(", ")
        )
    }
}

struct Source {
    at: usize,
    weight: f32,
}

const INSIDE: &str = "
fn is_inside(at: vec2<i32>) -> bool {
    return all(at >= vec2(0)) && all(at < target_size());
}
";

/// These give the value at a place that can be outside, and how much of its weight counts.
const NOTHING: &str = "
fn near(at: vec2<i32>) -> vec4<f32> {
    if !is_inside(at) {
        return vec4(0.0);
    }
    return value(at);
}

fn counts(at: vec2<i32>) -> f32 { return 1.0; }
";

const MIRRORED: &str = "
fn near(at: vec2<i32>) -> vec4<f32> {
    let before = select(at, -1 - at, at < vec2(0));
    return value(select(before, 2 * target_size() - 1 - before, before >= target_size()));
}

fn counts(at: vec2<i32>) -> f32 { return 1.0; }
";

const LEFT_OUT: &str = "
fn near(at: vec2<i32>) -> vec4<f32> {
    if !is_inside(at) {
        return vec4(0.0);
    }
    return value(at);
}

fn counts(at: vec2<i32>) -> f32 { return select(0.0, 1.0, is_inside(at)); }
";

const BLUR: &str = "
fn pixel(at: vec2<i32>) -> vec4<f32> {
    var sum = value(at) * WEIGHTS[0];
    let farthest = (COUNT - 1) * DIRECTION;
    if is_inside(at - farthest) && is_inside(at + farthest) {
        for (var distance = 1; distance < COUNT; distance++) {
            let step = distance * DIRECTION;
            sum += (value(at - step) + value(at + step)) * WEIGHTS[distance];
        }
        return sum;
    }
    var weight = WEIGHTS[0];
    for (var distance = 1; distance < COUNT; distance++) {
        let step = distance * DIRECTION;
        sum += (near(at - step) + near(at + step)) * WEIGHTS[distance];
        weight += (counts(at - step) + counts(at + step)) * WEIGHTS[distance];
    }
    return sum / weight;
}
";
