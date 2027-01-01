//! Finds motion for the steps that follow it, as files have no names for what is no clip.

use revontulet::Clip;
use revontulet_motion::Camera;
use revontulet_motion::CameraSettings;
use revontulet_motion::Motion;
use revontulet_motion::MotionExt;
use revontulet_motion::MotionSearchSettings;

/// How to search if the file does not say.
pub(super) fn search() -> MotionSearchSettings {
    MotionSearchSettings::default()
}

/// The same for the movement of the camera, for which large blocks are enough.
pub(super) fn search_for_camera() -> MotionSearchSettings {
    let mut search = search();
    search.block_size = 16;
    search.overlap = 0;
    search
}

pub(super) fn find(clip: &Clip, settings: &MotionSearchSettings) -> Result<Motion, String> {
    let found = clip.clone().find_motion(settings);
    found.map_err(|error| error.to_string())
}

pub(super) fn find_camera(
    clip: &Clip,
    motion: &Motion,
    settings: &CameraSettings,
) -> Result<Camera, String> {
    let found = clip.clone().find_camera(motion, settings);
    found.map_err(|error| error.to_string())
}

/// The most frames around that a search looks at. Steps that need more say so themselves.
const MOST_AROUND: usize = 6;

/// How many frames around have to be searched for the one that is so far away.
pub(super) fn as_far_as(offset: isize) -> usize {
    offset.unsigned_abs().clamp(1, MOST_AROUND)
}

/// The same to make these frames anew: one more than there are in a row. Those at the ends of the
/// clip repeat the nearest one, which takes no motion.
pub(super) fn in_a_row(numbers: &[usize], frame_count: usize) -> usize {
    let mut numbers = numbers.to_vec();
    numbers.sort_unstable();
    numbers.dedup();
    let rows = numbers.chunk_by(|one, next| next - one == 1);
    let inside = rows.filter(|row| {
        let is_first = row.first() == Some(&0);
        let is_last = row
            .last()
            .is_some_and(|last| *last >= frame_count.saturating_sub(1));
        !is_first && !is_last
    });
    let longest = inside.map(<[usize]>::len).max().unwrap_or(0);
    longest.saturating_add(1).min(MOST_AROUND)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_in_a_row_are_counted() {
        assert_eq!(in_a_row(&[], 100), 1, "none");
        assert_eq!(in_a_row(&[7], 100), 2, "one alone");
        assert_eq!(in_a_row(&[9, 3, 4, 20, 5, 4], 100), 4, "3 to 5");
        assert_eq!(in_a_row(&[0, 1, 2, 3, 97, 98, 99], 100), 1, "the ends");
        assert_eq!(in_a_row(&[usize::MAX, 0], 0), 1, "outside of the clip");
        let many: Vec<usize> = (10..30).collect();
        assert_eq!(in_a_row(&many, 100), 6, "the filter refuses those");
        assert_eq!(as_far_as(isize::MIN), 6, "and so far away");
        assert_eq!(as_far_as(0), 1, "at least one");
    }
}
