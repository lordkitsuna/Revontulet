//! The mean of a picture, to which each tile of the frame adds its share.

use revontulet_api::GpuPass;
use revontulet_api::GpuPicture;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;

use crate::network::Form;
use crate::network::Share;

pub(crate) struct Mean {
    fours: usize,
    /// The sums of rows.
    across: GpuShader,
    /// Their sum, over how many samples there are.
    down: GpuShader,
    /// The sum of those of two tiles.
    add: GpuShader,
}

impl Mean {
    pub(crate) fn new(form: Form) -> Self {
        let fours = form.fours();
        let across = format!(
            "
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let y = at.y + i32(top()) * {fours};
    var sum = vec4(0.0);
    for (var x = i32(first()); x < i32(end()); x++) {{ sum += source(vec2(x, y)); }}
    return sum;
}}
"
        );
        let down = format!(
            "
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    var sum = vec4(0.0);
    for (var y = at.y; y < sums_size().y; y += {fours}) {{ sum += sums(vec2(0, y)); }}
    return sum / total();
}}
"
        );
        let add = "fn pixel(at: vec2<i32>) -> vec4<f32> { return one(at) + other(at); }";
        Self {
            fours,
            across: GpuShader::new(across)
                .vector_source("source")
                .number("top")
                .number("first")
                .number("end"),
            down: GpuShader::new(down).vector_source("sums").number("total"),
            add: GpuShader::new(add)
                .vector_source("one")
                .vector_source("other"),
        }
    }

    /// Makes a picture of one sample from that of each tile, with its share.
    pub(crate) fn run(&self, work: &mut GpuWork, tiles: &[(GpuPicture, Share)]) -> GpuPicture {
        let mut made: Option<GpuPicture> = None;
        for (source, share) in tiles {
            let rows = share.down.len();
            let sums = work.vector_scratch(1, rows * self.fours);
            let pass = GpuPass::new(&self.across, &sums).read(source);
            let pass = pass.number(share.down.start as f32);
            let pass = pass.number(share.across.start as f32);
            let pass = pass.number(share.across.end as f32);
            work.run(pass.reads_per_sample(share.across.len()));
            let mean = work.vector_scratch(1, self.fours);
            let pass = GpuPass::new(&self.down, &mean).read(&sums);
            work.run(pass.number(share.total).reads_per_sample(rows));
            made = Some(match made {
                Some(before) => {
                    let both = work.vector_scratch(1, self.fours);
                    work.run(GpuPass::new(&self.add, &both).read(&before).read(&mean));
                    both
                }
                None => mean,
            });
        }
        made.expect("a frame has at least one tile")
    }
}
