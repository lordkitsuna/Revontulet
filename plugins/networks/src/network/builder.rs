//! Putting a network together from the tables of a file.

use super::layer::Bend;
use super::layer::FOUR;
use super::layer::Kind;
use super::layer::Layer;
use super::operation::Form;
use super::operation::Operation;
use super::operation::Program;
use crate::NetworkWeights;
use crate::weights::Tensor;

/// More planes than any network here has.
const MOST_PLANES: usize = 1024;

/// Shaders get places as floats, which are exact up to here. These are 268 MB.
const MOST_FOURS: usize = 1 << 24;

/// Why weights do not fit a network.
pub(crate) type Reason = String;

pub(super) struct Builder<'weights> {
    file: &'weights NetworkWeights,
    used: usize,
    layers: Vec<Layer>,
    numbers: Vec<f32>,
    /// How many planes each picture has.
    planes: Vec<usize>,
}

/// What a layer has besides its table.
#[derive(Clone, Copy)]
pub(super) struct Step {
    pub kind: Kind,
    pub source: usize,
    pub added_before: Option<usize>,
    pub added_after: Option<usize>,
    pub bend: Bend,
}

impl Step {
    pub(super) fn new(kind: Kind, source: usize) -> Self {
        Self {
            kind,
            source,
            added_before: None,
            added_after: None,
            bend: Bend::Straight,
        }
    }
}

impl<'weights> Builder<'weights> {
    /// `planes` is how many the network gets.
    pub(super) fn new(file: &'weights NetworkWeights, planes: usize) -> Self {
        Self {
            file,
            used: 0,
            layers: Vec::new(),
            numbers: Vec::new(),
            planes: vec![planes],
        }
    }

    pub(super) fn has(&self, name: &str) -> bool {
        self.file.tensor(name).is_some()
    }

    /// Adds a layer with the table `name`, and returns the number of the picture that it makes.
    pub(super) fn add(
        &mut self,
        step: Step,
        name: &str,
        biases: Option<&str>,
    ) -> Result<usize, Reason> {
        let planes = self.planes[step.source];
        let table = self.table(name)?;
        let side = step.kind.window().sides[0];
        // The table of a layer that doubles has the planes of its source first.
        let (made, read) = match (step.kind, table.shape.as_slice()) {
            (Kind::Spread(_), &[read, made, rows, columns]) if [rows, columns] == [side; 2] => {
                (made, read)
            }
            (_, &[made, read, rows, columns]) if [rows, columns] == [side; 2] => (made, read),
            (_, shape) => return Err(format!("{name} has the sides {shape:?}")),
        };
        if read != planes || !(1..=MOST_PLANES).contains(&made) {
            return Err(format!(
                "{name} makes {made} planes of {read}, but there are {planes}"
            ));
        }
        for other in [step.added_before, step.added_after].into_iter().flatten() {
            let expected = if Some(other) == step.added_before {
                read
            } else {
                made
            };
            if self.planes[other] != expected {
                return Err(format!("{name} does not fit the layers before it"));
            }
        }
        let biases = match biases {
            Some(biases) => {
                let table = self.table(biases)?;
                if table.shape != [made] {
                    return Err(format!("{biases} has the sides {:?}", table.shape));
                }
                Some(self.store(&table.numbers))
            }
            None => None,
        };
        let weights = self.store(&ordered(&table.numbers, step.kind, made, read));
        self.layers.push(Layer {
            kind: step.kind,
            fours_in: read.div_ceil(FOUR),
            fours_out: made.div_ceil(FOUR),
            source: step.source,
            added_before: step.added_before,
            added_after: step.added_after,
            bend: step.bend,
            biases,
            weights,
        });
        self.planes.push(made);
        Ok(self.layers.len())
    }

    /// How many planes the last layer makes.
    pub(super) fn planes_made(&self) -> usize {
        *self.planes.last().expect("the first is always there")
    }

    /// Fails if the file has tables that no layer uses, as then it is of another network. Also if
    /// it has more numbers than shaders can count.
    pub(super) fn check(&self) -> Result<(), Reason> {
        if self.numbers.len() / FOUR > MOST_FOURS {
            return Err("it has too many numbers".to_owned());
        }
        if self.used == self.file.count() {
            return Ok(());
        }
        Err(format!(
            "it has {} tables, but the network takes {}",
            self.file.count(),
            self.used
        ))
    }

    /// The network, whose result is that of the last layer.
    pub(super) fn program(self) -> Program {
        let form = |channels| Form {
            batches: 1,
            channels,
        };
        Program {
            result: self.layers.len(),
            operations: self.layers.into_iter().map(Operation::Layer).collect(),
            forms: self.planes.into_iter().map(form).collect(),
            numbers: self.numbers.into(),
            multiple: 1,
        }
    }

    fn table(&mut self, name: &str) -> Result<&'weights Tensor, Reason> {
        self.used += 1;
        let table = self.file.tensor(name);
        table.ok_or_else(|| format!("it has no table {name}"))
    }

    /// Returns where they begin, counted in fours.
    fn store(&mut self, numbers: &[f32]) -> usize {
        let start = self.numbers.len() / FOUR;
        self.numbers.extend_from_slice(numbers);
        // Shaders read weights by the matrix, so each table begins with a new one.
        let end = self.numbers.len().next_multiple_of(FOUR * FOUR);
        self.numbers.resize(end, 0.0);
        start
    }
}

/// Puts the numbers of a table in the order of [`Layer::weights`].
pub(crate) fn ordered(numbers: &[f32], kind: Kind, made: usize, read: usize) -> Vec<f32> {
    let taps = kind.window().taps();
    let (fours_out, fours_in) = (made.div_ceil(FOUR), read.div_ceil(FOUR));
    let mut ordered = Vec::with_capacity(fours_out * taps * fours_in * FOUR * FOUR);
    for group in 0..fours_out {
        for tap in 0..taps {
            for from in 0..fours_in * FOUR {
                for to in group * FOUR..(group + 1) * FOUR {
                    let place = match kind {
                        Kind::Spread(_) => (from * made + to) * taps + tap,
                        Kind::Gather(_) => (to * read + from) * taps + tap,
                    };
                    let is_there = to < made && from < read;
                    ordered.push(if is_there { numbers[place] } else { 0.0 });
                }
            }
        }
    }
    ordered
}
