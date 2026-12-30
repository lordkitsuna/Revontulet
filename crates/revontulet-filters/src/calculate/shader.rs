//! A formula as a shader.

use revontulet_api::GpuShader;

use super::operation::Operation;
use super::plane_program::PlaneSource;
use super::program::Program;
use super::scale::Scale;

/// `sources` are the planes that the program reads, and `target` is the
/// scale of what is made. The shader takes the number of the frame.
pub(super) fn shader(program: &Program, sources: &[PlaneSource], target: Scale) -> GpuShader {
    let mut text = String::from("fn pixel(at: vec2<i32>) -> f32 {\n");
    for (number, step) in program.steps.iter().enumerate() {
        let parts: Vec<String> = step.parts.iter().map(|part| format!("v{part}")).collect();
        let value = match step.operation {
            Operation::Constant(bits) => format!("{:?}", f32::from_bits(bits)),
            Operation::Read(read) => {
                let mut sources = sources.iter().enumerate();
                let (number, PlaneSource { scale, .. }) = sources
                    .find(|(_, known)| known.source == read.source)
                    .expect("the sources are those of the program");
                format!(
                    "source{number}(at + vec2({}, {})) * {:?} + {:?}",
                    read.right, read.down, scale.factor, scale.offset
                )
            }
            Operation::Column => "f32(at.x)".to_owned(),
            Operation::Row => "f32(at.y)".to_owned(),
            Operation::Width => "f32(target_size().x)".to_owned(),
            Operation::Height => "f32(target_size().y)".to_owned(),
            Operation::Frame => "frame()".to_owned(),
            Operation::One(one) => one.text(&parts[0]),
            Operation::Two(two) => two.text(&parts[0], &parts[1]),
            Operation::Choose => format!("select({}, {}, {})", parts[2], parts[1], parts[0]),
            Operation::TooLong => unreachable!("such formulas are refused"),
        };
        text.push_str(&format!("    let v{number} = {value};\n"));
    }
    text.push_str(&format!(
        "    return (v{} - {:?}) * {:?};\n}}\n",
        program.steps.len() - 1,
        target.offset,
        target.back()
    ));
    let mut shader = GpuShader::new(text).number("frame");
    for number in 0..sources.len() {
        shader = shader.source(&format!("source{number}"));
    }
    shader
}
