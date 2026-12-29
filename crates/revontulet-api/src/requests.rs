//! The list of input frames a filter needs.

use crate::Clip;
use crate::Error;
use crate::Result;
use crate::internals::FrameRequest;

/// Collects the input frames a filter needs. A wrong request fails the render
/// once the filter returns.
#[derive(Debug)]
pub struct Requests {
    /// Length of each input.
    frame_counts: Vec<usize>,
    wanted: Vec<FrameRequest>,
    first_error: Option<Error>,
}

impl Requests {
    /// Asks for frame `frame` of an input. Past the end is an error.
    pub fn frame(&mut self, input: usize, frame: usize) {
        match check(&self.frame_counts, input, frame) {
            Ok(request) if !self.wanted.contains(&request) => self.wanted.push(request),
            Ok(_) => {}
            Err(error) => self.fail(error),
        }
    }

    /// Asks for frame `n + offset`, held to the input's first and last frames.
    pub fn frame_clamped(&mut self, input: usize, n: usize, offset: isize) {
        match clamp(&self.frame_counts, input, n, offset) {
            Ok(frame) => self.frame(input, frame),
            Err(error) => self.fail(error),
        }
    }

    fn fail(&mut self, error: Error) {
        self.first_error.get_or_insert(error);
    }

    pub(crate) fn new(inputs: &[Clip]) -> Self {
        Self {
            frame_counts: frame_counts(inputs),
            wanted: Vec::new(),
            first_error: None,
        }
    }

    pub(crate) fn into_result(self) -> Result<Vec<FrameRequest>> {
        match self.first_error {
            Some(error) => Err(error),
            None => Ok(self.wanted),
        }
    }
}

/// The length of each input.
pub(crate) fn frame_counts(inputs: &[Clip]) -> Vec<usize> {
    inputs.iter().map(|clip| clip.info().frame_count).collect()
}

/// Fails unless the input exists and has this frame.
pub(crate) fn check(frame_counts: &[usize], input: usize, frame: usize) -> Result<FrameRequest> {
    let frame_count = frame_count(frame_counts, input)?;
    if frame >= frame_count {
        return Err(Error::OutOfRange {
            input,
            frame,
            frame_count,
        });
    }
    Ok(FrameRequest { input, frame })
}

/// Frame `n + offset`, held to the input's first and last frames.
pub(crate) fn clamp(
    frame_counts: &[usize],
    input: usize,
    n: usize,
    offset: isize,
) -> Result<usize> {
    let last = frame_count(frame_counts, input)?.saturating_sub(1);
    Ok(n.saturating_add_signed(offset).min(last))
}

fn frame_count(frame_counts: &[usize], input: usize) -> Result<usize> {
    frame_counts.get(input).copied().ok_or(Error::NoSuchInput {
        input,
        input_count: frame_counts.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamping_stays_inside_the_input() {
        for (n, offset, expected) in [
            (0, -1, 0),
            (0, 1, 1),
            (9, 1, 9),
            (5, -2, 3),
            (0, isize::MIN, 0),
            (usize::MAX, isize::MAX, 9),
        ] {
            let frame = clamp(&[10], 0, n, offset).expect("input 0 exists");
            assert_eq!(frame, expected, "{n} + {offset}");
        }
    }
}
