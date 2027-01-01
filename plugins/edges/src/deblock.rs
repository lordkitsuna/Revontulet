//! Settings and steps of the deblocking filter.

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;

use crate::block_edges;
use crate::block_edges::ColumnEdges;
use crate::block_edges::Joined;
use crate::block_edges::Padded;
use crate::block_edges::RowEdges;
use crate::block_edges::RowPart;
use crate::block_edges::Strength;
use crate::step_filter;
use crate::step_filter::Parts;
use crate::step_filter::Rule;
use crate::step_filter::Source;
use crate::step_filter::Step;
use crate::step_filter::Target;

/// The highest strength.
const MAX_STRENGTH: usize = 60;

/// For each strength, the difference from which an edge belongs to the picture.
/// From H.264, and from 52 on from the original.
const ALPHAS: [u8; MAX_STRENGTH + 1] = [
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 4, 4, 5, 6, 7, 8, 9, 10, 12, 13, 15, 17, 20,
    22, 25, 28, 32, 36, 40, 45, 50, 56, 63, 71, 80, 90, 101, 113, 127, 144, 162, 182, 203, 226,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
];

/// The same for differences on one side.
const BETAS: [u8; MAX_STRENGTH + 1] = [
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 6, 6, 7, 7, 8, 8,
    9, 9, 10, 10, 11, 11, 12, 12, 13, 13, 14, 14, 15, 15, 16, 16, 17, 17, 18, 18, 19, 20, 21, 22,
    23, 24, 25, 26, 27,
];

/// The same for how much samples change.
const LIMITS: [u8; MAX_STRENGTH + 1] = [
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 2,
    2, 2, 2, 3, 3, 3, 4, 4, 5, 5, 6, 7, 8, 8, 10, 11, 12, 13, 15, 17, 19, 21, 23, 25, 27, 29, 31,
    33, 35,
];

/// How to remove the edges of blocks.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct DeblockSettings {
    /// How strong to filter, from 0 to 60. Nothing happens if this and one of the offsets add up to
    /// less than 16. 25 by default.
    pub strength: u8,
    /// Added to the strength where it decides how large a step to filter, and how much. The sum is
    /// held to 0 to 60. 0 by default.
    pub alpha_offset: i8,
    /// Added to the strength where it decides how smooth both sides have to be. 0 by default.
    pub beta_offset: i8,
    /// Whether to filter U and V too. On by default.
    pub filters_chroma: bool,
}

impl Default for DeblockSettings {
    fn default() -> Self {
        Self {
            strength: 25,
            alpha_offset: 0,
            beta_offset: 0,
            filters_chroma: true,
        }
    }
}

pub(crate) fn deblock(clip: Clip, settings: &DeblockSettings) -> Result<Clip> {
    const NAME: &str = "deblock";
    if usize::from(settings.strength) > MAX_STRENGTH {
        return Err(Error::invalid_argument(
            NAME,
            "strength",
            format!(
                "it is {}, but must be at most {MAX_STRENGTH}",
                settings.strength
            ),
        ));
    }
    let info = clip.info().clone();
    let index = |offset: i8| {
        let sum = usize::from(settings.strength).saturating_add_signed(offset.into());
        sum.min(MAX_STRENGTH)
    };
    let (alpha, beta) = (index(settings.alpha_offset), index(settings.beta_offset));
    let most = info.sample.max_value().map(f32::from);
    let step = match most {
        Some(most) => (most + 1.0) / 256.0,
        None => 1.0 / 255.0,
    };
    let strength = Strength {
        alpha: f32::from(ALPHAS[alpha]) * step,
        beta: f32::from(BETAS[beta]) * step,
        limit: f32::from(LIMITS[alpha]) * step,
        side_limit: step,
        most,
    };
    let (mut scratch, mut steps) = (Vec::new(), Vec::new());
    let planes = if settings.filters_chroma || info.layout == PlaneLayout::Rgb {
        info.plane_count()
    } else {
        1
    };
    let mut last_size = None;
    for plane in 0..planes {
        // With either of them at 0, no difference is small enough.
        if strength.alpha == 0.0 || strength.beta == 0.0 {
            break;
        }
        let size = info.plane_size(plane).expect("the plane exists");
        if last_size != Some(size) {
            let mut whole = size;
            whole.width = size.width.next_multiple_of(block_edges::BLOCK);
            whole.height = size.height.next_multiple_of(block_edges::BLOCK);
            scratch.extend([whole; 4]);
            last_size = Some(size);
        }
        // Planes of the same size take turns with the same pictures.
        let first = scratch.len() - 4;
        let [padded, columns_done, rows_done, seconds] = [first, first + 1, first + 2, first + 3];
        steps.push(Step {
            rule: Box::new(Padded(size)),
            sources: vec![Source::Plane(plane)],
            target: Target::Scratch(padded),
        });
        let mut add = |rule: Box<dyn Rule>, sources: &[usize], target| {
            let sources = sources.iter().map(|&number| Source::Scratch(number));
            steps.push(Step {
                rule,
                sources: sources.collect(),
                target: Target::Scratch(target),
            });
        };
        let rows = |part| Box::new(RowEdges { strength, part });
        let columns = || Box::new(ColumnEdges(strength));
        add(columns(), &[padded], columns_done);
        add(rows(RowPart::Second), &[padded, columns_done], rows_done);
        add(columns(), &[rows_done], seconds);
        let sources = [padded, columns_done, seconds];
        add(rows(RowPart::All), &sources, rows_done);
        add(columns(), &[rows_done], columns_done);
        steps.push(Step {
            rule: Box::new(Joined),
            sources: vec![Source::Scratch(rows_done), Source::Scratch(columns_done)],
            target: Target::Plane(plane),
        });
    }
    let parts = Parts {
        name: NAME,
        output: info,
        scratch,
        steps,
    };
    Ok(step_filter::apply(clip, parts))
}
