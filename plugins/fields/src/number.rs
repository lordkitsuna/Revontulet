//! Calculating with samples exactly as the originals do: whole numbers for integer
//! formats, floats for floats.

use std::ops::Add;
use std::ops::Neg;
use std::ops::Sub;

use revontulet_api::Sample;

use crate::levels;

/// What the shaders need to do the same. `Number` is the type to calculate with.
pub(crate) fn text(is_integer: bool) -> &'static str {
    if is_integer {
        "
alias Number = i32;
const SCALE = 1;
fn half(number: Number) -> Number { return number >> 1u; }
fn unscaled(number: Number) -> Number { return number >> 13u; }
"
    } else {
        "
alias Number = f32;
const SCALE = 1.0 / 8192.0;
fn half(number: Number) -> Number { return number * 0.5; }
fn unscaled(number: Number) -> Number { return number; }
"
    }
}

/// A number to calculate with.
pub(crate) trait Number:
    Copy + Default + PartialOrd + Add<Output = Self> + Sub<Output = Self> + Neg<Output = Self>
{
    /// Half of it. Whole numbers are rounded down.
    fn half(self) -> Self;

    /// The mean. Whole numbers are rounded, and up if it is in the middle.
    fn mean(self, other: Self) -> Self;

    /// A cubic guess between rows, from the sum of the two next to it and the sum of those
    /// 3 away.
    fn cubic(near: Self, far: Self) -> Self;

    /// `factor` times this. Whole numbers get 8192 times as much, which
    /// [`unscaled`](Self::unscaled) undoes, so that they lose nothing in between.
    fn scaled(self, factor: i16) -> Self;

    fn unscaled(self) -> Self;

    fn least(self, other: Self) -> Self {
        if other < self { other } else { self }
    }

    fn most(self, other: Self) -> Self {
        if other > self { other } else { self }
    }

    /// How far it is from `other`.
    fn distance(self, other: Self) -> Self {
        (self - other).most(other - self)
    }

    fn held(self, lowest: Self, highest: Self) -> Self {
        self.most(lowest).least(highest)
    }
}

impl Number for i32 {
    fn half(self) -> Self {
        self >> 1
    }

    fn mean(self, other: Self) -> Self {
        (self + other + 1) >> 1
    }

    fn cubic(near: Self, far: Self) -> Self {
        (19 * near - 3 * far + 16) >> 5
    }

    fn scaled(self, factor: i16) -> Self {
        self * Self::from(factor)
    }

    fn unscaled(self) -> Self {
        self >> 13
    }
}

impl Number for f32 {
    fn half(self) -> Self {
        self * 0.5
    }

    fn mean(self, other: Self) -> Self {
        (self + other) * 0.5
    }

    fn cubic(near: Self, far: Self) -> Self {
        near * (19.0 / 32.0) - far * (3.0 / 32.0)
    }

    fn scaled(self, factor: i16) -> Self {
        self * (Self::from(factor) / 8192.0)
    }

    fn unscaled(self) -> Self {
        self
    }
}

/// A sample as a number and back.
pub(crate) trait Exact: Sample {
    type Number: Number;

    fn number(self) -> Self::Number;

    /// The sample as a whole number, as [`levels`] has it.
    fn level(self) -> i32;

    /// Holds whole numbers to the range from 0 to `most`.
    fn from_number(number: Self::Number, most: u16) -> Self;
}

impl Exact for u8 {
    type Number = i32;

    fn number(self) -> i32 {
        self.into()
    }

    fn level(self) -> i32 {
        self.into()
    }

    fn from_number(number: i32, _most: u16) -> Self {
        number.clamp(0, Self::MAX.into()) as Self
    }
}

impl Exact for u16 {
    type Number = i32;

    fn number(self) -> i32 {
        self.into()
    }

    fn level(self) -> i32 {
        self.into()
    }

    fn from_number(number: i32, most: u16) -> Self {
        number.clamp(0, most.into()) as Self
    }
}

impl Exact for f32 {
    type Number = Self;

    fn number(self) -> Self {
        self
    }

    fn level(self) -> i32 {
        levels::of_float(self)
    }

    fn from_number(number: Self, _most: u16) -> Self {
        number
    }
}
