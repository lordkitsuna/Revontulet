//! The modes of `repair`.

use revontulet_api::Clip;
use revontulet_api::Result;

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
use crate::remove_grain;

const MODES: u8 = 24;

/// The order in which `10` prefers samples that are equally near. 8 is the one
/// in the middle.
const NEAREST_ORDER: [usize; 9] = [6, 7, 5, 1, 2, 0, 4, 8, 3];

struct Repair {
    mode: u8,
}

pub(crate) fn repair(clip: Clip, reference: Clip, modes: &[u8]) -> Result<Clip> {
    const NAME: &str = "repair";
    let mut rules: Vec<Option<Box<dyn Rule>>> = Vec::new();
    for mode in remove_grain::plane_modes(NAME, &clip, modes, MODES)? {
        rules.push(match mode {
            0 => None,
            _ => Some(Box::new(Repair { mode })),
        });
    }
    let parts = Parts {
        name: NAME,
        others: &["reference"],
        sources: vec![
            SourceFrame::CURRENT,
            SourceFrame {
                input: 1,
                offset: 0,
            },
        ],
        margin: Margin {
            columns: 1,
            rows: 1,
        },
        rows: Rows::Mixed,
        rules,
    };
    point_filter::apply(vec![clip, reference], parts)
}

/// The range of the sample with this rank among nine to the one with the same
/// rank from above.
fn ranked_with_middle(near: &[f32; 8], middle: f32, rank: usize) -> Range {
    let mut sorted = [middle; 9];
    sorted[..8].copy_from_slice(near);
    sorted.sort_by(f32::total_cmp);
    Range {
        low: sorted[rank],
        high: sorted[8 - rank],
    }
}

/// How far `value` may move, for modes 19 to 24.
fn reach(mode: u8, value: f32, near: &[f32; 8], lines: &[Range; 4]) -> f32 {
    let mut distances = near.map(|other| (value - other).abs());
    distances.sort_by(f32::total_cmp);
    match mode {
        19 | 22 => distances[0],
        20 | 23 => distances[1],
        _ => lines
            .iter()
            .map(|line| (line.high - value).max(value - line.low))
            .fold(f32::MAX, f32::min),
    }
}

fn within(value: f32, middle: f32, reach: f32) -> f32 {
    let range = Range {
        low: middle - reach,
        high: middle + reach,
    };
    range.limit(value)
}

impl Rule for Repair {
    fn made(&self, near: &Near<'_>) -> f32 {
        let value = near.current();
        let middle = near.at(1, 0, 0);
        let near = neighbours::around(near, 1);
        let lines = neighbours::lines(&near);
        let range = match self.mode {
            1 | 11 => ranked_with_middle(&near, middle, 0),
            2..=4 => ranked_with_middle(&near, middle, usize::from(self.mode) - 1),
            5..=9 => {
                let lines = lines.map(|line| line.with(middle));
                neighbours::best_line(value, &lines, remove_grain::line_cost(self.mode))
            }
            10 => {
                let all = |number: usize| near.get(number).copied().unwrap_or(middle);
                let mut nearest = all(NEAREST_ORDER[0]);
                for number in NEAREST_ORDER {
                    if (value - all(number)).abs() < (value - nearest).abs() {
                        nearest = all(number);
                    }
                }
                return nearest;
            }
            12..=14 => neighbours::ranked(&near, usize::from(self.mode) - 11).with(middle),
            15 | 16 => {
                let cost = remove_grain::line_cost(self.mode - 10);
                neighbours::best_line(middle, &lines, cost).with(middle)
            }
            17 => neighbours::common_range(&lines).with(middle),
            18 => neighbours::line_of_nearest_ends(middle, &lines).with(middle),
            19..=21 => return within(value, middle, reach(self.mode, middle, &near, &lines)),
            _ => return within(middle, value, reach(self.mode, value, &near, &lines)),
        };
        range.limit(value)
    }

