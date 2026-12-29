//! How steep a picture is, and in which direction. The operators are those of
//! TCanny by HolyWu (GPL-3.0-or-later).

use std::fmt::Arguments;

use crate::blur;
use crate::near::Near;
use crate::step_filter::Rule;

/// Which neighbours tell how steep a place is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum EdgeOperator {
    /// Only the four nearest: `op` 0 of TCanny.
    Simple,
    /// All eight, equally: 1.
    #[default]
    Prewitt,
    /// More from the nearest: 2.
    Sobel,
    /// Closer to equal in all directions: 3.
    Scharr,
    /// The same with other numbers: 4.
    Kroon,
    /// The strongest of eight directions: 5.
    Kirsch,
    /// The first derivative of a Gaussian over 24 neighbours, for edges in noise:
    /// 6.
    Fdog,
}

impl EdgeOperator {
    /// What the rows or columns across a direction weigh. As many samples count
    /// on each side as there are weights on each side of the middle.
    fn weights(self) -> &'static [f32] {
        match self {
            Self::Simple => &[0.0, 1.0, 0.0],
            Self::Prewitt => &[0.5, 0.5, 0.5],
            Self::Sobel => &[1.0, 2.0, 1.0],
            Self::Scharr => &[3.0, 10.0, 3.0],
            Self::Kroon => &[17.0, 61.0, 17.0],
            Self::Fdog => &[1.0, 2.0, 3.0, 2.0, 1.0],
            // It has no two directions.
            Self::Kirsch => &[],
        }
    }
}

/// The eight neighbours, clockwise from the top left.
const RING: [(i8, i8); 8] = [
    (-1, -1),
    (0, -1),
    (1, -1),
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
];

/// Slopes at which directions are rounded: the tangents of 22.5 and 67.5 degrees.
const FLAT: f32 = 0.414_213_57;
const STEEP: f32 = 2.414_213_7;

/// What a [`Gradient`] makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Made {
    /// How steep it is.
    Slope,
    /// In which direction: 0 is right, 1 up and right, 2 up, 3 up and left.
    Direction,
}

/// Compares the samples of source 0 on both sides of a place.
pub(crate) struct Gradient {
    pub operator: EdgeOperator,
    pub scale: f32,
    pub made: Made,
    /// Slopes are held to this. Integer formats do that anyway.
    pub most: Option<f32>,
}

impl Gradient {
    fn held(&self, slope: f32) -> f32 {
        self.most.map_or(slope, |most| slope.min(most))
    }

    fn slopes(&self, at: impl Fn(isize, isize) -> f32) -> (f32, f32) {
        let weights = self.operator.weights();
        let reach = (weights.len() / 2).cast_signed();
        let (mut right, mut up) = (0.0, 0.0);
        for (across, weight) in (-reach..).zip(weights) {
            for step in 1..=reach {
                right += (at(step, across) - at(-step, across)) * weight;
                up += (at(across, -step) - at(across, step)) * weight;
            }
        }
        (right * self.scale, up * self.scale)
    }

    fn strongest(&self, at: impl Fn(isize, isize) -> f32) -> f32 {
        let ring = RING.map(|(x, y)| at(x.into(), y.into()));
        let sum: f32 = ring.iter().sum();
        let mut strongest = 0.0_f32;
        for first in 0..ring.len() {
            // 5 for three in a row, and -3 for the others.
            let three = ring[first] + ring[(first + 1) % 8] + ring[(first + 2) % 8];
            strongest = strongest.max((8.0 * three - 3.0 * sum).abs());
        }
        strongest * self.scale
    }
}

impl Rule for Gradient {
    fn made(&self, near: &Near<'_>) -> f32 {
        let size = near.sources[0].size;
        let at = |right: isize, down: isize| {
            let x = blur::mirrored(near.x.cast_signed() + right, size.width);
            let y = blur::mirrored(near.y.cast_signed() + down, size.height);
            near.sample(0, x, y)
        };
        if self.operator == EdgeOperator::Kirsch {
            return self.held(self.strongest(at));
        }
        let (right, up) = self.slopes(at);
        match self.made {
            Made::Slope => self.held((right * right + up * up).sqrt()),
            Made::Direction if up.abs() <= FLAT * right.abs() => 0.0,
            Made::Direction if up.abs() >= STEEP * right.abs() => 2.0,
            Made::Direction if (up > 0.0) == (right > 0.0) => 1.0,
            Made::Direction => 3.0,
        }
    }

