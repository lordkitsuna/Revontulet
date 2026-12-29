//! The input frames a filter asked for.

use std::collections::HashMap;

use crate::Clip;
use crate::Error;
use crate::Frame;
use crate::Result;
use crate::internals::FrameRequest;
use crate::requests;

/// The input frames a filter asked for, ready to read.
#[derive(Debug)]
pub struct Inputs {
    /// Length of each input.
    frame_counts: Vec<usize>,
    frames: HashMap<FrameRequest, Frame>,
}

impl Inputs {
    /// Frame `frame` of an input.
    ///
    /// # Errors
    /// If there is no such input or frame, or the filter did not request it.
    pub fn get(&self, input: usize, frame: usize) -> Result<&Frame> {
        let request = requests::check(&self.frame_counts, input, frame)?;
        self.frames
            .get(&request)
            .ok_or(Error::NotRequested { input, frame })
    }

    /// Frame `n + offset`, held to the input's first and last frames.
    ///
    /// # Errors
    /// If there is no such input, or the filter did not request the frame.
    pub fn get_clamped(&self, input: usize, n: usize, offset: isize) -> Result<&Frame> {
        let frame = requests::clamp(&self.frame_counts, input, n, offset)?;
        self.get(input, frame)
    }

    pub(crate) fn new(inputs: &[Clip]) -> Self {
        Self {
            frame_counts: requests::frame_counts(inputs),
            frames: HashMap::new(),
        }
    }

    pub(crate) fn insert(&mut self, request: FrameRequest, frame: Frame) {
        self.frames.insert(request, frame);
    }

    pub(crate) fn without_samples(&self) -> Self {
        let frames = self.frames.iter();
        Self {
            frame_counts: self.frame_counts.clone(),
            frames: frames
                .map(|(request, frame)| (*request, frame.without_samples()))
                .collect(),
        }
    }

    pub(crate) fn frames(&self) -> impl Iterator<Item = &Frame> {
        self.frames.values()
    }

    pub(crate) fn contains(&self, request: FrameRequest) -> bool {
        self.frames.contains_key(&request)
    }
}
