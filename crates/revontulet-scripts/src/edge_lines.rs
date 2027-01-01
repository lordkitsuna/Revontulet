//! Correcting rows and columns that are too dark or too bright, as they often are at the edges of
//! old masters. After `rektlvls` in rekt (MIT, OpusGang), which goes back to FixBrightnessProtect3.
//! U and V after `FixBorderBrightness` in vs-jetpack (MIT).

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::PlaneLayout;
use revontulet_api::PlaneSize;
use revontulet_api::Result;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;

use crate::levels;
use crate::levels::Levels;

const NAME: &str = "fix_edge_lines";

/// Within so many steps of black and white, a correction fades out.
const PROTECTED: f32 = 10.0;

/// A picture has no more broken rows than this. It also limits how long formulas get.
const MOST_LINES: usize = 64;

/// A row or a column, and how to correct it.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct EdgeLine {
    /// Its number from 0. Below 0 it counts from the other side: -1 is the last. U and V can have
    /// fewer lines than Y, and the number counts theirs.
    pub line: isize,
    /// How much brighter to make it, from -100 to 100. Below 0 it gets darker. In U and V, 100 is
    /// twice as colourful and -100 is grey.
    pub brighter: f32,
    /// The planes to correct it in, which all need to have such a line. `None`, the default, for Y
    /// alone, or for all three of RGB. Planes can have entries of their own for the same line.
    pub planes: Option<[bool; 3]>,
}

impl EdgeLine {
    /// For Y, or for all planes of RGB. See the fields.
    #[must_use]
    pub fn new(line: isize, brighter: f32) -> Self {
        Self {
            line,
            brighter,
            planes: None,
        }
    }

    /// The same for chosen planes.
    #[must_use]
    pub fn in_planes(line: isize, brighter: f32, planes: [bool; 3]) -> Self {
        Self {
            planes: Some(planes),
            ..Self::new(line, brighter)
        }
    }

    fn is_in(&self, plane: usize, layout: PlaneLayout) -> bool {
        match self.planes {
            Some(planes) => planes.get(plane).is_some_and(|&is_chosen| is_chosen),
            None => plane == 0 || layout == PlaneLayout::Rgb,
        }
    }
}

/// How [`fix_edge_lines`](crate::ScriptsExt::fix_edge_lines) works.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct EdgeLinesSettings {
    /// The rows to correct, up to 64.
    pub rows: Vec<EdgeLine>,
    /// The columns to correct after that, up to 64.
    pub columns: Vec<EdgeLine>,
    /// Whether to leave black and white as they are, and what is close to them nearly so. On by
    /// default. It is not for U and V.
    pub protects_black_and_white: bool,
}

impl Default for EdgeLinesSettings {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            columns: Vec::new(),
            protects_black_and_white: true,
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Direction {
    Rows,
    Columns,
}

impl Direction {
    fn argument(self) -> &'static str {
        match self {
            Self::Rows => "rows",
            Self::Columns => "columns",
        }
    }

    fn line_count(self, size: PlaneSize) -> usize {
        match self {
            Self::Rows => size.height,
            Self::Columns => size.width,
        }
    }
}

/// What the numbers in a plane mean.
#[derive(Clone, Copy, Debug)]
enum PlaneKind {
    Brightness(Levels),
    /// U or V, with grey in the middle.
    Colour,
}

impl PlaneKind {
    fn of(plane: usize, info: &ClipInfo) -> Self {
        match info.layout {
            PlaneLayout::Rgb => Self::Brightness(Levels {
                black: 0.0,
                white: levels::mask_white(info.sample),
            }),
            _ if plane == 0 => Self::Brightness(Levels::of(info.sample)),
            _ => Self::Colour,
        }
    }
}

