//! Deciding what a conversion takes, from what a frame states.

use revontulet_api::ChromaLocation;
use revontulet_api::ColourDescription;
use revontulet_api::ColourPrimaries;
use revontulet_api::ColourRange;
use revontulet_api::Error;
use revontulet_api::FrameShape;
use revontulet_api::MatrixCoefficients;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;
use revontulet_api::SampleFormat;
use revontulet_api::TransferFunction;

use crate::chroma_grid;
use crate::chroma_grid::Grid;
use crate::convert::colour_step::ColourStep;
use crate::convert::curve::Curve;
use crate::convert::matrix::Matrix;
use crate::convert::primaries;
use crate::set_colour;

/// The name in this module's errors.
pub(crate) const NAME: &str = "convert";

/// How to convert one frame.
#[derive(Debug, PartialEq)]
pub(crate) struct ColourPlan {
    /// What the output states.
    pub colour: ColourDescription,
    /// How to read the input's numbers.
    pub input_range: ColourRange,
    /// How to write the output's numbers.
    pub output_range: ColourRange,
    /// Where chroma samples are in the input and the output. `None` if they
    /// stay where they are, or if the output has none.
    pub chroma_move: Option<ChromaMove>,
    /// `None` if colours keep their Y, U and V, or their red, green and blue.
    pub step: Option<ColourStep>,
}

/// Where chroma samples are before and after a conversion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ChromaMove {
    pub from: Grid,
    pub to: Grid,
}

/// Fails if `wanted` can never work for these formats, whatever the frames
/// state.
pub(crate) fn check(
    input: FrameShape,
    output: FrameShape,
    wanted: ColourDescription,
) -> Result<()> {
    for shape in [input, output] {
        if !matches!(
            shape.layout,
            PlaneLayout::Grey
                | PlaneLayout::Yuv420
                | PlaneLayout::Yuv422
                | PlaneLayout::Yuv444
                | PlaneLayout::Rgb
        ) {
            return Err(Error::UnsupportedLayout {
                filter: NAME,
                found: shape.layout,
            });
        }
    }
    let to_rgb = output.layout == PlaneLayout::Rgb;
    match wanted.matrix {
        MatrixCoefficients::Unspecified if input.layout == PlaneLayout::Rgb && !to_rgb => {
            return Err(invalid("matrix", "leaving RGB needs one".to_owned()));
        }
        MatrixCoefficients::Unspecified => {}
        MatrixCoefficients::Identity if to_rgb => {}
        matrix if to_rgb => {
            return Err(invalid("matrix", format!("RGB cannot have {matrix:?}")));
        }
        matrix => {
            yuv_matrix(matrix)?;
        }
    }
    if wanted.primaries != ColourPrimaries::Unspecified {
        primaries_between(wanted.primaries, wanted.primaries)?;
    }
    if wanted.transfer != TransferFunction::Unspecified {
        curve(wanted.transfer)?;
    }
    match (input.sample, output.sample, wanted.range) {
        (_, SampleFormat::F32, ColourRange::Limited) => {
            Err(invalid("range", "floats have no limited range".to_owned()))
        }
        (SampleFormat::F32, output, ColourRange::Unspecified) if output != SampleFormat::F32 => {
            Err(invalid(
                "range",
                "going from floats to integers needs one".to_owned(),
            ))
        }
        _ => Ok(()),
    }?;
    let is_subsampled = |shape: FrameShape| has_subsampling(shape.layout);
    match wanted.chroma_location {
        ChromaLocation::Unspecified
            if output.layout == PlaneLayout::Yuv420 && !is_subsampled(input) =>
        {
            Err(invalid(
                "chroma_location",
                "going to 4:2:0 needs one".to_owned(),
            ))
        }
        ChromaLocation::Unspecified => Ok(()),
        location if !is_subsampled(output) => Err(invalid(
            "chroma_location",
            format!("{:?} has none, but {location:?} is given", output.layout),
        )),
        _ => Ok(()),
    }
}

impl ColourPlan {
    /// Decides how to convert a frame that states `stated`. The formats and
    /// `wanted` have passed `check`.
    pub(crate) fn try_new(
        input: FrameShape,
        output: FrameShape,
        stated: ColourDescription,
        wanted: ColourDescription,
    ) -> Result<Self> {
        let mut from = stated;
        if input.layout == PlaneLayout::Rgb {
            from.matrix = MatrixCoefficients::Identity;
        } else if input.layout == PlaneLayout::Grey && from.matrix == MatrixCoefficients::Identity {
            // One plane cannot be red, green and blue.
            from.matrix = MatrixCoefficients::Unspecified;
        }
        let mut to = set_colour::merge(from, wanted);
        if output.layout == PlaneLayout::Rgb {
            to.matrix = MatrixCoefficients::Identity;
        }
        let holds_rgb =
            input.layout != PlaneLayout::Rgb && from.matrix == MatrixCoefficients::Identity;
        let changes = input != output || to.range != from.range || to.matrix != from.matrix;
        if holds_rgb && changes {
            return Err(invalid(
                "clip",
                "its matrix says that the Y, U and V planes hold RGB, which is not supported"
                    .to_owned(),
            ));
        }
        let step = colour_step(input.layout, output.layout, from, to)?;

        let mut input_range = from.range;
        if input.sample == SampleFormat::F32 {
            input_range = ColourRange::Full;
        } else if input_range == ColourRange::Unspecified {
            // Both ranges give the same result as long as every number keeps its
            // meaning.
            let numbers_change = input.sample != output.sample || to.range != from.range;
            if numbers_change || step.is_some() {
                return Err(missing("range"));
            }
        }
        if output.sample == SampleFormat::F32 {
            to.range = ColourRange::Full;
        }
        let chroma_move = chroma_move(input.layout, output.layout, from, &mut to, step.is_some())?;
        Ok(Self {
            colour: to,
            input_range,
            output_range: to.range,
            chroma_move,
            step,
        })
    }
}

