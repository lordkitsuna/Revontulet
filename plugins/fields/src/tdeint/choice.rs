//! Where to take a missing sample from.

use revontulet_api::GpuShader;
use revontulet_api::SampleFormat;

use super::settings::CombMetric;
use super::settings::TdeintAgreement;
use crate::levels;
use crate::rows;
use crate::times::Moment;

/// How to choose.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Rules {
    /// How many fields in a row a sample has to stand still.
    pub length: usize,
    pub detects_motion: bool,
    pub agreement: TdeintAgreement,
    pub comb_threshold: Option<i32>,
    pub comb_metric: CombMetric,
}

/// The origin of a missing sample. The numbers are those in the shaders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Origin {
    /// The current frame, as it is.
    Current = 0,
    /// The frame that has the field before this moment.
    Earlier = 1,
    /// The mean of both.
    Mean = 2,
    /// The frame that has the field after this moment.
    Later = 3,
    /// The picture moves: the rows above and below, or the guide.
    New = 4,
}

/// Which marks to look at for a frame. Bit `i` of a sample's marks says whether it stands
/// still in frame `first + i` and the two after that.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Window {
    /// It can be before the clip.
    pub first: isize,
    /// How many bits come before those of the missing rows and of the others.
    missing_skips: u32,
    kept_skips: u32,
}

impl Window {
    pub(crate) fn new(length: usize, n: usize, moment: Moment) -> Self {
        let signed = |number: usize| isize::try_from(number).expect("clips are shorter");
        let earlier = match moment {
            Moment::First => signed(n) - 1,
            Moment::Second => signed(n),
        };
        let missing = earlier - signed((length - 2) / 2);
        let kept = signed(n) - signed((length - 1) / 2);
        let first = missing.min(kept);
        Self {
            first,
            missing_skips: u32::from(missing > first),
            kept_skips: u32::from(kept > first),
        }
    }

    /// The numbers that [`choices`] needs, in its order.
    pub(crate) fn numbers(self) -> [f32; 2] {
        [self.missing_skips as f32, self.kept_skips as f32]
    }
}

/// Marks of the missing rows and of the others in a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Counts {
    missing: usize,
    kept: usize,
}

impl Rules {
    /// How many marks each sample has, all from different frames.
    pub(crate) fn marks(self) -> usize {
        self.length - 2
    }

    fn counts(self) -> Counts {
        Counts {
            missing: (self.length - 2) / 2 * 2,
            kept: (self.length - 1) / 2 * 2 - 1,
        }
    }

    /// Whether marks of the missing rows are the ones with even places in time.
    fn starts_with_missing(self) -> bool {
        self.length.is_multiple_of(2)
    }

    /// Chooses by the marks of a missing sample, and of those above and below it.
    pub(crate) fn origin(self, window: Window, above: u32, own: u32, below: u32) -> Origin {
        let counts = self.counts();
        let own = (own >> window.missing_skips) & ones(counts.missing);
        let half = counts.missing / 2;
        let near = 1 << (half - 2) | 1 << half | 1 << (half + 1);
        if own & near == 0 {
            return Origin::New;
        }
        let (even, odd) = if self.starts_with_missing() {
            (0, 1)
        } else {
            (1, 0)
        };
        let own = spread(own) << even;
        let [above, below] = [above, below].map(|marks| {
            let marks = (marks >> window.kept_skips) & ones(counts.kept);
            self.directions(own | spread(marks) << odd)
        });
        let (common, any) = (above & below, above | below);
        let across = if self.agreement == TdeintAgreement::Always {
            common
        } else {
            any
        };
        if across & ACROSS != 0 {
            Origin::Mean
        } else if common & BEFORE != 0 {
            Origin::Earlier
        } else if common & AFTER != 0 {
            Origin::Later
        } else if self.agreement == TdeintAgreement::Never && any == BEFORE {
            Origin::Earlier
        } else if self.agreement == TdeintAgreement::Never && any == AFTER {
            Origin::Later
        } else {
            Origin::New
        }
    }

    /// In which directions the picture stands still: with the marks of the first fields of
    /// the window, the last ones, or some between. As each mark covers three frames, four
    /// fewer marks than `length` cover that many fields.
    fn directions(self, marks: u32) -> u32 {
        let mut starts = marks;
        for step in 1..self.length - 4 {
            starts &= marks >> step;
        }
        let last = self.length - 1;
        let between = starts & ones(last) & !1;
        let (before, after) = (starts & 1, (starts >> last) & 1);
        before * BEFORE + u32::from(between != 0) * ACROSS + after * AFTER
    }

    /// Whether a sample is combed, given the rows from two above to two below. Always, if
    /// that does not matter.
    pub(crate) fn is_combed(self, rows: [i32; 5]) -> bool {
        let Some(limit) = self.comb_threshold else {
            return true;
        };
        match self.comb_metric {
            CombMetric::Shape => rows::is_combed(rows, limit),
            CombMetric::Product => {
                let [_, above, own, below, _] = rows;
                let (over, under) = (own - above, own - below);
                let product = held(over) * held(under);
                (over < 0) == (under < 0) && product > limit.unsigned_abs().pow(2)
            }
        }
    }
}

const BEFORE: u32 = 1;
const ACROSS: u32 = 2;
const AFTER: u32 = 4;

/// The lowest `count` bits.
fn ones(count: usize) -> u32 {
    (1 << count) - 1
}

/// How large a difference is, held so that the product of two fits.
fn held(difference: i32) -> u32 {
    difference.unsigned_abs().min(65_535)
}

/// Puts a 0 between all bits of a number of 16 bits.
fn spread(bits: u32) -> u32 {
    let mut bits = bits;
    bits = (bits | bits << 8) & 0x00ff_00ff;
    bits = (bits | bits << 4) & 0x0f0f_0f0f;
    bits = (bits | bits << 2) & 0x3333_3333;
    (bits | bits << 1) & 0x5555_5555
}

