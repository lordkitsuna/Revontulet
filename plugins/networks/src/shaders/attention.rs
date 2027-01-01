//! Means of windows, whose samples count more or less: first the scores are made, and then the
//! means.

use revontulet_api::GpuPass;
use revontulet_api::GpuPicture;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;

use super::layers;
use super::layers::PictureNeeds;
use crate::network::Attention;
use crate::network::FOUR;
use crate::network::Form;

pub(crate) struct AttentionShaders {
    /// For each sample, one score for each other one in its window. Those of a head follow on
    /// those of the one before, each beginning with a new group of four.
    scores: GpuShader,
    means: GpuShader,
}

/// `place_of(p, inside)` is where sample `inside` is of the window in which `p` is.
fn place_of(attention: &Attention) -> String {
    let [width, height] = attention.window;
    let [left, top] = attention.shift;
    format!(
        "
fn place_of(p: vec2<i32>, inside: i32) -> vec2<i32> {{
    let window = vec2({width}, {height});
    // The first window begins before the picture.
    let inner = (p + window - vec2({left}, {top})) % window;
    return p - inner + vec2(inside % {width}, inside / {width});
}}

fn is_inside(q: vec2<i32>, size: vec2<i32>) -> bool {{
    return all(q >= vec2(0)) && all(q < size);
}}
"
    )
}

impl AttentionShaders {
    /// `forms` are those of all pictures.
    pub(crate) fn new(attention: &Attention, forms: &[Form]) -> Self {
        Self {
            scores: scores(attention, forms),
            means: means(attention, forms),
        }
    }

    pub(crate) fn run(
        &self,
        work: &mut GpuWork,
        attention: &Attention,
        [weights, target]: [&GpuPicture; 2],
        (made, [width, height]): (&[GpuPicture], [usize; 2]),
    ) {
        let fours = attention.heads * attention.score_fours();
        let scores = work.vector_scratch(width, height * fours);
        let mut pass = GpuPass::new(&self.scores, &scores)
            .read(&made[attention.queries.source])
            .read(&made[attention.keys.source]);
        if let Some(added) = attention.added {
            pass = pass.read(weights).number(added as f32);
        }
        let depth = attention.depth.div_ceil(FOUR) + 1;
        work.run(pass.reads_per_sample(5 * depth));
        let pass = GpuPass::new(&self.means, target)
            .read(&scores)
            .read(&made[attention.values.source]);
        let reads = attention.samples() + 2 * attention.score_fours();
        work.run(pass.reads_per_sample(reads));
    }

    /// What the scores need for a picture of `size`.
    pub(crate) fn needs(attention: &Attention, size: [usize; 2]) -> PictureNeeds {
        PictureNeeds::new(size, attention.heads * attention.score_fours())
    }
}

fn scores(attention: &Attention, forms: &[Form]) -> GpuShader {
    let (added, weight) = match attention.added {
        Some(_) => (
            "weight(added(), (head * SAMPLES + to) * HEAD_FOURS + part)",
            layers::weight(),
        ),
        None => ("vec4(0.0)", String::new()),
    };
    let depth = attention.depth;
    // Heads can begin and end within a group of four.
    let seen = if depth.is_multiple_of(FOUR) {
        String::new()
    } else {
        format!(
            "
        let plane = 4 * four + vec4(0, 1, 2, 3);
        query *= select(vec4(0.0), vec4(1.0), plane / {depth} == vec4(head));"
        )
    };
    let text = format!(
        "
const SAMPLES: i32 = {samples};
const HEAD_FOURS: i32 = {head_fours};
{weight}{place_of}
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let group = at.y % {fours};
    let p = vec2(at.x, at.y / {fours});
    let size = vec2(queries_size().x, queries_size().y / {query_fours});
    let head = group / HEAD_FOURS;
    let part = group % HEAD_FOURS;
    var places: array<vec2<i32>, 4>;
    var is_seen: vec4<bool>;
    for (var one = 0; one < 4; one++) {{
        let q = place_of(p, 4 * part + one);
        is_seen[one] = 4 * part + one < SAMPLES && is_inside(q, size);
        places[one] = clamp(q, vec2(0), size - 1);
    }}
    var sum = vec4(0.0);
    for (var four = head * {depth} / 4; four <= (head * {depth} + {depth} - 1) / 4; four++) {{
        var query = queries(vec2(p.x, p.y * {query_fours} + {first_query} + four));{seen}
        for (var one = 0; one < 4; one++) {{
            let q = places[one];
            sum[one] += dot(query, keys(vec2(q.x, q.y * {key_fours} + {first_key} + four)));
        }}
    }}
    let begin = place_of(p, 0);
    let to = (p.y - begin.y) * {width} + p.x - begin.x;
    let made = sum * ({scale:?}) + {added};
    // So low that it counts for nothing.
    return select(vec4(-1e30), made, is_seen);
}}
",
        samples = attention.samples(),
        head_fours = attention.score_fours(),
        place_of = place_of(attention),
        fours = attention.heads * attention.score_fours(),
        query_fours = forms[attention.queries.source].fours(),
        key_fours = forms[attention.keys.source].fours(),
        first_query = attention.queries.first / FOUR,
        first_key = attention.keys.first / FOUR,
        width = attention.window[0],
        scale = attention.scale,
    );
    let shader = GpuShader::new(text)
        .vector_source("queries")
        .vector_source("keys");
    match attention.added {
        Some(_) => shader.vector_source("weights").number("added"),
        None => shader,
    }
}

fn means(attention: &Attention, forms: &[Form]) -> GpuShader {
    let depth = attention.value_depth;
    let planes = attention.heads * depth;
    let text = format!(
        "
const HEAD_FOURS: i32 = {head_fours};
{place_of}
fn score(p: vec2<i32>, head: i32, part: i32) -> vec4<f32> {{
    return scores(vec2(p.x, (p.y * {heads} + head) * HEAD_FOURS + part));
}}

fn mean(p: vec2<i32>, head: i32, group: i32) -> vec4<f32> {{
    let size = vec2(values_size().x, values_size().y / {value_fours});
    var most = -1e30;
    for (var part = 0; part < HEAD_FOURS; part++) {{
        let four = score(p, head, part);
        most = max(most, max(max(four.x, four.y), max(four.z, four.w)));
    }}
    var sum = vec4(0.0);
    var total = 0.0;
    for (var part = 0; part < HEAD_FOURS; part++) {{
        let shares = exp(score(p, head, part) - most);
        total += dot(shares, vec4(1.0));
        for (var one = 0; one < 4; one++) {{
            let q = clamp(place_of(p, 4 * part + one), vec2(0), size - 1);
            sum += shares[one] * values(vec2(q.x, q.y * {value_fours} + {first} + group));
        }}
    }}
    return sum / total;
}}

fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let group = at.y % {fours};
    let p = vec2(at.x, at.y / {fours});
    let plane = 4 * group + vec4(0, 1, 2, 3);
    let head = plane / {depth};
    var made = vec4(0.0);
    for (var one = head.x; one <= min(head.w, {heads} - 1); one++) {{
        made = select(made, mean(p, one, group), head == vec4(one));
    }}
    return select(vec4(0.0), made, plane < vec4({planes}));
}}
",
        head_fours = attention.score_fours(),
        place_of = place_of(attention),
        heads = attention.heads,
        value_fours = forms[attention.values.source].fours(),
        first = attention.values.first / FOUR,
        fours = planes.div_ceil(FOUR),
    );
    GpuShader::new(text)
        .vector_source("scores")
        .vector_source("values")
}
