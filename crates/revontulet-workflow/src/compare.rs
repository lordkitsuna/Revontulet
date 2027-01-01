//! `compare`: how much a video differs from its original, in numbers.

use std::num::NonZeroUsize;
use std::ops::ControlFlow;
use std::path::Path;

use revontulet::ChromaLocation;
use revontulet::Clip;
use revontulet::ColourDescription;
use revontulet::ColourPrimaries;
use revontulet::ColourRange;
use revontulet::Conversion;
use revontulet::FiltersExt;
use revontulet::MatrixCoefficients;
use revontulet::PlaneLayout;
use revontulet::RenderExt;
use revontulet::RenderSettings;
use revontulet::SampleFormat;
use revontulet::TransferFunction;
use revontulet_quality::ButteraugliSettings;
use revontulet_quality::QualityExt;

use crate::assumed_colour;
use crate::files::Files;
use crate::gathered;
use crate::run::Progress;

/// What [`compare`] found.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Comparison {
    /// One for each measure.
    pub scores: Vec<Score>,
    /// Which measures do not suit these videos, and why.
    pub left_out: Vec<String>,
}

/// What one measure says about a video.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Score {
    /// The name of the measure, and of the plane if it looks at one alone.
    pub name: &'static str,
    /// What its numbers mean. Empty if the score before this one says it.
    pub about: &'static str,
    /// The mean of all frames that were measured.
    pub mean: f64,
    /// One in twenty frames is as bad as this, or worse.
    pub worst_twentieth: f64,
    /// That of the worst frame.
    pub worst: f64,
    /// The number of the worst frame.
    pub worst_frame: usize,
}

/// One measure of the clips.
struct Measure {
    name: &'static str,
    about: &'static str,
    /// Has one sample in each plane.
    clip: Clip,
    plane: usize,
    is_more_better: bool,
    /// Whether it is in dB, of which a plain mean says little.
    is_decibels: bool,
}

