//! Adding up a picture on the GPU.

use revontulet_api::GpuPass;
use revontulet_api::GpuPicture;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;

use crate::wide;

/// Rows and columns that one sample stands for after each pass. Small blocks keep all of
/// a GPU busy.
pub(crate) const BLOCK: usize = 16;

/// Pictures of sums, with some kinds of sums beside each other. Each sample has two sums
/// as pairs of [`wide`].
pub(crate) struct Sums {
    pub picture: GpuPicture,
    /// Kinds of sums.
    pub kinds: usize,
    /// Columns for each kind.
    pub width: usize,
    pub height: usize,
}

pub(crate) struct TotalShader {
    shader: GpuShader,
}

impl Sums {
    /// Room for the sums of the blocks of a picture.
    pub(crate) fn of_blocks(work: &mut GpuWork, kinds: usize, width: usize, height: usize) -> Self {
        let (width, height) = (width.div_ceil(BLOCK), height.div_ceil(BLOCK));
        Self {
            picture: work.vector_scratch(kinds * width, height),
            kinds,
            width,
            height,
        }
    }
}

impl TotalShader {
    pub(crate) fn new() -> Self {
        let text = format!(
            "{}
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let width = i32(width());
    let made = (width + {BLOCK} - 1) / {BLOCK};
    let kind = at.x / made;
    let first = vec2(at.x % made, at.y) * {BLOCK};
    let end = min(first + {BLOCK}, vec2(width, sums_size().y));
    var sum = vec4<f32>(0.0);
    for (var y = first.y; y < end.y; y++) {{
        for (var x = first.x; x < end.x; x++) {{
            let more = sums(vec2(kind * width + x, y));
            sum = vec4(joined(sum.xy, more.xy), joined(sum.zw, more.zw));
        }}
    }}
    return sum;
}}
",
            wide::TEXT
        );
        Self {
            shader: GpuShader::new(text).vector_source("sums").number("width"),
        }
    }

    /// Gives a picture of one row, with a sample for each kind.
    pub(crate) fn run(&self, work: &mut GpuWork, mut sums: Sums) -> GpuPicture {
        while sums.width > 1 || sums.height > 1 {
            let made = Sums::of_blocks(work, sums.kinds, sums.width, sums.height);
            let pass = GpuPass::new(&self.shader, &made.picture).read(&sums.picture);
            work.run(pass.number(sums.width as f32));
            sums = made;
        }
        sums.picture
    }
}
