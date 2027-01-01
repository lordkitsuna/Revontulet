//! Smoothing next to edges, where ringing is.

use revontulet_api::Clip;
use revontulet_api::Result;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::MaskShape;
use revontulet_filters::PlaneFormulas;
use revontulet_smooth::SmoothExt;

use super::parts;
use super::settings;
use crate::masks;

/// How often edges are followed by one sample from their strong parts to weaker ones.
const FOLLOWED: usize = 4;

/// Between once and so many times the limit, a change comes back bit by bit.
const ELASTICITY: f32 = 2.0;

/// How [`dering`](crate::ScriptsExt::dering) works.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct DeringSettings {
    /// What to smooth with, of the size and format of the clip. By default a light smoothing of
    /// its own. Only the brightness counts.
    pub smoothed: Option<Clip>,
    /// How far from an edge its ringing reaches, from 1 to 16 samples. 1 by default.
    pub radius: usize,
    /// From here on something is an edge, from 0 to 255 in steps of 8-bit video. Less smooths
    /// more places. 60 by default.
    pub edge_strength: f32,
    /// Whether to smooth the edges themselves too. Off by default.
    pub includes_edges: bool,
    /// How much to sharpen what was smoothed, from 0 to 10. 1.4 by default.
    pub sharpness: f32,
    /// How much darker a sample may get, in steps of 8-bit video, from 0 to 255. Up to twice as
    /// much counts in part, and more is taken back. 12 by default.
    pub darker: f32,
    /// The same for brighter. `None`, the default, is a quarter of `darker`.
    pub brighter: Option<f32>,
}

impl Default for DeringSettings {
    fn default() -> Self {
        Self {
            smoothed: None,
            radius: 1,
            edge_strength: 60.0,
            includes_edges: false,
            sharpness: 1.4,
            darker: 12.0,
            brighter: None,
        }
    }
}

const NAME: &str = "dering";

pub(crate) fn dering(clip: Clip, settings: &DeringSettings) -> Result<Clip> {
    settings::check_layout(NAME, &clip)?;
    settings::check_radius(NAME, settings.radius)?;
    settings::check(NAME, "edge_strength", settings.edge_strength, [0.0, 255.0])?;
    settings::check(NAME, "sharpness", settings.sharpness, [0.0, 10.0])?;
    settings::check(NAME, "darker", settings.darker, [0.0, 255.0])?;
    let brighter = settings.brighter.unwrap_or(settings.darker / 4.0);
    settings::check(NAME, "brighter", brighter, [0.0, 255.0])?;

    let brightness = clip.clone().plane(0)?;
    let smooth = match &settings.smoothed {
        Some(smooth) => {
            let smooth = smooth.clone().plane(0)?;
            settings::check_same(NAME, "smoothed", smooth.info(), brightness.info())?;
            smooth
        }
        None => parts::least_changed(brightness.clone(), 1)?,
    };
    let sharp = sharpened(smooth, &brightness, settings.sharpness)?;
    let repaired = brightness.clone().repair(sharp, &[24])?;
    let limited = limited(repaired, &brightness, settings.darker, brighter)?;
    let mask = mask(brightness, settings)?;
    parts::mixed(clip, limited, mask)
}

/// Sharpens, but no further than back to `source`.
fn sharpened(smooth: Clip, source: &Clip, sharpness: f32) -> Result<Clip> {
    if sharpness == 0.0 {
        return Ok(smooth);
    }
    let soft = PlaneFormulas::all(parts::soft());
    let soft = smooth.clone().calculate([], &soft)?;
    let held = soft.clone().median(2)?;
    let held = soft.clone().repair(held, &[1])?;
    let held = soft.clone().repair(held, &[1])?;
    let [own, source_sample, soft_sample, held_sample] = [0, 1, 2, 3].map(Formula::clip);
    let sharp = &own + (soft_sample - held_sample) * (sharpness * 2.5);
    let sharp = sharp.clamp(own.min(&source_sample), own.max(&source_sample));
    smooth.calculate([source.clone(), soft, held], &PlaneFormulas::all(sharp))
}

/// Takes back changes that go too far.
fn limited(changed: Clip, source: &Clip, darker: f32, brighter: f32) -> Result<Clip> {
    let change = Formula::clip(0) - Formula::clip(1);
    let is_brighter = change.is_above(0.0);
    let most = is_brighter.choose(brighter, darker);
    let distance = change.abs();
    // With a limit of 0 all of it is either kept or not, so what this divides by does not matter.
    let part = (&most * ELASTICITY - &distance) / (&most * (ELASTICITY - 1.0)).max(1e-6);
    let part = distance.is_above(&most).choose(part.clamp(0.0, 1.0), 1.0);
    let formula = PlaneFormulas::all(Formula::clip(1) + change * part);
    changed.calculate([source.clone()], &formula)
}

/// White next to edges, but not on them.
fn mask(brightness: Clip, settings: &DeringSettings) -> Result<Clip> {
    let edges = parts::edges(brightness)?;
    let is_edge = Formula::clip(0).is_at_least(settings.edge_strength.max(1.0));
    let edges = edges.calculate([], &PlaneFormulas::all(is_edge.choose(255.0, 0.0)))?;
    // Of the median, only what is an edge itself. It fills gaps too.
    let found = masks::followed(edges.clone().median(1)?, &edges, FOLLOWED)?;
    let wide = found.clone().grow(settings.radius, MaskShape::Square)?;
    let wide = masks::inflated(wide)?;
    if settings.includes_edges {
        return Ok(wide);
    }
    let inner = masks::inflated(found)?;
    let inner = inner.shrink(1, MaskShape::Square)?;
    let ring = Formula::clip(0) * (Formula::from(255.0) - Formula::clip(1)) / 255.0;
    wide.calculate([inner], &PlaneFormulas::all(ring))
}

#[cfg(test)]
mod tests {
    use super::*;
    use revontulet_api::ClipInfo;
    use revontulet_api::FrameProperties;
    use revontulet_api::FrameShape;
    use revontulet_api::PlaneLayout;
    use revontulet_api::SampleFormat;

    fn count_followed(edges: &'static [(usize, usize)]) -> Result<usize> {
        let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 20, 20);
        let info = ClipInfo::try_new(shape, 1)?;
        let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), |at| {
            let is_edge = edges.contains(&(at.x, at.y));
            if is_edge { 255.0 } else { 0.0 }
        });
        let frame = revontulet_testkit::render_frame(
            &masks::followed(clip.clone().median(1)?, &clip, FOLLOWED)?,
            0,
        )?;
        Ok(frame
            .rows::<u8>(0)?
            .flatten()
            .filter(|&&sample| sample > 0)
            .count())
    }

    #[test]
    fn edges_are_not_followed_from_gaps() -> Result<()> {
        // The gap at 10, 10 has five edges around it, and none of them has that many.
        let around_gap = &[(9, 9), (10, 9), (11, 9), (9, 10), (9, 11)];
        assert_eq!(count_followed(around_gap)?, 0);
        // With the gap closed, it is an edge with enough around it.
        let closed = &[(9, 9), (10, 9), (11, 9), (9, 10), (9, 11), (10, 10)];
        assert_eq!(count_followed(closed)?, 6);
        Ok(())
    }
}
