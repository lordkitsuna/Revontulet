//! The trait that adds the filters to clips.

use revontulet_api::Clip;
use revontulet_api::Result;

use crate::BlurSettings;
use crate::CompensateSettings;
use crate::DegrainSettings;
use crate::InterpolateSettings;
use crate::MaskSettings;
use crate::Motion;
use crate::RebuildSettings;
use crate::RefineSettings;
use crate::SearchSettings;
use crate::moved;
use crate::search;

/// Adds the search for motion, and the filters that follow it, to [`Clip`].
pub trait MotionExt: Sized {
    /// Finds how each block of a frame moves to the frames around it, by its brightness.
    ///
    /// Searching a clip with less noise, such as a blurred one, often finds truer motion. The
    /// result can be used for the original clip.
    ///
    /// There is no motion to a frame that is interlaced or states other colours. The largest
    /// motion found is about 6 samples of the smallest picture searched, which is at least two
    /// blocks high: with blocks of 8 that is 380 samples at 1080p.
    ///
    /// # Errors
    /// If a setting is out of range, or the clip is RGB. When rendering, if frames are
    /// interlaced.
    fn find_motion(self, settings: &SearchSettings) -> Result<Motion>;

    /// Looks again for motion that is known already, with other blocks or in another clip. Each
    /// block tries the known vectors around it, not moving at all, and then what lies near the
    /// best of them and near those of its neighbours. So large blocks can find motion surely,
    /// and smaller ones then follow the shapes of things.
    ///
    /// # Errors
    /// If a setting is out of range, the clip is RGB, or `motion` is of a clip with another size
    /// or length. When rendering, if frames are interlaced.
    fn refine_motion(self, motion: &Motion, settings: &RefineSettings) -> Result<Motion>;

    /// Removes noise: each block becomes a mean of itself and of where it was in the frames
    /// around. The more a block differs there, the less it counts. Frames that are
    /// interlaced or state other colours do not count at all.
    ///
    /// # Errors
    /// If a setting is out of range, or `motion` is of a clip with another size or length.
    /// When rendering, if the frame itself is interlaced.
    fn degrain(self, motion: &Motion, settings: &DegrainSettings) -> Result<Clip>;

    /// Shows an earlier or later frame, with each block moved to where it is in this one. Where
    /// there is no such frame, or only another scene, it shows this frame.
    ///
    /// # Errors
    /// If a setting is out of range, or `motion` is of a clip with another size or length or
    /// does not know the frame. When rendering, if the frame itself is interlaced.
    fn compensate(self, motion: &Motion, settings: &CompensateSettings) -> Result<Clip>;

    /// Changes the frame rate, and makes the frames in between from the two around them, with
    /// everything moved to where it is at that time. Between two scenes, or frames that do not
    /// go together, it shows the nearer one, or the earlier one halfway. After the last frame
    /// it shows that one.
    ///
    /// # Errors
    /// If the rate is out of range, or the clip has no constant frame rate, which
    /// [`NewRate::Exactly`](crate::NewRate::Exactly) needs. If the clip is RGB, or `motion` is
    /// of a clip with another size or length. When rendering, if frames are interlaced.
    fn interpolate(self, motion: &Motion, settings: &InterpolateSettings) -> Result<Clip>;

    /// Makes single frames anew, such as damaged ones, from the nearest others before and after,
    /// with everything moved to where it is at that time. The frames to make are never looked
    /// at, nor is motion to them. Between two scenes, or frames that do not go together, it
    /// shows the nearer one, or the earlier one halfway. At the start and the end of the clip it
    /// shows the nearest one.
    ///
    /// For frames in a row, search for motion with `frames` set to one more than there are.
    /// That can be up to 6, so up to 5 in a row can be made. For one alone, set it to 2.
    ///
    /// # Errors
    /// If a listed frame is not in the clip, or all are listed. If the clip is RGB, or `motion`
    /// is of a clip with another size or length or does not know enough frames. When rendering,
    /// if frames that others are made from are interlaced.
    fn rebuild_frames(self, motion: &Motion, settings: &RebuildSettings) -> Result<Clip>;

    /// Blurs things along their motion, as a shutter that stays open for longer does. A frame
    /// stays as it is if the one before or after is not there, shows another scene, is
    /// interlaced or states other colours.
    ///
    /// # Errors
    /// If a setting is out of range, the clip is RGB, or `motion` is of a clip with another size
    /// or length. When rendering, if the frame is interlaced, unless `shutter` is 0.
    fn motion_blur(self, motion: &Motion, settings: &BlurSettings) -> Result<Clip>;

    /// Shows the motion as a grey picture with the sample format of this clip, of which
    /// nothing else is used.
    ///
    /// # Errors
    /// If a setting is out of range, or `motion` is of a clip with another size or length or
    /// does not know the frame.
    fn motion_mask(self, motion: &Motion, settings: &MaskSettings) -> Result<Clip>;
}

impl MotionExt for Clip {
    fn find_motion(self, settings: &SearchSettings) -> Result<Motion> {
        search::find_motion(self, settings)
    }

    fn refine_motion(self, motion: &Motion, settings: &RefineSettings) -> Result<Motion> {
        search::refine_motion(self, motion, settings)
    }

    fn degrain(self, motion: &Motion, settings: &DegrainSettings) -> Result<Clip> {
        moved::degrain(self, motion, settings)
    }

    fn compensate(self, motion: &Motion, settings: &CompensateSettings) -> Result<Clip> {
        moved::compensate(self, motion, settings)
    }

    fn interpolate(self, motion: &Motion, settings: &InterpolateSettings) -> Result<Clip> {
        moved::interpolate(self, motion, settings)
    }

    fn rebuild_frames(self, motion: &Motion, settings: &RebuildSettings) -> Result<Clip> {
        moved::rebuild_frames(self, motion, settings)
    }

    fn motion_blur(self, motion: &Motion, settings: &BlurSettings) -> Result<Clip> {
        moved::motion_blur(self, motion, settings)
    }

    fn motion_mask(self, motion: &Motion, settings: &MaskSettings) -> Result<Clip> {
        moved::motion_mask(self, motion, settings)
    }
}
