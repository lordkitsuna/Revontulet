//! The frames that can be made of a field and its neighbours.

use revontulet_api::GpuFrame;
use revontulet_api::GpuPass;
use revontulet_api::Result;

use crate::number::Exact;

/// One field of the current frame, and the other field from the current frame or one
/// beside it. The names are those of the originals: `p`, `c`, `n`, `b` and `u`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Candidate {
    /// The matched field of the frame before.
    P,
    /// The current frame as it is.
    C,
    /// The matched field of the frame after.
    N,
    /// The other field of the frame before.
    B,
    /// The other field of the frame after.
    U,
}

impl Candidate {
    pub(crate) const ALL: [Self; 5] = [Self::P, Self::C, Self::N, Self::B, Self::U];

    /// Its number in shaders.
    pub(crate) fn index(self) -> usize {
        self as usize
    }

    /// The candidate that takes its place if the other field is matched.
    pub(crate) fn mirrored(self) -> Self {
        match self {
            Self::P => Self::N,
            Self::C => Self::C,
            Self::N => Self::P,
            Self::B => Self::U,
            Self::U => Self::B,
        }
    }
}

/// WGSL with `woven(candidate, field, at)`: a sample of a candidate, whose matched
/// field has the rows `field`, `field + 2` and so on.
pub(crate) const TEXT: &str = "
fn woven(candidate: i32, field: i32, at: vec2<i32>) -> f32 {
    // Past the end the last row repeats, whichever field that is.
    let is_matched = (min(at.y, current_size().y - 1) & 1) == field;
    if (candidate == 0 && is_matched) || (candidate == 3 && !is_matched) { return before(at); }
    if (candidate == 2 && is_matched) || (candidate == 4 && !is_matched) { return after(at); }
    return current(at);
}
";

/// The frame before, the current one and the one after.
pub(crate) struct Around<F> {
    pub before: F,
    pub current: F,
    pub after: F,
}

/// One plane of them as rows.
pub(crate) type Rows<'frames, T> = Around<Vec<&'frames [T]>>;

impl<F> Around<F> {
    pub(crate) fn map<G>(&self, mut change: impl FnMut(&F) -> Result<G>) -> Result<Around<G>> {
        Ok(Around {
            before: change(&self.before)?,
            current: change(&self.current)?,
            after: change(&self.after)?,
        })
    }
}

impl Around<GpuFrame> {
    /// Has a pass read a plane of all three.
    pub(crate) fn read(&self, pass: GpuPass, plane: usize) -> GpuPass {
        pass.read(&self.before.plane(plane))
            .read(&self.current.plane(plane))
            .read(&self.after.plane(plane))
    }
}

impl<'frames, T: Exact> Rows<'frames, T> {
    /// Row `y` of a candidate. Past the end the last row repeats.
    pub(crate) fn woven(&self, candidate: Candidate, field: usize, y: usize) -> &'frames [T] {
        let y = y.min(self.current.len() - 1);
        let is_matched = y % 2 == field;
        match (candidate, is_matched) {
            (Candidate::P, true) | (Candidate::B, false) => self.before[y],
            (Candidate::N, true) | (Candidate::U, false) => self.after[y],
            _ => self.current[y],
        }
    }
}
