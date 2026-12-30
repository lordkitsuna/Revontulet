//! Adding up differences along lines, on which the eye finds them best.

use std::collections::BTreeMap;
use std::fmt::Write as _;

/// How far lines reach.
const REACH: usize = 4;

/// A line through a sample.
struct Line {
    /// How often it counts.
    count: f32,
    /// Half of the places on it, as steps across and down. The others are on the other side.
    half: &'static [[i32; 2]],
}

const fn line(count: f32, half: &'static [[i32; 2]]) -> Line {
    Line { count, half }
}

/// Lines with gaps, for all but the finest detail.
const COARSE: [Line; 16] = [
    line(1.0, &[[4, 0], [2, 0]]),
    line(1.0, &[[0, 4], [0, 2]]),
    line(1.0, &[[3, 3], [2, 2]]),
    line(1.0, &[[-3, 3], [-2, 2]]),
    line(1.0, &[[-1, 4], [-1, 2]]),
    line(1.0, &[[1, 4], [1, 2]]),
    line(1.0, &[[4, 1], [2, 1]]),
    line(1.0, &[[4, -1], [2, -1]]),
    line(1.0, &[[2, 3], [1, 2]]),
    line(1.0, &[[-2, 3], [-1, 2]]),
    line(1.0, &[[3, 2], [2, 1]]),
    line(1.0, &[[3, -2], [2, -1]]),
    line(1.0, &[[4, -2], [2, -1]]),
    line(1.0, &[[4, 2], [2, 1]]),
    line(1.0, &[[2, 4], [1, 2]]),
    line(1.0, &[[-2, 4], [-1, 2]]),
];

/// Lines for the finest detail. The original has four of them twice.
const FINE: [Line; 12] = [
    line(1.0, &[[4, 0], [3, 0], [2, 0], [1, 0]]),
    line(1.0, &[[0, 4], [0, 3], [0, 2], [0, 1]]),
    line(1.0, &[[3, 3], [2, 2], [1, 1]]),
    line(1.0, &[[-3, 3], [-2, 2], [-1, 1]]),
    line(2.0, &[[-1, 4], [-1, 3], [-1, 2], [0, 1]]),
    line(2.0, &[[1, 4], [1, 3], [1, 2], [0, 1]]),
    line(2.0, &[[4, 1], [3, 1], [2, 1], [1, 0]]),
    line(2.0, &[[4, -1], [3, -1], [2, -1], [1, 0]]),
    line(1.0, &[[2, 3], [1, 2], [1, 1]]),
    line(1.0, &[[-2, 3], [-1, 2], [-1, 1]]),
    line(1.0, &[[3, 2], [2, 1], [1, 1]]),
    line(1.0, &[[3, -2], [2, -1], [1, -1]]),
];

/// Which lines to take.
#[derive(Clone, Copy)]
pub(super) enum Lines {
    Coarse,
    Fine,
}

impl Lines {
    fn all(self) -> &'static [Line] {
        match self {
            Self::Coarse => &COARSE,
            Self::Fine => &FINE,
        }
    }

    /// Adds the squared sums along all lines through each sample to `total`. Beyond the edges
    /// there is nothing.
    pub(super) fn add_squares(self, plane: &[f32], width: usize, total: &mut [f32]) {
        let padded_width = width + 2 * REACH;
        let height = plane.len() / width;
        let mut padded = vec![0.0; padded_width * (height + 2 * REACH)];
        let rows = padded.chunks_exact_mut(padded_width).skip(REACH);
        for (to, from) in rows.zip(plane.chunks_exact(width)) {
            to[REACH..][..width].copy_from_slice(from);
        }
        for line in self.all() {
            for (y, total) in total.chunks_exact_mut(width).enumerate() {
                for (x, total) in total.iter_mut().enumerate() {
                    let at = ((y + REACH) * padded_width + x + REACH) as isize;
                    let mut sum = padded[at as usize];
                    for [across, down] in line.half {
                        let step = *across as isize + *down as isize * padded_width as isize;
                        sum += padded[(at + step) as usize] + padded[(at - step) as usize];
                    }
                    *total += line.count * sum * sum;
                }
            }
        }
    }

    /// The shader that does the same for four planes at once, each in one number of `source`.
    pub(super) fn shader(self) -> String {
        let mut names = BTreeMap::new();
        let mut reads = String::new();
        let mut sums = String::new();
        for line in self.all() {
            write!(sums, "    sum = centre").expect("a string takes all");
            for step in line.half {
                let number = names.len();
                let name = names.entry(*step).or_insert_with(|| {
                    let [across, down] = step;
                    writeln!(
                        reads,
                        "    let pair{number} = near(at + vec2({across}, {down})) \
                         + near(at - vec2({across}, {down}));"
                    )
                    .expect("a string takes all");
                    format!("pair{number}")
                });
                write!(sums, " + {name}").expect("a string takes all");
            }
            writeln!(sums, ";\n    total += {:?} * sum * sum;", line.count)
                .expect("a string takes all");
        }
        format!(
            "
fn near(at: vec2<i32>) -> vec4<f32> {{
    if any(at < vec2(0)) || any(at >= target_size()) {{
        return vec4(0.0);
    }}
    return source(at);
}}

fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let centre = source(at);
{reads}    var sum = vec4(0.0);
    var total = vec4(0.0);
{sums}    return vec4(dot(total, vec4(1.0)), 0.0, 0.0, 0.0);
}}
"
        )
    }
}
