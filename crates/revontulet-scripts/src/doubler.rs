//! What doubles the size of a picture inside other filters.

use revontulet_api::Clip;
use revontulet_api::Result;
use revontulet_doubling::DoublingExt;
use revontulet_doubling::EnlargeSettings;
use revontulet_doubling::Enlarger;
use revontulet_networks::NetworkWeights;
use revontulet_networks::NetworksExt;

/// What doubles the size of a picture inside another filter.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum Doubler {
    /// Fills in rows and columns along edges.
    AlongEdges(Enlarger),
    /// The neural network [`artcnn`](NetworksExt::artcnn), with weights that you download. It comes
    /// closer to the original, but works on the brightness alone, not on RGB. Other filters than
    /// [`good_resize`](crate::ScriptsExt::good_resize) then need clips in floats.
    ArtCnn(NetworkWeights),
}

impl Doubler {
    /// Makes a picture 2 or 4 times as wide and high, in the same place.
    pub(crate) fn enlarged(&self, clip: Clip, times: usize) -> Result<Clip> {
        match self {
            Self::AlongEdges(method) => {
                let mut settings = EnlargeSettings::default();
                settings.times = times;
                settings.doubler = method.clone();
                clip.enlarge(&settings)
            }
            Self::ArtCnn(weights) => {
                let width = clip.info().width.saturating_mul(times);
                let mut clip = clip;
                while clip.info().width < width {
                    clip = clip.artcnn(weights)?;
                }
                Ok(clip)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use revontulet_api::ClipInfo;
    use revontulet_api::FrameProperties;
    use revontulet_api::FrameShape;
    use revontulet_api::PlaneLayout;
    use revontulet_api::SampleFormat;

    use super::*;

    #[test]
    fn a_network_doubles_until_the_size_is_right() -> Result<()> {
        let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, 24, 18);
        let info = ClipInfo::try_new(shape, 1)?;
        let stated = FrameProperties::default();
        let clip = revontulet_testkit::painted_clip(info, stated, |at| {
            (40 + at.x * 5 + at.y * 3 + at.x * at.y % 7) as f32 / 255.0
        });
        let weights = NetworkWeights::open("../../plugins/networks/tests/data/artcnn_small.onnx")?;
        let doubler = Doubler::ArtCnn(weights.clone());
        let once = clip.clone().artcnn(&weights)?;
        let twice = once.clone().artcnn(&weights)?;
        for (times, expected) in [(2, once), (4, twice)] {
            let made = doubler.enlarged(clip.clone(), times)?;
            assert_eq!(made.info().width, 24 * times);
            let expected = revontulet_testkit::render_frame(&expected, 0)?;
            let made = revontulet_testkit::render_frame(&made, 0)?;
            assert_eq!(revontulet_testkit::first_difference(&made, &expected), None);
        }
        Ok(())
    }
}
