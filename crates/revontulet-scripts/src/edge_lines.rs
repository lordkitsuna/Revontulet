//! Correcting rows and columns that are too dark or too bright, as they often are at the edges of
//! old masters. After `rektlvls` in rekt (MIT, OpusGang), which goes back to FixBrightnessProtect3.

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;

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
    /// Its number from 0. Below 0 it counts from the other side: -1 is the last.
    pub line: isize,
    /// How much brighter to make it, from -100 to 100. Below 0 it gets darker.
    pub brighter: f32,
}

impl EdgeLine {
    /// See the fields.
    #[must_use]
    pub fn new(line: isize, brighter: f32) -> Self {
        Self { line, brighter }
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
    /// default.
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

pub(crate) fn fix_edge_lines(clip: Clip, settings: &EdgeLinesSettings) -> Result<Clip> {
    let info = clip.info().clone();
    if info.layout == PlaneLayout::Rgb {
        return Err(Error::UnsupportedLayout {
            filter: NAME,
            found: info.layout,
        });
    }
    let levels = Levels::of(info.sample);
    let directions = [
        ("rows", &settings.rows, info.height, Formula::row()),
        ("columns", &settings.columns, info.width, Formula::column()),
    ];
    let mut clip = clip;
    for (argument, lines, length, place) in directions {
        if lines.is_empty() {
            continue;
        }
        let lines = checked(argument, lines, length)?;
        let mut formula = Formula::clip(0);
        for EdgeLine { line, brighter } in lines {
            let corrected = corrected(brighter, settings.protects_black_and_white, levels);
            formula = place.is_equal_to(line as f32).choose(corrected, formula);
        }
        clip = clip.calculate([], &PlaneFormulas::first(formula))?;
    }
    Ok(clip)
}

/// Counts all from the first side.
fn checked(argument: &'static str, lines: &[EdgeLine], length: usize) -> Result<Vec<EdgeLine>> {
    let invalid = |reason| Error::InvalidArgument {
        filter: NAME,
        argument,
        reason,
    };
    if lines.len() > MOST_LINES {
        let reason = format!("there are {}, but at most {MOST_LINES}", lines.len());
        return Err(invalid(reason));
    }
    let mut found: Vec<EdgeLine> = Vec::with_capacity(lines.len());
    for &EdgeLine { line, brighter } in lines {
        if !(-100.0..=100.0).contains(&brighter) {
            let reason = format!("line {line} gets {brighter}, but -100 to 100 is possible");
            return Err(invalid(reason));
        }
        let length = length.cast_signed();
        let place = if line < 0 { line + length } else { line };
        if !(0..length).contains(&place) {
            return Err(invalid(format!("there is no line {line} of {length}")));
        }
        if found.iter().any(|other| other.line == place) {
            return Err(invalid(format!("line {line} is there twice")));
        }
        found.push(EdgeLine::new(place, brighter));
    }
    Ok(found)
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