/// Collects the marks of a window: one source for each of its frames. The numbers `used0`
/// and so on are 1 for those that count and 0 for the others.
pub(crate) fn collected(marks: usize) -> GpuShader {
    use std::fmt::Write;

    let mut text = "fn pixel(at: vec2<i32>) -> f32 {\n    var bits = 0.0;\n".to_owned();
    for i in 0..marks {
        let value = 1_u32 << i;
        writeln!(
            text,
            "    if used{i}() > 0.0 {{ bits += {value}.0 * marks{i}(at); }}"
        )
        .expect("a string takes all text");
    }
    text.push_str("    return bits;\n}\n");
    let mut shader = GpuShader::new(text);
    for i in 0..marks {
        shader = shader
            .source(&format!("marks{i}"))
            .number(&format!("used{i}"));
    }
    shader
}

/// Gives the [`Origin`] of each missing sample, and 0 for the others.
pub(crate) fn choices(sample: SampleFormat, rules: Rules) -> GpuShader {
    let counts = rules.counts();
    let half = counts.missing / 2;
    let (even, odd) = if rules.starts_with_missing() {
        (0, 1)
    } else {
        (1, 0)
    };
    let threshold = rules.comb_threshold.unwrap_or(0);
    let text = format!(
        "{}{}
const AGREES_ALWAYS = {};
const AGREES_NEVER = {};
const LIMIT = {threshold};
fn spread(marks: u32) -> u32 {{
    var bits = marks;
    bits = (bits | (bits << 8u)) & 0x00ff00ffu;
    bits = (bits | (bits << 4u)) & 0x0f0f0f0fu;
    bits = (bits | (bits << 2u)) & 0x33333333u;
    return (bits | (bits << 1u)) & 0x55555555u;
}}
fn directions(marks: u32) -> u32 {{
    var starts = marks;
    for (var step = 1u; step < {run}u; step++) {{ starts &= marks >> step; }}
    let between = starts & {between}u;
    return (starts & 1u) | select(0u, {ACROSS}u, between != 0u) | (((starts >> {last}u) & 1u) * {AFTER}u);
}}
fn kept_marks(at: vec2<i32>, distance: i32) -> u32 {{
    let row = mirrored(at.y, distance, target_size().y);
    return (u32(marks(vec2(at.x, row))) >> u32(kept_skips())) & {kept_ones}u;
}}
fn origin(at: vec2<i32>) -> f32 {{
    let own = (u32(marks(at)) >> u32(missing_skips())) & {missing_ones}u;
    if (own & {near}u) == 0u {{ return 4.0; }}
    let spread_own = spread(own) << {even}u;
    let above = directions(spread_own | (spread(kept_marks(at, -1)) << {odd}u));
    let below = directions(spread_own | (spread(kept_marks(at, 1)) << {odd}u));
    let both = above & below;
    let any = above | below;
    if (select(any, both, AGREES_ALWAYS) & {ACROSS}u) != 0u {{ return 2.0; }}
    if (both & {BEFORE}u) != 0u {{ return 1.0; }}
    if (both & {AFTER}u) != 0u {{ return 3.0; }}
    if AGREES_NEVER && any == {BEFORE}u {{ return 1.0; }}
    if AGREES_NEVER && any == {AFTER}u {{ return 3.0; }}
    return 4.0;
}}
fn row(at: vec2<i32>, distance: i32) -> i32 {{
    return level(current(vec2(at.x, mirrored(at.y, distance, target_size().y))));
}}
fn stands_out(at: vec2<i32>) -> bool {{
    let own = row(at, 0);
    let above = row(at, -1);
    let below = row(at, 1);
    if {is_shape} {{ return is_combed(row(at, -2) + row(at, 2), above, own, below, LIMIT); }}
    let over = own - above;
    let under = own - below;
    let product = u32(min(abs(over), 65535)) * u32(min(abs(under), 65535));
    return (over < 0) == (under < 0) && product > u32(LIMIT) * u32(LIMIT);
}}
fn pixel(at: vec2<i32>) -> f32 {{
    if (at.y & 1) != i32(missing()) {{ return 0.0; }}
    let found = {found};
    if found == 4.0 && {checks_combs} && !stands_out(at) {{ return 0.0; }}
    return found;
}}
",
        levels::text(sample),
        rows::TEXT,
        rules.agreement == TdeintAgreement::Always,
        rules.agreement == TdeintAgreement::Never,
        run = rules.length - 4,
        last = rules.length - 1,
        between = ones(rules.length - 1) & !1,
        kept_ones = ones(counts.kept),
        missing_ones = ones(counts.missing),
        near = 1 << (half - 2) | 1 << half | 1 << (half + 1),
        is_shape = rules.comb_metric == CombMetric::Shape,
        found = if rules.detects_motion { "origin(at)" } else { "4.0" },
        checks_combs = rules.comb_threshold.is_some(),
    );
    GpuShader::new(text)
        .source("marks")
        .source("current")
        .number("missing")
        .number("missing_skips")
        .number("kept_skips")
}

/// Widens what moves to the left and right.
pub(crate) fn widened() -> GpuShader {
    let text = "
fn pixel(at: vec2<i32>) -> f32 {
    if (at.y & 1) != i32(missing()) { return 0.0; }
    let by = i32(distance());
    for (var x = at.x - by; x <= at.x + by; x++) {
        if choices(vec2(x, at.y)) == 4.0 { return 4.0; }
    }
    return choices(at);
}
";
    GpuShader::new(text)
        .source("choices")
        .number("missing")
        .number("distance")
}
