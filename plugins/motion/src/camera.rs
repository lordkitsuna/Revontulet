//! The movement of the camera, and frames as another camera position shows them.
//!
//! The vectors of the blocks give a first movement, and the slopes of the picture then make it
//! exact. No code of Depan is used: it is an own way, after textbook methods.

mod exact;
mod fit;
mod found;
mod moved;
mod settings;
mod slopes;

pub use found::Camera;
pub(crate) use found::find_camera;
pub(crate) use moved::compensate_camera;
pub use settings::CameraCompensateSettings;
pub use settings::CameraEdges;
pub use settings::CameraMoves;
pub use settings::CameraSettings;
