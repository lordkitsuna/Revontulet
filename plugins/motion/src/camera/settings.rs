//! The settings of the filters for the camera.

/// How [`find_camera`](crate::MotionExt::find_camera) looks for the movement of the camera.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct CameraSettings {
    /// What the camera can do. `All` by default.
    pub moves: CameraMoves,
    /// If less than this share of the blocks moves with the camera, its movement is not known.
    /// From 0 to 1, and 0.25 by default.
    pub share: f32,
}

/// What a camera can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum CameraMoves {
    /// The whole picture shifts. This is surer for small shaking.
    Shift,
    /// The picture shifts, turns and gets larger or smaller.
    All,
}

/// What [`compensate_camera`](crate::MotionExt::compensate_camera) shows.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct CameraCompensateSettings {
    /// The frame to show, counted from this one. -1, the default, is the one before.
    pub offset: isize,
    /// What to show where that frame has nothing. `Repeat` by default.
    pub beyond_edges: CameraEdges,
}

/// How [`steady_camera`](crate::MotionExt::steady_camera) works.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct SteadySettings {
    /// How many frames before and after each one say how the camera would move if it did not
    /// shake, from 1 to 60. 7 by default. More frames also take away slower shaking. But they
    /// change even zooms and turns, and need larger memory budgets: see `docs/filters.md`.
    pub frames: usize,
    /// How many samples any place of the picture is moved at most, from 0 to 1000. 16 by default.
    /// Where more is needed, some of the shaking stays.
    pub most_shift: f32,
    /// What to show where a moved frame has nothing. `Repeat` by default.
    pub beyond_edges: CameraEdges,
}

/// What to show beyond the edges of a moved frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum CameraEdges {
    /// Its last samples again.
    Repeat,
    /// The current frame, in `steady_camera` as it was.
    Current,
}

impl Default for CameraSettings {
    fn default() -> Self {
        Self {
            moves: CameraMoves::All,
            share: 0.25,
        }
    }
}

impl Default for SteadySettings {
    fn default() -> Self {
        Self {
            frames: 7,
            most_shift: 16.0,
            beyond_edges: CameraEdges::Repeat,
        }
    }
}

impl Default for CameraCompensateSettings {
    fn default() -> Self {
        Self {
            offset: -1,
            beyond_edges: CameraEdges::Repeat,
        }
    }
}
