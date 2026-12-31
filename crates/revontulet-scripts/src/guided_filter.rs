//! Smoothing that follows the edges of a picture, after `guided_filter` of vs-jetpack (MIT,
//! Jaded-Encoding-Thaumaturgy).

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::PlaneSize;
use revontulet_api::Result;
use revontulet_api::SampleFormat;
use revontulet_filters::Blur;
use revontulet_filters::Conversion;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::Read;

const NAME: &str = "guided_filter";

/// Half the side of the small square that says where edges are.
const NEAR: usize = 2;

/// Keeps divisors away from 0.
const TINY: f32 = 1e-6;

/// More than rounding leaves of the variance where a picture is flat, which is about 2e-8. That
/// may not count, as the root of it and a true variance is far more than [`TINY`]. It is about a
/// fortieth of the variance where samples differ by one step of 8-bit video.
const ROUNDING: f32 = 1e-7;

/// Beyond this, `exp` is as good as 0 or infinite.
const MOST_EXPONENT: f32 = 80.0;

/// How [`guided_filter`](crate::ScriptsExt::guided_filter) works.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct GuidedFilterSettings {
    /// The clip whose edges stay: `guidance`. The filtered clip itself by default.
    pub guide: Option<Clip>,
    /// How far to look, in samples of each plane, from 1 to 255. By default more for larger
    /// planes: 12 for 1280x720 and 16 for 1920x1080.
    pub radius: Option<usize>,
    /// How much is smoothed, from 0 to 255: `thr`. A third by default.
    pub strength: f32,
    /// How edges are told from the rest: `mode`.
    pub edges: GuidedEdges,
}

/// How [`guided_filter`](crate::ScriptsExt::guided_filter) tells edges from the rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum GuidedEdges {
    /// By the contrast around a sample alone: the first guided filter. It leaves halos.
    Contrast,
    /// It smooths less where the contrast is high for this picture, and more elsewhere.
    Weighted,
    /// The same, and it keeps the slope of edges. The default.
    Gradient,
}

impl Default for GuidedFilterSettings {
    fn default() -> Self {
        Self {
            guide: None,
            radius: None,
            strength: 1.0 / 3.0,
            edges: GuidedEdges::Gradient,
        }
    }
}

/// How to filter one plane.
#[derive(Clone, Copy, Debug)]
struct PlaneSettings {
    radius: usize,
    /// For samples from 0 to 1.
    strength: f32,
    edges: GuidedEdges,
}

pub(crate) fn guided_filter(clip: Clip, settings: &GuidedFilterSettings) -> Result<Clip> {
    let invalid = |argument, reason| {
        Err(Error::InvalidArgument {
            filter: NAME,
            argument,
            reason,
        })
    };
    if !(0.0..=255.0).contains(&settings.strength) {
        let reason = format!("it is {}, but must be from 0 to 255", settings.strength);
        return invalid("strength", reason);
    }
    if let Some(radius) = settings.radius
        && !(1..=255).contains(&radius)
    {
        return invalid(
            "radius",
            format!("it is {radius}, but must be from 1 to 255"),
        );
    }
    let info = clip.info().clone();
    if let Some(guide) = &settings.guide {
        let own = guide.info();
        let described = |of: &ClipInfo| (of.layout, of.width, of.height, of.frame_count);
        if described(own) != described(&info) {
            let reason = "it needs the layout, size and length of the clip".to_owned();
            return invalid("guide", reason);
        }
    }
    // The filtered sample is `slope * guide + base`.
    let mut others = vec![settings.guide.clone().unwrap_or_else(|| clip.clone())];
    let mut formulas = [None, None, None];
    for (plane, formula) in formulas.iter_mut().enumerate().take(info.plane_count()) {
        let size = info.plane_size(plane).expect("the plane exists");
        let own = PlaneSettings {
            radius: settings.radius.unwrap_or_else(|| usual_radius(size)),
            strength: settings.strength / 256.0,
            edges: settings.edges,
        };
        let source = floats(clip.clone().plane(plane)?)?;
        let guide = match &settings.guide {
            Some(guide) => Some(floats(guide.clone().plane(plane)?)?),
            None => None,
        };
        let [slope, base] = fit(&source, guide.as_ref(), own)?;
        let first = others.len() + 1;
        others.extend([slope, base]);
        let guide = centred(Formula::clip(1));
        let made = plain(first) * guide + plain(first + 1);
        *formula = Some(made * 255.0 + 128.0);
    }
    clip.calculate(others, &PlaneFormulas::new(formulas))
}

fn usual_radius(size: PlaneSize) -> usize {
    let [width, height] = [size.width, size.height].map(|side| side as f32);
    let radius = ((width - 1280.0) / 160.0 + 12.0).max((height - 720.0) / 90.0 + 12.0);
    // `as` cuts off, after rounding.
    radius.round_ties_even().clamp(1.0, 255.0) as usize
}

/// The same numbers in floats, so black stays at 16 in limited range.
fn floats(plane: Clip) -> Result<Clip> {
    if plane.info().sample == SampleFormat::F32 {
        return Ok(plane);
    }
    let mut conversion = Conversion::default();
    conversion.sample = Some(SampleFormat::F32);
    let format = plane.clone().convert(&conversion)?;
    format.calculate([plane], &PlaneFormulas::all(Formula::clip(1)))
}

