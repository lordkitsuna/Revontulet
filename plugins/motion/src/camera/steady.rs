//! Moving each frame to where a steady camera would have it.

use std::ops::Range;

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::Inputs;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;

use super::found;
use super::found::Camera;
use super::moved;
use super::path;
use super::settings::CameraCompensateSettings;
use super::settings::SteadySettings;

const NAME: &str = "steady";

/// Its input is the movement of the camera from each frame to the next.
struct Path {
    info: ClipInfo,
    /// Of the clip that was searched.
    size: [usize; 2],
    settings: SteadySettings,
}

pub(crate) fn steady(clip: Clip, camera: &Camera, settings: &SteadySettings) -> Result<Clip> {
    let invalid = |argument, reason| {
        Err(Error::InvalidArgument {
            filter: NAME,
            argument,
            reason,
        })
    };
    if !(1..=60).contains(&settings.frames) {
        let reason = format!("it is {}, but must be from 1 to 60", settings.frames);
        return invalid("frames", reason);
    }
    if !(0.0..=1000.0).contains(&settings.most) {
        let reason = format!("it is {}, but must be from 0 to 1000", settings.most);
        return invalid("most", reason);
    }
    camera.motion.check(&clip, NAME, "camera")?;
    let next = camera.motion.field(1, NAME)?.vectors.clone();
    let filter = Path {
        info: next.info().clone(),
        size: [camera.motion.width, camera.motion.height],
        settings: settings.clone(),
    };
    let numbers = Clip::from_filter(vec![next], filter);
    let moved = CameraCompensateSettings {
        offset: 0,
        edges: settings.edges,
    };
    Ok(moved::moved(NAME, clip, numbers, &moved))
}

impl Path {
    /// The frames whose movement to the next one counts for frame `n`. That of the clip's last frame
    /// is not known.
    fn around(&self, n: usize) -> Range<usize> {
        let end = (n + self.settings.frames).min(self.info.frame_count);
        n.saturating_sub(self.settings.frames)..end
    }
}

impl Filter for Path {
    fn name(&self) -> &'static str {
        NAME
    }

    fn output(&self) -> &ClipInfo {
        &self.info
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        for other in self.around(n) {
            requests.frame(0, other);
        }
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let around = self.around(n);
        let mut before = Vec::new();
        for other in (around.start..n).rev() {
            let Some(movement) = found::read(inputs.get(0, other)?)? else {
                break;
            };
            before.push(movement);
        }
        let mut after = Vec::new();
        for other in n..around.end {
            let Some(movement) = found::read(inputs.get(0, other)?)? else {
                break;
            };
            after.push(movement);
        }
        let most = self.settings.most.into();
        path::end_at_sudden(&mut before, &mut after, self.size, most);
        let movement = path::limited(path::steadied(&before, &after), self.size, most);
        found::written(Some(movement), context)
    }
}
