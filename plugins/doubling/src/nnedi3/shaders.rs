//! The networks on the GPU.

use revontulet_api::GpuShader;

use super::predictor::Predictor;
use super::prescreener::Kind;
use super::prescreener::Prescreener;
use crate::kept;
use crate::kept::Content;

/// Columns and rows of the tiles that samples are listed in.
pub(crate) const TILE: usize = 32;
/// How many squares of 8 by 8 samples are side by side in a tile.
const SQUARES: usize = TILE / 8;

/// Reads the rows that are there as [`Wide`](super::wide::Wide) has them.
const MIRRORED: &str = "
fn mirrored(place: vec2<i32>) -> f32 {
    let last = kept_size() - 1;
    let at = abs(place);
    return kept(max(select(at, 2 * last - at, at > last), vec2(0)));
}
";

/// Writes four marks to a sample: 1 for each sample that needs the predictor, and 0 for the
/// others.
pub(crate) fn screen(content: Content, prescreener: &Prescreener) -> GpuShader {
    let kept = kept::text(content);
    let kind = prescreener.kind();
    let (columns, left) = (kind.columns(), kind.left());
    let count = 4 * columns;
    let marks = match kind {
        Kind::Newer => {
            "
fn marks(at: vec2<i32>) -> vec4<f32> {
    let first = softened(samples(at));
    let second = SECOND_START_SUM;
    return vec4<f32>(second <= vec4(0.0));
}
"
        }
        Kind::Older => {
            "
fn needs_network(at: vec2<i32>) -> f32 {
    let sums = samples(at);
    var first = softened(sums);
    first.x = sums.x;
    let second = softened(SECOND_START_SUM);
    let third = layer(COUNT + 6, first) + layer(COUNT + 10, second) + weight(COUNT + 14);
    return f32(max(third.z, third.w) > max(third.x, third.y));
}
fn marks(at: vec2<i32>) -> vec4<f32> {
    return vec4(
        needs_network(at),
        needs_network(at + vec2(1, 0)),
        needs_network(at + vec2(2, 0)),
        needs_network(at + vec2(3, 0)),
    );
}
"
        }
    };
    let marks = marks.replace(
        "SECOND_START_SUM",
        "layer(COUNT + 1, first) + weight(COUNT + 5)",
    );
    let text = format!(
        "
{kept}
{MIRRORED}
const COUNT = {count};
fn weight(place: i32) -> vec4<f32> {{
    let at = 4 * place;
    return vec4(weights(at), weights(at + 1), weights(at + 2), weights(at + 3));
}}
fn softened(sums: vec4<f32>) -> vec4<f32> {{ return sums / (1.0 + abs(sums)); }}
fn samples(at: vec2<i32>) -> vec4<f32> {{
    var sums = weight(COUNT);
    for (var y = 0; y < 4; y++) {{
        for (var x = 0; x < {columns}; x++) {{
            let sample = mirrored(at + vec2(x - {left}, y - 1));
            sums += sample * weight(y * {columns} + x);
        }}
    }}
    return sums;
}}
fn layer(start: i32, numbers: vec4<f32>) -> vec4<f32> {{
    return numbers.x * weight(start) + numbers.y * weight(start + 1)
        + numbers.z * weight(start + 2) + numbers.w * weight(start + 3);
}}
{marks}
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    return marks(vec2(4 * at.x, at.y - i32(is_bottom())));
}}
"
    );
    GpuShader::new(text)
        .source("plane")
        .number("first_row")
        .table("weights")
}

/// Puts the marks of a row of a tile together: two numbers of 16 bits each, the lower bits for
/// samples farther left, and then how many are set.
pub(crate) fn tile_rows() -> GpuShader {
    let text = format!(
        "
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    var bits = 0u;
    for (var x = 0; x < {TILE}; x++) {{
        let column = {TILE} * at.x + x;
        if column < i32(width()) && marks(vec2(column / 4, at.y))[column % 4] > 0.5 {{
            bits |= 1u << u32(x);
        }}
    }}
    let halves = vec2(f32(bits & 0xffffu), f32(bits >> 16u));
    return vec4(halves, f32(countOneBits(bits)), 0.0);
}}
"
    );
    GpuShader::new(text).vector_source("marks").number("width")
}