    fn text(&self) -> String {
        let made = match self.mode {
            1 | 11 => "return limit(value, ranked_with_middle(near, middle, 0));".to_owned(),
            2..=4 => format!(
                "return limit(value, ranked_with_middle(near, middle, {}));",
                self.mode - 1
            ),
            5..=9 => {
                let LineCost { distance, contrast } = remove_grain::line_cost(self.mode);
                format!(
                    "var all = lines(near);
for (var line = 0; line < 4; line++) {{ all[line] = including(all[line], middle); }}
return limit(value, best_line(value, all, {distance:?}, {contrast:?}));"
                )
            }
            10 => {
                let name = |number: usize| match number {
                    8 => "middle".to_owned(),
                    _ => format!("near[{number}]"),
                };
                let mut text = format!("var nearest = {};\n", name(NEAREST_ORDER[0]));
                for number in &NEAREST_ORDER[1..] {
                    let other = name(*number);
                    text.push_str(&format!(
                        "if abs(value - {other}) < abs(value - nearest) {{ nearest = {other}; }}\n"
                    ));
                }
                text + "return nearest;"
            }
            12..=14 => format!(
                "return limit(value, including(ranked(near, {}), middle));",
                self.mode - 11
            ),
            15 | 16 => {
                let LineCost { distance, contrast } = remove_grain::line_cost(self.mode - 10);
                format!(
                    "let line = best_line(middle, lines(near), {distance:?}, {contrast:?});
return limit(value, including(line, middle));"
                )
            }
            17 => "return limit(value, including(common_range(lines(near)), middle));".to_owned(),
            18 => "let line = line_of_nearest_ends(middle, lines(near));
return limit(value, including(line, middle));"
                .to_owned(),
            19 => "return within(value, middle, nearest_two(middle, near).x);".to_owned(),
            20 => "return within(value, middle, nearest_two(middle, near).y);".to_owned(),
            21 => "return within(value, middle, line_reach(middle, near));".to_owned(),
            22 => "return within(middle, value, nearest_two(value, near).x);".to_owned(),
            23 => "return within(middle, value, nearest_two(value, near).y);".to_owned(),
            _ => "return within(middle, value, line_reach(value, near));".to_owned(),
        };
        let common = neighbours::text("frame1");
        format!(
            "{common}
fn ranked_with_middle(near: array<f32, 8>, middle: f32, rank: i32) -> Range {{
    // Sorting nine: where the middle goes among the sorted eight decides.
    let inner = ranked(near, rank);
    if rank == 0 {{ return including(inner, middle); }}
    let outer = ranked(near, rank - 1);
    return Range(limit(middle, Range(outer.low, inner.low)),
        limit(middle, Range(inner.high, outer.high)));
}}

/// The smallest two distances.
fn nearest_two(value: f32, around: array<f32, 8>) -> vec2<f32> {{
    var near = around;
    var least = vec2(abs(value - near[0]), abs(value - near[1]));
    least = vec2(min(least.x, least.y), max(least.x, least.y));
    for (var number = 2; number < 8; number++) {{
        let distance = abs(value - near[number]);
        least = vec2(min(least.x, distance), min(least.y, max(least.x, distance)));
    }}
    return least;
}}

fn line_reach(value: f32, near: array<f32, 8>) -> f32 {{
    var all = lines(near);
    var reach = max(all[0].high - value, value - all[0].low);
    for (var line = 1; line < 4; line++) {{
        reach = min(reach, max(all[line].high - value, value - all[line].low));
    }}
    return reach;
}}

fn within(value: f32, middle: f32, reach: f32) -> f32 {{
    return limit(value, Range(middle - reach, middle + reach));
}}

fn made(at: vec2<i32>) -> f32 {{
    let value = frame0(at);
    let middle = frame1(at);
    var near = around(at);
{made}
}}
"
        )
    }
}
