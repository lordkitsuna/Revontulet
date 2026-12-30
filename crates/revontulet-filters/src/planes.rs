//! Taking pictures apart into planes, and putting them together.

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;

use crate::Formula;
use crate::Read;
use crate::calculate;
use crate::calculate::Kind;
use crate::calculate::Parts;

/// Shows one plane as a grey picture.
pub(crate) fn plane(clip: Clip, plane: usize) -> Result<Clip> {
    const NAME: &str = "plane";
    let mut output = clip.info().clone();
    let Some(size) = output.plane_size(plane) else {
        return Err(Error::InvalidArgument {
            filter: NAME,
            argument: "plane",
            reason: format!(
                "it is {plane}, but the clip has {}, counted from 0",
                output.plane_count()
            ),
        });
    };
    output.layout = PlaneLayout::Grey;
    output.width = size.width;
    output.height = size.height;
    let parts = Parts {
        name: NAME,
        output,
        formulas: &[Some(Read::clip(0).plane(plane).into())],
        kind: Kind::Calculates,
    };
    calculate::apply(vec![clip], parts)
}

/// Makes a picture of the first planes of three clips.
pub(crate) fn join_planes(clips: [Clip; 3], layout: PlaneLayout) -> Result<Clip> {
    const NAME: &str = "join_planes";
    if layout.plane_count() != clips.len() {
        return Err(Error::InvalidArgument {
            filter: NAME,
            argument: "layout",
            reason: format!("{layout:?} does not have three planes"),
        });
    }
    let mut output = clips[0].info().clone();
    output.layout = layout;
    for (number, clip) in clips.iter().enumerate() {
        let info = clip.info();
        let (size, needed) = (info.plane_size(0), output.plane_size(number));
        if (size, info.frame_count) != (needed, output.frame_count) {
            return Err(Error::InvalidArgument {
                filter: NAME,
                argument: "others",
                reason: format!(
                    "plane {number} would be {} frames of {} by {}, which do not fit {layout:?} \
                     with {} frames of {} by {}",
                    info.frame_count,
                    info.width,
                    info.height,
                    output.frame_count,
                    output.width,
                    output.height
                ),
            });
        }
    }
    let formulas: Vec<Option<Formula>> = (0..clips.len())
        .map(|clip| Some(Read::clip(clip).plane(0).into()))
        .collect();
    let parts = Parts {
        name: NAME,
        output,
        formulas: &formulas,
        kind: Kind::Calculates,
    };
    calculate::apply(clips.into(), parts)
}
