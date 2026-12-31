//! Making halos thinner by moving samples towards edges.

use revontulet_api::Clip;
use revontulet_api::Result;
use revontulet_filters::Blur;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::Shape;
use revontulet_sharpen::SharpenExt;
use revontulet_sharpen::WarpBlur;
use revontulet_sharpen::WarpSharpSettings;
use revontulet_smooth::SmoothExt;

use super::parts;
use super::settings;

/// How [`edge_cleaner`](crate::ScriptsExt::edge_cleaner) works.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct EdgeCleanerSettings {
    /// How far to move samples, from 1 to 64. 5 by default.
    pub strength: u8,
    /// Whether to spare weak detail too, such as small dots, and to do 4 more elsewhere. Off by
    /// default.
    pub spares_detail: bool,
    /// Whether to hold each sample to those around it in the clip in the end. Off by default.
    pub holds: bool,
}

impl Default for EdgeCleanerSettings {
    fn default() -> Self {
        Self {
            strength: 5,
            spares_detail: false,
            holds: false,
        }
    }
}

/// How [`yahr`](crate::ScriptsExt::yahr) works.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct YahrSettings {
    /// How far to move samples, from 1 to 64. 32 by default.
    pub depth: u8,
    /// How often to blur edges before that, from 1 to 16. 3 by default.
    pub blur: u8,
    /// How far around edges to work, from 1 to 32. 5 by default, and `None` is everywhere.
    pub expand: Option<u8>,
    /// How weak edges count, in steps of 8-bit video from 0 to 255. Less counts more. 8 by
    /// default.
    pub weakest: f32,
}

impl Default for YahrSettings {
    fn default() -> Self {
        Self {
            depth: 32,
            blur: 3,
            expand: Some(5),
            weakest: 8.0,
        }
    }
}

const MOST_DEPTH: u8 = 64;

/// For a clip with one plane.
fn warped(clip: Clip, depth: u8, blur: u8) -> Result<Clip> {
    let mut warp = WarpSharpSettings::default();
    warp.blur = WarpBlur::Narrow;
    // Two of these are as wide as one of the original.
    warp.blur_passes = 2 * blur;
    warp.depth = depth.cast_signed();
    clip.warp_sharp(&warp)
}

/// White around everything that is stronger than `least` in a picture of edges.
fn around(least: f32) -> PlaneFormulas {
    let sample = Formula::clip(0);
    PlaneFormulas::all(sample.is_above(least).choose(255.0, &sample))
}

/// Edges, without what is so weak that it does not count at all.
fn edges(clip: Clip) -> Result<Clip> {
    let edges = Formula::clip(0);
    let counting = PlaneFormulas::all(edges.is_at_least(4.0).choose(&edges, 0.0));
    parts::edges(clip)?.calculate([], &counting)
}

pub(crate) fn edge_cleaner(clip: Clip, settings: &EdgeCleanerSettings) -> Result<Clip> {
    const NAME: &str = "edge_cleaner";
    settings::check_layout(NAME, &clip)?;
    let strength = f32::from(settings.strength);
    settings::check(NAME, "strength", strength, [1.0, f32::from(MOST_DEPTH)])?;

    let brightness = clip.clone().plane(0)?;
    let depth = settings.strength + if settings.spares_detail { 4 } else { 0 };
    let warped = warped(brightness.clone(), depth, 2)?;
    let warped = warped.repair(brightness.clone(), &[17])?;
    let mask = edges(brightness.clone())?.calculate([], &around(32.0))?;
    let mask = mask.blur(Blur::Mean(1), Blur::Mean(1))?;
    let mut made = parts::mixed(warped, brightness.clone(), mask)?;
    if settings.holds {
        made = made.repair(brightness.clone(), &[2])?;
    }
    if settings.spares_detail {
        let mask = detail(brightness.clone())?;
        made = parts::mixed(made, brightness, mask)?;
    }
    // Of the outermost samples nothing is held to those around them, so they stay as they were.
    let (column, row) = (Formula::column(), Formula::row());
    let from_side = column.min(Formula::width() - 1.0 - &column);
    let from_top = row.min(Formula::height() - 1.0 - &row);
    let is_inside = from_side.min(from_top).is_above(0.0);
    let formula = is_inside.choose(Formula::clip(1), Formula::clip(0));
    clip.calculate([made], &PlaneFormulas::first(formula))
}

/// White where there is weak detail.
fn detail(brightness: Clip) -> Result<Clip> {
    let clean = brightness.clone().remove_grain(&[17])?;
    let change = Formula::clip(0) - Formula::clip(1) + 128.0;
    let change = brightness.calculate([clean], &PlaneFormulas::all(change))?;
    let part = ((Formula::clip(0) - 40.0) / 128.0).clamp(0.0, 1.0);
    let strong = part.pow(1.0 / 0.35) * 255.0;
    let strong = change.calculate([], &PlaneFormulas::all(strong))?;
    let mask = edges(strong)?.remove_grain(&[7])?;
    mask.calculate([], &around(16.0))
}

pub(crate) fn yahr(clip: Clip, settings: &YahrSettings) -> Result<Clip> {
    const NAME: &str = "yahr";
    settings::check_layout(NAME, &clip)?;
    let numbers = [
        (
            "depth",
            f32::from(settings.depth),
            [1.0, f32::from(MOST_DEPTH)],
        ),
        ("blur", f32::from(settings.blur), [1.0, 16.0]),
        (
            "expand",
            f32::from(settings.expand.unwrap_or(1)),
            [1.0, 32.0],
        ),
        ("weakest", settings.weakest, [0.0, 255.0]),
    ];
    for (argument, found, range) in numbers {
        settings::check(NAME, argument, found, range)?;
    }

    let brightness = clip.clone().plane(0)?;
    let warped = warped(brightness.clone(), settings.depth, settings.blur)?;
    // What a strong blur takes away: halos, among others. In the warped picture they are thinner.
    let [lost, lost_warped] = [brightness.clone(), warped].map(|clip| -> Result<Clip> {
        let soft = parts::least_changed(clip.clone(), 2)?;
        let soft = soft.calculate([], &PlaneFormulas::all(parts::soft()))?;
        let lost = Formula::clip(0) - Formula::clip(1) + 128.0;
        clip.calculate([soft], &PlaneFormulas::all(lost))
    });
    let lost = lost?;
    let kept = lost.clone().repair(lost_warped?, &[13])?;
    let made = Formula::clip(0) - (Formula::clip(1) - Formula::clip(2));
    let made = brightness
        .clone()
        .calculate([lost, kept], &PlaneFormulas::all(made))?;
    let Some(expand) = settings.expand else {
        return clip.calculate([made], &PlaneFormulas::first(Formula::clip(1)));
    };

    let bright = brightness.clone().grow(2, Shape::Square)?;
    let edge = (Formula::clip(1) - Formula::clip(0) - settings.weakest) * 128.0;
    let edge = PlaneFormulas::all(edge.clamp(0.0, 255.0));
    let edge = brightness.calculate([bright], &edge)?;
    let blur = Blur::Binomial(2 * usize::from(expand));
    let near = edge.clone().blur(blur, blur)?;
    let mask = (Formula::clip(0) * 16.0).min(Formula::from(255.0) - Formula::clip(1));
    let soft_edge = edge.calculate([], &PlaneFormulas::all(parts::soft()))?;
    let mask = near.calculate([soft_edge], &PlaneFormulas::all(mask.clamp(0.0, 255.0)))?;
    parts::mixed(clip, made, mask)
}
