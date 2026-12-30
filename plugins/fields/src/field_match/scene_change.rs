//! Whether the picture changes completely between two frames.

use revontulet_api::GpuPass;
use revontulet_api::GpuPicture;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;
use revontulet_api::PlaneSize;
use revontulet_api::SampleFormat;

use super::candidates::Rows;
use super::comparison;
use super::totals::BLOCK;
use super::totals::Sums;
use super::totals::TotalShader;
use crate::levels;
use crate::number::Exact;
use crate::wide;

/// Whether the current frame differs by more than `limit` in sum from the one before or
/// after.
pub(crate) fn is_near<T: Exact>(rows: &Rows<'_, T>, limit: u64) -> bool {
    let sum = |others: &[&[T]]| -> u64 {
        let both = rows.current.iter().zip(others);
        let samples = both.flat_map(|(one, other)| one.iter().zip(*other));
        samples
            .map(|(one, other)| u64::from(one.level().abs_diff(other.level())))
            .sum()
    };
    sum(&rows.before) > limit || sum(&rows.after) > limit
}

/// The same on the GPU.
pub(crate) struct SceneShaders {
    block_sums: GpuShader,
    total: TotalShader,
    is_near: GpuShader,
}

impl SceneShaders {
    pub(crate) fn new(sample: SampleFormat) -> Self {
        let block_sums = format!(
            "{}{}
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let start = at * {BLOCK};
    let end = min(start + {BLOCK}, current_size());
    var past = vec2<f32>(0.0);
    var future = vec2<f32>(0.0);
    for (var y = start.y; y < end.y; y++) {{
        for (var x = start.x; x < end.x; x++) {{
            let own = level(current(vec2(x, y)));
            past = added(past, f32(abs(own - level(before(vec2(x, y))))));
            future = added(future, f32(abs(own - level(after(vec2(x, y))))));
        }}
    }}
    return vec4(past, future);
}}
",
            levels::text(sample),
            wide::TEXT
        );
        let is_near = format!(
            "{}
fn pixel(at: vec2<i32>) -> f32 {{
    let sums = total(vec2(0, 0));
    let limit = vec2(high(), low());
    return select(0.0, 1.0, is_less(limit, sums.xy) || is_less(limit, sums.zw));
}}
",
            wide::TEXT
        );
        Self {
            block_sums: comparison::around(GpuShader::new(block_sums)),
            total: TotalShader::new(),
            is_near: GpuShader::new(is_near)
                .vector_source("total")
                .number("high")
                .number("low"),
        }
    }

    /// Gives a picture of one sample: 1 near a change and 0 elsewhere.
    pub(crate) fn run(
        &self,
        work: &mut GpuWork,
        size: PlaneSize,
        read: impl Fn(GpuPass, usize) -> GpuPass,
        limit: u64,
    ) -> GpuPicture {
        let sums = Sums::of_blocks(work, 1, size.width, size.height);
        work.run(read(GpuPass::new(&self.block_sums, &sums.picture), 0));
        let total = self.total.run(work, sums);
        let is_near = work.scratch(1, 1);
        let [high, low] = wide::split(limit);
        let pass = GpuPass::new(&self.is_near, &is_near).read(&total);
        work.run(pass.number(high).number(low));
        is_near
    }
}
