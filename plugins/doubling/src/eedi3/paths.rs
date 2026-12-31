//! The cheapest path of directions along a row.

use super::costs::Costs;

/// So many samples get their directions from one path. Then the first direction and all steps
/// from there on fit into four floats.
pub(super) const BLOCK: usize = 45;

/// So many samples before and after a block count too. On six real pictures, 0.02 % of the
/// samples or fewer changed by more than one step of 8-bit video against paths along whole rows.
/// With 64 it was 0.2 %.
pub(super) const MARGIN: usize = 96;

/// The direction for each sample, as how many samples it goes to the right in the row above.
pub(super) fn path(costs: &[i32], width: usize, settings: &Costs) -> Vec<i32> {
    let mut path = Vec::with_capacity(width);
    for first in (0..width).step_by(BLOCK) {
        block(costs, width, first, settings, &mut path);
    }
    path
}

fn block(costs: &[i32], width: usize, first: usize, settings: &Costs, path: &mut Vec<i32>) {
    let count = settings.directions();
    let from = first.saturating_sub(MARGIN);
    let to = (first + BLOCK - 1 + MARGIN).min(width - 1);
    let costs_at = |x: usize| &costs[x * count..][..count];
    let mut sums = costs_at(from).to_vec();
    let mut next = vec![0; count];
    // Which direction the cheapest path had before, for each sample and direction.
    let mut origins: Vec<usize> = Vec::with_capacity((to - from) * count);
    for x in from + 1..=to {
        for (number, (next, &cost)) in next.iter_mut().zip(costs_at(x)).enumerate() {
            let (mut least, mut origin) = (sums[number], number);
            // If they cost the same, the direction stays.
            if number > 0 && sums[number - 1] + settings.change < least {
                (least, origin) = (sums[number - 1] + settings.change, number - 1);
            }
            if number + 1 < count && sums[number + 1] + settings.change < least {
                (least, origin) = (sums[number + 1] + settings.change, number + 1);
            }
            *next = least + cost;
            origins.push(origin);
        }
        std::mem::swap(&mut sums, &mut next);
    }
    // As in the original, rows end straight.
    let mut number = if to == width - 1 {
        settings.distance
    } else {
        let least = sums.iter().enumerate().min_by_key(|&(_, sum)| *sum);
        least.expect("there are directions").0
    };
    let start = path.len();
    for x in (first..=to).rev() {
        if x < first + BLOCK {
            path.push(number.cast_signed() as i32 - settings.distance as i32);
        }
        if x > from {
            number = origins[(x - from - 1) * count + number];
        }
    }
    path[start..].reverse();
}
