//! A formula as a list of steps.

use std::collections::HashMap;
use std::sync::Arc;

use super::formula::Formula;
use super::formula::Node;
use super::operation::One;
use super::operation::Operation;
use super::read::SampleRead;
use super::read::Source;

/// More would take long to compile.
const MAX_STEPS: usize = 4096;

/// How many samples the CPU makes at once.
pub(super) const RUN: usize = 64;

/// One number for each of a few samples of a row.
pub(super) type Numbers = [f32; RUN];

/// The steps come after those that they need. The last one makes the sample.
#[derive(Debug)]
pub(super) struct Program {
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct Step {
    pub operation: Operation,
    /// The numbers of the steps that it works with.
    pub parts: Vec<usize>,
}

/// Where the samples are that are made.
#[derive(Clone, Copy, Debug)]
pub(super) struct Place {
    /// Of the first one.
    pub column: usize,
    pub row: usize,
    pub width: usize,
    pub height: usize,
    pub frame: usize,
}

struct Builder {
    plane: usize,
    steps: Vec<Step>,
    /// The number of each step.
    known: HashMap<Step, usize>,
    /// The step of each part of the formula that was seen, by its address.
    seen: HashMap<*const Node, usize>,
}

impl Program {
    /// `plane` is the one to make. Fails with a reason.
    pub(super) fn new(formula: &Formula, plane: usize) -> Result<Self, String> {
        let mut builder = Builder {
            plane,
            steps: Vec::new(),
            known: HashMap::new(),
            seen: HashMap::new(),
        };
        let last = builder.add(formula)?;
        // Equal steps are made once, so the last one can be anywhere.
        builder.steps.truncate(last + 1);
        Ok(Self {
            steps: builder.steps,
        })
    }

    /// The planes that it reads, and how many rows below the one that is made. `None` is for any
    /// row.
    pub(super) fn reads(&self) -> impl Iterator<Item = (Source, Option<i32>)> {
        self.steps.iter().filter_map(|step| match step.operation {
            Operation::Read(read) => Some((read.source, Some(read.down))),
            Operation::ReadAt(read) => {
                let row = self.steps[step.parts[1]].operation;
                let down = (row == Operation::Row).then_some(read.down);
                Some((read.source, down))
            }
            _ => None,
        })
    }

    /// Makes a few samples of a row. `made` has room for each step, and the numbers that are
    /// read are there already, but for those of [`Operation::ReadAt`]. `read_at` gets these from
    /// columns and rows.
    pub(super) fn run(
        &self,
        place: Place,
        made: &mut [Numbers],
        read_at: impl Fn(SampleRead, [&Numbers; 2], &mut Numbers),
    ) {
        for (number, step) in self.steps.iter().enumerate() {
            let (before, rest) = made.split_at_mut(number);
            let made = &mut rest[0];
            let part = |part: usize| &before[step.parts[part]];
            match step.operation {
                Operation::Constant(bits) => made.fill(f32::from_bits(bits)),
                Operation::Read(_) => {}
                Operation::ReadAt(read) => read_at(read, [part(0), part(1)], made),
                Operation::Column => {
                    for (index, made) in made.iter_mut().enumerate() {
                        *made = (place.column + index) as f32;
                    }
                }
                Operation::Row => made.fill(place.row as f32),
                Operation::Width => made.fill(place.width as f32),
                Operation::Height => made.fill(place.height as f32),
                Operation::Frame => made.fill(place.frame as f32),
                Operation::One(one) => {
                    for (made, part) in made.iter_mut().zip(part(0)) {
                        *made = one.apply(*part);
                    }
                }
                Operation::Two(two) => {
                    let parts = part(0).iter().zip(part(1));
                    for (made, (one, other)) in made.iter_mut().zip(parts) {
                        *made = two.apply(*one, *other);
                    }
                }
                Operation::Choose => {
                    let parts = part(0).iter().zip(part(1)).zip(part(2));
                    for (made, ((condition, one), other)) in made.iter_mut().zip(parts) {
                        *made = if *condition != 0.0 { *one } else { *other };
                    }
                }
                Operation::TooLong => unreachable!("such formulas are refused"),
            }
        }
    }
}

impl Builder {
    /// Adds what a formula needs, and returns the number of its last step.
    fn add(&mut self, formula: &Formula) -> Result<usize, String> {
        let address = Arc::as_ptr(&formula.node);
        if let Some(&number) = self.seen.get(&address) {
            return Ok(number);
        }
        let mut parts = Vec::with_capacity(formula.node.parts.len());
        for part in &formula.node.parts {
            parts.push(self.add(part)?);
        }
        let step = Step {
            operation: self.folded(formula.node.operation, &parts)?,
            parts,
        };
        let number = self.number(step)?;
        self.seen.insert(address, number);
        Ok(number)
    }

    /// Makes what is the same for all samples now. A shader's compiler would do that too, but
    /// refuses some of it.
    fn folded(&self, operation: Operation, parts: &[usize]) -> Result<Operation, String> {
        let constant = |part: usize| match self.steps[parts[part]].operation {
            Operation::Constant(bits) => Some(f32::from_bits(bits)),
            _ => None,
        };
        let made = match operation {
            Operation::TooLong => {
                return Err("it has more than 1000 operations in a row".to_owned());
            }
            Operation::Constant(bits) => Some(f32::from_bits(bits)),
            // What is true or not is no number in a shader.
            Operation::One(One::Not) => None,
            Operation::Two(two) if two.is_condition() => None,
            Operation::One(one) => constant(0).map(|part| one.apply(part)),
            Operation::Two(two) => match (constant(0), constant(1)) {
                (Some(one), Some(other)) => Some(two.apply(one, other)),
                _ => None,
            },
            _ => None,
        };
        match made {
            None => Ok(self.in_plane(operation)),
            Some(made) if made.is_finite() => Ok(Operation::Constant(made.to_bits())),
            Some(made) => Err(format!("a number in it is {made}")),
        }
    }

    /// Says which plane is read, so that no other step reads the same by another name.
    fn in_plane(&self, operation: Operation) -> Operation {
        match operation {
            Operation::Read(mut read) => {
                read.source.plane.get_or_insert(self.plane);
                Operation::Read(read)
            }
            Operation::ReadAt(mut read) => {
                read.source.plane.get_or_insert(self.plane);
                Operation::ReadAt(read)
            }
            other => other,
        }
    }

    fn number(&mut self, mut step: Step) -> Result<usize, String> {
        if let Operation::Constant(_) = step.operation {
            step.parts.clear();
        }
        if let Some(&number) = self.known.get(&step) {
            return Ok(number);
        }
        if self.steps.len() == MAX_STEPS {
            return Err(format!("it has more than {MAX_STEPS} operations"));
        }
        self.steps.push(step.clone());
        self.known.insert(step, self.steps.len() - 1);
        Ok(self.steps.len() - 1)
    }
}
