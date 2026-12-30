//! For tests: a clip whose frames can state different things.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::Inputs;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_testkit::Position;

/// Shows frame `n` of its input `n`.
struct Joined {
    info: ClipInfo,
}

impl Filter for Joined {
    fn name(&self) -> &'static str {
        "joined"
    }

    fn output(&self) -> &ClipInfo {
        &self.info
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(n, n);
    }

    fn render(&self, n: usize, inputs: &Inputs, _: &RenderContext<'_>) -> Result<Frame> {
        Ok(inputs.get(n, n)?.clone())
    }
}

/// Of the frames of a painted clip, number `changed` states something else.
pub(crate) fn painted_clip(
    info: ClipInfo,
    changed: usize,
    change: fn(&mut FrameProperties),
    paint: impl Fn(Position) -> f32 + Clone + Send + Sync + 'static,
) -> Clip {
    let clips = (0..info.frame_count).map(|n| {
        let mut properties = FrameProperties::default();
        if n == changed {
            change(&mut properties);
        }
        revontulet_testkit::painted_clip(info.clone(), properties, paint.clone())
    });
    Clip::from_filter(clips.collect(), Joined { info })
}