/// Adds how many samples are marked in the rows of the tile above each one.
pub(crate) fn tile_starts() -> GpuShader {
    let text = format!(
        "
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    var start = 0.0;
    for (var y = at.y - at.y % {TILE}; y < at.y; y++) {{ start += tile_rows(vec2(at.x, y)).z; }}
    return vec4(tile_rows(at).xyz, start);
}}
"
    );
    GpuShader::new(text).vector_source("tile_rows")
}

/// Reads what [`tile_starts`] wrote.
fn marked_text() -> String {
    format!(
        "
fn marked_bits(row: vec4<f32>) -> u32 {{ return u32(row.x) | (u32(row.y) << 16u); }}
// Where the sample `number` of the list of a tile is in `guesses`. 64 in a row are in one
// square of 8 by 8, which the GPU works on together.
fn listed_place(tile: vec2<i32>, number: i32) -> vec2<i32> {{
    let square = number / 64;
    let inside = vec2(number % 8, (number / 8) % 8);
    return {TILE} * tile + 8 * vec2(square % {SQUARES}, square / {SQUARES}) + inside;
}}
fn listed_number(at: vec2<i32>) -> i32 {{
    let inside = at % {TILE};
    let square = inside / 8;
    return 64 * (square.y * {SQUARES} + square.x) + 8 * (inside.y % 8) + inside.x % 8;
}}
"
    )
}

/// Makes the samples that need the predictor. With a prescreener, those of each tile come one
/// after another and the rest of the tile is left out: neighbours on a GPU wait for each other,
/// so a few slow samples between fast ones would make all of them slow.
pub(crate) fn guess(
    content: Content,
    prescreener: Option<&Prescreener>,
    predictors: &[Predictor],
) -> GpuShader {
    let kept = kept::text(content);
    let (columns, rows) = predictors[0].size();
    let (length, neurons) = (columns * rows, predictors[0].count());
    let networks = predictors.len();
    let fours = length / 4;
    let each = |text: &dyn Fn(usize) -> String| -> String { (0..networks).map(text).collect() };
    // Four neurons at once, as four sums.
    let four = |what: &dyn Fn(usize) -> String| {
        let sums: Vec<_> = (0..4).map(what).collect();
        format!("vec4({})", sums.join(", "))
    };
    let begin = each(&|number| {
        let bias = |kind: &'static str| {
            move |neuron: usize| format!("weights_{number}(vec2(2 * {fours}, i + {neuron})).{kind}")
        };
        let (weighing, guessing) = (four(&bias("x")), four(&bias("y")));
        format!(
            "
        var weighing_{number} = {weighing};
        var guessing_{number} = {guessing};"
        )
    });
    let add = each(&|number| {
        let product = |start: usize| {
            move |neuron: usize| {
                format!("dot(samples, weights_{number}(vec2({start} + j, i + {neuron})))")
            }
        };
        let (weighing, guessing) = (four(&product(0)), four(&product(fours)));
        format!(
            "
            weighing_{number} += {weighing};
            guessing_{number} += {guessing};"
        )
    });
    let end = each(&|number| {
        format!(
            "
        let share_{number} = exp(clamp(weighing_{number}, vec4(-80.0), vec4(80.0)));
        let guess_{number} = guessing_{number} / (1.0 + abs(guessing_{number}));
        guesses[{number}] += dot(share_{number}, guess_{number});
        shares[{number}] += dot(share_{number}, vec4(1.0));"
        )
    });
    // A sample of the window takes long to read, as all of them do not fit into the registers of
    // some GPUs. So each one serves many neurons.
    let guesses = format!(
        "
fn guess() -> f32 {{
    var guesses = vec2<f32>();
    var shares = vec2<f32>();
    for (var i = 0; i < {neurons}; i += 4) {{{begin}
        for (var j = 0; j < {fours}; j++) {{
            let samples = near[j];{add}
        }}{end}
    }}
    let all = select(vec2(0.0), 5.0 * guesses / shares, shares > vec2(1e-10));
    return all.x + all.y;
}}
"
    );
    let pixel = if prescreener.is_some() {
        format!(
            "
{marked}
fn pixel(at: vec2<i32>) -> f32 {{
    let tile = at / {TILE};
    let number = listed_number(at);
    var first = {TILE} * tile.y;
    var last = min(first + {TILE}, marked_size().y) - 1;
    let end = marked(vec2(tile.x, last));
    if number >= i32(end.w + end.z) {{ return 0.0; }}
    // The last row that starts at this number or before it.
    while first < last {{
        let middle = (first + last + 1) / 2;
        if i32(marked(vec2(tile.x, middle)).w) <= number {{
            first = middle;
        }} else {{
            last = middle - 1;
        }}
    }}
    let row = marked(vec2(tile.x, first));
    var bits = marked_bits(row);
    for (var left = number - i32(row.w); left > 0; left--) {{ bits &= bits - 1u; }}
    return guessed(vec2({TILE} * tile.x + i32(firstTrailingBit(bits)), first));
}}
",
            marked = marked_text()
        )
    } else {
        "fn pixel(at: vec2<i32>) -> f32 { return guessed(at); }".to_owned()
    };
    let text = format!(
        "
{kept}
{MIRRORED}
// The samples around, four at a time.
var<private> near: array<vec4<f32>, {fours}>;
{guesses}
fn guessed(missing: vec2<i32>) -> f32 {{
    let at = missing - vec2(0, i32(is_bottom()));
    let start = at + vec2(1 - {columns} / 2, 1 - {rows} / 2);
    let first = mirrored(start);
    var sum = vec4<f32>();
    for (var j = 0; j < {fours}; j++) {{
        let place = start + vec2(4 * (j % {row_fours}), j / {row_fours});
        near[j] = vec4(
            mirrored(place),
            mirrored(place + vec2(1, 0)),
            mirrored(place + vec2(2, 0)),
            mirrored(place + vec2(3, 0)),
        ) - first;
        sum += near[j];
    }}
    let mean = (sum.x + sum.y + sum.z + sum.w) / {length}.0;
    var squares = 0.0;
    for (var j = 0; j < {fours}; j++) {{
        near[j] -= mean;
        squares += dot(near[j], near[j]);
    }}
    let variance = squares / {length}.0;
    if variance <= {epsilon:?} {{ return first + mean; }}
    let spread = sqrt(variance);
    for (var j = 0; j < {fours}; j++) {{ near[j] /= spread; }}
    return first + mean + guess() / {networks}.0 * spread;
}}
{pixel}
",
        row_fours = columns / 4,
        epsilon = f32::EPSILON,
    );
    let mut shader = GpuShader::new(text).source("plane");
    if prescreener.is_some() {
        shader = shader.vector_source("marked");
    }
    for number in 0..networks {
        shader = shader.vector_source(&format!("weights_{number}"));
    }
    shader.number("first_row")
}

