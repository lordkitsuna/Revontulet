//! A formula as a shader.

use revontulet_api::GpuShader;

use super::operation::NEAREST;
use super::operation::Operation;
use super::operation::REMAINDER;
use super::operation::Two;
use super::plane_program::PlaneSource;
use super::program::Program;
use super::program::Step;
use super::read::SampleRead;
use super::scale::Scale;

/// `sources` are the planes that the program reads, and `target` is the
/// scale of what is made. The shader takes the number of the frame.
pub(super) fn shader(program: &Program, sources: &[PlaneSource], target: Scale) -> GpuShader {
    let mut text = String::new();
    let remainder = Operation::Two(Two::Remainder);
    if program.steps.iter().any(|step| step.operation == remainder) {
        text.push_str(REMAINDER);
    }
    let is_picked = |step: &Step| matches!(step.operation, Operation::ReadAt(_));
    if program.steps.iter().any(is_picked) {
        text.push_str(NEAREST);
    }
    text.push_str("fn pixel(at: vec2<i32>) -> f32 {\n");
    for (number, step) in program.steps.iter().enumerate() {
        let parts: Vec<String> = step.parts.iter().map(|part| format!("v{part}")).collect();
        let value = match step.operation {
            Operation::Constant(bits) => format!("{:?}", f32::from_bits(bits)),
            Operation::Read(read) => {
                let place = format!("at + vec2({}, {})", read.right, read.down);
                sample(sources, read, &place)
            }
            Operation::ReadAt(read) => {
                let place = format!(
                    "vec2(nearest({}) + {}, nearest({}) + {})",
                    parts[0], read.right, parts[1], read.down
                );
                sample(sources, read, &place)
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

/// The number of the sample at a place, which is a text.
fn sample(sources: &[PlaneSource], read: SampleRead, place: &str) -> String {
    let mut known = sources.iter().enumerate();
    let (number, PlaneSource { scale, .. }) = known
        .find(|(_, known)| known.source == read.source)
        .expect("the sources are those of the program");
    format!(
        "source{number}({place}) * {:?} + {:?}",
        scale.factor, scale.offset
    )
}