/// Measures how much `new` differs from `original` by SSIMULACRA2, Butteraugli and XPSNR, in one
/// of `every` frames.
///
/// Both need the same size and the same number of frames. They can differ in bits and in how they
/// store colours. What a file does not say about its colours is taken from the original, or else
/// for the usual.
///
/// `tell` hears how far it is, and stops everything with `ControlFlow::Break`.
///
/// # Errors
/// If a file cannot be opened, if they do not fit together, if making a frame fails, or if `tell`
/// stopped it.
pub fn compare(
    new: &Path,
    original: &Path,
    files: &Files,
    every: NonZeroUsize,
    mut tell: impl FnMut(Progress<'_>) -> ControlFlow<()>,
) -> Result<Comparison, String> {
    let (clip, original) = (files.open(new)?, files.open(original)?);
    check_alike(&clip, &original)?;
    let length = original.info().frame_count;
    let (measures, left_out) = measures(clip, original).map_err(worded)?;
    // All in one render, so that each frame is decoded only once.
    let of_each = measures
        .iter()
        .map(|measure| (measure.clip.clone(), measure.plane));
    let gathered = gathered::gathered(of_each.collect(), length)
        .and_then(|clip| clip.select_every(every.get(), &[0]))
        .map_err(worded)?;
    let frame_count = gathered.info().frame_count;
    let frames = gathered
        .frames(.., &RenderSettings::default())
        .map_err(worded)?;
    let mut numbers: Vec<Vec<f64>> = vec![Vec::new(); measures.len()];
    for (n, frame) in frames.enumerate() {
        let frame = frame.map_err(worded)?;
        let row = frame.rows::<f32>(0).map_err(worded)?.next();
        for (place, &number) in row.unwrap_or_default().iter().enumerate() {
            if number.is_nan() {
                let (name, n) = (measures[place].name, n * every.get());
                return Err(format!(
                    "{name} has no score for frame {n}: it has samples that are no numbers"
                ));
            }
            numbers[place].push(f64::from(number));
        }
        let progress = Progress {
            file: new,
            done: n + 1,
            frame_count,
        };
        if tell(progress).is_break() {
            return Err("it was stopped".to_owned());
        }
    }
    let scores = measures.iter().zip(&numbers);
    let scores = scores.filter_map(|(measure, numbers)| score(measure, numbers, every.get()));
    Ok(Comparison {
        scores: scores.collect(),
        left_out,
    })
}

#[expect(clippy::needless_pass_by_value, reason = "it is for `map_err`")]
fn worded(error: revontulet::Error) -> String {
    error.to_string()
}

fn check_alike(clip: &Clip, original: &Clip) -> Result<(), String> {
    let (new, old) = (clip.info(), original.info());
    if (new.width, new.height) != (old.width, old.height) {
        return Err(format!(
            "it is {}x{}, but the original {}x{}. Bring one to the size of the other first",
            new.width, new.height, old.width, old.height
        ));
    }
    if new.frame_count != old.frame_count {
        return Err(format!(
            "it has {} frames, but the original {}. Each frame is compared with the one of the \
             same number, so cut the original in the same way first",
            new.frame_count, old.frame_count
        ));
    }
    Ok(())
}

fn measures(clip: Clip, original: Clip) -> revontulet::Result<(Vec<Measure>, Vec<String>)> {
    let old_colour = colour_of(&original, ColourDescription::default())?;
    let new_colour = colour_of(&clip, old_colour)?;
    let clip = clip.set_colour(new_colour);
    let original = original.set_colour(old_colour);
    let mut measures = Vec::new();
    let mut left_out = Vec::new();
    if is_hdr(new_colour) || is_hdr(old_colour) {
        let reason = "SSIMULACRA2 and Butteraugli are left out: they do not suit HDR.";
        left_out.push(reason.to_owned());
    } else {
        let mut light = Conversion::default();
        light.sample = Some(SampleFormat::F32);
        light.layout = Some(PlaneLayout::Rgb);
        light.colour.transfer = TransferFunction::Linear;
        light.colour.primaries = ColourPrimaries::Bt709;
        let (new, old) = (
            clip.clone().convert(&light)?,
            original.clone().convert(&light)?,
        );
        measures.push(Measure {
            name: "SSIMULACRA2",
            about: "SSIMULACRA2: 100 is the same, 90 looks the same, 70 is high, 50 medium and \
                    30 low quality.",
            clip: new.clone().ssimulacra2(old.clone())?,
            plane: 0,
            is_more_better: true,
            is_decibels: false,
        });
        measures.push(Measure {
            name: "Butteraugli",
            about: "Butteraugli: 0 is the same, and below 1 hardly anybody sees a difference.",
            clip: new.butteraugli(old, &ButteraugliSettings::default())?,
            plane: 0,
            is_more_better: false,
            is_decibels: false,
        });
    }
    let info = original.info().clone();
    if info.layout == PlaneLayout::Rgb || info.sample.is_float() {
        let reason = "XPSNR is left out: it takes an original in YUV and whole numbers only.";
        left_out.push(reason.to_owned());
    } else {
        // In the more exact of both formats, so that nothing is lost by it.
        let sample = deeper(clip.info().sample, info.sample);
        let new = stored_as(clip, sample, info.layout, new_colour, old_colour)?;
        let old = stored_as(original, sample, info.layout, old_colour, old_colour)?;
        let result = new.xpsnr(old)?;
        let about = "XPSNR, in dB: the more, the better. Errors count less where they are hard \
                     to see.";
        for (plane, name) in ["XPSNR Y", "XPSNR U", "XPSNR V"].into_iter().enumerate() {
            if plane > 0 && info.layout == PlaneLayout::Grey {
                break;
            }
            measures.push(Measure {
                name,
                about: if plane == 0 { about } else { "" },
                clip: result.clone(),
                plane,
                is_more_better: true,
                is_decibels: true,
            });
        }
    }
    Ok((measures, left_out))
}

/// The colours of a clip, with those of `other` for what it does not say, or else the usual.
fn colour_of(clip: &Clip, other: ColourDescription) -> revontulet::Result<ColourDescription> {
    let info = clip.info();
    let mut colour = clip.frame(0)?.properties().colour;
    if colour.primaries == ColourPrimaries::Unspecified {
        colour.primaries = other.primaries;
    }
    if colour.transfer == TransferFunction::Unspecified {
        colour.transfer = other.transfer;
    }
    if info.layout != PlaneLayout::Rgb && other.matrix != MatrixCoefficients::Identity {
        if colour.matrix == MatrixCoefficients::Unspecified {
            colour.matrix = other.matrix;
        }
        if colour.range == ColourRange::Unspecified {
            colour.range = other.range;
        }
    }
    if colour.chroma_location == ChromaLocation::Unspecified {
        colour.chroma_location = other.chroma_location;
    }
    Ok(assumed_colour::assumed(colour, info.layout, info.height))
}

fn is_hdr(colour: ColourDescription) -> bool {
    matches!(
        colour.transfer,
        TransferFunction::Pq | TransferFunction::Hlg
    )
}

/// The format that holds all values of both, or the second one if the first is in floats.
fn deeper(new: SampleFormat, original: SampleFormat) -> SampleFormat {
    if new.max_value() > original.max_value() {
        new
    } else {
        original
    }
}

/// Converts a clip that is not stored so yet.
fn stored_as(
    clip: Clip,
    sample: SampleFormat,
    layout: PlaneLayout,
    from: ColourDescription,
    to: ColourDescription,
) -> revontulet::Result<Clip> {
    let info = clip.info();
    let is_so = (info.sample, info.layout) == (sample, layout)
        && (from.matrix, from.range) == (to.matrix, to.range);
    if is_so {
        return Ok(clip);
    }
    let mut conversion = Conversion::default();
    conversion.sample = Some(sample);
    conversion.layout = Some(layout);
    conversion.colour.matrix = to.matrix;
    conversion.colour.range = to.range;
    clip.convert(&conversion)
}

/// Sums up the numbers of all frames. `None` without frames.
fn score(measure: &Measure, numbers: &[f64], every: usize) -> Option<Score> {
    let mut worst_first: Vec<(usize, f64)> = numbers.iter().copied().enumerate().collect();
    worst_first.sort_by(|(_, one), (_, two)| {
        let order = one.total_cmp(two);
        if measure.is_more_better {
            order
        } else {
            order.reverse()
        }
    });
    let &(worst_frame, worst) = worst_first.first()?;
    let (_, worst_twentieth) = *worst_first.get((numbers.len() / 20).saturating_sub(1))?;
    #[expect(clippy::cast_precision_loss, reason = "no video has that many frames")]
    let count = numbers.len() as f64;
    let mean = if measure.is_decibels {
        let errors: f64 = numbers
            .iter()
            .map(|number| 10_f64.powf(-number / 20.0))
            .sum();
        -20.0 * (errors / count).log10()
    } else {
        numbers.iter().sum::<f64>() / count
    };
    Some(Score {
        name: measure.name,
        about: measure.about,
        mean,
        worst_twentieth,
        worst,
        worst_frame: worst_frame * every,
    })
}
