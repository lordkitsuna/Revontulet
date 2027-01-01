//! The trait that adds the filters to clips.

use revontulet_api::Clip;
use revontulet_api::Result;

use crate::Camera;
use crate::CameraCompensateSettings;
use crate::CameraSettings;
use crate::CompensateSettings;
use crate::DegrainSettings;
use crate::InterpolateSettings;
use crate::Motion;
use crate::MotionBlurSettings;
use crate::MotionMaskSettings;
use crate::MotionRefineSettings;
use crate::MotionSearchSettings;
use crate::RebuildSettings;
use crate::SteadySettings;
use crate::camera;
use crate::moved;
use crate::sealed::Sealed;
use crate::search;

/// Adds the search for motion, and the filters that follow it, to [`Clip`].
pub trait MotionExt: Sealed + Sized {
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
    fn find_motion(self, settings: &MotionSearchSettings) -> Result<Motion>;

    /// Looks again for motion that is known already, with other blocks or in another clip. Each
    /// block tries the known vectors around it, not moving at all, and then what lies near the
    /// best of them and near those of its neighbours. So large blocks can find motion surely,
    /// and smaller ones then follow the shapes of things.
    ///
    /// # Errors
    /// If a setting is out of range, the clip is RGB, or `motion` is of a clip with another size
    /// or length. When rendering, if frames are interlaced.
    fn refine_motion(self, motion: &Motion, settings: &MotionRefineSettings) -> Result<Motion>;

    /// Removes noise: each block becomes a mean of itself and of where it was in the frames
    /// around. The more a block differs there, the less it counts. Frames that are
    /// interlaced or state other colours do not count at all.
    ///
    /// # Errors
    /// If a setting is out of range, or `motion` is of a clip with another size or length.
    /// When rendering, if the frame itself is interlaced.
    fn degrain(self, motion: &Motion, settings: &DegrainSettings) -> Result<Clip>;

    /// Does the same as [`degrain`](Self::degrain), but takes the frames around from another clip,
    /// such as this one after another filter. If that is sharper, so becomes what can be followed.
    ///
    /// How much a block counts depends on `motion` alone, so on the clip that was searched. Nothing
    /// checks whether `around` shows the same things. Frames of it that are interlaced or state
    /// other colours than the clip do not count. A sample of it that is no number can get into
    /// the result.
    ///
    /// # Errors
    /// The same as for [`degrain`](Self::degrain), and if `around` differs from the clip in format,
    /// size or length.
    fn degrain_from(
        self,
        around: Clip,
        motion: &Motion,
        settings: &DegrainSettings,
    ) -> Result<Clip>;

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
    /// [`InterpolateRate::Exactly`](crate::InterpolateRate::Exactly) needs. If the clip is RGB, or `motion` is
    /// of a clip with another size or length. When rendering, if frames are interlaced.
    fn interpolate(self, motion: &Motion, settings: &InterpolateSettings) -> Result<Clip>;

    /// Makes single frames anew, such as damaged ones, from the nearest others before and after,
    /// with everything moved to where it is at that time. The frames to make are never looked
    /// at, nor is motion to them. Between two scenes, or frames that do not go together, it
    /// shows the nearer one, or the earlier one halfway. At the start and the end of the clip it
    /// shows the nearest one. Frames that only repeat another can be made too: see
    /// [`RebuildReason`](crate::RebuildReason).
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
    fn motion_blur(self, motion: &Motion, settings: &MotionBlurSettings) -> Result<Clip>;

    /// Shows the motion as a grey picture with the sample format of this clip, of which
    /// nothing else is used.
    ///
    /// # Errors
    /// If a setting is out of range, or `motion` is of a clip with another size or length or
    /// does not know the frame.
    fn motion_mask(self, motion: &Motion, settings: &MotionMaskSettings) -> Result<Clip>;

    /// Finds the movement of the camera: the one that most blocks of `motion` follow, made exact
    /// with the brightness of this clip. Things that move otherwise are left out,
    /// if they are not most of the picture. Flat areas do not count. Black bars with captions in
    /// them never move, so crop them before the search. For the search, blocks of 16 without
    /// overlap are enough, and with noise a larger `scene_difference` is needed.
    ///
    /// # Errors
    /// If a setting is out of range, the clip is RGB, or `motion` is of a clip with another size
    /// or length. When rendering, if frames are interlaced.
    fn find_camera(self, motion: &Motion, settings: &CameraSettings) -> Result<Camera>;

    /// Shows another frame as the camera sees it now: shifted, turned and enlarged so that what
    /// stands still in the scene is where it is in the current frame.
    /// [`find_camera`](Self::find_camera) finds that movement. Where it is not known, the current
    /// frame is shown, as at another scene or if there is no such frame.
    ///
    /// # Errors
    /// If `camera` is of a clip with another size or length or does not know the frame. When
    /// rendering, if frames are interlaced.
    fn compensate_camera(
        self,
        camera: &Camera,
        settings: &CameraCompensateSettings,
    ) -> Result<Clip>;

    /// Steadies a picture that shakes: takes the movement of the camera over some frames, finds the
    /// even movement that comes nearest to it, and moves each frame there. Scenes, and stretches
    /// between frames whose movement is not known, are steadied by themselves.
    ///
    /// `camera` needs the motion to the next frame only, so that of one frame around is enough.
    /// With [`CameraMoves::Shift`](crate::CameraMoves::Shift) turns are left alone.
    ///
    /// # Errors
    /// If a setting is out of range, or `camera` is of a clip with another size or length. When
    /// rendering, if frames are interlaced.
    fn steady_camera(self, camera: &Camera, settings: &SteadySettings) -> Result<Clip>;
}

impl MotionExt for Clip {
    fn find_motion(self, settings: &MotionSearchSettings) -> Result<Motion> {
        search::find_motion(self, settings)
    }

    fn refine_motion(self, motion: &Motion, settings: &MotionRefineSettings) -> Result<Motion> {
        search::refine_motion(self, motion, settings)
    }

    fn degrain(self, motion: &Motion, settings: &DegrainSettings) -> Result<Clip> {
        moved::degrain("degrain", self.clone(), self, motion, settings)
    }

    fn degrain_from(
        self,
        around: Clip,
        motion: &Motion,
        settings: &DegrainSettings,
    ) -> Result<Clip> {
        moved::degrain("degrain_from", self, around, motion, settings)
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

    fn motion_blur(self, motion: &Motion, settings: &MotionBlurSettings) -> Result<Clip> {
        moved::motion_blur(self, motion, settings)
    }

    fn motion_mask(self, motion: &Motion, settings: &MotionMaskSettings) -> Result<Clip> {
        moved::motion_mask(self, motion, settings)
    }

    fn find_camera(self, motion: &Motion, settings: &CameraSettings) -> Result<Camera> {
        camera::find_camera(&self, motion, settings)
    }

    fn compensate_camera(
        self,
        camera: &Camera,
        settings: &CameraCompensateSettings,
    ) -> Result<Clip> {
        camera::compensate_camera(self, camera, settings)
    }

    fn steady_camera(self, camera: &Camera, settings: &SteadySettings) -> Result<Clip> {
        camera::steady(self, camera, settings)
    }
}