/// Puts the missing samples in their places, and copies the others.
pub(crate) fn finish(content: Content, prescreener: Option<&Prescreener>) -> GpuShader {
    let (kept, pixel) = (kept::text(content), kept::finish(content));
    let (marked, made) = if prescreener.is_some() {
        (
            marked_text(),
            format!(
                "
    let tile = missing / {TILE};
    let row = marked(vec2(tile.x, missing.y));
    let bits = marked_bits(row);
    let bit = 1u << u32(missing.x % {TILE});
    if (bits & bit) != 0u {{
        let number = i32(row.w) + i32(countOneBits(bits & (bit - 1u)));
        return guesses(listed_place(tile, number));
    }}
    let at = missing - vec2(0, i32(is_bottom()));
    let nearest = mirrored(at) + mirrored(at + vec2(0, 1));
    let farther = mirrored(at - vec2(0, 1)) + mirrored(at + vec2(0, 2));
    return nearest * (19.0 / 32.0) - farther * (3.0 / 32.0);
"
            ),
        )
    } else {
        (String::new(), "    return guesses(missing);".to_owned())
    };
    let text = format!(
        "
{kept}
{MIRRORED}
{marked}
fn made(missing: vec2<i32>) -> f32 {{
{made}
}}
{pixel}
"
    );
    let mut shader = GpuShader::new(text).source("plane").source("guesses");
    if prescreener.is_some() {
        shader = shader.vector_source("marked");
    }
    shader.number("first_row")
}

/// Puts the numbers of a table in fours, as shaders read those much faster.
pub(crate) fn pack() -> GpuShader {
    let text = "
fn pixel(at: vec2<i32>) -> vec4<f32> {
    let start = 4 * (at.y * target_size().x + at.x);
    return vec4(numbers(start), numbers(start + 1), numbers(start + 2), numbers(start + 3));
}
";
    GpuShader::new(text).table("numbers")
}
