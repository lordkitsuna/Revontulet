//! The modes of `remove_grain`.

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::Result;
use revontulet_api::SampleFormat;

use crate::near::Near;
use crate::neighbours;
use crate::neighbours::LineCost;
use crate::neighbours::Range;
use crate::point_filter;
use crate::point_filter::Margin;
use crate::point_filter::Parts;
use crate::point_filter::Rows;
use crate::point_filter::Rule;
use crate::point_filter::SourceFrame;

const MODES: u8 = 24;

/// The order in which `10` prefers neighbours that are equally near.
const NEAREST_ORDER: [usize; 8] = [6, 7, 5, 1, 2, 0, 4, 3];

struct RemoveGrain {
    mode: u8,
    is_integer: bool,
}

/// The mode of each plane: planes without one take the last. Shared with
/// `repair`.
pub(crate) fn plane_modes(
    filter: &'static str,
    clip: &Clip,
    modes: &[u8],
    most: u8,
) -> Result<Vec<u8>> {
    let invalid = |reason| Error::InvalidArgument {
        filter,
        argument: "modes",
        reason,
    };
    let planes = clip.info().plane_count();
    let Some(&last) = modes.last() else {
        return Err(invalid("there are none".to_owned()));
    };
    if modes.len() > planes {
        let count = modes.len();
        return Err(invalid(format!("there are {count} for {planes} planes")));
    }
    if let Some(mode) = modes.iter().find(|&&mode| mode > most) {
        return Err(invalid(format!("{mode} is not one: they go up to {most}")));
    }
    let mut all = modes.to_vec();
    all.resize(planes, last);
    Ok(all)
}

pub(crate) fn remove_grain(clip: Clip, modes: &[u8]) -> Result<Clip> {
    const NAME: &str = "remove_grain";
    let modes = plane_modes(NAME, &clip, modes, MODES)?;
    // These fill in one field from the other.
    let is_for_fields = modes.iter().all(|mode| matches!(mode, 0 | 13..=16));
    let is_integer = clip.info().sample != SampleFormat::F32;
    let mut rules: Vec<Option<Box<dyn Rule>>> = Vec::with_capacity(modes.len());
    for mode in modes {
        rules.push(match mode {
            0 => None,
            _ => Some(Box::new(RemoveGrain { mode, is_integer })),
        });
    }
    let parts = Parts {
        name: NAME,
        others: &[],
        sources: vec![SourceFrame::CURRENT],
        margin: Margin {
            columns: 1,
            rows: 1,
        },
        rows: if is_for_fields {
            Rows::Apart
        } else {
            Rows::Mixed
        },
        rules,
    };
    point_filter::apply(vec![clip], parts)
}

/// How modes 5 to 9 choose a line.
pub(crate) fn line_cost(mode: u8) -> LineCost {
    let (distance, contrast) = match mode {
        5 => (1.0, 0.0),
        6 => (2.0, 1.0),
        7 => (1.0, 1.0),
        8 => (1.0, 2.0),
        _ => (0.0, 1.0),
    };
    LineCost { distance, contrast }
}

/// The largest of `values`, but not below 0.
fn largest(values: [f32; 4]) -> f32 {
    values.into_iter().fold(0.0, f32::max)
}

impl RemoveGrain {
    /// A mean, rounded as the original does.
    fn mean(&self, sum: f32, factor: f32) -> f32 {
        let mean = sum * factor;
        if self.is_integer {
            (mean + 0.5).floor()
        } else {
            mean
        }
    }

    /// Which of the lines that change rows has the least contrast. The vertical
    /// one wins between equals.
    fn slope(near: &[f32; 8]) -> usize {
        let contrast = |line: usize| (near[line] - near[7 - line]).abs();
        let mut best = 1;
        for line in [2, 0] {
            if contrast(line) < contrast(best) {
                best = line;
            }
        }
        best
    }
}

