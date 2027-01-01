//! `Scores`: how much each sample of a window counts for each other one, as a file works it out.

use super::super::builder::Reason;
use super::tables;
use super::view;
use super::view::Digit;
use super::view::Layout;
use super::view::Side;
use crate::weights::onnx::Table;

/// Samples that do not see each other have a score so far below the others that it counts for
/// nothing.
const UNSEEN: f32 = -50.0;

/// Some planes of a picture.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Planes {
    pub name: String,
    pub first: usize,
}

#[derive(Clone, Debug)]
pub(super) struct Scores {
    pub queries: Planes,
    pub keys: Planes,
    pub heads: usize,
    /// How many planes of both a head has.
    pub depth: usize,
    /// The sides of a window, across and down.
    pub window: [usize; 2],
    /// Those of the picture.
    pub size: [usize; 2],
    pub scale: f32,
    /// What is added for each head, sample and other sample. Empty if nothing is.
    pub added: Vec<f32>,
    /// Whether samples that were moved in from the other side of the picture do not see others.
    pub is_parted: bool,
    pub layout: Layout,
}

/// A pair of samples in a window.
#[derive(Clone, Copy)]
struct Pair {
    head: usize,
    to: [usize; 2],
    from: [usize; 2],
}

/// The sides of the scores for a picture with this layout, where each head has `depth` planes.
/// `None` if its last two sides are not the samples of a window and the planes of a head.
pub(super) fn layout(picture: &Layout, depth: usize) -> Option<(Layout, [usize; 2])> {
    let (planes, rest) = picture.axes.split_last()?;
    let (samples, before) = rest.split_last()?;
    if *planes != view::all(Side::Plane, depth) {
        return None;
    }
    let &[down, across] = samples.as_slice() else {
        return None;
    };
    let is_window = [down.side, across.side] == [Side::Down, Side::Across];
    if !is_window || [down.stride, across.stride] != [1, 1] {
        return None;
    }
    let of_heads = |digit: &Digit| match digit.side {
        Side::Plane => Digit::new(Side::Plane, digit.size, digit.stride / depth),
        _ => *digit,
    };
    let mut axes: Vec<Vec<Digit>> = before
        .iter()
        .map(|axis| axis.iter().map(of_heads).collect())
        .collect();
    axes.push(samples.clone());
    axes.push(vec![
        Digit::new(Side::FromDown, down.size, 1),
        Digit::new(Side::FromAcross, across.size, 1),
    ]);
    let roll = picture.roll;
    Some((Layout { axes, roll }, [across.size, down.size]))
}

impl Scores {
    fn place(&self, pair: Pair, shape: &[usize]) -> usize {
        self.layout.place_in(shape, |side| match side {
            Side::Plane => pair.head,
            Side::Down => pair.to[1],
            Side::Across => pair.to[0],
            Side::FromDown => pair.from[1],
            Side::FromAcross => pair.from[0],
        })
    }

    /// All pairs in the window that begins here, in the order of `added`.
    fn pairs(&self, heads: usize, start: [usize; 2]) -> impl Iterator<Item = Pair> {
        let [width, height] = self.window;
        let samples = width * height;
        (0..heads * samples * samples).map(move |number| {
            let (to, from) = (number / samples % samples, number % samples);
            Pair {
                head: number / samples / samples,
                to: [start[0] + to % width, start[1] + to / width],
                from: [from % width, from / width],
            }
        })
    }

    /// How many pairs have to be looked at to add a table, or more.
    pub(super) fn pairs_with(&self, table: &Table) -> usize {
        let samples = self.window[0] * self.window[1];
        let of_window = self.heads * samples * samples;
        // One with as few numbers can still say something for each window.
        if table.len() < samples * samples {
            return of_window;
        }
        let pixels = self.size[0].saturating_mul(self.size[1]);
        pixels.saturating_mul(samples * self.heads).max(of_window)
    }

    /// Adds a table. It says something for each pair in all windows, or which pairs see each other.
    pub(super) fn add(&mut self, table: &Table) -> Result<(), Reason> {
        let wrong = || {
            let shape = self.layout.shape();
            format!(
                "a table with the sides {:?} is added to {shape:?}",
                table.shape
            )
        };
        let more = self.layout.axes.len().checked_sub(table.shape.len());
        let mut shape = vec![1; more.ok_or_else(wrong)?];
        shape.extend(&table.shape);
        let sides = self.layout.shape().into_iter().zip(&shape);
        if sides
            .into_iter()
            .any(|(side, &other)| other != 1 && other != side)
        {
            return Err(wrong());
        }
        let numbers = table.floats()?;
        let [width, height] = self.window;
        let axes = self.layout.axes.iter().zip(&shape);
        let mut digits = axes
            .filter(|(_, side)| **side > 1)
            .flat_map(|(axis, _)| axis);
        let is_of_windows = digits.any(|digit| match digit.side {
            Side::Down => digit.stride >= height,
            Side::Across => digit.stride >= width,
            _ => false,
        });
        if is_of_windows {
            return self.part(numbers, &shape);
        }
        let pairs = self.pairs(self.heads, [0; 2]);
        let new: Vec<f32> = pairs
            .map(|pair| numbers[self.place(pair, &shape)])
            .collect();
        if self.added.is_empty() {
            self.added = new;
        } else {
            for (number, new) in self.added.iter_mut().zip(new) {
                *number += new;
            }
        }
        Ok(())
    }

    /// Checks that a table only parts samples that were moved in from the other side.
    fn part(&mut self, numbers: &[f32], shape: &[usize]) -> Result<(), Reason> {
        let is_moved = |at: usize, axis: usize| at + self.layout.roll[axis] >= self.size[axis];
        for top in (0..self.size[1]).step_by(self.window[1]) {
            for left in (0..self.size[0]).step_by(self.window[0]) {
                for pair in self.pairs(self.heads, [left, top]) {
                    let start = [left, top];
                    let sees = (0..2).all(|axis| {
                        is_moved(pair.to[axis], axis)
                            == is_moved(start[axis] + pair.from[axis], axis)
                    });
                    let number = numbers[self.place(pair, shape)];
                    let is_right = if sees {
                        number == 0.0
                    } else {
                        number <= UNSEEN
                    };
                    if !is_right {
                        return Err("its windows leave out other samples than those that come \
                                    from the other side"
                            .to_owned());
                    }
                }
            }
        }
        self.is_parted = true;
        Ok(())
    }

    /// Sets the scores of some pairs to a number. `is_set` is not 0 where the scores stay, if
    /// `is_kept`.
    pub(super) fn set(
        &mut self,
        is_set: &Table,
        number: &Table,
        is_kept: bool,
    ) -> Result<(), Reason> {
        let low = number.number().filter(|&number| number <= UNSEEN);
        let low = low.ok_or("it sets scores to something else than a low number")?;
        let (low, zero) = (tables::single(low), tables::single(0.0));
        let [one, other] = if is_kept {
            [&zero, &low]
        } else {
            [&low, &zero]
        };
        self.add(&is_set.chosen(one, other)?)
    }

    /// Multiplies all scores. What was added before counts that often too.
    pub(super) fn multiply(&mut self, number: f32) {
        self.scale *= number;
        for added in &mut self.added {
            *added *= number;
        }
    }
}
