//! Smoothing jagged edges, after `based_aa` of vs-jetpack (MIT, Jaded-Encoding-Thaumaturgy).

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;
use revontulet_doubling::DoublingExt;
use revontulet_doubling::Eedi3DirectionCheck;
use revontulet_doubling::Eedi3Settings;
use revontulet_doubling::EnlargeSettings;
use revontulet_doubling::FilledRows;
use revontulet_doubling::KeptField;
use revontulet_filters::Blur;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::MaskShape;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::ResizeKernel;
use revontulet_filters::Turn;
use revontulet_smooth::BilateralSettings;
use revontulet_smooth::SmoothExt;

use crate::dehalo;
use crate::doubler::Doubler;

const NAME: &str = "based_aa";

/// How [`based_aa`](crate::ScriptsExt::based_aa) works.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct BasedAaSettings {
    /// How much larger to work, from 1 to 4: `rfactor` of the original. More keeps more detail
    /// and takes longer. 2 by default. Above 2 the picture is first made 4 times as wide and high.
    pub enlargement: f32,
    /// What enlarges the picture. By default `nnedi3` with its default settings. The original takes
    /// [`Doubler::ArtCnn`] with the weights `R8F64`, for which the clip has to be in floats.
    /// With an `enlargement` of 1 it has nothing to do.
    pub doubler: Doubler,
    /// How `eedi3` finds edges. The defaults are those of the original.
    /// `fallback` has to stay `None`, as the picture itself is taken.
    pub directions: Eedi3Settings,
    /// From which strength on edges are smoothed, from 0 to 255: `mask_thr`. 60 by default.
    /// `None` smooths everywhere.
    pub edge_strength: Option<f32>,
    /// How much of what enlarging and shrinking alone change to keep, from 0 to 1: `pscale`. 0 by
    /// default.
    pub scaling: f32,
    /// Whether to remove halos that the smoothing leaves. On by default.
    pub cleans_halos: bool,
}

impl Default for BasedAaSettings {
    fn default() -> Self {
        let mut directions = Eedi3Settings::default();
        directions.connects = 0.125;
        directions.straightens = 40.0;
        let mut check = Eedi3DirectionCheck::default();
        check.difference = 12.0;
        check.change = 24.0;
        directions.check = Some(check);
        Self {
            enlargement: 2.0,
            doubler: Doubler::AlongEdges(EnlargeSettings::default().doubler),
            directions,
            edge_strength: Some(60.0),
            scaling: 0.0,
            cleans_halos: true,
        }
    }
}

impl BasedAaSettings {
    fn check(&self) -> Result<()> {
        dehalo::check(NAME, "enlargement", self.enlargement, [1.0, 4.0])?;
        dehalo::check(NAME, "scaling", self.scaling, [0.0, 1.0])?;
        if let Some(strength) = self.edge_strength {
            dehalo::check(NAME, "edge_strength", strength, [0.0, 255.0])?;
        }
        if self.directions.fallback.is_some() {
            let reason = "the picture itself is taken: leave it `None`";
            return Err(Error::invalid_argument(NAME, "directions.fallback", reason));
        }
        Ok(())
    }

    /// How much larger the doubler makes the picture first.
    fn times(&self) -> usize {
        if self.enlargement > 2.0 { 4 } else { 2 }
    }

    /// The even number that is nearest to the size to work at, as `eedi3` needs it.
    fn enlarged(&self, size: usize) -> usize {
        (size as f32 * self.enlargement / 2.0).round() as usize * 2
    }
}

pub(crate) fn based_aa(clip: Clip, settings: &BasedAaSettings) -> Result<Clip> {
    settings.check()?;
    dehalo::check_layout(NAME, &clip)?;
    let brightness = match clip.info().layout {
        PlaneLayout::Grey => clip.clone(),
        _ => clip.clone().plane(0)?,
    };
    let mut made = smoothed(brightness.clone(), settings)?;
    if settings.cleans_halos {
        // Smooths where the clip itself is flat, and takes that if it is between the other two.
        let mut softening = BilateralSettings::default();
        softening.spatial = 2.0;
        softening.contrast = 1.0;
        softening.guide = Some(brightness.clone());
        let soft = made.clone().bilateral(&softening)?;
        let [made_sample, own, soft_sample] = [0, 1, 2].map(Formula::clip);
        let (least, most) = (made_sample.clone().min(&own), made_sample.max(&own));
        let median = soft_sample.clamp(least, most);
        made = made.calculate([brightness.clone(), soft], &PlaneFormulas::all(median))?;
    }
    let Some(strength) = settings.edge_strength else {
        return clip.calculate([made], &PlaneFormulas::first(Formula::clip(1)));
    };
    let is_edge = Formula::clip(0).is_at_least(strength);
    let edges = dehalo::edges(brightness)?;
    let edges = edges.calculate([], &PlaneFormulas::all(is_edge.choose(255.0, 0.0)))?;
    let mask = edges.grow(1, MaskShape::Square)?;
    let mask = mask.blur(Blur::Mean(1), Blur::Mean(1))?;
    dehalo::mixed(clip, made, mask)
}