/// A sample of a picture, from about -0.5 to 0.5. Squares lose less there than from 0 to 1.
fn centred(sample: Formula) -> Formula {
    (sample - 128.0) / 255.0
}

/// A number from an earlier step, which wrote it with [`keep`].
fn plain(clip: usize) -> Formula {
    Formula::from(Read::clip(clip).plane(0)) / 255.0
}

fn keep(number: Formula) -> PlaneFormulas {
    PlaneFormulas::all(number * 255.0)
}

/// The mean over a square around each sample.
fn mean(clip: Clip, radius: usize) -> Result<Clip> {
    clip.blur(Blur::Mean(radius), Blur::Mean(radius))
}

/// Finds the line that comes closest to the samples around each one, as slope and base.
fn fit(source: &Clip, guide: Option<&Clip>, settings: PlaneSettings) -> Result<[Clip; 2]> {
    // The original has it one larger too.
    let radius = settings.radius + 1;
    let guide_or_source = guide.unwrap_or(source);
    let own = || centred(Formula::clip(0));
    let around = |clip: &Clip| mean(clip.clone().calculate([], &keep(own()))?, radius);
    let source_mean = around(source)?;
    let squares = guide_or_source
        .clone()
        .calculate([], &keep(own() * own()))?;
    let guide_mean = around(guide_or_source)?;
    let variance = spread(&squares, &guide_mean, radius)?;
    let shared = match guide {
        None => variance.clone(),
        Some(guide) => {
            let products = own() * centred(Formula::clip(1));
            let products = guide.clone().calculate([source.clone()], &keep(products))?;
            let shared = plain(0) - plain(1) * plain(2);
            let means = [guide_mean.clone(), source_mean.clone()];
            mean(products, radius)?.calculate(means, &keep(shared))?
        }
    };
    let slope = match settings.edges {
        GuidedEdges::Contrast => {
            let slope = plain(0) / (plain(1) + settings.strength);
            shared.calculate([variance], &keep(slope))?
        }
        edges => {
            let centred_guide = guide_or_source.clone().calculate([], &keep(own()))?;
            let near = spread(&squares, &mean(centred_guide, NEAR)?, NEAR)?;
            weighted_slope([shared, variance, near], edges, settings)?
        }
    };
    let slopes = [slope.clone(), guide_mean];
    let base = source_mean.calculate(slopes, &keep(plain(0) - plain(1) * plain(2)))?;
    Ok([mean(slope, radius)?, mean(base, radius)?])
}

/// The variance around each sample, from the squares and the mean.
fn spread(squares: &Clip, average: &Clip, radius: usize) -> Result<Clip> {
    let variance = (plain(0) - plain(1) * plain(1) - ROUNDING).max(0.0);
    mean(squares.clone(), radius)?.calculate([average.clone()], &keep(variance))
}

/// Smooths by how strong an edge is, compared with the whole plane.
fn weighted_slope(
    [shared, variance, near]: [Clip; 3],
    edges: GuidedEdges,
    settings: PlaneSettings,
) -> Result<Clip> {
    let strength = settings.strength;
    let contrast = if edges == GuidedEdges::Weighted {
        near
    } else {
        near.calculate([variance.clone()], &keep((plain(0) * plain(1)).sqrt()))?
    };
    let inverse = Formula::from(1.0) / (plain(0) + TINY);
    let inverse = contrast
        .clone()
        .calculate([], &keep(inverse))?
        .plane_average();
    // 0 is what both vary with, 1 the variance, 2 the contrast, and 3 the mean of its inverse.
    let smoothing = Formula::from(strength) / ((plain(2) + TINY) * plain(3));
    let mut others = vec![variance, contrast.clone(), inverse];
    let slope = if edges == GuidedEdges::Weighted {
        plain(0) / (plain(1) + smoothing)
    } else {
        others.push(contrast.clone().plane_average());
        others.push(contrast.plane_minimum());
        // 1 at edges and 0 in flat parts, which is the slope to end up with.
        let steepness = Formula::from(4.0) / (plain(4) - plain(5)).max(TINY);
        let exponent = steepness * (plain(4) - plain(2));
        let exponent = exponent.clamp(-MOST_EXPONENT, MOST_EXPONENT);
        let wanted = Formula::from(1.0) / (exponent.exp() + 1.0);
        (plain(0) + wanted * &smoothing) / (plain(1) + &smoothing)
    };
    shared.calculate(others, &keep(slope))
}

#[cfg(test)]
mod tests {
    use revontulet_api::FrameShape;
    use revontulet_api::PlaneLayout;

    use super::*;

    #[test]
    fn larger_planes_have_a_larger_radius() {
        let radius = |width, height| {
            let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, width, height);
            let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
            usual_radius(info.plane_size(0).expect("it has one plane"))
        };
        assert_eq!(radius(1280, 720), 12, "HD");
        assert_eq!(radius(1920, 1080), 16, "Full HD");
        assert_eq!(radius(1920, 800), 16, "by its width");
        // Halves go to the even number, as in the original: 8.5 here.
        assert_eq!(radius(720, 404), 8, "SD");
        assert_eq!(radius(1, 1), 4, "the least");
    }
}
