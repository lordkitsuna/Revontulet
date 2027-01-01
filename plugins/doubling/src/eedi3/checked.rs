//! Making samples along directions, and checking those.

use super::settings::Eedi3DirectionCheck;
use super::settings::Eedi3Strictness;
use super::value::Value;
use crate::kept::Kept;

/// The sample so many to the right. Beyond the edges the last one repeats.
fn beside<T: Value>(row: &[T], x: usize, right: i32) -> f32 {
    let x = x.saturating_add_signed(right as isize);
    row[x.min(row.len() - 1)].value()
}

fn cubic(near: f32, far: f32) -> f32 {
    0.5625 * near - 0.0625 * far
}

/// The sample between the rows in this direction.
pub(super) fn along<T: Value>(rows: [&[T]; 4], x: usize, direction: i32) -> f32 {
    let [higher, above, below, lower] = rows;
    let near = beside(above, x, direction) + beside(below, x, -direction);
    let reach = 3 * direction.unsigned_abs() as usize;
    if x >= reach && x + reach < above.len() {
        let far = beside(higher, x, 3 * direction) + beside(lower, x, -3 * direction);
        cubic(near, far)
    } else {
        near * 0.5
    }
}

/// Parts of the guide are whole numbers of `2^14` to 1 for formats of whole numbers. Then the CPU
/// and the GPU mix the same. In floats a small difference could grow from round to round.
pub(super) const PART_BITS: u32 = 14;
pub(super) const WHOLE: f32 = (1 << PART_BITS) as f32;

/// The settings in steps of the sample format.
pub(super) struct Limits {
    pub strictness: Eedi3Strictness,
    pub difference: f32,
    pub change: f32,
    pub reach: f32,
}

impl Limits {
    pub(super) fn new(check: &Eedi3DirectionCheck, most: Option<u16>) -> Self {
        let step = most.map_or(1.0 / 255.0, |most| (f32::from(most) + 1.0) / 256.0);
        // So that neither they nor what is divided by them gets infinite.
        let limit = |limit: f32| (limit * step).clamp(1e-20, 1e30);
        Self {
            strictness: check.strictness,
            difference: limit(check.difference),
            change: limit(check.change),
            reach: check.reach,
        }
    }

    fn of_both(&self, above: f32, below: f32) -> f32 {
        match self.strictness {
            Eedi3Strictness::Least => above.min(below),
            Eedi3Strictness::Mean => (above + below) * 0.5,
            Eedi3Strictness::Most => above.max(below),
        }
    }

    /// How much of the guide a direction gets at least that reaches so far to the side.
    pub(super) fn steep(&self, reach: usize) -> f32 {
        ((self.reach - reach as f32) / self.reach).max(0.0)
    }

    /// Mixes whole numbers. `difference` and `change` are exact, and the products are rounded in
    /// the same way everywhere.
    fn mix_whole(&self, difference: f32, change: f32, reach: usize, [own, guide]: [f32; 2]) -> f32 {
        let part = (difference * (WHOLE / self.difference)).max(change * (WHOLE / self.change));
        let part = part.min(WHOLE).max((self.steep(reach) * WHOLE).floor()) as i32;
        let (own, guide) = (own as i32, guide as i32);
        let sum = ((1 << PART_BITS) - part) * own + part * guide;
        // The part is rounded down. So where the guide is larger, halves would be too.
        let missing = (guide - own).max(0);
        ((sum + missing + (1 << (PART_BITS - 1))) >> PART_BITS) as f32
    }

    fn mix_floats(
        &self,
        difference: f32,
        change: f32,
        reach: usize,
        [own, guide]: [f32; 2],
    ) -> f32 {
        let part = (difference / self.difference).max(change / self.change);
        let part = part.max(self.steep(reach)).min(1.0);
        (1.0 - part) * own + part * guide
    }

    /// Checks all missing rows but the first and the last. `first` are the samples without a
    /// check, and `made` those of the round before.
    pub(super) fn round<T: Value>(
        &self,
        kept: &Kept<'_, T>,
        directions: &[i32],
        first: &[f32],
        made: &[f32],
        most: Option<u16>,
    ) -> Vec<f32> {
        let (width, count) = (kept.rows[0].len(), kept.rows.len());
        let mut checked = first.to_vec();
        for missing in 1..count.saturating_sub(1) {
            let rows = kept.around(missing);
            let start = missing * width;
            let own = &first[start..][..width];
            let before = &made[start - width..][..width];
            let after = &first[start + width..][..width];
            for x in 0..width {
                let guide = match kept.guide.get(missing) {
                    Some(guide) => guide[x].value(),
                    None => T::made(along(rows, x, 0), most).value(),
                };
                let at = start + x;
                let direction = directions[at];
                let beside = [directions[at - width], directions[at + width]];
                let reach = direction.unsigned_abs() as usize;
                let is_alone = beside.iter().all(|other| other * direction < 0)
                    || beside.iter().all(|&other| other == 0);
                if direction == 0 || is_alone || x < reach || x + reach >= width {
                    checked[at] = guide;
                    continue;
                }
                let (right, left) = (
                    x.strict_add_signed(direction as isize),
                    x.strict_add_signed(-direction as isize),
                );
                let (above, below) = (rows[1], rows[2]);
                let upper = (before[right] + own[left]) * 0.5;
                let lower = (own[right] + after[left]) * 0.5;
                let near = above[right].value();
                let upper_change = (before[right] - near).abs() + (own[right] - near).abs();
                let near = below[left].value();
                let lower_change = (after[left] - near).abs() + (own[left] - near).abs();
                let (above, below) = (above[x].value(), below[x].value());
                let change = (own[x] - above).abs() + (own[x] - below).abs();
                let difference = self.of_both((upper - above).abs(), (lower - below).abs());
                let change =
                    self.of_both((upper_change - change).abs(), (lower_change - change).abs());
                let samples = [own[x], guide];
                checked[at] = if most.is_some() {
                    self.mix_whole(difference, change, reach, samples)
                } else {
                    self.mix_floats(difference, change, reach, samples)
                };
            }
        }
        checked
    }
}