    fn text(&self) -> String {
        use std::fmt::Write;
        let mut text = format!("{}const SCALE = {:?};\n", blur::MIRROR_TEXT, self.scale);
        let held = match self.most {
            Some(most) => format!("min(slope, {most:?})"),
            None => "slope".to_owned(),
        };
        text += &format!("fn held(slope: f32) -> f32 {{ return {held}; }}\n");
        text += "fn pixel(at: vec2<i32>) -> f32 {\n";
        let mut add = |line: Arguments<'_>| {
            writeln!(text, "    {line}").expect("writing to a string cannot fail");
        };
        if self.operator == EdgeOperator::Kirsch {
            for (number, (x, y)) in RING.iter().enumerate() {
                add(format_args!("let n{number} = mirror(at + vec2({x}, {y}));"));
            }
            add(format_args!(
                "let sum = n0 + n1 + n2 + n3 + n4 + n5 + n6 + n7;"
            ));
            add(format_args!("var strongest = 0.0;"));
            for first in 0..RING.len() {
                let (second, third) = ((first + 1) % 8, (first + 2) % 8);
                add(format_args!(
                    "strongest = max(strongest, \
                     abs(8.0 * (n{first} + n{second} + n{third}) - 3.0 * sum));"
                ));
            }
            add(format_args!("return held(strongest * SCALE);"));
            return text + "}\n";
        }
        let weights = self.operator.weights();
        let reach = (weights.len() / 2).cast_signed();
        add(format_args!("var right = 0.0;"));
        add(format_args!("var up = 0.0;"));
        for (across, weight) in (-reach..).zip(weights) {
            for step in 1..=reach {
                add(format_args!(
                    "right += (mirror(at + vec2({step}, {across})) \
                     - mirror(at + vec2(-{step}, {across}))) * {weight:?};"
                ));
                add(format_args!(
                    "up += (mirror(at + vec2({across}, -{step})) \
                     - mirror(at + vec2({across}, {step}))) * {weight:?};"
                ));
            }
        }
        add(format_args!("right *= SCALE;"));
        add(format_args!("up *= SCALE;"));
        match self.made {
            Made::Slope => add(format_args!("return held(sqrt(right * right + up * up));")),
            Made::Direction => {
                add(format_args!(
                    "if abs(up) <= {FLAT:?} * abs(right) {{ return 0.0; }}"
                ));
                add(format_args!(
                    "if abs(up) >= {STEEP:?} * abs(right) {{ return 2.0; }}"
                ));
                add(format_args!(
                    "return select(3.0, 1.0, (up > 0.0) == (right > 0.0));"
                ));
            }
        }
        text + "}\n"
    }
}

/// Slopes count as equal if one is at least this share of the other. A sharp edge
/// has two equal slopes next to each other. Without this, rounding would decide
/// whether both stay, and CPUs and GPUs do not round alike.
const SAME: f32 = 0.99999;

/// Keeps slopes that are the steepest in their direction, and makes the others
/// 0. Source 0 has slopes, source 1 directions.
pub(crate) struct Ridges;

impl Rule for Ridges {
    fn made(&self, near: &Near<'_>) -> f32 {
        let size = near.sources[0].size;
        let (right, down) = match near.at(1, 0, 0) as u8 {
            0 => (1, 0),
            1 => (1, -1),
            2 => (0, -1),
            _ => (-1, -1),
        };
        let at = |right: isize, down: isize| {
            let x = blur::mirrored(near.x.cast_signed() + right, size.width);
            let y = blur::mirrored(near.y.cast_signed() + down, size.height);
            near.sample(0, x, y)
        };
        let slope = at(0, 0);
        if slope >= at(right, down).max(at(-right, -down)) * SAME {
            slope
        } else {
            0.0
        }
    }

    fn text(&self) -> String {
        format!(
            "{}
fn pixel(at: vec2<i32>) -> f32 {{
    var steps = array(vec2(1, 0), vec2(1, -1), vec2(0, -1), vec2(-1, -1));
    let step = steps[i32(source1(at))];
    let slope = source0(at);
    let most = max(mirror(at + step), mirror(at - step));
    return select(0.0, slope, slope >= most * {SAME:?});
}}
",
            blur::MIRROR_TEXT
        )
    }
}
