//! `FrameList`: frames that a file lists, and the steps that replace, remove or freeze them.

use std::ops::Range;

use revontulet::Clip;
use revontulet::FiltersExt;
use revontulet::FramePick;

use crate::given::Given;
use crate::setting::Clips;
use crate::setting::Setting;
use crate::setting_info::Input;
use crate::step_info::Apply;
use crate::step_info::StepInfo;
use crate::steps::phrases;

pub(super) const REPLACE: StepInfo = StepInfo {
    name: "replace_frames",
    group: "basics",
    about: "Shows some frames of another clip in place of those with the same numbers in this one. \
            The other clip makes only these, so its steps may take long.",
    describe: |list| {
        list.needs::<Clip>("other", "The clip to take the frames from.");
        list.needs::<Vec<FrameList>>("frames", "Which frames. The first frame of a clip is 0.");
    },
    apply: Apply::Filter(replace_frames),
};

pub(super) const REMOVE: StepInfo = StepInfo {
    name: "remove_frames",
    group: "basics",
    about: "Leaves some frames out. Those after them move up.",
    describe: |list| {
        list.needs::<Vec<FrameList>>("frames", "Which frames. The first frame of a clip is 0.");
    },
    apply: Apply::Filter(remove_frames),
};

pub(super) const FREEZE: StepInfo = StepInfo {
    name: "freeze_frames",
    group: "basics",
    about: "Shows one frame in place of others, such as of damaged ones.",
    describe: |list| {
        list.needs::<Vec<FrameList>>("frames", "Which frames. The first frame of a clip is 0.");
        list.needs::<usize>("show", "The number of the frame to show there.");
    },
    apply: Apply::Filter(freeze_frames),
};

/// One frame, or some in a row.
#[derive(Debug)]
struct FrameList(Range<usize>);

impl Setting for FrameList {
    fn input() -> Input {
        Input::Phrase(
            "the number of a frame, or two such as 20..40, which leaves the second one out",
        )
    }

    fn read(text: &str, _clips: &Clips) -> Result<Self, String> {
        let (start, end) = match text.split_once("..") {
            Some((start, end)) => (start.parse::<usize>().ok(), end.parse().ok()),
            None => {
                let only = text.parse::<usize>().ok();
                (only, only.and_then(|only| only.checked_add(1)))
            }
        };
        match (start, end) {
            (Some(start), Some(end)) if start < end => Ok(Self(start..end)),
            _ => Err(phrases::unfit::<Self>(text)),
        }
    }

    fn show(&self) -> String {
        let Range { start, end } = self.0;
        if end - start == 1 {
            return start.to_string();
        }
        format!("{start}..{end}")
    }
}

/// The frames in order, with none twice. Fails if there are not as many in a clip.
fn frames(given: &mut Given<'_>, frame_count: usize) -> Result<Vec<Range<usize>>, String> {
    let listed: Vec<FrameList> = given.need("frames")?;
    let mut listed: Vec<Range<usize>> = listed.into_iter().map(|one| one.0).collect();
    listed.sort_by_key(|range| range.start);
    let mut joined: Vec<Range<usize>> = Vec::with_capacity(listed.len());
    for range in listed {
        has_frame(range.end - 1, frame_count)?;
        match joined.last_mut() {
            Some(before) if range.start <= before.end => before.end = before.end.max(range.end),
            _ => joined.push(range),
        }
    }
    Ok(joined)
}

fn has_frame(number: usize, frame_count: usize) -> Result<(), String> {
    if number < frame_count {
        return Ok(());
    }
    Err(format!(
        "there is no frame {number}: the clip has {frame_count}, and the first is 0"
    ))
}

/// Whether a frame is one of those that [`frames`] gave.
fn contains(frames: &[Range<usize>], number: usize) -> bool {
    let after = frames.partition_point(|range| range.start <= number);
    after > 0 && number < frames[after - 1].end
}

fn replace_frames(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let other: Clip = given.need("other")?;
    let frame_count = clip.info().frame_count;
    let frames = frames(given, frame_count.min(other.info().frame_count))?;
    let replaced = clip.rearrange([other], frame_count, move |number| {
        FramePick::new(usize::from(contains(&frames, number)), number)
    });
    replaced.map_err(|error| error.to_string())
}

fn remove_frames(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let frame_count = clip.info().frame_count;
    let frames = frames(given, frame_count)?;
    // For each part that stays, its first number without those before it, and how many those are.
    let mut removed = 0;
    let parts: Vec<(usize, usize)> = frames
        .iter()
        .map(|range| {
            let start = range.start - removed;
            removed += range.len();
            (start, removed)
        })
        .collect();
    if removed == frame_count {
        return Err("no frame would be left".to_owned());
    }
    let rest = clip.rearrange([], frame_count - removed, move |number| {
        let after = parts.partition_point(|(start, _)| *start <= number);
        let removed = if after == 0 { 0 } else { parts[after - 1].1 };
        FramePick::new(0, number + removed)
    });
    rest.map_err(|error| error.to_string())
}

fn freeze_frames(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let frame_count = clip.info().frame_count;
    let frames = frames(given, frame_count)?;
    let shown = given.need("show")?;
    has_frame(shown, frame_count)?;
    let frozen = clip.rearrange([], frame_count, move |number| {
        let is_frozen = contains(&frames, number);
        FramePick::new(0, if is_frozen { shown } else { number })
    });
    frozen.map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_shown_can_be_read() {
        let text = "0,20..40,57";
        let read = Vec::<FrameList>::read(text, &Clips::new()).expect("it is right");
        assert_eq!(read.show(), text, "the same list");
    }

    #[test]
    fn what_is_no_frame_is_told() {
        let most = usize::MAX.to_string();
        for text in [
            "", "a", "-1", "5..5", "5..4", "1..", "..3", "1..2..3", &most,
        ] {
            let told = FrameList::read(text, &Clips::new()).expect_err("it is wrong");
            assert!(told.contains("20..40"), "{text}: {told}");
        }
    }
}