/// The brightness with smooth edges everywhere.
fn smoothed(brightness: Clip, settings: &BasedAaSettings) -> Result<Clip> {
    let info = brightness.info();
    let (width, height) = (info.width, info.height);
    let size = [settings.enlarged(width), settings.enlarged(height)];
    if size == [width, height] {
        return both_ways(brightness, &settings.directions);
    }
    if settings.enlargement == 1.0 {
        return Err(Error::invalid_argument(
            NAME,
            "clip",
            format!("it is {width}x{height}, but with an enlargement of 1 must be even"),
        ));
    }
    let mut large = settings
        .doubler
        .enlarged(brightness.clone(), settings.times())?;
    if size != [large.info().width, large.info().height] {
        large = large.resize(size[0], size[1], SHARP)?;
    }
    let is_whole = size[0].is_multiple_of(width) && size[1].is_multiple_of(height);
    let kernel = if is_whole { ResizeKernel::Mean } else { SHARP };
    let made = both_ways(large.clone(), &settings.directions)?;
    let made = made.resize(width, height, kernel)?;
    if settings.scaling == 1.0 {
        return Ok(made);
    }
    let scaled = large.resize(width, height, kernel)?;
    let lost = Formula::clip(1) - Formula::clip(2);
    let whole = Formula::clip(0) + lost * (1.0 - settings.scaling);
    made.calculate([brightness, scaled], &PlaneFormulas::all(whole))
}

const SHARP: ResizeKernel = ResizeKernel::bicubic(0.0, 0.5);

/// Smooths flat edges, and then steep ones in the turned picture.
fn both_ways(clip: Clip, settings: &Eedi3Settings) -> Result<Clip> {
    let turned = clip.clone().turn(Turn::Transpose)?;
    let made = of_both_fields(clip.clone(), clip, settings)?;
    let made = of_both_fields(made.turn(Turn::Transpose)?, turned, settings)?;
    made.turn(Turn::Transpose)
}

/// Makes each field from the other one, and takes the mean of both pictures.
fn of_both_fields(clip: Clip, guide: Clip, settings: &Eedi3Settings) -> Result<Clip> {
    let mut settings = settings.clone();
    settings.fallback = Some(guide);
    let from = |kept| {
        let rows = FilledRows::replaced(kept, [true; 3]);
        clip.clone().eedi3(rows, &settings)
    };
    let (top, bottom) = (from(KeptField::Top)?, from(KeptField::Bottom)?);
    let mean = (Formula::clip(0) + Formula::clip(1)) * 0.5;
    top.calculate([bottom], &PlaneFormulas::all(mean))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As in the original, and never smaller than the picture.
    #[test]
    fn sizes_are_the_nearest_even_ones() {
        let expected = [
            (1.05, 120, 126),
            (1.05, 1920, 2016),
            (1.3, 720, 936),
            (1.5, 854, 1282),
            (1.1, 576, 634),
            (1.004, 41, 42),
            (1.02, 1, 2),
            (1.0, 720, 720),
        ];
        for (enlargement, size, enlarged) in expected {
            let settings = BasedAaSettings {
                enlargement,
                ..BasedAaSettings::default()
            };
            assert_eq!(settings.enlarged(size), enlarged, "{enlargement} {size}");
        }
    }

    #[test]
    fn the_picture_is_first_made_larger_than_needed() {
        for (enlargement, times) in [(1.1, 2), (2.0, 2), (2.1, 4), (4.0, 4)] {
            let settings = BasedAaSettings {
                enlargement,
                ..BasedAaSettings::default()
            };
            assert_eq!(settings.times(), times, "{enlargement}");
        }
    }
}
