//! The same conversion as in `converter`, on the GPU.

use revontulet_api::FrameProperties;
use revontulet_api::GpuFrame;
use revontulet_api::GpuPass;
use revontulet_api::GpuPicture;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;
use revontulet_api::PlaneLayout;
use revontulet_api::PlaneSize;
use revontulet_api::SampleFormat;

use crate::chroma_grid::Grid;
use crate::convert::colour_step::ColourStep;
use crate::convert::converter::Job;
use crate::convert::step_shader;
use crate::gpu_resampler;
use crate::gpu_resampler::GpuPlane;
use crate::gpu_resampler::GpuTarget;
use crate::gpu_resampler::GpuWeights;
use crate::plane_rows::Coding;
use crate::resampler::Plane;

/// A picture and what its numbers mean.
struct Coded {
    picture: GpuPicture,
    coding: Coding,
}

/// The names of the planes in the shader of a step.
const PLANES: [&str; 3] = ["first", "second", "third"];

/// The work for one frame, whose output has `properties`.
pub(crate) fn work(job: &Job, frame: &GpuFrame, properties: FrameProperties) -> GpuWork {
    let mut work = GpuWork::new(properties);
    match &job.step_shader {
        Some(step) => with_step(job, step, frame, &mut work),
        None => by_plane(job, frame, &mut work),
    }
    work
}

/// Converts plane by plane, as the colours stay the same.
fn by_plane(job: &Job, frame: &GpuFrame, work: &mut GpuWork) {
    let dither = job.dither.square(job.output.sample);
    for number in 0..job.output.layout.plane_count() {
        let target = GpuTarget {
            picture: &GpuWork::output(number),
            coding: job.output_coding(number),
            dither: &dither,
        };
        if job.input.layout == PlaneLayout::Grey && number > 0 {
            gpu_resampler::fill(work, target);
            continue;
        }
        let source = GpuPlane {
            picture: &frame.plane(number),
            component: None,
            coding: job.input_coding(number),
        };
        gpu_resampler::resample(work, source, &job.scale(number).gpu, target);
    }
}

/// Brings chroma to full resolution, applies the step to all planes at once, and
/// takes the result apart again.
fn with_step(job: &Job, step: &GpuShader, frame: &GpuFrame, work: &mut GpuWork) {
    let full = Plane::new(job.input, 0, Grid::LUMA);
    let mut planes = vec![coded(job, frame, 0)];
    if let Some(up) = &job.up {
        let is_full = up.weights.across.is_identity() && up.weights.down.is_identity();
        for number in 1..3 {
            let plane = coded(job, frame, number);
            planes.push(if is_full {
                plane
            } else {
                scale_up(work, &plane, &up.gpu, full.size)
            });
        }
    }
    let changed = work.vector_scratch(full.size.width, full.size.height);
    work.run(step_pass(step, &planes, &changed));

    let dither = job.dither.square(job.output.sample);
    for number in 0..job.output.layout.plane_count() {
        let source = GpuPlane {
            picture: &changed,
            component: Some(number),
            coding: Coding::plain(SampleFormat::F32),
        };
        let target = GpuTarget {
            picture: &GpuWork::output(number),
            coding: job.output_coding(number),
            dither: &dither,
        };
        gpu_resampler::resample(work, source, &job.scale(number).gpu, target);
    }
}

fn coded(job: &Job, frame: &GpuFrame, plane: usize) -> Coded {
    Coded {
        picture: frame.plane(plane),
        coding: job.input_coding(plane),
    }
}

/// A chroma plane at the size of luma, as floats.
fn scale_up(work: &mut GpuWork, plane: &Coded, weights: &GpuWeights, size: PlaneSize) -> Coded {
    let floats = Coding::plain(SampleFormat::F32);
    let scaled = work.scratch(size.width, size.height);
    let source = GpuPlane {
        picture: &plane.picture,
        component: None,
        coding: plane.coding,
    };
    let target = GpuTarget {
        picture: &scaled,
        coding: floats,
        dither: &gpu_resampler::plain_rounding(),
    };
    gpu_resampler::resample(work, source, weights, target);
    Coded {
        picture: scaled,
        coding: floats,
    }
}

/// Applies `step` to one plane, or to three of the same size. Each has an offset and a factor.
pub(crate) fn step_shader(step: &ColourStep, plane_count: usize) -> GpuShader {
    let mut text = step_shader::text(step);
    let names = &PLANES[..plane_count];
    let mut values: Vec<String> = names
        .iter()
        .map(|name| format!("({name}(at) - {name}_offset()) * {name}_factor()"))
        .collect();
    // Grey has no colour.
    values.resize(PLANES.len(), "0.0".to_owned());
    text.push_str(&format!(
        "
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    return vec4(change(vec3<f32>({})), 0.0);
}}
",
        values.join(", ")
    ));
    let mut shader = GpuShader::new(text);
    for name in names {
        shader = shader
            .source(name)
            .number(&format!("{name}_offset"))
            .number(&format!("{name}_factor"));
    }
    shader
}

fn step_pass(step: &GpuShader, planes: &[Coded], target: &GpuPicture) -> GpuPass {
    let pass = GpuPass::new(step, target);
    planes.iter().fold(pass, |pass, plane| {
        pass.read(&plane.picture)
            .number(plane.coding.offset())
            .number(1.0 / plane.coding.span())
    })
}
