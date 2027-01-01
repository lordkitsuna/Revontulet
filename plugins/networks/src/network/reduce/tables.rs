//! Steps that only work with tables: what they make is known before any picture is there.

use super::super::builder::Reason;
use super::super::model;
use crate::weights::onnx::GraphStep;
use crate::weights::onnx::Numbers;
use crate::weights::onnx::Setting;
use crate::weights::onnx::Table;

/// More numbers than any table here has. Those that say which samples of a window see each other
/// are the largest.
const MOST_NUMBERS: usize = 1 << 24;

/// The numbers of ONNX for the types of tables.
const FLOATS: i64 = 1;
const WHOLES: [i64; 3] = [6, 7, 9];

/// Something that is done with two whole numbers, and the same with two others. `None` if it has no
/// result.
type Pair = (fn(i64, i64) -> Option<i64>, fn(f32, f32) -> f32);

fn count(shape: &[usize]) -> Result<usize, Reason> {
    let count = shape
        .iter()
        .try_fold(1_usize, |count, &side| count.checked_mul(side));
    count
        .filter(|&count| count <= MOST_NUMBERS)
        .ok_or_else(|| format!("a table with the sides {shape:?} is too large"))
}

pub(super) fn single(number: f32) -> Table {
    Table {
        shape: Vec::new(),
        numbers: Numbers::Floats(vec![number]),
    }
}

pub(super) fn row(numbers: impl IntoIterator<Item = usize>) -> Table {
    let numbers: Vec<i64> = numbers.into_iter().map(|number| number as i64).collect();
    Table {
        shape: vec![numbers.len()],
        numbers: Numbers::Wholes(numbers),
    }
}

/// Counts sides from the first. Negative numbers count from the last.
pub(super) fn axis(axis: i64, sides: usize) -> Result<usize, Reason> {
    let from_last = axis + i64::try_from(sides).unwrap_or(i64::MAX);
    usize::try_from(if axis < 0 { from_last } else { axis })
        .ok()
        .filter(|&axis| axis < sides)
        .ok_or_else(|| format!("there is no side {axis}"))
}

/// The sides that a step asks for: 0 stands for the old one, and -1 for what is left.
pub(super) fn asked(asked: &[i64], old: &[usize]) -> Result<Vec<usize>, Reason> {
    let wrong = || format!("the sides {old:?} do not become {asked:?}");
    let whole = count(old)?;
    let mut shape = Vec::new();
    let mut open = None;
    for (place, &side) in asked.iter().enumerate() {
        shape.push(match side {
            0 => *old.get(place).ok_or_else(wrong)?,
            -1 if open.replace(place).is_none() => 1,
            side => usize::try_from(side).map_err(|_| wrong())?,
        });
    }
    if let Some(open) = open {
        let others = count(&shape)?;
        shape[open] = whole.checked_div(others).ok_or_else(wrong)?;
    }
    if count(&shape)? == whole {
        Ok(shape)
    } else {
        Err(wrong())
    }
}

/// The sides without some of 1, or with some more.
pub(super) fn squeezed(
    kind: &str,
    axes: Option<&[i64]>,
    old: &[usize],
) -> Result<Vec<usize>, Reason> {
    let axes_of = |axes: &[i64], sides| -> Result<Vec<usize>, Reason> {
        axes.iter().map(|&one| axis(one, sides)).collect()
    };
    if kind == "Unsqueeze" {
        let axes = axes.ok_or("it does not say which sides it adds")?;
        let sides = old.len() + axes.len();
        let axes = axes_of(axes, sides)?;
        let mut rest = old.iter().copied();
        let side = |place| {
            if axes.contains(&place) {
                Some(1)
            } else {
                rest.next()
            }
        };
        return (0..sides)
            .map(side)
            .collect::<Option<Vec<usize>>>()
            .ok_or_else(|| "it adds a side twice".to_owned());
    }
    let axes = match axes {
        Some(axes) => axes_of(axes, old.len())?,
        None => (0..old.len()).filter(|&place| old[place] == 1).collect(),
    };
    if axes.iter().any(|&place| old[place] != 1) {
        return Err("it takes away a side that is not 1".to_owned());
    }
    let kept = old.iter().enumerate();
    let kept = kept.filter(|(place, _)| !axes.contains(place));
    Ok(kept.map(|(_, &side)| side).collect())
}

