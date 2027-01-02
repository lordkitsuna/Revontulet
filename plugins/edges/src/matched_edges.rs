//! Repairing dirty lines at the edges of the picture, by the line beside them. After EdgeFixer
//! (WTFPL, sekrit-twc), with the limit of `bbmod` in awsmfunc (MIT, OpusGang).

use std::ops::Range;

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::PlaneSize;
use revontulet_api::Result;

use crate::near::Near;
use crate::step_filter;
use crate::step_filter::Parts;
use crate::step_filter::Rule;
use crate::step_filter::Source;
use crate::step_filter::Step;
use crate::step_filter::Target;

const NAME: &str = "match_edge_lines";

/// The most lines on one side.
const MOST_LINES: usize = 32;

/// The largest `radius`.
const MOST_RADIUS: usize = 1000;

/// Differences as small as this, in steps of 8-bit video, are no contrast to go by.
const NO_CONTRAST: f32 = 0.05;

/// How many samples of a line are compared at a time.
const PART: usize = 64;

/// How many numbers a comparison has.
const NUMBERS: usize = 4;

/// How to repair the edges.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct MatchEdgesSettings {
    /// How many columns on the left are dirty, up to 32. Where U and V have half as many
    /// columns, so do their edges, rounded up. 0 by default, as for the other sides.
    pub left: usize,
    /// How many columns on the right.
    pub right: usize,
    /// How many rows at the top.
    pub top: usize,
    /// How many rows at the bottom.
    pub bottom: usize,
    /// How many samples on both sides of each one in a line to compare, from 1 to 1000. Few follow
    /// dirt that changes along the line, such as 64, but remove more detail. `None`, the default,
    /// compares whole lines, which is best for dirt that is even.
    pub radius: Option<usize>,
    /// The most that a row or column may change a sample, from 0 to 255, in steps of 8-bit video.
    /// Where both cross, it can be twice as much. 255 by default, which is no limit.
    pub most_change: f32,
    /// Which planes to repair. All by default.
    pub planes: [bool; 3],
}

