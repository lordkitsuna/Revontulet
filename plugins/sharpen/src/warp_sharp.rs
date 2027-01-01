//! Sharpening by moving samples towards edges. After aWarpSharp2 by MysteryX,
//! SEt and Marc FD, in the version for VapourSynth by dubhater (ISC licence).

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;

use crate::blur::Along;
use crate::blur::NarrowBlur;
use crate::blur::WideBlur;
use crate::edge_mask::EdgeMask;
use crate::shrink::Shrink;
use crate::step_filter;
use crate::step_filter::Parts;
use crate::step_filter::Rule;
use crate::step_filter::Source;
use crate::step_filter::Step;
use crate::step_filter::Target;
use crate::warp::Warp;

const NAME: &str = "warp_sharp";

/// Each takes two passes over the picture.
const MAX_BLUR_PASSES: usize = 32;

/// How to sharpen.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct WarpSharpSettings {
    /// The most that an edge counts, in steps of 8-bit video. Less sharpens less. 128 by default.
    pub threshold: u8,
    /// How to blur the edges before moving samples. [`WarpBlur::Wide`] by default.
    pub blur: WarpBlur,
    /// How often to do that, up to 32. More sharpens less. 2 by default, which is good for
    /// [`WarpBlur::Wide`]. The original takes 3 for the other.
    pub blur_passes: usize,
    /// How far to move samples. Below 0 it blurs instead. 0 leaves the plane alone. From -128 to
    /// 127, and 16 by default.
    pub depth: i8,
    /// The same for U and V. 8 by default.
    pub chroma_depth: i8,
    /// Which edges U and V follow. [`WarpChroma::LumaEdges`] by default.
    pub chroma: WarpChroma,
}

/// How [`warp_sharp`](crate::SharpenExt::warp_sharp) blurs edges.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum WarpBlur {
    /// Six samples to each side: type 0 of the original.
    #[default]
    Wide,
    /// Two samples to each side: type 1 of the original. It takes more passes,
    /// and looks better.
    Narrow,
}

/// Which edges U and V follow in [`warp_sharp`](crate::SharpenExt::warp_sharp).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum WarpChroma {
    /// Those of luma.
    #[default]
    LumaEdges,
    /// Each its own, blurred half as often, rounded up.
    OwnEdges,
}

impl Default for WarpSharpSettings {
    fn default() -> Self {
        Self {
            threshold: 128,
            blur: WarpBlur::default(),
            blur_passes: 2,
            depth: 16,
            chroma_depth: 8,
            chroma: WarpChroma::default(),
        }
    }
}

pub(crate) fn warp_sharp(clip: Clip, settings: &WarpSharpSettings) -> Result<Clip> {
    let invalid = |argument, reason| Error::invalid_argument(NAME, argument, reason);
    if settings.blur_passes > MAX_BLUR_PASSES {
        let reason = format!(
            "it is {}, but must be at most {MAX_BLUR_PASSES}",
            settings.blur_passes
        );
        return Err(invalid("blur_passes", reason));
    }
    let info = clip.info().clone();
    if info.layout == PlaneLayout::Rgb {
        let reason = "it is RGB, whose planes would move apart: convert it to YUV".to_owned();
        return Err(invalid("clip", reason));
    }
    let mut builder = Builder {
        info,
        settings: settings.clone(),
        parts: Parts {
            name: NAME,
            scratch: Vec::new(),
            steps: Vec::new(),
        },
    };
    let has_chroma = builder.info.plane_count() > 1 && settings.chroma_depth != 0;
    let luma_edges = has_chroma && settings.chroma == WarpChroma::LumaEdges;
    if settings.depth != 0 || luma_edges {
        let mask = builder.add_mask(0, settings.blur_passes);
        if settings.depth != 0 {
            builder.add_warp(0, mask, settings.depth);
        }
        if luma_edges {
            let mask = builder.add_shrink(mask);
            for plane in [1, 2] {
                builder.add_warp(plane, mask, settings.chroma_depth);
            }
        }
    }
    if has_chroma && !luma_edges {
        for plane in [1, 2] {
            let mask = builder.add_mask(plane, settings.blur_passes.div_ceil(2));
            builder.add_warp(plane, mask, settings.chroma_depth);
        }
    }
    Ok(step_filter::apply(clip, builder.parts))
}

struct Builder {
    info: ClipInfo,
    settings: WarpSharpSettings,
    parts: Parts,
}

impl Builder {
    fn is_integer(&self) -> bool {
        !self.info.sample.is_float()
    }

    /// One step of 8-bit video. For integers a power of 2, as in the original.
    fn step(&self) -> f32 {
        match self.info.sample.max_value() {
            Some(most) => (f32::from(most) + 1.0) / 256.0,
            None => 1.0 / 255.0,
        }
    }

    /// Adds a picture of the size of a plane, and gives its number.
    fn add_scratch(&mut self, plane: usize) -> usize {
        let size = self.info.plane_size(plane).expect("the plane exists");
        self.parts.scratch.push(size);
        self.parts.scratch.len() - 1
    }

    fn add_step(&mut self, rule: impl Rule, sources: Vec<Source>, target: Target) {
        self.parts.steps.push(Step {
            rule: Box::new(rule),
            sources,
            target,
        });
    }

    /// Adds the steps that make the edge mask of a plane, and gives the number of
    /// its picture.
    fn add_mask(&mut self, plane: usize, blur_passes: usize) -> usize {
        let is_integer = self.is_integer();
        let mask = self.add_scratch(plane);
        let find = EdgeMask {
            threshold: f32::from(self.settings.threshold) * self.step(),
            is_integer,
        };
        self.add_step(find, vec![Source::Plane(plane)], Target::Scratch(mask));
        if blur_passes == 0 {
            return mask;
        }
        let halfway = self.add_scratch(plane);
        for _ in 0..blur_passes {
            for (along, from, to) in [
                (Along::Rows, mask, halfway),
                (Along::Columns, halfway, mask),
            ] {
                let (from, to) = (vec![Source::Scratch(from)], Target::Scratch(to));
                match self.settings.blur {
                    WarpBlur::Wide => self.add_step(WideBlur { along, is_integer }, from, to),
                    WarpBlur::Narrow => self.add_step(NarrowBlur { along, is_integer }, from, to),
                }
            }
        }
        mask
    }

    /// Adds the step that brings the mask of luma to the size of chroma.
    fn add_shrink(&mut self, mask: usize) -> usize {
        let rows = match self.info.layout {
            PlaneLayout::Yuv420 => 2,
            PlaneLayout::Yuv422 => 1,
            _ => return mask,
        };
        let shrunk = self.add_scratch(1);
        let shrink = Shrink {
            filter: NAME,
            rows,
            is_integer: self.is_integer(),
        };
        self.add_step(shrink, vec![Source::Scratch(mask)], Target::Scratch(shrunk));
        shrunk
    }

    fn add_warp(&mut self, plane: usize, mask: usize, depth: i8) {
        let warp = Warp {
            depth: f32::from(depth),
            scale: 1.0 / self.step(),
            is_integer: self.is_integer(),
        };
        let from = vec![Source::Plane(plane), Source::Scratch(mask)];
        self.add_step(warp, from, Target::Plane(plane));
    }
}