/// Which numbers of one side a slice takes: the first, how far it is to the next, and how many.
fn taken(start: i64, end: i64, step: i64, side: usize) -> Result<(i64, i64, usize), Reason> {
    let whole = i64::try_from(side).map_err(|_| "a side is too long")?;
    let place = |at: i64, least: i64, most: i64| {
        let at = if at < 0 { at.saturating_add(whole) } else { at };
        at.clamp(least, most)
    };
    let (start, end) = match step {
        1.. => (place(start, 0, whole), place(end, 0, whole)),
        // The end is before the first number if it is as far away as can be.
        i64::MIN..0 => (place(start, 0, whole - 1), place(end, -1, whole - 1)),
        0 => return Err("it does not move on".to_owned()),
    };
    let length = if step > 0 { end - start } else { start - end };
    let count = length.max(0).unsigned_abs().div_ceil(step.unsigned_abs());
    Ok((start, step, usize::try_from(count).unwrap_or_default()))
}

/// A slice along a side, in a list of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Cut {
    pub axis: usize,
    pub first: i64,
    pub step: i64,
    pub count: usize,
}

/// What a slice takes of a table with these sides. The inputs are those after the first.
pub(super) fn cuts(
    step: &GraphStep,
    inputs: &[Option<&Table>],
    shape: &[usize],
) -> Result<Vec<Cut>, Reason> {
    let numbers = |place: usize, name: &str| -> Result<Option<Vec<i64>>, Reason> {
        match inputs.get(place).copied().flatten() {
            Some(table) => Ok(Some(table.wholes()?.to_vec())),
            None => Ok(model::wholes(step, name)?.map(<[i64]>::to_vec)),
        }
    };
    let starts = numbers(0, "starts")?.ok_or("it has no start")?;
    let ends = numbers(1, "ends")?.ok_or("it has no end")?;
    let axes = numbers(2, "axes")?.unwrap_or_else(|| (0..).take(starts.len()).collect());
    let steps = numbers(3, "steps")?.unwrap_or_else(|| vec![1; starts.len()]);
    if [&ends, &axes, &steps]
        .iter()
        .any(|other| other.len() != starts.len())
    {
        return Err("its starts and ends do not fit each other".to_owned());
    }
    let mut cuts = Vec::new();
    for (place, &start) in starts.iter().enumerate() {
        let axis = axis(axes[place], shape.len())?;
        let (first, step, count) = taken(start, ends[place], steps[place], shape[axis])?;
        cuts.push(Cut {
            axis,
            first,
            step,
            count,
        });
    }
    Ok(cuts)
}

/// The sides of two tables together. Those of 1 count for all of the other.
fn together(one: &[usize], other: &[usize]) -> Result<Vec<usize>, Reason> {
    let sides = one.len().max(other.len());
    let side = |shape: &[usize], place: usize| {
        let before = sides - shape.len();
        place.checked_sub(before).map_or(1, |place| shape[place])
    };
    let side = |place| match (side(one, place), side(other, place)) {
        (one, other) if one == other || other == 1 => Ok(one),
        (1, other) => Ok(other),
        _ => Err(format!("the sides {one:?} and {other:?} do not fit")),
    };
    (0..sides).map(side).collect()
}

/// How far it is from one number to the next along each side.
fn strides(shape: &[usize]) -> Vec<usize> {
    let mut strides = vec![1; shape.len()];
    for place in (1..shape.len()).rev() {
        strides[place - 1] = strides[place] * shape[place];
    }
    strides
}

/// The places that a table with these sides has, each `strides` from the next one along a side.
fn places(shape: &[usize], first: i64, strides: &[i64]) -> Result<Vec<usize>, Reason> {
    let mut places = Vec::with_capacity(count(shape)?);
    places.push(first);
    for (&side, &stride) in shape.iter().zip(strides) {
        let mut next = Vec::with_capacity(places.len() * side);
        for place in places {
            next.extend((0..side as i64).map(|at| place + at * stride));
        }
        places = next;
    }
    let places = places.into_iter().map(usize::try_from);
    places
        .collect::<Result<_, _>>()
        .map_err(|_| "it reads before a table".to_owned())
}

