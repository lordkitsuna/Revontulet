//! `ColourStep` as a shader function.

use crate::convert::colour_step::ColourStep;
use crate::convert::curve;
use crate::convert::curve::Curve;
use crate::convert::matrix::Matrix;

/// The function `change`, which takes and returns a colour, and what it needs.
/// All constants are part of the text, so that the GPU's compiler can use them.
pub(crate) fn text(step: &ColourStep) -> String {
    match *step {
        ColourStep::Matrix(matrix) => format!(
            "{}
fn change(colour: vec3<f32>) -> vec3<f32> {{ return convert(colour); }}
",
            matrix_function("convert", matrix)
        ),
        ColourStep::Light {
            to_rgb,
            from_curve,
            primaries,
            to_curve,
            from_rgb,
        } => format!(
            "{}{}{}{}{}
fn change(colour: vec3<f32>) -> vec3<f32> {{
    let rgb = to_rgb(colour);
    let light = primaries(vec3(to_light(rgb.x), to_light(rgb.y), to_light(rgb.z)));
    return from_rgb(vec3(to_value(light.x), to_value(light.y), to_value(light.z)));
}}
",
            matrix_function("to_rgb", to_rgb),
            mirrored("to_light", &light_of(from_curve)),
            matrix_function("primaries", primaries),
            mirrored("to_value", &value_of(to_curve)),
            matrix_function("from_rgb", from_rgb),
        ),
    }
}

/// `value` as WGSL writes it.
fn literal(value: f32) -> String {
    // `Debug` always has a point or an exponent, and enough digits.
    format!("{value:?}f")
}

fn matrix_function(name: &str, matrix: Matrix) -> String {
    let rows = matrix.0.map(|row| {
        let row = row.map(|value| literal(value as f32));
        format!("dot(vec3({}), colour)", row.join(", "))
    });
    format!(
        "
fn {name}(colour: vec3<f32>) -> vec3<f32> {{
    return vec3({});
}}
",
        rows.join(", ")
    )
}

/// A function that is computed by `body` from `x`, which is not negative, and
/// mirrored below 0.
fn mirrored(name: &str, body: &str) -> String {
    format!(
        "
fn {name}_above(x: f32) -> f32 {{
{body}
}}
fn {name}(value: f32) -> f32 {{
    let result = {name}_above(abs(value));
    return select(result, -result, value < 0.0);
}}
"
    )
}

/// The formula of [`Curve::to_light`].
fn light_of(curve: Curve) -> String {
    match curve {
        Curve::Linear => "return x;".to_owned(),
        Curve::Power(exponent) => format!("return pow(x, {});", literal(exponent)),
        Curve::Sloped {
            exponent,
            offset,
            end,
            slope,
        } => format!(
            "if x < {} {{ return x / {}; }}
return pow((x + {}) / {}, {});",
            literal(end * slope),
            literal(slope),
            literal(offset),
            literal(1.0 + offset),
            literal(1.0 / exponent),
        ),
        Curve::Pq => format!(
            "let power = pow(select(x, 1.0, x > 1.0), {});
let difference = power - {};
let above = select(0.0, difference, difference > 0.0);
return pow(above / ({} - {} * power), {});",
            literal(1.0 / curve::PQ_M2),
            literal(curve::PQ_C1),
            literal(curve::PQ_C2),
            literal(curve::PQ_C3),
            literal(1.0 / curve::PQ_M1),
        ),
        Curve::Hlg => format!(
            "if x <= 0.5 {{ return x * x / 3.0; }}
return (exp((x - {}) / {}) + {}) / 12.0;",
            literal(curve::HLG_C),
            literal(curve::HLG_A),
            literal(curve::HLG_B),
        ),
    }
}

/// The formula of [`Curve::to_value`].
fn value_of(curve: Curve) -> String {
    match curve {
        Curve::Linear => "return x;".to_owned(),
        Curve::Power(exponent) => format!("return pow(x, {});", literal(1.0 / exponent)),
        Curve::Sloped {
            exponent,
            offset,
            end,
            slope,
        } => format!(
            "if x < {} {{ return x * {}; }}
return {} * pow(x, {}) - {};",
            literal(end),
            literal(slope),
            literal(1.0 + offset),
            literal(exponent),
            literal(offset),
        ),
        Curve::Pq => format!(
            "let power = pow(x, {});
return pow(({} + {} * power) / (1.0 + {} * power), {});",
            literal(curve::PQ_M1),
            literal(curve::PQ_C1),
            literal(curve::PQ_C2),
            literal(curve::PQ_C3),
            literal(curve::PQ_M2),
        ),
        Curve::Hlg => format!(
            "if x <= {} {{ return sqrt(3.0 * x); }}
return {} * log(12.0 * x - {}) + {};",
            literal(1.0 / 12.0),
            literal(curve::HLG_A),
            literal(curve::HLG_B),
            literal(curve::HLG_C),
        ),
    }
}
