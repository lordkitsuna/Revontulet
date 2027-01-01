//! What a step of a formula does.

use super::read::SampleRead;

/// Calculations stay away from what the GPU leaves open, such as roots of negative numbers.
/// The CPU and the shader do the same about it, as long as no step gets infinite.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Operation {
    /// As the bits of a float, so that it can be compared.
    Constant(u32),
    Read(SampleRead),
    /// In the column and row that its parts say, and then as far away as the read says.
    ReadAt(SampleRead),
    Column,
    Row,
    Width,
    Height,
    Frame,
    One(One),
    Two(Two),
    /// The second if the first is true, or else the third.
    Choose,
    /// The formula is too long to be used.
    TooLong,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum One {
    Negative,
    Absolute,
    Root,
    Exponential,
    Logarithm,
    Sine,
    Cosine,
    Floor,
    Round,
    Truncate,
    Not,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Two {
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    Least,
    Most,
    Power,
    Above,
    AtLeast,
    Equal,
    And,
    Or,
}

/// For [`Two::Remainder`]. Divisions of a GPU are not exact, so there is none here: what is left is
/// made smaller by the divisor times a power of two, as in long division by hand. Each step is exact.
pub(super) const REMAINDER: &str = "
fn remainder(one: f32, other: f32) -> f32 {
    if other == 0.0 { return 0.0; }
    let divisor = abs(other);
    var left = abs(one);
    // No two floats are farther apart.
    let most = min(frexp(left).exp - frexp(divisor).exp, 254);
    for (var power = most; power >= 0; power--) {
        // At once, it could be more than `ldexp` takes.
        let part = ldexp(ldexp(divisor, power / 2), power - power / 2);
        if left >= part { left -= part; }
    }
    return select(left, -left, one < 0.0);
}

";

/// For [`Operation::ReadAt`]: the whole number that is nearest, or 0 for what is no number. That
/// is seen from the bits, as compilers take comparisons with it for granted.
pub(super) const NEAREST: &str = "
fn nearest(at: f32) -> i32 {
    let is_number = (bitcast<u32>(at) & 0x7fffffffu) <= 0x7f800000u;
    return i32(clamp(round(select(0.0, at, is_number)), -16777216.0, 16777216.0));
}

";

/// The largest number whose exponential is a float.
const MOST_EXPONENT: f32 = 88.0;

impl One {
    /// Conditions are 1 if true and 0 if not.
    pub(super) fn apply(self, one: f32) -> f32 {
        match self {
            Self::Negative => -one,
            Self::Absolute => one.abs(),
            Self::Root => one.max(0.0).sqrt(),
            Self::Exponential => one.min(MOST_EXPONENT).exp(),
            Self::Logarithm => one.max(f32::MIN_POSITIVE).ln(),
            Self::Sine => one.sin(),
            Self::Cosine => one.cos(),
            Self::Floor => one.floor(),
            Self::Round => one.round_ties_even(),
            Self::Truncate => one.trunc(),
            Self::Not => 1.0 - one,
        }
    }

    pub(super) fn text(self, one: &str) -> String {
        match self {
            Self::Negative => format!("-{one}"),
            Self::Absolute => format!("abs({one})"),
            Self::Root => format!("sqrt(max({one}, 0.0))"),
            Self::Exponential => format!("exp(min({one}, {MOST_EXPONENT:?}))"),
            Self::Logarithm => format!("log(max({one}, {:?}))", f32::MIN_POSITIVE),
            Self::Sine => format!("sin({one})"),
            Self::Cosine => format!("cos({one})"),
            Self::Floor => format!("floor({one})"),
            Self::Round => format!("round({one})"),
            Self::Truncate => format!("trunc({one})"),
            Self::Not => format!("!{one}"),
        }
    }
}

impl Two {
    /// Whether it says if something is true.
    pub(super) fn is_condition(self) -> bool {
        matches!(
            self,
            Self::Above | Self::AtLeast | Self::Equal | Self::And | Self::Or
        )
    }

    pub(super) fn apply(self, one: f32, other: f32) -> f32 {
        let number = |is_true: bool| if is_true { 1.0 } else { 0.0 };
        match self {
            Self::Add => one + other,
            Self::Subtract => one - other,
            Self::Multiply => one * other,
            Self::Divide | Self::Remainder if other == 0.0 => 0.0,
            Self::Divide => one / other,
            Self::Remainder => one % other,
            Self::Least => one.min(other),
            Self::Most => one.max(other),
            Self::Power if one <= 0.0 => 0.0,
            Self::Power => (one.ln() * other).min(MOST_EXPONENT).exp(),
            Self::Above => number(one > other),
            Self::AtLeast => number(one >= other),
            Self::Equal => number(one == other),
            Self::And => one * other,
            Self::Or => one.max(other),
        }
    }

    pub(super) fn text(self, one: &str, other: &str) -> String {
        match self {
            Self::Add => format!("{one} + {other}"),
            Self::Subtract => format!("{one} - {other}"),
            Self::Multiply => format!("{one} * {other}"),
            Self::Divide => {
                format!("select({one} / select({other}, 1.0, {other} == 0.0), 0.0, {other} == 0.0)")
            }
            Self::Remainder => format!("remainder({one}, {other})"),
            Self::Least => format!("min({one}, {other})"),
            Self::Most => format!("max({one}, {other})"),
            Self::Power => format!(
                "select(exp(min(log(max({one}, {:?})) * {other}, {MOST_EXPONENT:?})), 0.0, \
                 {one} <= 0.0)",
                f32::MIN_POSITIVE
            ),
            Self::Above => format!("{one} > {other}"),
            Self::AtLeast => format!("{one} >= {other}"),
            Self::Equal => format!("{one} == {other}"),
            Self::And => format!("{one} && {other}"),
            Self::Or => format!("{one} || {other}"),
        }
    }
}