impl Table {
    pub(super) fn wholes(&self) -> Result<&[i64], Reason> {
        match &self.numbers {
            Numbers::Wholes(numbers) => Ok(numbers),
            _ => Err("a table of it does not hold whole numbers".to_owned()),
        }
    }

    pub(super) fn floats(&self) -> Result<&[f32], Reason> {
        match &self.numbers {
            Numbers::Floats(numbers) => Ok(numbers),
            _ => Err("a table of it does not hold floats".to_owned()),
        }
    }

    /// The only number in it.
    pub(super) fn number(&self) -> Option<f32> {
        match &self.numbers {
            Numbers::Floats(numbers) if numbers.len() == 1 => Some(numbers[0]),
            _ => None,
        }
    }

    pub(super) fn len(&self) -> usize {
        match &self.numbers {
            Numbers::Floats(numbers) => numbers.len(),
            Numbers::Wholes(numbers) => numbers.len(),
            Numbers::Other(_) => 0,
        }
    }

    /// A table of these numbers of this one.
    fn picked(&self, shape: Vec<usize>, places: &[usize]) -> Result<Self, Reason> {
        fn picked<T: Copy>(numbers: &[T], places: &[usize]) -> Result<Vec<T>, Reason> {
            let picked = places.iter().map(|&place| numbers.get(place).copied());
            let picked: Option<Vec<T>> = picked.collect();
            picked.ok_or_else(|| "it reads behind a table".to_owned())
        }
        let numbers = match &self.numbers {
            Numbers::Floats(numbers) => Numbers::Floats(picked(numbers, places)?),
            Numbers::Wholes(numbers) => Numbers::Wholes(picked(numbers, places)?),
            Numbers::Other(kind) => return Err(format!("it reads numbers of type {kind}")),
        };
        Ok(Self { shape, numbers })
    }

    /// The same table for all of larger sides.
    fn spread(&self, shape: &[usize]) -> Result<Self, Reason> {
        if self.shape == shape {
            return Ok(self.clone());
        }
        let before = shape.len() - self.shape.len();
        let mut strides: Vec<i64> = vec![0; before];
        for (stride, &side) in self::strides(&self.shape).iter().zip(&self.shape) {
            strides.push(if side == 1 { 0 } else { *stride as i64 });
        }
        self.picked(shape.to_vec(), &places(shape, 0, &strides)?)
    }

    fn reshaped(&self, shape: Vec<usize>) -> Self {
        Self {
            shape,
            numbers: self.numbers.clone(),
        }
    }

    fn cut(&self, cuts: &[Cut]) -> Result<Self, Reason> {
        let mut shape = self.shape.clone();
        let mut first = 0;
        let mut strides: Vec<i64> = strides(&shape).iter().map(|&one| one as i64).collect();
        for cut in cuts {
            first += cut.first * strides[cut.axis];
            strides[cut.axis] = strides[cut.axis].saturating_mul(cut.step);
            shape[cut.axis] = cut.count;
        }
        if shape.contains(&0) {
            return self.picked(shape, &[]);
        }
        self.picked(shape.clone(), &places(&shape, first, &strides)?)
    }

    pub(super) fn turned(&self, order: &[usize]) -> Result<Self, Reason> {
        let mut sorted = order.to_vec();
        sorted.sort_unstable();
        if !sorted.into_iter().eq(0..self.shape.len()) {
            return Err(format!("it puts the sides in the order {order:?}"));
        }
        let strides = strides(&self.shape);
        let shape: Vec<usize> = order.iter().map(|&axis| self.shape[axis]).collect();
        let strides: Vec<i64> = order.iter().map(|&axis| strides[axis] as i64).collect();
        self.picked(shape.clone(), &places(&shape, 0, &strides)?)
    }

