//! Removing what compression of telecined video leaves of one field in the other. After
//! `mpeg2stinx` of vs-jetpack (MIT).

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::FieldOrder;
use revontulet_api::Result;
use revontulet_doubling::DoublingExt;
use revontulet_doubling::Rows;
use revontulet_fields::DeinterlaceSettings;
use revontulet_fields::FieldsExt;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::Read;
use revontulet_filters::Shape;

use crate::field_rows;
use crate::floats;
use crate::linear_light;

const NAME: &str = "remove_field_leftovers";

/// The farthest that samples are looked for around one.
const MAX_RADIUS: usize = 3;

/// How [`remove_field_leftovers`](crate::ScriptsExt::remove_field_leftovers) works.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct FieldLeftoversSettings {
    /// Which field came first before the frames were put together again. It matters little, and
    /// not at all without `compares_frames`. `TopFirst` by default.
    pub order: FieldOrder,
    /// Whether to compare with the frames before and after, so that rows that do not move are taken
    /// from there. On by default.
    pub compares_frames: bool,
    /// Every sample has to lie between the least and the most that the other field shows in this
    /// many columns and rows around it, from 1 to 3. More keep more detail, and more leftovers at
    /// edges. 2 by default.
    pub radius: usize,
    /// How much each of the two passes may change a sample, as a multiple of how much it, or one close
    /// to it in the same field, differs from the more similar one of the frames before and after.
    /// From 0 to 255, or `None` for any change. 2 by default, so what stands still stays, and so do
    /// the first frame and the last.
    pub limit: Option<f32>,
}

impl Default for FieldLeftoversSettings {
    fn default() -> Self {
        Self {
            order: FieldOrder::TopFirst,
            compares_frames: true,
            radius: 2,
            limit: Some(2.0),
        }
    }
}

impl FieldLeftoversSettings {
    fn check(&self) -> Result<()> {
        let invalid = |argument, reason| Error::InvalidArgument {
            filter: NAME,
            argument,
            reason,
        };
        if !matches!(self.order, FieldOrder::TopFirst | FieldOrder::BottomFirst) {
            let reason = "it has to be the top or the bottom field".to_owned();
            return Err(invalid("order", reason));
        }
        if !(1..=MAX_RADIUS).contains(&self.radius) {
            let reason = format!("it is {}, but must be from 1 to {MAX_RADIUS}", self.radius);
            return Err(invalid("radius", reason));
        }
        if let Some(limit) = self.limit.filter(|limit| !(0.0..=255.0).contains(limit)) {
            let reason = format!("it is {limit}, but must be from 0 to 255");
            return Err(invalid("limit", reason));
        }
        Ok(())
    }
}

pub(crate) fn remove_field_leftovers(
    clip: Clip,
    settings: &FieldLeftoversSettings,
) -> Result<Clip> {
    settings.check()?;
    check_heights(&clip)?;
    let floats = floats::of(clip.clone())?;
    let once = repaired(floats.clone(), &floats, settings)?;
    let twice = repaired(once.clone(), &floats, settings)?;
    let result = (Formula::clip(1) + Formula::clip(2)) / 2.0;
    // There is no such row, but a formula that reads another one refuses interlaced frames, whatever
    // the settings are.
    let is_never = Formula::row().is_below(0.0);
    let result = is_never.choose(Read::clip(0).shifted(0, 1), result);
    clip.calculate([once, twice], &PlaneFormulas::all(result))
}

/// Both fields need as many rows, in every plane.
fn check_heights(clip: &Clip) -> Result<()> {
    let info = clip.info();
    let sizes = (0..info.plane_count()).filter_map(|plane| info.plane_size(plane));
    for size in sizes {
        if !size.height.is_multiple_of(2) {
            return Err(Error::InvalidArgument {
                filter: NAME,
                argument: "clip",
                reason: format!("a plane has {} rows, which is odd", size.height),
            });
        }
    }
    Ok(())
}

/// Holds each field to what the other one shows. `original` has the neighbours to compare with.
fn repaired(clip: Clip, original: &Clip, settings: &FieldLeftoversSettings) -> Result<Clip> {
    let [of_upper, of_lower] = bobbed(&clip, settings)?;
    let mut others = Vec::new();
    for made in [of_lower, of_upper] {
        others.push(made.clone().shrink(settings.radius, Shape::Square)?);
        others.push(made.grow(settings.radius, Shape::Square)?);
    }
    let sample = Formula::clip(0);
    let held = |least| sample.clamp(Formula::clip(least), Formula::clip(least + 1));
    let held = field_rows::is_lower().choose(held(3), held(1));
    let result = if let Some(limit) = settings.limit {
        others.push(movement(&clip, original)?);
        let allowed = Formula::clip(5) * limit;
        held.clamp(&sample - &allowed, &sample + allowed)
    } else {
        held
    };
    clip.calculate(others, &PlaneFormulas::all(result))
}

/// The pictures that the upper and the lower rows alone make.
fn bobbed(clip: &Clip, settings: &FieldLeftoversSettings) -> Result<[Clip; 2]> {
    let mut network = linear_light::strong_network();
    network.rows = Rows::Deinterlaced {
        order: settings.order,
        both_fields: true,
    };
    let mut bobbed = clip.clone().nnedi3(&network)?;
    if settings.compares_frames {
        let mut deinterlace = DeinterlaceSettings::default();
        deinterlace.order = settings.order;
        deinterlace.guide = Some(bobbed);
        bobbed = clip.clone().bwdif(&deinterlace)?;
    }
    let first = bobbed.clone().select_every(2, &[0])?;
    let second = bobbed.select_every(2, &[1])?;
    Ok(match settings.order {
        FieldOrder::BottomFirst => [second, first],
        _ => [first, second],
    })
}

/// How far samples are from the nearer one of the frames before and after, and the most of that among
/// the same rows of a field nearby.
fn movement(clip: &Clip, original: &Clip) -> Result<Clip> {
    let far = |later| (Formula::clip(0) - Read::clip(1).later(later)).abs();
    let nearer = far(-1).min(far(1));
    // Beyond the clip `later` gives the frame itself, so the first and last one stay as they are.
    let nearer = clip
        .clone()
        .calculate([original.clone()], &PlaneFormulas::all(nearer))?;
    let mut most = Formula::clip(0);
    let row = Formula::row();
    // Beyond the edge, rows of the other field would be read.
    let rows = [
        (-2, row.is_above(1.0)),
        (0, row.is_at_least(0.0)),
        (2, row.is_below(Formula::height() - 2.0)),
    ];
    for (down, is_there) in rows {
        let mut most_of_row = Formula::from(0.0);
        for right in -2..=2 {
            most_of_row = most_of_row.max(Read::clip(0).shifted(right, down));
        }
        most = most.max(is_there.choose(most_of_row, 0.0));
    }
    nearer.calculate([], &PlaneFormulas::all(most))
}