impl Rule for RemoveGrain {
    fn made(&self, near: &Near<'_>) -> f32 {
        let middle = near.current();
        let row = near.y;
        let near = neighbours::around(near, 0);
        let lines = neighbours::lines(&near);
        let sum: f32 = near.iter().sum();
        match self.mode {
            1..=4 => neighbours::ranked(&near, usize::from(self.mode) - 1).limit(middle),
            5..=9 => neighbours::best_line(middle, &lines, line_cost(self.mode)).limit(middle),
            10 => {
                let mut nearest = near[NEAREST_ORDER[0]];
                for number in NEAREST_ORDER {
                    if (middle - near[number]).abs() < (middle - nearest).abs() {
                        nearest = near[number];
                    }
                }
                nearest
            }
            11 | 12 => {
                let straight = near[1] + near[3] + near[4] + near[6];
                self.mean(4.0 * middle + straight + sum, 1.0 / 16.0)
            }
            13..=16 if row % 2 != usize::from(self.mode - 13) % 2 => middle,
            13 | 14 => {
                let line = Self::slope(&near);
                self.mean(near[line] + near[7 - line], 0.5)
            }
            15 | 16 => {
                let line = Self::slope(&near);
                let mean = self.mean(near[1] + near[6] + sum - near[3] - near[4], 1.0 / 8.0);
                Range::of(near[line], near[7 - line]).limit(mean)
            }
            17 => neighbours::common_range(&lines).limit(middle),
            18 => neighbours::line_of_nearest_ends(middle, &lines).limit(middle),
            19 => self.mean(sum, 1.0 / 8.0),
            20 => (sum + middle) / 9.0,
            21 | 22 => {
                let halves = lines.map(|line| (line.low + line.high) * 0.5);
                let mut range = Range {
                    low: f32::MAX,
                    high: f32::MIN,
                };
                for half in halves {
                    let (down, up) = match (self.is_integer, self.mode) {
                        (false, _) => (half, half),
                        (true, 21) => (half.floor(), half.ceil()),
                        (true, _) => (half.ceil(), half.ceil()),
                    };
                    range.low = range.low.min(down);
                    range.high = range.high.max(up);
                }
                range.limit(middle)
            }
            _ => {
                let pull = |beyond: f32, line: Range| {
                    let contrast = line.high - line.low;
                    match self.mode {
                        23 => beyond.min(contrast),
                        _ => beyond.min(contrast - beyond),
                    }
                };
                let down = largest(lines.map(|line| pull(middle - line.high, line)));
                let up = largest(lines.map(|line| pull(line.low - middle, line)));
                middle - down + up
            }
        }
    }

    fn text(&self) -> String {
        let made = match self.mode {
            1..=4 => format!("return limit(middle, ranked(near, {}));", self.mode - 1),
            5..=9 => {
                let LineCost { distance, contrast } = line_cost(self.mode);
                format!(
                    "return limit(middle, best_line(middle, lines(near), {distance:?}, {contrast:?}));"
                )
            }
            10 => {
                let mut text = format!("var nearest = near[{}];\n", NEAREST_ORDER[0]);
                for number in &NEAREST_ORDER[1..] {
                    text.push_str(&format!(
                        "if abs(middle - near[{number}]) < abs(middle - nearest) {{ nearest = near[{number}]; }}\n"
                    ));
                }
                text + "return nearest;"
            }
            11 | 12 => "let straight = near[1] + near[3] + near[4] + near[6];
return mean(4.0 * middle + straight + sum, 1.0 / 16.0);"
                .to_owned(),
            13 | 14 => format!(
                "if at.y % 2 != {} {{ return middle; }}
let line = slope(near);
return mean(near[line] + near[7 - line], 0.5);",
                self.mode - 13
            ),
            15 | 16 => format!(
                "if at.y % 2 != {} {{ return middle; }}
let line = slope(near);
let average = mean(near[1] + near[6] + sum - near[3] - near[4], 0.125);
return limit(average, range_of(near[line], near[7 - line]));",
                self.mode - 15
            ),
            17 => "return limit(middle, common_range(lines(near)));".to_owned(),
            18 => "return limit(middle, line_of_nearest_ends(middle, lines(near)));".to_owned(),
            19 => "return mean(sum, 0.125);".to_owned(),
            20 => "return (sum + middle) / 9.0;".to_owned(),
            21 | 22 => format!(
                "let halves = 0.5 * vec4(
    near[0] + near[7], near[1] + near[6], near[2] + near[5], near[3] + near[4]);
let down = select(halves, {}(halves), IS_INTEGER);
let up = select(halves, ceil(halves), IS_INTEGER);
let low = min(min(down.x, down.y), min(down.z, down.w));
let high = max(max(up.x, up.y), max(up.z, up.w));
return limit(middle, Range(low, high));",
                if self.mode == 21 { "floor" } else { "ceil" }
            ),
            _ => format!(
                "var all = lines(near);
var down = 0.0;
var up = 0.0;
for (var line = 0; line < 4; line++) {{
    let contrast = all[line].high - all[line].low;
    let above = middle - all[line].high;
    let below = all[line].low - middle;
    down = max(down, min(above, contrast{0}));
    up = max(up, min(below, contrast{1}));
}}
return middle - down + up;",
                if self.mode == 23 { "" } else { " - above" },
                if self.mode == 23 { "" } else { " - below" },
            ),
        };
        let common = neighbours::text("frame0");
        format!(
            "{common}
fn slope(near: array<f32, 8>) -> i32 {{
    let diagonal = abs(near[0] - near[7]);
    let vertical = abs(near[1] - near[6]);
    let other = abs(near[2] - near[5]);
    let least = min(min(diagonal, vertical), other);
    if vertical == least {{ return 1; }}
    if other == least {{ return 2; }}
    return 0;
}}

fn made(at: vec2<i32>) -> f32 {{
    let middle = frame0(at);
    var near = around(at);
    let sum = near[0] + near[1] + near[2] + near[3] + near[4] + near[5] + near[6] + near[7];
{made}
}}
"
        )
    }
}