    fn paired(&self, other: &Self, (wholes, floats): Pair) -> Result<Self, Reason> {
        let shape = together(&self.shape, &other.shape)?;
        let (one, other) = (self.spread(&shape)?, other.spread(&shape)?);
        let numbers = match (one.numbers, other.numbers) {
            (Numbers::Floats(one), Numbers::Floats(other)) => {
                let pairs = one.into_iter().zip(other);
                Numbers::Floats(pairs.map(|(one, other)| floats(one, other)).collect())
            }
            (Numbers::Wholes(one), Numbers::Wholes(other)) => {
                let pairs = one.into_iter().zip(other);
                let made: Option<_> = pairs.map(|(one, other)| wholes(one, other)).collect();
                Numbers::Wholes(made.ok_or("it has no result")?)
            }
            _ => return Err("it mixes types of numbers".to_owned()),
        };
        Ok(Self { shape, numbers })
    }

    /// Whether the numbers of both are equal.
    fn equal(&self, other: &Self) -> Result<Self, Reason> {
        let shape = together(&self.shape, &other.shape)?;
        let (one, other) = (self.spread(&shape)?, other.spread(&shape)?);
        let equal: Vec<bool> = match (&one.numbers, &other.numbers) {
            (Numbers::Floats(one), Numbers::Floats(other)) => one
                .iter()
                .zip(other)
                .map(|(one, other)| one == other)
                .collect(),
            (Numbers::Wholes(one), Numbers::Wholes(other)) => one
                .iter()
                .zip(other)
                .map(|(one, other)| one == other)
                .collect(),
            _ => return Err("it mixes types of numbers".to_owned()),
        };
        let numbers = Numbers::Wholes(equal.into_iter().map(i64::from).collect());
        Ok(Self { shape, numbers })
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        reason = "this is what the step does"
    )]
    fn cast(&self, kind: i64) -> Result<Self, Reason> {
        let numbers = match &self.numbers {
            Numbers::Floats(numbers) if WHOLES.contains(&kind) => {
                let is_truth = kind == WHOLES[2];
                let whole = |number: &f32| match is_truth {
                    true => i64::from(*number != 0.0),
                    false => *number as i64,
                };
                Numbers::Wholes(numbers.iter().map(whole).collect())
            }
            Numbers::Wholes(numbers) if kind == WHOLES[2] => {
                Numbers::Wholes(numbers.iter().map(|&one| i64::from(one != 0)).collect())
            }
            Numbers::Wholes(numbers) if kind == FLOATS => {
                Numbers::Floats(numbers.iter().map(|&one| one as f32).collect())
            }
            Numbers::Floats(_) if kind == FLOATS => self.numbers.clone(),
            Numbers::Wholes(_) if WHOLES.contains(&kind) => self.numbers.clone(),
            _ => return Err(format!("it makes numbers of type {kind}")),
        };
        let shape = self.shape.clone();
        Ok(Self { shape, numbers })
    }

    fn joined(parts: &[&Self], axis: usize) -> Result<Self, Reason> {
        let first = parts.first().ok_or("it joins nothing")?;
        let mut shape = first.shape.clone();
        shape[axis] = 0;
        for part in parts {
            let mut others = part.shape.clone();
            let side = *others.get(axis).ok_or("its parts do not fit")?;
            others[axis] = shape[axis];
            if others != shape {
                return Err("its parts do not fit each other".to_owned());
            }
            shape[axis] += side;
        }
        count(&shape)?;
        let rows: usize = shape[..axis].iter().product();
        let mut floats = Vec::new();
        let mut wholes = Vec::new();
        for row in 0..rows {
            for part in parts {
                let size = part.len() / rows;
                let range = row * size..(row + 1) * size;
                match &part.numbers {
                    Numbers::Floats(numbers) => floats.extend_from_slice(&numbers[range]),
                    Numbers::Wholes(numbers) => wholes.extend_from_slice(&numbers[range]),
                    Numbers::Other(kind) => {
                        return Err(format!("it reads numbers of type {kind}"));
                    }
                }
            }
        }
        let numbers = match (floats.is_empty(), wholes.is_empty()) {
            (false, false) => return Err("it mixes types of numbers".to_owned()),
            (false, true) => Numbers::Floats(floats),
            _ => Numbers::Wholes(wholes),
        };
        Ok(Self { shape, numbers })
    }

    /// Numbers of `updates` go to where `places` says.
    fn scattered(&self, places: &Self, updates: &Self) -> Result<Self, Reason> {
        let wrong = || "its places do not fit the table".to_owned();
        let (&depth, rows) = places.shape.split_last().ok_or_else(wrong)?;
        if depth == 0 || depth > self.shape.len() {
            return Err(wrong());
        }
        let block: usize = self.shape[depth..].iter().product();
        let count: usize = rows.iter().product();
        if updates.len() != count * block {
            return Err(wrong());
        }
        // For each number, which one of both it comes from.
        let mut sources: Vec<Option<usize>> = vec![None; self.len()];
        for (row, place) in places.wholes()?.chunks_exact(depth).enumerate() {
            let mut at = 0;
            for (&place, &side) in place.iter().zip(&self.shape) {
                at = at * side + axis(place, side)?;
            }
            for inside in 0..block {
                sources[at * block + inside] = Some(row * block + inside);
            }
        }
        let numbers = match (&self.numbers, &updates.numbers) {
            (Numbers::Floats(old), Numbers::Floats(new)) => {
                let pairs = sources.iter().zip(old);
                Numbers::Floats(
                    pairs
                        .map(|(at, &old)| at.map_or(old, |at| new[at]))
                        .collect(),
                )
            }
            (Numbers::Wholes(old), Numbers::Wholes(new)) => {
                let pairs = sources.iter().zip(old);
                Numbers::Wholes(
                    pairs
                        .map(|(at, &old)| at.map_or(old, |at| new[at]))
                        .collect(),
                )
            }
            _ => return Err("it mixes types of numbers".to_owned()),
        };
        let shape = self.shape.clone();
        Ok(Self { shape, numbers })
    }

    /// Numbers of `one` where this is not 0, and of `other` elsewhere.
    pub(super) fn chosen(&self, one: &Self, other: &Self) -> Result<Self, Reason> {
        let shape = together(&together(&self.shape, &one.shape)?, &other.shape)?;
        let choice = self.spread(&shape)?;
        let (one, other) = (one.spread(&shape)?, other.spread(&shape)?);
        let choice = choice.wholes()?.iter();
        let numbers = match (&one.numbers, &other.numbers) {
            (Numbers::Floats(one), Numbers::Floats(other)) => {
                let pairs = choice.zip(one.iter().zip(other));
                let chosen = pairs.map(|(&is, (&one, &other))| if is != 0 { one } else { other });
                Numbers::Floats(chosen.collect())
            }
            (Numbers::Wholes(one), Numbers::Wholes(other)) => {
                let pairs = choice.zip(one.iter().zip(other));
                let chosen = pairs.map(|(&is, (&one, &other))| if is != 0 { one } else { other });
                Numbers::Wholes(chosen.collect())
            }
            _ => return Err("it mixes types of numbers".to_owned()),
        };
        Ok(Self { shape, numbers })
    }
}

