//! `Feed`: what fills the planes that a network gets.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;

use crate::network::Packing;
use crate::network::Taken;
use crate::network_inputs::NetworkPlane;

/// Gives the number of a frame, for that of the frame to make.
type FrameOf = Box<dyn Fn(usize) -> usize + Send + Sync>;

type NumberOf = Box<dyn Fn(usize) -> f32 + Send + Sync>;

pub(crate) struct Feed {
    /// Of the frames to make, before the network enlarges them.
    pub info: ClipInfo,
    pub frames: Vec<FedFrame>,
    /// In the order in which the network gets them.
    pub planes: Vec<Fed>,
    /// Whether the network makes U and V from all planes of YUV. Y stays.
    pub makes_colours: bool,
}

/// A frame for each that is made.
pub(crate) struct FedFrame {
    pub clip: Clip,
    pub number: FrameOf,
}

pub(crate) enum Fed {
    /// A plane of one of the frames.
    Plane {
        frame: usize,
        plane: usize,
    },
    Number(NumberOf),
    Place(NetworkPlane),
}

impl Feed {
    pub(crate) fn new(info: ClipInfo) -> Self {
        Self {
            info,
            frames: Vec::new(),
            planes: Vec::new(),
            makes_colours: false,
        }
    }

    /// Each frame of a clip by itself, and a plane with one number after it.
    pub(crate) fn of_clip(clip: Clip, number: Option<f32>) -> Self {
        let mut feed = Self::new(clip.info().clone());
        feed.add_frames(clip, |n| n);
        let filled = number.map(|number| Fed::Number(Box::new(move |_| number)));
        feed.planes.extend(filled);
        feed
    }

    /// Adds all planes of a clip's frames.
    pub(crate) fn add_frames(
        &mut self,
        clip: Clip,
        number: impl Fn(usize) -> usize + Send + Sync + 'static,
    ) {
        let frame = self.frames.len();
        let planes = 0..clip.info().plane_count();
        self.planes
            .extend(planes.map(|plane| Fed::Plane { frame, plane }));
        self.frames.push(FedFrame {
            clip,
            number: Box::new(number),
        });
    }

    /// What to add to a plane of a frame, as networks get numbers from 0 to 1. U and V in floats go
    /// from -0.5 to 0.5.
    pub(crate) fn offset(&self, plane: usize) -> f32 {
        if self.makes_colours && plane > 0 {
            0.5
        } else {
            0.0
        }
    }

    /// The first plane of the output that the network makes.
    pub(crate) fn first_made(&self) -> usize {
        usize::from(self.makes_colours)
    }

    /// Where the samples of each plane come from that the network gets.
    pub(crate) fn taken(&self, packing: Packing) -> Vec<Taken> {
        let mut taken = Vec::new();
        for (fed, plane) in self.planes.iter().enumerate() {
            let parts = match (packing, plane) {
                (Packing::Quarters, Fed::Plane { .. }) => 4,
                _ => 1,
            };
            taken.extend((0..parts).map(|part| Taken {
                plane: fed,
                x: part % 2,
                y: part / 2,
            }));
        }
        taken
    }
}
