//! Edges, in the dark too.

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;
use revontulet_colour::ColourExt;
use revontulet_colour::RetinexSettings;
use revontulet_edges::EdgeMaskSettings;
use revontulet_edges::EdgesExt;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::Read;

use crate::levels;

pub(crate) fn dark_edge_mask(clip: Clip, blur: f32) -> Result<Clip> {
    if clip.info().layout == PlaneLayout::Rgb {
        return Err(Error::UnsupportedLayout {
            filter: "dark_edge_mask",
            found: PlaneLayout::Rgb,
        });
    }
    if !blur.is_finite() {
        return Err(Error::InvalidArgument {
            filter: "dark_edge_mask",
            argument: "blur",
            reason: format!("it is {blur}"),
        });
    }
    let brightness = clip.plane(0)?;
    let white = levels::mask_white(brightness.info().sample);
    let mut retinex = RetinexSettings::default();
    retinex.sizes = vec![50.0, 200.0, 350.0];
    retinex.cut_bright = 0.005;
    let mut edges = EdgeMaskSettings::default();
    edges.blur = blur;
    let dark = brightness.clone().retinex(&retinex)?.edge_mask(&edges)?;
    // The smallest of a sample and those at its corners.
    let corners = [(-1, -1), (1, -1), (-1, 1), (1, 1)];
    let thin = corners.into_iter().fold(Formula::clip(0), |least, (x, y)| {
        least.min(Read::clip(0).shifted(x, y))
    });
    let thin = dark.calculate([], &PlaneFormulas::all(thin))?;
    let sum = (Formula::clip(1) + kirsch()).min(white);
    brightness.calculate([thin], &PlaneFormulas::all(sum))
}

/// The operator of Kirsch in four directions, the others being taken for the same.
fn kirsch() -> Formula {
    let kernels = [
        [[5.0, 5.0, 5.0], [-3.0, 0.0, -3.0], [-3.0, -3.0, -3.0]],
        [[-3.0, 5.0, 5.0], [-3.0, 0.0, 5.0], [-3.0, -3.0, -3.0]],
        [[-3.0, -3.0, 5.0], [-3.0, 0.0, 5.0], [-3.0, -3.0, 5.0]],
        [[-3.0, -3.0, -3.0], [-3.0, 0.0, 5.0], [-3.0, 5.0, 5.0]],
    ];
    let strengths = kernels.map(|kernel| Read::clip(0).weighted(kernel).abs());
    strengths
        .into_iter()
        .fold(Formula::from(0.0), |most, strength| most.max(strength))
}