/// A remainder with the sign of the divisor, or with that of the number.
fn remainder(number: i64, divisor: i64, is_of_number: bool) -> Option<i64> {
    let rest = number.checked_rem(divisor)?;
    let is_other = rest != 0 && (rest < 0) != (divisor < 0);
    Some(if is_other && !is_of_number {
        rest + divisor
    } else {
        rest
    })
}

/// Whole numbers from one to before another.
fn range(start: &[i64], end: &[i64], step: &[i64]) -> Result<Table, Reason> {
    let (&[start], &[end], &[step]) = (start, end, step) else {
        return Err("it does not count from one number to another".to_owned());
    };
    let length = if step < 0 {
        start.checked_sub(end)
    } else {
        end.checked_sub(start)
    };
    let count = length
        .and_then(|length| {
            length
                .max(0)
                .unsigned_abs()
                .checked_next_multiple_of(step.unsigned_abs())
        })
        .map(|length| length / step.unsigned_abs())
        .and_then(|count| usize::try_from(count).ok())
        .filter(|&count| count <= MOST_NUMBERS)
        .ok_or("it counts too far")?;
    let numbers = (0..count as i64).map(|at| start + at * step);
    Ok(Table {
        shape: vec![count],
        numbers: Numbers::Wholes(numbers.collect()),
    })
}

