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
    pub edges: CameraEdges,
}

/// What to show beyond the edges of a moved frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum CameraEdges {
    /// Its last samples again.
    Repeat,
    /// The current frame.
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

impl Default for CameraCompensateSettings {
    fn default() -> Self {
        Self {
            offset: -1,
            edges: CameraEdges::Repeat,
        }
    }
}