impl Default for MatchEdgesSettings {
    fn default() -> Self {
        Self {
            left: 0,
            right: 0,
            top: 0,
            bottom: 0,
            radius: None,
            most_change: 255.0,
            planes: [true; 3],
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

/// The dirty lines at one side of a plane. A strip has them as columns, the outermost first.
#[derive(Clone, Copy, Debug)]
struct Edge {
    side: Side,
    lines: usize,
    plane: PlaneSize,
}

impl Edge {
    fn strip(&self) -> PlaneSize {
        let mut strip = self.plane;
        strip.width = self.lines;
        strip.height = match self.side {
            Side::Left | Side::Right => self.plane.height,
            Side::Top | Side::Bottom => self.plane.width,
        };
        strip
    }

    /// Where a sample of the strip is in the plane, in WGSL.
    fn place_text(&self) -> String {
        let (right, bottom) = (self.plane.width - 1, self.plane.height - 1);
        match self.side {
            Side::Left => "vec2(line, along)".to_owned(),
            Side::Right => format!("vec2({right} - line, along)"),
            Side::Top => "vec2(along, line)".to_owned(),
            Side::Bottom => format!("vec2(along, {bottom} - line)"),
        }
    }

    fn place(&self, line: isize, along: isize) -> (isize, isize) {
        let (width, height) = (
            self.plane.width.cast_signed(),
            self.plane.height.cast_signed(),
        );
        match self.side {
            Side::Left => (line, along),
            Side::Right => (width - 1 - line, along),
            Side::Top => (along, line),
            Side::Bottom => (along, height - 1 - line),
        }
    }

    /// Where a sample of the plane would be in the strip.
    fn line_and_along(&self, x: usize, y: usize) -> (usize, usize) {
        match self.side {
            Side::Left => (x, y),
            Side::Right => (self.plane.width - 1 - x, y),
            Side::Top => (y, x),
            Side::Bottom => (self.plane.height - 1 - y, x),
        }
    }
}

/// A dirty line and the one beside it. Source 0 is the plane. Source 1 is the strip with the lines
/// that are farther inside, which were repaired before. The innermost line does not read it.
#[derive(Clone, Copy, Debug)]
struct Pair {
    edge: Edge,
    line: usize,
}

impl Pair {
    fn is_innermost(&self) -> bool {
        self.line + 1 == self.edge.lines
    }

    /// The sample itself and the one beside it.
    fn samples(&self, near: &Near<'_>, along: isize) -> (f32, f32) {
        let line = self.line.cast_signed();
        let (x, y) = self.edge.place(line, along);
        let inside = if self.is_innermost() {
            let (x, y) = self.edge.place(line + 1, along);
            near.sample(0, x, y)
        } else {
            near.sample(1, line + 1, along)
        };
        (near.sample(0, x, y), inside)
    }

    /// The same as a WGSL function `samples(along: i32) -> vec2<f32>`.
    fn text(&self) -> String {
        let place = self.edge.place_text();
        let inside = if self.is_innermost() {
            "source0(place(LINE + 1, along))"
        } else {
            "source1(vec2(LINE + 1, along))"
        };
        format!(
            "
const LINE = {};
fn place(line: i32, along: i32) -> vec2<i32> {{ return {place}; }}
fn samples(along: i32) -> vec2<f32> {{ return vec2(source0(place(LINE, along)), {inside}); }}
",
            self.line
        )
    }
}

/// Which samples of a line to compare.
#[derive(Clone, Copy, Debug)]
enum Window {
    /// Around each sample, this far.
    Around(usize),
    /// The line in parts of [`PART`]. One sample after another would take a GPU much longer.
    Parts,
}

/// Compares a dirty line with the one beside it. Each row of the result is for one window: the
/// means of both, the variance of the dirty one, and what it has in common with the other.
struct Comparison {
    pair: Pair,
    window: Window,
    /// The part of the line to compare. Dirty columns would spoil what is found for rows.
    clean: Range<usize>,
}

impl Comparison {
    fn size(&self) -> PlaneSize {
        let mut size = self.pair.edge.strip();
        size.width = NUMBERS;
        if matches!(self.window, Window::Parts) {
            size.height = self.clean.len().div_ceil(PART);
        }
        size
    }
}

impl Rule for Comparison {
    fn made(&self, near: &Near<'_>) -> f32 {
        let (start, end) = (self.clean.start, self.clean.end);
        let places = match self.window {
            Window::Around(radius) => {
                let middle = near.y.clamp(start, end - 1);
                middle.saturating_sub(radius).max(start)..(middle + radius + 1).min(end)
            }
            Window::Parts => {
                let first = start + near.y * PART;
                first..(first + PART).min(end)
            }
        };
        let count = places.len() as f32;
        let samples = places.map(|place| self.pair.samples(near, place.cast_signed()));
        let (mut mean, mut mean_inside) = (0.0, 0.0);
        for (own, inside) in samples.clone() {
            mean += own;
            mean_inside += inside;
        }
        mean /= count;
        mean_inside /= count;
        match near.x {
            0 => return mean,
            1 => return mean_inside,
            _ => {}
        }
        let is_variance = near.x == 2;
        let apart = samples.map(|(own, inside)| {
            let other = if is_variance {
                own - mean
            } else {
                inside - mean_inside
            };
            (own - mean) * other
        });
        apart.sum::<f32>() / count
    }

    fn text(&self) -> String {
        let Range { start, end } = self.clean;
        let places = match self.window {
            Window::Around(radius) => format!(
                "let middle = clamp(at.y, {start}, {end} - 1);
    let first = max(middle - {radius}, {start});
    let last = min(middle + {radius}, {end} - 1);"
            ),
            Window::Parts => format!(
                "let first = {start} + at.y * {PART};
    let last = min(first + {PART}, {end}) - 1;"
            ),
        };
        format!(
            "{}
fn pixel(at: vec2<i32>) -> f32 {{
    {places}
    let count = f32(last - first + 1);
    var mean = vec2(0.0);
    for (var i = first; i <= last; i++) {{ mean += samples(i); }}
    mean /= count;
    if at.x < 2 {{ return mean[at.x]; }}
    var sums = vec2(0.0);
    for (var i = first; i <= last; i++) {{
        let apart = samples(i) - mean;
        sums += apart.x * apart;
    }}
    return sums[at.x - 2] / count;
}}
",
            self.pair.text()
        )
    }
}

/// Puts the comparisons of parts together to one of the whole line.
struct Whole {
    /// How many samples were compared.
    length: usize,
}

impl Rule for Whole {
    fn made(&self, near: &Near<'_>) -> f32 {
        let parts = (0..self.length.div_ceil(PART)).map(|part| {
            let share = PART.min(self.length - part * PART) as f32 / self.length as f32;
            (part.cast_signed(), share)
        });
        let sum = |number: isize| -> f32 {
            let parts = parts.clone();
            parts
                .map(|(part, share)| near.sample(0, number, part) * share)
                .sum()
        };
        let number = near.x.cast_signed();
        if number < 2 {
            return sum(number);
        }
        let other = number - 2;
        let (mean, other_mean) = (sum(0), sum(other));
        let between: f32 = parts
            .clone()
            .map(|(part, share)| {
                let apart = near.sample(0, 0, part) - mean;
                apart * (near.sample(0, other, part) - other_mean) * share
            })
            .sum();
        sum(number) + between
    }

    fn text(&self) -> String {
        let (length, parts) = (self.length, self.length.div_ceil(PART));
        format!(
            "
fn share(part: i32) -> f32 {{ return f32(min({PART}, {length} - part * {PART})) / {length}.0; }}
fn sum(number: i32) -> f32 {{
    var sum = 0.0;
    for (var i = 0; i < {parts}; i++) {{ sum += source0(vec2(number, i)) * share(i); }}
    return sum;
}}
fn pixel(at: vec2<i32>) -> f32 {{
    if at.x < 2 {{ return sum(at.x); }}
    let other = at.x - 2;
    let mean = sum(0);
    let other_mean = sum(other);
    var between = 0.0;
    for (var i = 0; i < {parts}; i++) {{
        let apart = source0(vec2(0, i)) - mean;
        between += apart * (source0(vec2(other, i)) - other_mean) * share(i);
    }}
    return sum(at.x) + between;
}}
"
        )
    }
}

/// Repairs one line of a strip. The comparison is the last source, after those of the pair.
struct Matched {
    pair: Pair,
    /// Whether each sample has a comparison of its own.
    has_own_window: bool,
    /// What is added to the variance, so that noise of rounding alone counts as no contrast.
    no_contrast: f32,
    /// The most that a sample may change.
    limit: f32,
    /// The largest sample of integer formats.
    most: Option<f32>,
}

impl Rule for Matched {
    fn made(&self, near: &Near<'_>) -> f32 {
        let line = self.pair.line;
        if near.x != line {
            return if near.x < line || self.pair.is_innermost() {
                0.0
            } else {
                near.at(1, 0, 0)
            };
        }
        let along = near.y.cast_signed();
        let (own, _) = self.pair.samples(near, along);
        let row = if self.has_own_window { along } else { 0 };
        let [mean, mean_inside, variance, shared] =
            [0, 1, 2, 3].map(|number| near.sample(near.sources.len() - 1, number, row));
        let slope = shared / (variance + self.no_contrast);
        let change = mean_inside + slope * (own - mean) - own;
        let made = own + change.clamp(-self.limit, self.limit);
        self.most.map_or(made, |most| made.clamp(0.0, most))
    }

    fn text(&self) -> String {
        let (kept, compared) = if self.pair.is_innermost() {
            ("0.0", "source1")
        } else {
            ("select(0.0, source1(at), at.x > LINE)", "source2")
        };
        let row = if self.has_own_window { "at.y" } else { "0" };
        let held = match self.most {
            Some(most) => format!("clamp(made, 0.0, {most:?})"),
            None => "made".to_owned(),
        };
        format!(
            "{}
fn compared(number: i32, row: i32) -> f32 {{ return {compared}(vec2(number, row)); }}
fn pixel(at: vec2<i32>) -> f32 {{
    if at.x != LINE {{ return {kept}; }}
    let own = source0(place(LINE, at.y));
    let slope = compared(3, {row}) / (compared(2, {row}) + {no_contrast:?});
    let change = compared(1, {row}) + slope * (own - compared(0, {row})) - own;
    let made = own + clamp(change, -{limit:?}, {limit:?});
    return {held};
}}
",
            self.pair.text(),
            limit = self.limit,
            no_contrast = self.no_contrast
        )
    }
}

/// Puts strips into the plane, which is source 0. The strips follow.
struct Framed(Vec<Edge>);

impl Rule for Framed {
    fn made(&self, near: &Near<'_>) -> f32 {
        for (source, edge) in (1..).zip(&self.0) {
            let (line, along) = edge.line_and_along(near.x, near.y);
            if line < edge.lines {
                return near.sample(source, line.cast_signed(), along.cast_signed());
            }
        }
        near.at(0, 0, 0)
    }

    fn text(&self) -> String {
        let strips = (1..).zip(&self.0).map(|(source, edge)| {
            let (right, bottom) = (edge.plane.width - 1, edge.plane.height - 1);
            let place = match edge.side {
                Side::Left => "at".to_owned(),
                Side::Right => format!("vec2({right} - at.x, at.y)"),
                Side::Top => "at.yx".to_owned(),
                Side::Bottom => format!("vec2({bottom} - at.y, at.x)"),
            };
            format!(
                "
    let place{source} = {place};
    if place{source}.x < {} {{ return source{source}(place{source}); }}",
                edge.lines
            )
        });
        format!(
            "
fn pixel(at: vec2<i32>) -> f32 {{{}
    return source0(at);
}}
",
            strips.collect::<String>()
        )
    }
}

fn check(settings: &MatchEdgesSettings) -> Result<()> {
    let MatchEdgesSettings {
        left,
        right,
        top,
        bottom,
        radius,
        most_change,
        ..
    } = *settings;
    for (argument, lines) in [
        ("left", left),
        ("right", right),
        ("top", top),
        ("bottom", bottom),
    ] {
        if lines > MOST_LINES {
            let reason = format!("it is {lines}, but must be at most {MOST_LINES}");
            return Err(Error::invalid_argument(NAME, argument, reason));
        }
    }
    if let Some(radius) = radius
        && !(1..=MOST_RADIUS).contains(&radius)
    {
        let reason = format!("it is {radius}, but must be from 1 to {MOST_RADIUS}");
        return Err(Error::invalid_argument(NAME, "radius", reason));
    }
    if !(0.0..=255.0).contains(&most_change) {
        let reason = format!("it is {most_change}, but must be from 0 to 255");
        return Err(Error::invalid_argument(NAME, "most_change", reason));
    }
    Ok(())
}

/// What is dirty in a plane: rows, and then columns. Fails if nothing clean is between them.
fn edges(
    settings: &MatchEdgesSettings,
    info: &ClipInfo,
    plane: PlaneSize,
) -> Result<[Vec<Edge>; 2]> {
    let sides = |own: usize, whole: usize, argument, sides: [(Side, usize); 2]| {
        let found = sides.map(|(side, lines)| Edge {
            side,
            lines: (lines * own).div_ceil(whole),
            plane,
        });
        if found[0].lines + found[1].lines >= own {
            let reason = format!("no clean line would be left of {own}");
            return Err(Error::invalid_argument(NAME, argument, reason));
        }
        Ok(found.into_iter().filter(|edge| edge.lines > 0).collect())
    };
    let &MatchEdgesSettings {
        left,
        right,
        top,
        bottom,
        ..
    } = settings;
    let rows = [(Side::Top, top), (Side::Bottom, bottom)];
    let columns = [(Side::Left, left), (Side::Right, right)];
    Ok([
        sides(plane.height, info.height, "top", rows)?,
        sides(plane.width, info.width, "left", columns)?,
    ])
}

/// The steps for the planes so far.
struct Plan<'settings> {
    settings: &'settings MatchEdgesSettings,
    /// One step of 8-bit video.
    step: f32,
    /// The largest sample of integer formats.
    most: Option<f32>,
    scratch: Vec<PlaneSize>,
    steps: Vec<Step>,
}

impl Plan<'_> {
    /// A step that makes a picture for later ones.
    fn add(&mut self, rule: impl Rule, sources: Vec<Source>, size: PlaneSize) -> Source {
        let number = self.scratch.len();
        self.scratch.push(size);
        self.steps.push(Step {
            rule: Box::new(rule),
            sources,
            target: Target::Scratch(number),
        });
        Source::Scratch(number)
    }

    /// Repairs the lines of an edge, and gives the strip with them.
    fn repaired(&mut self, edge: Edge, clean: &Range<usize>, plane: Source) -> Source {
        let mut strip = None;
        for line in (0..edge.lines).rev() {
            let pair = Pair { edge, line };
            let mut sources = vec![plane];
            sources.extend(strip);
            sources.push(self.compared(pair, clean, sources.clone()));
            let matched = Matched {
                pair,
                has_own_window: self.settings.radius.is_some(),
                no_contrast: (NO_CONTRAST * self.step).powi(2),
                limit: self.settings.most_change * self.step,
                most: self.most,
            };
            strip = Some(self.add(matched, sources, edge.strip()));
        }
        strip.expect("an edge has lines")
    }

    fn compared(&mut self, pair: Pair, clean: &Range<usize>, sources: Vec<Source>) -> Source {
        let comparison = Comparison {
            pair,
            window: self.settings.radius.map_or(Window::Parts, Window::Around),
            clean: clean.clone(),
        };
        let mut size = comparison.size();
        let compared = self.add(comparison, sources, size);
        if self.settings.radius.is_some() {
            return compared;
        }
        size.height = 1;
        let length = clean.len();
        self.add(Whole { length }, vec![compared], size)
    }

    /// Repairs rows, and then columns.
    fn add_plane(&mut self, plane: usize, size: PlaneSize, edges: [Vec<Edge>; 2]) {
        let [rows, columns] = edges;
        let mut clean_columns = 0..size.width;
        for edge in &columns {
            match edge.side {
                Side::Left => clean_columns.start = edge.lines,
                _ => clean_columns.end -= edge.lines,
            }
        }
        let mut from = Source::Plane(plane);
        for (edges, clean) in [(rows, clean_columns), (columns, 0..size.height)] {
            if edges.is_empty() {
                continue;
            }
            let mut sources = vec![from];
            for &edge in &edges {
                sources.push(self.repaired(edge, &clean, from));
            }
            from = self.add(Framed(edges), sources, size);
        }
        if let Source::Scratch(_) = from {
            let last = self.steps.last_mut().expect("a step has made it");
            last.target = Target::Plane(plane);
            self.scratch.pop();
        }
    }
}

pub(crate) fn match_edge_lines(clip: Clip, settings: &MatchEdgesSettings) -> Result<Clip> {
    check(settings)?;
    let info = clip.info().clone();
    let most = info.sample.max_value().map(f32::from);
    let mut plan = Plan {
        settings,
        step: most.map_or(1.0 / 255.0, |most| (most + 1.0) / 256.0),
        most,
        scratch: Vec::new(),
        steps: Vec::new(),
    };
    for plane in (0..info.plane_count()).filter(|&plane| settings.planes[plane]) {
        let size = info.plane_size(plane).expect("the plane exists");
        plan.add_plane(plane, size, edges(settings, &info, size)?);
    }
    let parts = Parts {
        name: NAME,
        output: info,
        scratch: plan.scratch,
        steps: plan.steps,
    };
    Ok(step_filter::apply(clip, parts))
}
