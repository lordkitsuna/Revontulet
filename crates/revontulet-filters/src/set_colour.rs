//! Stating how sample values map to colours.

use revontulet_api::ChromaLocation;
use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::ColourDescription;
use revontulet_api::ColourPrimaries;
use revontulet_api::ColourRange;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::Inputs;
use revontulet_api::MatrixCoefficients;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::TransferFunction;

pub(crate) fn set_colour(clip: Clip, colour: ColourDescription) -> Clip {
    let output = clip.info().clone();
    Clip::from_filter(vec![clip], SetColour { output, colour })
}

/// `current` with everything replaced that `wanted` specifies.
pub(crate) fn merge(current: ColourDescription, wanted: ColourDescription) -> ColourDescription {
    let mut merged = current;
    if wanted.primaries != ColourPrimaries::Unspecified {
        merged.primaries = wanted.primaries;
    }
    if wanted.transfer != TransferFunction::Unspecified {
        merged.transfer = wanted.transfer;
    }
    if wanted.matrix != MatrixCoefficients::Unspecified {
        merged.matrix = wanted.matrix;
    }
    if wanted.range != ColourRange::Unspecified {
        merged.range = wanted.range;
    }
    if wanted.chroma_location != ChromaLocation::Unspecified {
        merged.chroma_location = wanted.chroma_location;
    }
    merged
}

struct SetColour {
    output: ClipInfo,
    colour: ColourDescription,
}

impl Filter for SetColour {
    fn name(&self) -> &'static str {
        "set_colour"
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(0, n);
    }

    fn render(&self, n: usize, inputs: &Inputs, _context: &RenderContext<'_>) -> Result<Frame> {
        let source = inputs.get(0, n)?;
        let mut properties = source.properties().clone();
        properties.colour = merge(properties.colour, self.colour);
        Ok(source.with_properties(properties))
    }
}
