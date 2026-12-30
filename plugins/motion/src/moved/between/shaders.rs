//! WGSL for making frames between others.

use revontulet_api::GpuShader;

use crate::motion::NOTHING_THERE;

/// Writes where the blocks are in one of the frames, and how much that counts. If the frames
/// show different scenes, only the nearer one counts, as it is.
pub(super) fn moved() -> GpuShader {
    let text = format!(
        "
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let start = vec2(0, 0);
    if max(forward(start), back(start)) >= {NOTHING_THERE:?} {{
        return vec4(0.0, 0.0, share_of_other_scene(), 1.0);
    }}
    return vec4(chosen(at).xy * length_there(), share(), 1.0);
}}
"
    );
    GpuShader::new(text)
        .vector_source("chosen")
        .source("forward")
        .source("back")
        .number("length_there")
        .number("share")
        .number("share_of_other_scene")
}