/// Where chroma samples are and will be. Completes the location in `to`.
fn chroma_move(
    input: PlaneLayout,
    output: PlaneLayout,
    from: ColourDescription,
    to: &mut ColourDescription,
    has_step: bool,
) -> Result<Option<ChromaMove>> {
    if !has_subsampling(output) {
        to.chroma_location = ChromaLocation::Unspecified;
    }
    let is_kept = input == output && to.chroma_location == from.chroma_location;
    // The arithmetic of a step takes chroma at the place of every luma sample.
    let is_untouched = !has_step && (is_kept || output == PlaneLayout::Grey);
    if is_untouched {
        return Ok(None);
    }
    let from_grid =
        Grid::of_chroma(input, from.chroma_location).ok_or_else(|| missing("chroma location"))?;
    if output == PlaneLayout::Yuv422 && !is_kept {
        // Only left and centre make a difference in 4:2:2.
        to.chroma_location = match to.chroma_location {
            ChromaLocation::Center | ChromaLocation::Top | ChromaLocation::Bottom => {
                ChromaLocation::Center
            }
            _ => ChromaLocation::Left,
        };
    }
    let to_grid =
        Grid::of_chroma(output, to.chroma_location).ok_or_else(|| missing("chroma location"))?;
    Ok(Some(ChromaMove {
        from: from_grid,
        to: to_grid,
    }))
}

fn colour_step(
    input: PlaneLayout,
    output: PlaneLayout,
    from: ColourDescription,
    to: ColourDescription,
) -> Result<Option<ColourStep>> {
    let mut light = None;
    if from.transfer != to.transfer || from.primaries != to.primaries {
        light = light_step(from, to)?;
    }
    if light.is_none() && from.matrix == to.matrix {
        return Ok(None);
    }
    let is_grey = input == PlaneLayout::Grey;
    // Without chroma, every matrix gives the same.
    let any = MatrixCoefficients::Bt709;
    let from_rgb = match to.matrix {
        MatrixCoefficients::Identity if output == PlaneLayout::Rgb => Matrix::IDENTITY,
        MatrixCoefficients::Unspecified if is_grey => yuv_matrix(any)?,
        MatrixCoefficients::Unspecified => return Err(missing("matrix")),
        matrix => yuv_matrix(matrix)?,
    };
    let input_from_rgb = match from.matrix {
        MatrixCoefficients::Identity if input == PlaneLayout::Rgb => Matrix::IDENTITY,
        _ if is_grey && output == PlaneLayout::Rgb => yuv_matrix(any)?,
        _ if is_grey => from_rgb,
        MatrixCoefficients::Unspecified => return Err(missing("matrix")),
        matrix => yuv_matrix(matrix)?,
    };
    let to_rgb = input_from_rgb.inverse();
    if let Some((from_curve, primaries, to_curve)) = light {
        return Ok(Some(ColourStep::Light {
            to_rgb,
            from_curve,
            primaries,
            to_curve,
            from_rgb,
        }));
    }
    if input_from_rgb == from_rgb {
        // Two names for the same matrix.
        return Ok(None);
    }
    Ok(Some(ColourStep::Matrix(from_rgb.after(to_rgb))))
}

/// `None` if the names differ but the colours do not.
fn light_step(
    from: ColourDescription,
    to: ColourDescription,
) -> Result<Option<(Curve, Matrix, Curve)>> {
    let from_curve = match from.transfer {
        TransferFunction::Unspecified => return Err(missing("transfer function")),
        transfer => curve(transfer)?,
    };
    let to_curve = curve(to.transfer)?;
    if from_curve != to_curve && (from_curve.is_hdr() || to_curve.is_hdr()) {
        return Err(invalid(
            "transfer",
            format!(
                "going from {:?} to {:?} takes tone mapping",
                from.transfer, to.transfer
            ),
        ));
    }
    let primaries = match from.primaries {
        // Unknown primaries do no harm if they stay.
        same if same == to.primaries => Matrix::IDENTITY,
        ColourPrimaries::Unspecified => return Err(missing("primaries")),
        other => primaries_between(other, to.primaries)?,
    };
    if from_curve == to_curve && primaries == Matrix::IDENTITY {
        return Ok(None);
    }
    Ok(Some((from_curve, primaries, to_curve)))
}

fn yuv_matrix(coefficients: MatrixCoefficients) -> Result<Matrix> {
    Matrix::rgb_to_yuv(coefficients)
        .ok_or_else(|| invalid("matrix", format!("{coefficients:?} is not supported")))
}

fn curve(transfer: TransferFunction) -> Result<Curve> {
    Curve::new(transfer)
        .ok_or_else(|| invalid("transfer", format!("{transfer:?} is not supported")))
}

fn primaries_between(from: ColourPrimaries, to: ColourPrimaries) -> Result<Matrix> {
    primaries::between(from, to).ok_or_else(|| {
        invalid(
            "primaries",
            format!("going from {from:?} to {to:?} is not supported"),
        )
    })
}

fn has_subsampling(layout: PlaneLayout) -> bool {
    let size = chroma_grid::subsampling(layout);
    size.width > 1 || size.height > 1
}

pub(crate) fn invalid(argument: &'static str, reason: String) -> Error {
    Error::InvalidArgument {
        filter: NAME,
        argument,
        reason,
    }
}

/// The error for a frame that does not state something.
fn missing(what: &str) -> Error {
    invalid(
        "clip",
        format!("the {what} of the frame is not known: state it with set_colour"),
    )
}
