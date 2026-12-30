//! Layers that halve or double a picture.

use revontulet_api::GpuShader;

use super::layers;
use crate::network::Kind;
use crate::network::Layer;

pub(super) fn shader(layer: &Layer) -> GpuShader {
    let (fours_in, fours_out) = (layer.fours_in, layer.fours_out);
    let taps = layer.kind.taps();
    let add = format!(
        "for (var from_group = 0; from_group < {fours_in}; from_group++) {{
            let numbers = before(vec2(q.x, q.y * {fours_in} + from_group));
            let place = ((group * {taps} + tap) * {fours_in} + from_group) * 4;
            sum += numbers.x * weight(first(), place);
            sum += numbers.y * weight(first(), place + 1);
            sum += numbers.z * weight(first(), place + 2);
            sum += numbers.w * weight(first(), place + 3);
        }}"
    );
    let sum = if layer.kind == Kind::Double {
        format!(
            "{{
        let q = p / 2;
        let tap = p.y % 2 * 2 + p.x % 2;
        {add}
    }}"
        )
    } else {
        format!(
            "for (var tap = 0; tap < {taps}; tap++) {{
        let q = 2 * p + vec2(tap % 2, tap / 2);
        {add}
    }}"
        )
    };
    let text = format!(
        "{weight}{before}{after}
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let group = at.y % {fours_out};
    let p = vec2(at.x, at.y / {fours_out});
    var sum = vec4(0.0);
    {sum}
    return after(at, group, sum);
}}
",
        weight = layers::weight(),
        before = layers::before(layer),
        after = layers::after(layer),
    );
    let shader = layers::with_before(GpuShader::new(text), layer);
    layers::with_after(shader, layer).number("first")
}
