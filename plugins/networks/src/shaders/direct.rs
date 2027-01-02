//! Layers done plainly: each sample is a sum over all those in its window.

use revontulet_api::GpuShader;

use super::layers;
use super::products::Products;
use crate::network::FOUR;
use crate::network::Kind;
use crate::network::Layer;
use crate::network::Window;
use crate::store;

/// How many samples of the source go into one of the result.
pub(super) fn taps(kind: Kind) -> usize {
    match kind {
        Kind::Gather(window) => window.taps(),
        Kind::Spread(Window { sides, stride, .. }) => {
            sides[0].div_ceil(stride[0]) * sides[1].div_ceil(stride[1])
        }
    }
}

pub(super) fn shader(layer: &Layer) -> GpuShader {
    let (fours_in, fours_out) = (layer.fours_in, layer.fours_out);
    let window = layer.kind.window();
    let [[across, down], [stride_x, stride_y]] = [window.sides, window.stride];
    let [left, top] = window.before;
    let taps = window.taps();
    // `x` and `y` are the place in the window, and `q` that in the source.
    let (starts, step, place) = match layer.kind {
        Kind::Gather(_) => (
            ["0".to_owned(), "0".to_owned()],
            [1, 1],
            format!("p * vec2({stride_x}, {stride_y}) + vec2(x - {left}, y - {top})"),
        ),
        Kind::Spread(_) => (
            [
                format!("(p.x + {left}) % {stride_x}"),
                format!("(p.y + {top}) % {stride_y}"),
            ],
            [stride_x, stride_y],
            format!("(p + vec2({left} - x, {top} - y)) / vec2({stride_x}, {stride_y})"),
        ),
    };
    let functions = format!(
        "{weight}{before}{after}
fn factors(place: i32) -> mat4x4<f32> {{
    let at = i32(first()) / {FOUR} + place;
    return matrices(vec2(at % {matrices}, at / {matrices}));
}}
",
        weight = layers::weight(),
        before = layers::before(layer),
        after = layers::after(layer),
        matrices = store::FOURS / FOUR,
    );
    let begin = format!(
        "    let group = at.y % {fours_out};
    let p = vec2(at.x, at.y / {fours_out});
    let size = vec2(source_size().x, source_size().y / {fours_in});"
    );
    let open = format!(
        "    for (var y = {begin_y}; y < {down}; y += {step_y}) {{
    for (var x = {begin_x}; x < {across}; x += {step_x}) {{
        let q = {place};
        // Beyond the edges are zeros.
        if any(q < vec2(0)) || any(q >= size) {{
            continue;
        }}
        let tap = y * {across} + x;",
        begin_x = starts[0],
        begin_y = starts[1],
        step_x = step[0],
        step_y = step[1],
    );
    let factors = format!("factors(((group + ROW) * {taps} + tap) * {fours_in} + from_group)");
    let products = Products {
        functions: &functions,
        begin: &begin,
        open: &open,
        close: "    }\n    }",
        factors: &factors,
        source: &format!("before(vec2(q.x, q.y * {fours_in} + from_group))"),
        end: "after(at + vec2(0, ROW), group + ROW, SUM)",
    };
    let shader = layers::with_before(products.shader(layer), layer);
    let shader = layers::with_after(shader, layer);
    shader.matrix_source("matrices").number("first")
}