/// What a step makes, if all that it reads are tables.
pub(super) fn made(step: &GraphStep, inputs: &[Option<&Table>]) -> Result<Table, Reason> {
    let input = |place: usize| -> Result<&Table, Reason> {
        let input = inputs.get(place).copied().flatten();
        input.ok_or_else(|| "it reads too little".to_owned())
    };
    let pair = |pair: Pair| input(0)?.paired(input(1)?, pair);
    match step.kind.as_str() {
        "Constant" => model::constant(step),
        "Identity" => input(0).cloned(),
        "Shape" => Ok(row(input(0)?.shape.iter().copied())),
        "Add" => pair((i64::checked_add, |one, other| one + other)),
        "Sub" => pair((i64::checked_sub, |one, other| one - other)),
        "Mul" => pair((i64::checked_mul, |one, other| one * other)),
        "Div" => pair((i64::checked_div, |one, other| one / other)),
        "Mod" if model::whole(step, "fmod", 0)? == 0 => pair((
            |one, other| remainder(one, other, false),
            |one, other| one - (one / other).floor() * other,
        )),
        "Mod" => pair((
            |one, other| remainder(one, other, true),
            |one, other| one % other,
        )),
        "Neg" => {
            let minus = match &input(0)?.numbers {
                Numbers::Floats(_) => single(-1.0),
                _ => single(-1.0).cast(WHOLES[0])?,
            };
            minus.paired(input(0)?, (i64::checked_mul, |one, other| one * other))
        }
        "Equal" => input(0)?.equal(input(1)?),
        "Not" => input(0)?.equal(&Table {
            shape: Vec::new(),
            numbers: Numbers::Wholes(vec![0]),
        }),
        "Cast" => input(0)?.cast(model::whole(step, "to", 0)?),
        "Concat" => {
            let parts: Option<Vec<&Table>> = inputs.iter().copied().collect();
            let parts = parts.ok_or("it reads too little")?;
            let sides = parts.first().map_or(0, |part| part.shape.len());
            Table::joined(&parts, axis(model::whole(step, "axis", 0)?, sides)?)
        }
        "ConstantOfShape" => {
            let shape = input(0)?
                .wholes()?
                .iter()
                .map(|&side| usize::try_from(side));
            let shape: Result<Vec<usize>, _> = shape.collect();
            let shape = shape.map_err(|_| "it has a side below 0")?;
            match step.settings.get("value") {
                Some(Setting::Table(table)) => table.reshaped(Vec::new()).spread(&shape),
                None => single(0.0).spread(&shape),
                Some(_) => Err("it is filled with something else than a number".to_owned()),
            }
        }
        "Expand" => {
            let table = input(0)?;
            let asked = input(1)?
                .wholes()?
                .iter()
                .map(|&side| usize::try_from(side));
            let asked: Result<Vec<usize>, _> = asked.collect();
            let asked = asked.map_err(|_| "it has a side below 0")?;
            table.spread(&together(&table.shape, &asked)?)
        }
        "Gather" => {
            let (table, places) = (input(0)?, input(1)?);
            let axis = axis(model::whole(step, "axis", 0)?, table.shape.len())?;
            gathered(table, places, axis)
        }
        "Range" => range(
            input(0)?.wholes()?,
            input(1)?.wholes()?,
            input(2)?.wholes()?,
        ),
        "Reshape" => {
            let table = input(0)?;
            Ok(table.reshaped(asked(input(1)?.wholes()?, &table.shape)?))
        }
        "ScatterND" => input(0)?.scattered(input(1)?, input(2)?),
        "Slice" => {
            let table = input(0)?;
            table.cut(&cuts(step, &inputs[1..], &table.shape)?)
        }
        "Squeeze" | "Unsqueeze" => {
            let table = input(0)?;
            let axes = match inputs.get(1).copied().flatten() {
                Some(axes) => Some(axes.wholes()?),
                None => model::wholes(step, "axes")?,
            };
            Ok(table.reshaped(squeezed(&step.kind, axes, &table.shape)?))
        }
        "Transpose" => {
            let table = input(0)?;
            table.turned(&order(step, table.shape.len())?)
        }
        "Where" => input(0)?.chosen(input(1)?, input(2)?),
        _ => Err("it is not supported for tables".to_owned()),
    }
}