pub(crate) fn fix_edge_lines(clip: Clip, settings: &EdgeLinesSettings) -> Result<Clip> {
    let info = clip.info().clone();
    let directions = [
        (Direction::Rows, &settings.rows, Formula::row()),
        (Direction::Columns, &settings.columns, Formula::column()),
    ];
    let mut clip = clip;
    for (direction, lines, place) in directions {
        if lines.is_empty() {
            continue;
        }
        check_all(direction, lines, &info)?;
        let mut formulas = [const { None }; 3];
        for (plane, formula) in formulas.iter_mut().enumerate() {
            let lines = counted_from_first(direction, lines, plane, &info)?;
            if lines.is_empty() {
                continue;
            }
            let kind = PlaneKind::of(plane, &info);
            let mut made = Formula::clip(0);
            for EdgeLine { line, brighter, .. } in lines {
                let corrected = match kind {
                    PlaneKind::Brightness(levels) => {
                        corrected(brighter, settings.protects_black_and_white, levels)
                    }
                    PlaneKind::Colour => more_colourful(brighter),
                };
                made = place.is_equal_to(line as f32).choose(corrected, made);
            }
            *formula = Some(made);
        }
        clip = clip.calculate([], &PlaneFormulas::new(formulas))?;
    }
    Ok(clip)
}

fn invalid(direction: Direction, reason: String) -> Error {
    Error::InvalidArgument {
        filter: NAME,
        argument: direction.argument(),
        reason,
    }
}

fn check_all(direction: Direction, lines: &[EdgeLine], info: &ClipInfo) -> Result<()> {
    if lines.len() > MOST_LINES {
        let reason = format!("there are {}, but at most {MOST_LINES}", lines.len());
        return Err(invalid(direction, reason));
    }
    for line in lines {
        let EdgeLine {
            line: number,
            brighter,
            ..
        } = *line;
        if !(-100.0..=100.0).contains(&brighter) {
            let reason = format!("line {number} gets {brighter}, but -100 to 100 is possible");
            return Err(invalid(direction, reason));
        }
        if !(0..info.plane_count()).any(|plane| line.is_in(plane, info.layout)) {
            let reason = format!("line {number} is for no plane that the clip has");
            return Err(invalid(direction, reason));
        }
    }
    Ok(())
}

/// The lines of one plane, all counted from the first side. None if there is no such plane.
fn counted_from_first(
    direction: Direction,
    lines: &[EdgeLine],
    plane: usize,
    info: &ClipInfo,
) -> Result<Vec<EdgeLine>> {
    let Some(size) = info.plane_size(plane) else {
        return Ok(Vec::new());
    };
    let length = direction.line_count(size).cast_signed();
    let mut found: Vec<EdgeLine> = Vec::with_capacity(lines.len());
    for line in lines.iter().filter(|line| line.is_in(plane, info.layout)) {
        let number = line.line;
        let place = if number < 0 { number + length } else { number };
        if !(0..length).contains(&place) {
            let reason = format!("plane {plane} has no line {number}, but {length} in all");
            return Err(invalid(direction, reason));
        }
        if found.iter().any(|other| other.line == place) {
            let reason = format!("line {number} is there twice for plane {plane}");
            return Err(invalid(direction, reason));
        }
        found.push(EdgeLine {
            line: place,
            ..*line
        });
    }
    Ok(found)
}

/// Farther from grey, or nearer to it.
fn more_colourful(brighter: f32) -> Formula {
    (Formula::clip(0) - 128.0) * (1.0 + brighter / 100.0) + 128.0
}

fn corrected(brighter: f32, protects: bool, levels: Levels) -> Formula {
    if brighter == 0.0 {
        return Formula::clip(0);
    }
    let Levels { black, white } = levels;
    let height = white - black;
    let change = brighter / 100.0 * height;
    let sample = Formula::clip(0);
    let factor = if change > 0.0 {
        height / (height - change).max(0.01)
    } else {
        (height + change) / height
    };
    if !protects {
        let inside = sample.clamp(black, white);
        return ((inside - black) * factor + black).min(white);
    }
    let made = (&sample - black) * factor + black;
    // How much of the correction counts.
    let from_white = ((Formula::from(white) - &sample) / PROTECTED).clamp(0.0, 1.0);
    let from_black = ((&sample - black) / PROTECTED).clamp(0.0, 1.0);
    &sample + (made - &sample) * from_white * from_black
}
