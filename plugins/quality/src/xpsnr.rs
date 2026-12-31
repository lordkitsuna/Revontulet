//! XPSNR, by Christian R. Helmrich and others at Fraunhofer HHI.
//!
//! It is the well-known PSNR, but errors weigh less where the original has many details or moves,
//! as they are harder to see there. The weights are those of blocks. After the filter of FFmpeg
//! (LGPL-2.1-or-later).

mod blocks;
mod layout;
mod weighed;

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;
use revontulet_api::SampleFormat;

use crate::compared;

use layout::Layout;

const NAME: &str = "xpsnr";

pub(crate) fn xpsnr(clip: Clip, original: Clip) -> Result<Clip> {
    compared::check_alike(NAME, &clip, &original)?;
    let info = clip.info();
    let reason = if info.sample == SampleFormat::F32 {
        Some("it is in floats, but has to be in whole numbers: convert it first")
    } else if info.layout == PlaneLayout::Rgb {
        Some("it is RGB, but has to be YUV or grey: convert it first")
    } else {
        None
    };
    if let Some(reason) = reason {
        return Err(Error::InvalidArgument {
            filter: NAME,
            argument: "clip",
            reason: reason.to_owned(),
        });
    }
    let layout = Layout::new(info, original.info().frame_rate);
    let blocks = blocks::blocks(clip, original, layout.clone());
    Ok(weighed::weighed(blocks, layout))
}
