//! `rife`: frames between others, made by a network.

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::FrameProperties;
use revontulet_api::PlaneLayout;
use revontulet_api::Rational;
use revontulet_api::Result;

use crate::NetworkModel;
use crate::NetworkPlane;
use crate::RifeRate;
use crate::RifeSettings;
use crate::feed::Fed;
use crate::feed::Feed;
use crate::filter;
use crate::filter::Shown;
use crate::filter::Task;
use crate::timing;
use crate::timing::Place;
use crate::timing::Timing;

const NAME: &str = "rife";

fn invalid(argument: &'static str, reason: impl Into<String>) -> Error {
    Error::invalid_argument(NAME, argument, reason)
}

impl RifeRate {
    /// How many times as many frames there are, in lowest terms.
    fn times(self, rate: Option<Rational>) -> Result<Rational> {
        let found = match self {
            Self::Times(times) => times.reduced(),
            Self::Exactly(wanted) => {
                let reason = "it has no constant frame rate, so say how many times as many frames \
                              to make";
                timing::divided(wanted, rate.ok_or_else(|| invalid("clip", reason))?)
            }
        };
        let is_possible = |times: &Rational| {
            let most = times.denominator.saturating_mul(100);
            times.numerator > 0 && times.numerator <= most
        };
        found.filter(is_possible).ok_or_else(|| {
            let reason = "it must give more than 0 and at most 100 times as many frames";
            invalid("rate", reason)
        })
    }
}

/// What a frame shows that is made between two others. Those around it with other colours cannot
/// be mixed, so the nearer one is shown.
fn shown(
    timing: Timing,
    place: Place,
    rate: Option<Rational>,
    [before, after]: [&FrameProperties; 2],
    is_last: bool,
) -> Shown {
    let mut made = before.clone();
    timing.set_time(&mut made, (!is_last).then_some(after), place, rate);
    if place.is_at_frame() || is_last {
        return Shown::Frame(0, made);
    }
    if before.colour == after.colour {
        return Shown::Made(made);
    }
    if !place.is_nearer_to_next() {
        return Shown::Frame(0, made);
    }
    let mut shown = after.clone();
    shown.timestamp = made.timestamp;
    shown.duration = made.duration;
    shown.picture_type = None;
    Shown::Frame(1, shown)
}

pub(crate) fn rife(clip: Clip, model: &NetworkModel, settings: &RifeSettings) -> Result<Clip> {
    if clip.info().layout != PlaneLayout::Rgb {
        return Err(Error::unsupported_layout(NAME, clip.info().layout));
    }
    let limit = settings.scene_change;
    if !(0.0..=1.0).contains(&limit) {
        let reason = format!("it is {limit}, but must be from 0 to 1");
        return Err(invalid("scene_change", reason));
    }
    let mut info = clip.info().clone();
    let (old_count, rate) = (info.frame_count, info.frame_rate);
    let timing = Timing::new(settings.rate.times(rate)?);
    let count = timing.count(old_count);
    let too_many = || invalid("rate", "it gives more frames than can be counted");
    info.set_frame_count(count.ok_or_else(too_many)?);
    info.frame_rate = rate.and_then(|rate| timing.rate(rate));
    let mut feed = Feed::new(info);
    let last = old_count.saturating_sub(1);
    feed.add_frames(clip.clone(), move |n| timing.place(n).before);
    feed.add_frames(clip, move |n| (timing.place(n).before + 1).min(last));
    let share = move |n| timing.place(n).share();
    feed.planes.push(Fed::Number(Box::new(share)));
    feed.planes.extend(
        [
            NetworkPlane::Across,
            NetworkPlane::Down,
            NetworkPlane::StepAcross,
            NetworkPlane::StepDown,
        ]
        .map(Fed::Place),
    );
    let task = Task {
        name: NAME,
        argument: "model",
        file: model.path(),
        network: Box::new(|_| model.rife(limit)),
        shown: Box::new(move |n, frames| {
            let place = timing.place(n);
            shown(
                timing,
                place,
                rate,
                [frames[0], frames[1]],
                place.before == last,
            )
        }),
    };
    filter::filtered(feed, task)
}
