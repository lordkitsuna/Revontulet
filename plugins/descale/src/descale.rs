//! Settings and steps of `descale`.

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::PlaneLayout;
use revontulet_api::PlaneSize;
use revontulet_api::Result;

use crate::enlargement::DescaleEdges;
use crate::enlargement::Enlargement;
use crate::kernel::DescaleKernel;
use crate::step_filter;
use crate::step_filter::Parts;
use crate::step_filter::Source;
use crate::step_filter::Step;
use crate::step_filter::Target;
use crate::undone::Along;
use crate::undone::Undone;
use crate::undone::Unsolvable;
use crate::undone::Weights;

const NAME: &str = "descale";

/// How a picture was enlarged.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct DescaleSettings {
    /// The curve that was used. A wrong one gives halos or a blurred picture.
    /// [`DescaleKernel::Bilinear`] by default.
    pub kernel: DescaleKernel,
    /// What was taken for samples beyond the edges. [`DescaleEdges::Mirrored`] by default.
    pub beyond_edges: DescaleEdges,
    /// Which part of the small picture was enlarged. `None`, the default, for all of it.
    pub area: Option<DescaleArea>,
}

/// A part of the small picture, in its samples. It may end between samples, or
/// beyond the picture. Its middle must be inside. Its size must be at least half
/// that of the picture, and not above that of the enlarged one. Samples outside
/// were lost: the nearest known one repeats there.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct DescaleArea {
    /// How far its left side is from that of the picture.
    pub left: f64,
    /// How far its top is from that of the picture.
    pub top: f64,
    /// Its width.
    pub width: f64,
    /// Its height.
    pub height: f64,
}

impl DescaleArea {
    /// An area with these sides.
    #[must_use]
    pub const fn new(left: f64, top: f64, width: f64, height: f64) -> Self {
        Self {
            left,
            top,
            width,
            height,
        }
    }
}

impl Default for DescaleSettings {
    fn default() -> Self {
        Self {
            kernel: DescaleKernel::Bilinear,
            beyond_edges: DescaleEdges::default(),
            area: None,
        }
    }
}

fn invalid(argument: &'static str, reason: String) -> Error {
    Error::invalid_argument(NAME, argument, reason)
}

pub(crate) fn descale(
    clip: Clip,
    width: usize,
    height: usize,
    settings: &DescaleSettings,
) -> Result<Clip> {
    let input = clip.info().clone();
    input.validate()?;
    if matches!(input.layout, PlaneLayout::Yuv420 | PlaneLayout::Yuv422) {
        let reason = "its U and V have other sizes, and were rarely enlarged the same way: \
                      convert it to grey or 4:4:4 first";
        return Err(invalid("clip", reason.to_owned()));
    }
    if let Some(reason) = settings.kernel.fault() {
        return Err(invalid("kernel", reason));
    }
    let is_dark_at_0 = input.sample.is_float() || input.layout == PlaneLayout::Rgb;
    if settings.beyond_edges == DescaleEdges::Black && !is_dark_at_0 {
        let reason = "0 is not black in integer YUV and grey: convert it to floats first";
        return Err(invalid("beyond_edges", reason.to_owned()));
    }
    let area = settings.area;
    let across = undo(
        settings,
        ("width", width, input.width),
        area.map(|area| (area.left, area.width)),
    )?;
    let down = undo(
        settings,
        ("height", height, input.height),
        area.map(|area| (area.top, area.height)),
    )?;
    let mut output = input.clone();
    output.width = width;
    output.height = height;
    let mut halfway: PlaneSize = output.plane_size(0).expect("every clip has a first plane");
    halfway.height = input.height;
    let mut steps = Vec::with_capacity(2 * output.plane_count());
    let mut scratch = Vec::with_capacity(output.plane_count());
    let step = |along, weights: &Weights, source, target| Step {
        rule: Box::new(Undone {
            along,
            weights: weights.clone(),
        }),
        sources: vec![source],
        target,
    };
    for plane in 0..output.plane_count() {
        let (source, target) = (Source::Plane(plane), Target::Plane(plane));
        match (&across, &down) {
            (None, None) => return Ok(clip),
            (Some(across), None) => steps.push(step(Along::Rows, across, source, target)),
            (None, Some(down)) => steps.push(step(Along::Columns, down, source, target)),
            (Some(across), Some(down)) => {
                let (made, read) = (Target::Scratch(plane), Source::Scratch(plane));
                steps.push(step(Along::Rows, across, source, made));
                steps.push(step(Along::Columns, down, read, target));
                scratch.push(halfway);
            }
        }
    }
    let parts = Parts {
        name: NAME,
        output,
        scratch,
        steps,
    };
    Ok(step_filter::apply(clip, parts))
}

/// What undoes the enlargement in one direction. `None` if there was none.
/// `area` has a start and a length.
fn undo(
    settings: &DescaleSettings,
    (argument, small, large): (&'static str, usize, usize),
    area: Option<(f64, f64)>,
) -> Result<Option<Weights>> {
    if small == 0 || small > large {
        let reason = format!("it is {small}, but must be from 1 to {large}");
        return Err(invalid(argument, reason));
    }
    let whole = (0.0, small as f64);
    let (start, length) = area.unwrap_or(whole);
    if small == large && (start, length) == whole {
        return Ok(None);
    }
    // A longer one would have shrunk. Of a shorter one, too little is left.
    let (least, most) = (0.5 * small as f64, large as f64);
    let middle = start + 0.5 * length;
    if !((least..=most).contains(&length) && (0.0..=small as f64).contains(&middle)) {
        let reason = format!(
            "its {argument} is {length} from {start} on, but must be from {least} to {most}, \
             with its middle inside the picture"
        );
        return Err(invalid("area", reason));
    }
    let enlargement = Enlargement {
        kernel: settings.kernel,
        edges: settings.beyond_edges,
        small,
        large,
        start,
        length,
    };
    let found = Weights::new(&enlargement).map_err(|problem| {
        let reason = match problem {
            Unsolvable::TooFar => "too many samples were made from each one",
            Unsolvable::TooWeak => "too much was lost to tell samples apart",
        };
        let argument = if area.is_some() { "area" } else { argument };
        let reason = format!("{reason} when a {argument} of {small} became {large}");
        invalid(argument, reason)
    })?;
    Ok(Some(found))
}
