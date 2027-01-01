//! Flipping and turning pictures.

use revontulet_api::ChromaLocation;
use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameMut;
use revontulet_api::FrameProperties;
use revontulet_api::GpuFilter;
use revontulet_api::GpuInputs;
use revontulet_api::GpuPass;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;
use revontulet_api::Inputs;
use revontulet_api::PlaneLayout;
use revontulet_api::Rational;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;

use crate::chroma_grid;
use crate::resize;

const NAME: &str = "turn";

/// How [`turn`](crate::FiltersExt::turn) moves a picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Turn {
    /// Left and right change places.
    FlipAcross,
    /// Top and bottom change places.
    FlipDown,
    /// By a quarter, clockwise.
    Right,
    /// By a quarter, anticlockwise.
    Left,
    /// Upside down, by turning.
    Half,
    /// Rows become columns. The top left corner stays.
    Transpose,
}

/// Where a sample comes from.
#[derive(Clone, Copy)]
struct Moves {
    /// Rows become columns first.
    swaps: bool,
    /// Then left and right of the source change places.
    from_right: bool,
    from_bottom: bool,
}

struct Turned {
    source: ClipInfo,
    output: ClipInfo,
    moves: Moves,
    shader: GpuShader,
}

impl Turn {
    fn moves(self) -> Moves {
        let [swaps, from_right, from_bottom] = match self {
            Self::FlipAcross => [false, true, false],
            Self::FlipDown => [false, false, true],
            Self::Right => [true, false, true],
            Self::Left => [true, true, false],
            Self::Half => [false, true, true],
            Self::Transpose => [true, false, false],
        };
        Moves {
            swaps,
            from_right,
            from_bottom,
        }
    }
}

pub(crate) fn turn(clip: Clip, turn: Turn) -> Result<Clip> {
    let mut output = clip.info().clone();
    let moves = turn.moves();
    if moves.swaps {
        if output.layout == PlaneLayout::Yuv422 {
            return Err(Error::invalid_argument(
                NAME,
                "clip",
                "it is 4:2:2, which cannot be turned by a quarter: convert it to 4:4:4",
            ));
        }
        (output.width, output.height) = (output.height, output.width);
    }
    let text = format!(
        "
fn pixel(at: vec2<i32>) -> f32 {{
    let place = {};
    let last = source_size() - 1;
    return source(vec2({}, {}));
}}
",
        if moves.swaps { "at.yx" } else { "at" },
        if moves.from_right {
            "last.x - place.x"
        } else {
            "place.x"
        },
        if moves.from_bottom {
            "last.y - place.y"
        } else {
            "place.y"
        },
    );
    let filter = Turned {
        source: clip.info().clone(),
        output,
        moves,
        shader: GpuShader::new(text).source("source"),
    };
    Ok(Clip::from_filter(vec![clip], filter))
}

impl Turned {
    fn properties(&self, source: &FrameProperties) -> Result<FrameProperties> {
        let moves_rows = self.moves.swaps || self.moves.from_bottom;
        if moves_rows && resize::is_interlaced(source) {
            return Err(Error::invalid_argument(
                NAME,
                "clip",
                "it is interlaced, so its rows cannot change places",
            ));
        }
        let mut properties = source.clone();
        let location = source.colour.chroma_location;
        properties.colour.chroma_location = self.location(location).ok_or_else(|| {
            Error::invalid_argument(
                NAME,
                "clip",
                format!(
                    "its colours lie at {location:?}, and would come to lie where there is no \
                         name for: convert it to 4:4:4 first"
                ),
            )
        })?;
        if self.moves.swaps {
            let turned = |aspect: Rational| Rational::new(aspect.denominator, aspect.numerator);
            properties.pixel_aspect = properties.pixel_aspect.map(turned);
        }
        Ok(properties)
    }

    /// Where the colours are afterwards. `None` if there is no name for it, as for the right
    /// side.
    fn location(&self, location: ChromaLocation) -> Option<ChromaLocation> {
        use ChromaLocation::Bottom;
        use ChromaLocation::BottomLeft;
        use ChromaLocation::Center;
        use ChromaLocation::Left;
        use ChromaLocation::Top;
        use ChromaLocation::TopLeft;
        let step = chroma_grid::subsampling(self.source.layout);
        if step.width == 1 && step.height == 1 {
            return Some(location);
        }
        // How far to the right and down, in halves.
        let mut place = match location {
            Center => [1, 1],
            Left => [0, 1],
            TopLeft => [0, 0],
            Top => [1, 0],
            BottomLeft => [0, 2],
            Bottom => [1, 2],
            // That of 4:2:2 is taken as `Left` everywhere.
            _ if step.height == 1 => [0, 1],
            // What is not known stays so.
            _ => return Some(ChromaLocation::Unspecified),
        };
        // The last chroma sample of an odd side lies beyond the picture in part.
        let mirrored = |place: i32, side: usize| {
            if side.is_multiple_of(2) {
                2 - place
            } else {
                -place
            }
        };
        if self.moves.from_right {
            place[0] = mirrored(place[0], self.source.width);
        }
        // Only 4:2:0 has fewer rows of colours.
        if self.moves.from_bottom && step.height == 2 {
            place[1] = mirrored(place[1], self.source.height);
        }
        if self.moves.swaps {
            place.swap(0, 1);
        }
        match place {
            _ if step.height == 1 && place[0] == 0 => Some(location),
            [1, 1] => Some(Center),
            [0, 1] => Some(Left),
            [0, 0] => Some(TopLeft),
            [1, 0] => Some(Top),
            [0, 2] => Some(BottomLeft),
            [1, 2] => Some(Bottom),
            _ => None,
        }
    }

    fn copy<T: Sample>(&self, source: &Frame, output: &mut FrameMut) -> Result<()> {
        for plane in 0..self.output.plane_count() {
            let rows: Vec<&[T]> = source.rows::<T>(plane)?.collect();
            for (y, to) in output.rows_mut::<T>(plane)?.enumerate() {
                for (x, to) in to.iter_mut().enumerate() {
                    let (mut x, mut y) = if self.moves.swaps { (y, x) } else { (x, y) };
                    if self.moves.from_bottom {
                        y = rows.len() - 1 - y;
                    }
                    if self.moves.from_right {
                        x = rows[y].len() - 1 - x;
                    }
                    *to = rows[y][x];
                }
            }
        }
        Ok(())
    }
}

impl Filter for Turned {
    fn name(&self) -> &'static str {
        NAME
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(0, n);
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let source = inputs.get(0, n)?;
        let mut output = context.new_frame();
        *output.properties_mut() = self.properties(source.properties())?;
        match self.output.sample {
            SampleFormat::U8 => self.copy::<u8>(source, &mut output)?,
            SampleFormat::F32 => self.copy::<f32>(source, &mut output)?,
            _ => self.copy::<u16>(source, &mut output)?,
        }
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for Turned {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let source = inputs.get(0, n)?;
        let mut work = GpuWork::new(self.properties(source.properties())?);
        for plane in 0..self.output.plane_count() {
            let target = GpuWork::output(plane);
            work.run(GpuPass::new(&self.shader, &target).read(&source.plane(plane)));
        }
        Ok(work)
    }
}