/// The order in which a step puts sides.
pub(super) fn order(step: &GraphStep, sides: usize) -> Result<Vec<usize>, Reason> {
    match model::wholes(step, "perm")? {
        Some(order) => order.iter().map(|&one| axis(one, sides)).collect(),
        None => Ok((0..sides).rev().collect()),
    }
}

fn gathered(table: &Table, places: &Table, axis: usize) -> Result<Table, Reason> {
    let side = table.shape[axis];
    let (before, behind) = (&table.shape[..axis], &table.shape[axis + 1..]);
    let shape = [before, &places.shape, behind].concat();
    let (rows, block): (usize, usize) = (before.iter().product(), behind.iter().product());
    let mut picked = Vec::with_capacity(count(&shape)?);
    let places = places
        .wholes()?
        .iter()
        .map(|&place| self::axis(place, side));
    let places = places.collect::<Result<Vec<_>, _>>()?;
    for row in 0..rows {
        for place in &places {
            let first = (row * side + place) * block;
            picked.extend(first..first + block);
        }
    }
    table.picked(shape, &picked)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wholes(shape: &[usize], numbers: &[i64]) -> Table {
        Table {
            shape: shape.to_vec(),
            numbers: Numbers::Wholes(numbers.to_vec()),
        }
    }

    fn step(kind: &str, settings: &[(&str, Setting)]) -> GraphStep {
        let settings = settings.iter().cloned();
        GraphStep {
            kind: kind.to_owned(),
            settings: settings
                .map(|(name, value)| (name.to_owned(), value))
                .collect(),
            ..GraphStep::default()
        }
    }

    fn run(kind: &str, settings: &[(&str, Setting)], inputs: &[Table]) -> Result<Table, Reason> {
        let inputs: Vec<_> = inputs.iter().map(Some).collect();
        made(&step(kind, settings), &inputs)
    }

    #[test]
    fn tables_become_others() {
        let six = wholes(&[2, 3], &[0, 1, 2, 3, 4, 5]);
        let row = |numbers: &[i64]| wholes(&[numbers.len()], numbers);
        let one = |number| wholes(&[], &[number]);
        let axis = |axis| ("axis", Setting::Whole(axis));
        let far = i64::MAX;
        let cases = [
            (
                run("Transpose", &[], std::slice::from_ref(&six)),
                wholes(&[3, 2], &[0, 3, 1, 4, 2, 5]),
            ),
            (
                run(
                    "Slice",
                    &[],
                    &[six.clone(), row(&[-2]), row(&[far]), row(&[1])],
                ),
                wholes(&[2, 2], &[1, 2, 4, 5]),
            ),
            (
                run(
                    "Slice",
                    &[],
                    &[six.clone(), row(&[-1]), row(&[-far]), row(&[0]), row(&[-1])],
                ),
                wholes(&[2, 3], &[3, 4, 5, 0, 1, 2]),
            ),
            (
                run("Gather", &[axis(1)], &[six.clone(), row(&[2, -3])]),
                wholes(&[2, 2], &[2, 0, 5, 3]),
            ),
            (
                run("Gather", &[axis(0)], &[six.clone(), one(1)]),
                row(&[3, 4, 5]),
            ),
            (
                run("Sub", &[], &[six.clone(), wholes(&[2, 1], &[1, 10])]),
                wholes(&[2, 3], &[-1, 0, 1, -7, -6, -5]),
            ),
            (run("Mod", &[], &[row(&[-3, 5]), one(4)]), row(&[1, 1])),
            (
                run(
                    "Mod",
                    &[("fmod", Setting::Whole(1))],
                    &[row(&[-3, 5]), one(4)],
                ),
                row(&[-3, 1]),
            ),
            (run("Neg", &[], &[row(&[-3, 5])]), row(&[3, -5])),
            (run("Not", &[], &[row(&[0, 1])]), row(&[1, 0])),
            (
                run("Range", &[], &[one(5), one(0), one(-2)]),
                row(&[5, 3, 1]),
            ),
            (
                run("Expand", &[], &[row(&[1, 2]), row(&[2, 1])]),
                wholes(&[2, 2], &[1, 2, 1, 2]),
            ),
            (
                run("Reshape", &[], &[six.clone(), row(&[0, -1, 1])]),
                wholes(&[2, 3, 1], &[0, 1, 2, 3, 4, 5]),
            ),
            (
                run(
                    "Concat",
                    &[axis(-1)],
                    &[six.clone(), wholes(&[2, 1], &[7, 8])],
                ),
                wholes(&[2, 4], &[0, 1, 2, 7, 3, 4, 5, 8]),
            ),
            (
                run(
                    "ScatterND",
                    &[],
                    &[
                        six.clone(),
                        wholes(&[1, 1], &[1]),
                        wholes(&[1, 3], &[7, 8, 9]),
                    ],
                ),
                wholes(&[2, 3], &[0, 1, 2, 7, 8, 9]),
            ),
            (
                run("Where", &[], &[row(&[1, 0, 1]), six.clone(), one(9)]),
                wholes(&[2, 3], &[0, 9, 2, 3, 9, 5]),
            ),
            (
                run("Unsqueeze", &[], &[row(&[4, 5]), row(&[0, -1])]),
                wholes(&[1, 2, 1], &[4, 5]),
            ),
            (
                run("Squeeze", &[], &[wholes(&[1, 2, 1], &[4, 5]), row(&[2])]),
                wholes(&[1, 2], &[4, 5]),
            ),
        ];
        for (number, (made, expected)) in cases.into_iter().enumerate() {
            assert_eq!(made, Ok(expected), "case {number}");
        }
    }

    /// Files can ask for anything.
    #[test]
    fn what_cannot_be_is_an_error() {
        let row = |numbers: &[i64]| wholes(&[numbers.len()], numbers);
        let one = |number| wholes(&[], &[number]);
        let far = i64::MAX;
        for (made, part) in [
            (run("Div", &[], &[row(&[1]), one(0)]), "no result"),
            (run("Mul", &[], &[row(&[far]), one(2)]), "no result"),
            (run("Range", &[], &[one(0), one(far), one(1)]), "too far"),
            (run("Range", &[], &[one(0), one(4), one(0)]), "too far"),
            (run("Range", &[], &[one(-far), one(far), one(1)]), "too far"),
            (
                run("ConstantOfShape", &[], &[row(&[1 << 20, 1 << 20])]),
                "too large",
            ),
            (run("Gather", &[], &[row(&[1]), one(1)]), "no side 1"),
            (run("Gather", &[], &[row(&[1]), one(i64::MIN)]), "no side"),
            (
                run(
                    "Slice",
                    &[],
                    &[row(&[1]), row(&[0]), row(&[1]), row(&[0]), row(&[0])],
                ),
                "does not move",
            ),
            (
                run("Reshape", &[], &[row(&[1, 2]), row(&[3])]),
                "do not become",
            ),
            (
                run("Reshape", &[], &[row(&[1]), row(&[-1, 0])]),
                "do not become",
            ),
            (run("Add", &[], &[row(&[1]), single(1.0)]), "mixes types"),
            (
                run("Add", &[], &[row(&[1, 2]), row(&[1, 2, 3])]),
                "do not fit",
            ),
            (run("Unsqueeze", &[], &[row(&[1]), row(&[0, 0])]), "twice"),
            (run("Concat", &[], &[one(1)]), "no side"),
            (run("Sin", &[], &[one(1)]), "not supported"),
        ] {
            let why = made.expect_err("it cannot be");
            assert!(why.contains(part), "{why}, not {part}");
        }
    }
}
