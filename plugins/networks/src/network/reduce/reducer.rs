//! `Reducer`: follows the steps of a file with a frame of a known size.

use std::collections::HashMap;
use std::collections::HashSet;
use std::f32::consts::FRAC_1_SQRT_2;
use std::sync::Arc;

use super::super::attention;
use super::super::builder::Reason;
use super::super::layer::FOUR;
use super::super::model;
use super::scores;
use super::scores::Planes;
use super::scores::Scores;
use super::tables;
use super::view;
use super::view::Digit;
use super::view::Layout;
use super::view::Side;
use crate::weights::onnx::Graph;
use crate::weights::onnx::GraphStep;
use crate::weights::onnx::Numbers;
use crate::weights::onnx::Setting;
use crate::weights::onnx::Table;

/// Steps that only networks with attention have.
const OF_ATTENTION: [&str; 5] = ["MatMul", "Softmax", "LayerNormalization", "Gelu", "Erf"];

/// What the sides of a frame can be multiples of, for files that do not say it.
const USUAL_STEPS: [usize; 3] = [64, 96, 112];

/// More than any file here says.
const MOST_STEP: usize = 512;

/// How many numbers the tables of all steps can have together, so that a small file does not take
/// forever.
const MOST_NUMBERS: usize = 1 << 28;

/// How many numbers can be left for the steps that are. This is as many as shaders can count.
const MOST_STORED: usize = 1 << 26;

/// More than any network here has.
const MOST_HEADS: usize = 64;

/// The largest side of a picture, and the most planes.
const MOST_SIDE: usize = 1 << 16;

/// A short list of steps, and what the sides of frames have to be a multiple of.
pub(in super::super) struct Reduced {
    pub graph: Graph,
    pub step: usize,
}

/// A picture, or a part of one.
#[derive(Clone, Debug, PartialEq)]
struct Tensor {
    /// The picture that holds its numbers.
    name: String,
    /// Its planes, rows and columns.
    size: [usize; 3],
    layout: Layout,
    /// The rows or columns that it has of it, if not all.
    cut: Option<Cut>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Cut {
    axis: usize,
    first: usize,
    count: usize,
}

/// How much of the curve of GELU is done: `x * (erf(x / sqrt(2)) + 1) / 2`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Curve {
    Erf,
    Raised,
    /// All but the half.
    Doubled,
    /// All but `x`.
    Halved,
}

#[derive(Clone, Debug)]
enum Value {
    Table(Arc<Table>),
    Picture(Tensor),
    Curve(Tensor, Curve),
    Scores(Box<Scores>),
    /// Scores that became shares of 1.
    Shares(Box<Scores>),
}

struct Reducer<'graph> {
    known: HashMap<&'graph str, Value>,
    /// How many steps still read a name.
    uses: HashMap<&'graph str, usize>,
    made: Graph,
    /// Pictures that are another one times a number, or some planes of one.
    scaled: HashMap<String, (String, f32)>,
    taken: HashMap<String, Planes>,
    /// The pictures that are another one without its edges.
    cut: HashSet<String>,
    /// How many numbers were in all tables.
    numbers: usize,
    /// How many are in those that are left.
    stored: usize,
}

pub(in super::super) fn is_needed(graph: &Graph) -> bool {
    let mut steps = graph.steps.iter();
    steps.any(|step| OF_ATTENTION.contains(&step.kind.as_str()))
}

/// Follows the steps twice, with frames of different sizes. If both give the same, it holds for all
/// sizes.
pub(in super::super) fn reduced(graph: &Graph) -> Result<Reduced, Reason> {
    let step = stated_step(graph)?;
    let usual = USUAL_STEPS.map(Some);
    let steps = if step.is_some() { &[step][..] } else { &usual };
    let mut first_reason = None;
    for side in steps.iter().flatten() {
        let made = Reducer::run(graph, [2 * side, 3 * side])
            .and_then(|one| Ok((one, Reducer::run(graph, [3 * side, 2 * side])?)));
        match made {
            Ok((one, other)) if one == other => {
                return Ok(Reduced {
                    graph: one,
                    step: step.unwrap_or(1),
                });
            }
            Ok(_) => {
                first_reason.get_or_insert("what it does depends on the size".to_owned());
            }
            Err(reason) => {
                first_reason.get_or_insert(reason);
            }
        }
    }
    Err(first_reason.expect("there is at least one size"))
}

/// Files fill frames up to a multiple of a number, for which they work out a remainder.
fn stated_step(graph: &Graph) -> Result<Option<usize>, Reason> {
    let mut constants = HashMap::new();
    for step in graph.steps.iter().filter(|step| step.kind == "Constant") {
        if let (Some(name), Ok(table)) = (step.outputs.first(), model::constant(step)) {
            constants.insert(name.as_str(), table);
        }
    }
    let mut stated = None;
    for step in graph.steps.iter().filter(|step| step.kind == "Mod") {
        let Some(name) = step.inputs.get(1) else {
            continue;
        };
        let table = constants.get(name.as_str());
        let table = table.or_else(|| graph.tables.get(name).map(AsRef::as_ref));
        let Some(Ok(numbers)) = table.map(Table::wholes) else {
            continue;
        };
        for &number in numbers {
            let number = usize::try_from(number).ok().filter(|&number| number > 0);
            let number = number.filter(|&number| number <= MOST_STEP);
            let number = number.ok_or("it divides sizes by something else than a small number")?;
            let before = stated.unwrap_or(1);
            let mut both = (1..=number).map(|times| before * times);
            let both = both.find(|both| both.is_multiple_of(number));
            stated = both.filter(|&both| both <= MOST_STEP);
            if stated.is_none() {
                return Err("its frames would have to be multiples of a large number".to_owned());
            }
        }
    }
    Ok(stated)
}

/// The sides down and across of what a window makes of a picture.
fn windowed(step: &GraphStep, sides: [usize; 2], size: [usize; 2]) -> Result<[usize; 2], Reason> {
    let window = model::window(step, sides)?;
    let [height, width] = size;
    let made = if step.kind == "ConvTranspose" {
        window.covered([width, height])
    } else {
        window.places([width, height])
    };
    let [width, height] = made.ok_or("the picture is too small for its window")?;
    Ok([height, width])
}

impl Tensor {
    fn picture(name: &str, size: [usize; 3]) -> Result<Self, Reason> {
        if size.iter().any(|side| !(1..=MOST_SIDE).contains(side)) {
            return Err(format!("it makes a picture with the sides {size:?}"));
        }
        Ok(Self {
            name: name.to_owned(),
            size,
            layout: Layout::of_picture(size),
            cut: None,
        })
    }

    /// One that lies like this one.
    fn renamed(self, name: &str) -> Value {
        Value::Picture(Self {
            name: name.to_owned(),
            ..self
        })
    }

    /// Whether it is a picture as layers take it.
    fn is_plain(&self) -> bool {
        self.cut.is_none() && self.layout == Layout::of_picture(self.size)
    }

    fn shape(&self) -> Vec<usize> {
        let mut shape = self.layout.shape();
        if let Some(cut) = self.cut {
            shape[cut.axis] = cut.count;
        }
        shape
    }

    /// The direction of a side that has all rows or all columns.
    fn rows_or_columns(&self, axis: usize) -> Option<usize> {
        let [_, height, width] = self.size;
        let axis = self.layout.axes.get(axis)?;
        if *axis == view::all(Side::Across, width) {
            Some(0)
        } else if *axis == view::all(Side::Down, height) {
            Some(1)
        } else {
            None
        }
    }
}

impl Value {
    fn shape(&self) -> Vec<usize> {
        match self {
            Self::Table(table) => table.shape.clone(),
            Self::Picture(tensor) | Self::Curve(tensor, _) => tensor.shape(),
            Self::Scores(scores) | Self::Shares(scores) => scores.layout.shape(),
        }
    }

    /// The same with other sides.
    fn with_layout(&self, change: impl Fn(&Layout) -> Option<Layout>) -> Result<Self, Reason> {
        let changed = |layout: &Layout| {
            change(layout).ok_or_else(|| "it mixes samples in an unknown way".to_owned())
        };
        let mut made = self.clone();
        match &mut made {
            Self::Picture(tensor) => tensor.layout = changed(&tensor.layout)?,
            Self::Scores(scores) | Self::Shares(scores) => {
                scores.layout = changed(&scores.layout)?;
            }
            Self::Table(_) | Self::Curve(..) => return Err("it is not supported here".to_owned()),
        }
        Ok(made)
    }
}

impl<'graph> Reducer<'graph> {
    /// `size` is that of the frame: down and across.
    fn run(graph: &'graph Graph, size: [usize; 2]) -> Result<Graph, Reason> {
        let mut known = HashMap::new();
        for (name, table) in &graph.tables {
            known.insert(name.as_str(), Value::Table(Arc::clone(table)));
        }
        let mut uses = HashMap::new();
        let read = graph.steps.iter().flat_map(|step| &step.inputs);
        for name in read.chain(&graph.outputs) {
            *uses.entry(name.as_str()).or_insert(0) += 1;
        }
        let (input, channels) = model::input_of(graph)?;
        let picture = Tensor::picture(&input.name, [channels, size[0], size[1]])?;
        known.insert(&input.name, Value::Picture(picture));
        let mut reducer = Self {
            known,
            uses,
            made: Graph::default(),
            scaled: HashMap::new(),
            taken: HashMap::new(),
            cut: HashSet::new(),
            numbers: 0,
            stored: 0,
        };
        for step in &graph.steps {
            reducer
                .step(step)
                .map_err(|reason| model::unusable(step, &reason))?;
        }
        for name in &graph.outputs {
            let result = reducer.picture(name)?;
            if !result.is_plain() {
                return Err("its result is no picture".to_owned());
            }
            reducer.made.outputs.push(result.name);
        }
        reducer.made.inputs.push(input.clone());
        Ok(without_unread(reducer.made))
    }

    fn known(&self, name: &str) -> Result<&Value, Reason> {
        let known = self.known.get(name);
        known.ok_or_else(|| format!("it reads `{name}`, which no step before it makes"))
    }

    fn value(&self, step: &GraphStep, place: usize) -> Result<&Value, Reason> {
        self.known(model::input(step, place)?)
    }

    fn table(&self, step: &GraphStep, place: usize) -> Result<Option<Arc<Table>>, Reason> {
        if !model::has(step, place) {
            return Ok(None);
        }
        match self.value(step, place)? {
            Value::Table(table) => Ok(Some(Arc::clone(table))),
            _ => Err("a setting of it depends on the picture".to_owned()),
        }
    }

    /// A picture of which nothing is left out.
    fn picture(&mut self, name: &str) -> Result<Tensor, Reason> {
        match self.known(name)?.clone() {
            Value::Picture(tensor) => self.whole(tensor, &format!("{name}:cut")),
            _ => Err(format!("`{name}` is not a picture")),
        }
    }

    /// If something is left out, what is left becomes a picture with this name.
    fn whole(&mut self, tensor: Tensor, made: &str) -> Result<Tensor, Reason> {
        let Some(cut) = tensor.cut else {
            return Ok(tensor);
        };
        let before = Tensor {
            cut: None,
            ..tensor
        };
        if !before.is_plain() {
            return Err("it cuts a part out of a picture in an unknown way".to_owned());
        }
        let mut size = before.size;
        let side = size[cut.axis - 1];
        size[cut.axis - 1] = cut.count;
        // From the far edge, so that it is the same for all sizes.
        let end = match side - cut.first - cut.count {
            0 => i64::MAX,
            behind => -(behind as i64),
        };
        let end = Table {
            shape: vec![1],
            numbers: Numbers::Wholes(vec![end]),
        };
        // Several steps can read it.
        if self.cut.insert(made.to_owned()) {
            let numbers = [tables::row([cut.first]), end, tables::row([cut.axis])];
            self.add(
                "Slice",
                &before.name,
                numbers.map(Arc::new),
                HashMap::new(),
                made,
            )?;
        }
        Tensor::picture(made, size)
    }

    fn plain(&mut self, step: &GraphStep, place: usize) -> Result<Tensor, Reason> {
        let tensor = self.picture(model::input(step, place)?)?;
        if tensor.is_plain() {
            Ok(tensor)
        } else {
            Err("its planes, rows and columns are in another order".to_owned())
        }
    }

    /// Counts numbers that were worked out.
    fn count(&mut self, numbers: usize) -> Result<(), Reason> {
        self.numbers = self.numbers.saturating_add(numbers);
        if self.numbers > MOST_NUMBERS {
            return Err("there are too many numbers in its tables".to_owned());
        }
        Ok(())
    }

    /// Adds a table that steps can read by the name that is returned. The same table can be read by
    /// many steps, so a small file could otherwise ask for more memory than there is.
    fn store(&mut self, table: Arc<Table>) -> Result<String, Reason> {
        self.stored = self.stored.saturating_add(table.len());
        if self.stored > MOST_STORED {
            return Err("it has too many numbers".to_owned());
        }
        let name = format!("table:{}", self.made.tables.len());
        self.made.tables.insert(name.clone(), table);
        Ok(name)
    }

    /// Adds a step that reads a picture and then some tables.
    fn add(
        &mut self,
        kind: &str,
        source: &str,
        tables: impl IntoIterator<Item = Arc<Table>>,
        settings: HashMap<String, Setting>,
        made: &str,
    ) -> Result<(), Reason> {
        let mut inputs = vec![source.to_owned()];
        for table in tables {
            inputs.push(self.store(table)?);
        }
        self.push(kind, inputs, settings, made);
        Ok(())
    }

    fn push(
        &mut self,
        kind: &str,
        inputs: Vec<String>,
        settings: HashMap<String, Setting>,
        made: &str,
    ) {
        self.made.steps.push(GraphStep {
            kind: kind.to_owned(),
            inputs,
            outputs: vec![made.to_owned()],
            settings,
        });
    }

    fn step(&mut self, step: &'graph GraphStep) -> Result<(), Reason> {
        let inputs = step.inputs.iter().filter(|name| !name.is_empty());
        let values: Result<Vec<_>, _> = inputs.map(|name| self.known(name)).collect();
        let is_known = |value: &&Value| matches!(value, Value::Table(_));
        if step.kind == "Split" {
            self.split(step)?;
        } else {
            let made = if step.kind == "Shape" {
                let shape = self.value(step, 0)?.shape();
                Value::Table(tables::row(shape).into())
            } else if values?.iter().all(is_known) {
                let mut inputs = Vec::new();
                for place in 0..step.inputs.len() {
                    inputs.push(self.table(step, place)?);
                }
                let inputs: Vec<_> = inputs.iter().map(Option::as_deref).collect();
                let made = tables::made(step, &inputs)?;
                self.count(made.len())?;
                Value::Table(made.into())
            } else {
                self.changed(step)?
            };
            let name = step.outputs.first().ok_or("it makes nothing")?;
            self.known.insert(name, made);
        }
        // Tables can be large, and most are read once.
        for name in &step.inputs {
            if let Some(uses) = self.uses.get_mut(name.as_str()) {
                *uses -= 1;
                if *uses == 0 {
                    self.known.remove(name.as_str());
                }
            }
        }
        Ok(())
    }

    /// What a step makes that reads a picture.
    fn changed(&mut self, step: &'graph GraphStep) -> Result<Value, Reason> {
        let made = step.outputs.first().ok_or("it makes nothing")?.as_str();
        match step.kind.as_str() {
            "Identity" => Ok(self.value(step, 0)?.clone()),
            "Reshape" => {
                let value = self.value(step, 0)?;
                let asked = self.table(step, 1)?.ok_or("it has no sides")?;
                let shape = tables::asked(asked.wholes()?, &value.shape())?;
                value.with_layout(|layout| layout.reshaped(&shape))
            }
            "Squeeze" | "Unsqueeze" => {
                let axes = self.table(step, 1)?;
                let axes = match &axes {
                    Some(axes) => Some(axes.wholes()?),
                    None => model::wholes(step, "axes")?,
                };
                let value = self.value(step, 0)?;
                let shape = tables::squeezed(&step.kind, axes, &value.shape())?;
                value.with_layout(|layout| layout.reshaped(&shape))
            }
            "Transpose" => {
                let value = self.value(step, 0)?;
                let order = tables::order(step, value.shape().len())?;
                value.with_layout(|layout| layout.turned(&order))
            }
            "Slice" => self.slice(step, made),
            "Concat" => self.join(step, made),
            "MatMul" => self.multiply(step, made),
            "Softmax" => self.shares(step),
            "LayerNormalization" => self.normalize(step, made),
            "Where" => self.set(step),
            "Erf" => self.erf(step),
            "Gelu" if model::choice(step, "approximate", "none")? != "none" => {
                Err("its curve is another one".to_owned())
            }
            "Gelu" | "Relu" | "LeakyRelu" | "Sigmoid" | "Clip" => {
                let source = self.picture(model::input(step, 0)?)?;
                let mut limits = Vec::new();
                for place in 1..step.inputs.len() {
                    limits.push(self.table(step, place)?.ok_or("it has one limit")?);
                }
                self.add(
                    &step.kind,
                    &source.name,
                    limits,
                    step.settings.clone(),
                    made,
                )?;
                Ok(source.renamed(made))
            }
            "Add" | "Sub" | "Mul" | "Div" | "Min" | "Max" => self.combine(step, made),
            "Conv" | "ConvTranspose" | "DepthToSpace" | "SpaceToDepth" | "Pad" | "Resize" => {
                self.reform(step, made)
            }
            _ => Err("it is not supported in a network with attention".to_owned()),
        }
    }

    /// Steps that take a picture as it is, and make one of another size.
    fn reform(&mut self, step: &GraphStep, made: &str) -> Result<Value, Reason> {
        let source = self.plain(step, 0)?;
        let [planes, height, width] = source.size;
        let mut inputs = Vec::new();
        for place in 1..step.inputs.len() {
            inputs.push(self.table(step, place)?);
        }
        let input = |place: usize| inputs.get(place - 1).cloned().flatten();
        let mut settings = step.settings.clone();
        let (tables, size): (Vec<Arc<Table>>, [usize; 3]) = match step.kind.as_str() {
            "Pad" => {
                let margins = input(1).ok_or("it has no margins")?;
                let margins_of = margins.wholes()?;
                if margins_of.iter().all(|&margin| margin == 0) {
                    return Ok(Value::Picture(source));
                }
                let &[0, 0, top, left, 0, 0, bottom, right] = margins_of else {
                    return Err("it does not only widen a picture".to_owned());
                };
                let side = |side: usize, before: i64, behind: i64| {
                    let side = i64::try_from(side).ok()?.checked_add(before)?;
                    usize::try_from(side.checked_add(behind)?).ok()
                };
                let sides = side(height, top, bottom).zip(side(width, left, right));
                let (height, width) = sides.ok_or("its margins are too large")?;
                let tables = [Some(margins), input(2)].into_iter().flatten();
                (tables.collect(), [planes, height, width])
            }
            "Resize" => {
                let scale = if let Some(sizes) = input(3) {
                    let &[batches, channels, down, across] = sizes.wholes()? else {
                        return Err("it does not resize a picture".to_owned());
                    };
                    let of = |made: i64, side: usize| made as f32 / side as f32;
                    [
                        of(batches, 1),
                        of(channels, planes),
                        of(down, height),
                        of(across, width),
                    ]
                } else {
                    let scale = input(2).ok_or("it has no size")?;
                    *scale
                        .floats()?
                        .as_array()
                        .ok_or("it does not resize a picture")?
                };
                let side = |side: usize, scale: f32| (side as f32 * scale).round() as usize;
                let size = [planes, side(height, scale[2]), side(width, scale[3])];
                let scale = Table {
                    shape: vec![4],
                    numbers: Numbers::Floats(scale.to_vec()),
                };
                // Between them is a part that no step here uses.
                (vec![tables::single(0.0).into(), scale.into()], size)
            }
            "DepthToSpace" | "SpaceToDepth" => {
                let block = model::whole(step, "blocksize", 0)?;
                let block = usize::try_from(block)
                    .ok()
                    .filter(|block| (1..=MOST_STEP).contains(block))
                    .ok_or("its blocks have no size")?;
                let size = if step.kind == "DepthToSpace" {
                    [planes / (block * block), height * block, width * block]
                } else {
                    [planes * block * block, height / block, width / block]
                };
                (Vec::new(), size)
            }
            _ => {
                let weights = input(1).ok_or("it has no weights")?;
                let &[first, second, rows, columns] = weights.shape.as_slice() else {
                    return Err("its weights are not for pictures".to_owned());
                };
                let [height, width] = windowed(step, [columns, rows], [height, width])?;
                let made = if step.kind == "Conv" { first } else { second };
                // It can be left out.
                settings.remove("kernel_shape");
                let tables = inputs.iter().flatten().cloned();
                (tables.collect(), [made, height, width])
            }
        };
        self.add(&step.kind, &source.name, tables, settings, made)?;
        Ok(Value::Picture(Tensor::picture(made, size)?))
    }

    fn slice(&mut self, step: &GraphStep, made: &str) -> Result<Value, Reason> {
        let source = self.picture(model::input(step, 0)?)?;
        let mut inputs = Vec::new();
        for place in 1..step.inputs.len() {
            inputs.push(self.table(step, place)?);
        }
        let inputs: Vec<_> = inputs.iter().map(Option::as_deref).collect();
        let shape = source.shape();
        let mut made_of = source;
        for (number, cut) in tables::cuts(step, &inputs, &shape)?.into_iter().enumerate() {
            let first = usize::try_from(cut.first).map_err(|_| "it starts before the first")?;
            if cut.step != 1 {
                return Err("it leaves out samples in between".to_owned());
            }
            if cut.count == 0 {
                return Err("it takes nothing".to_owned());
            }
            if cut.count == shape[cut.axis] {
                continue;
            }
            if made_of.rows_or_columns(cut.axis).is_none() {
                let made = format!("{made}:{number}");
                made_of = self.planes_of(made_of, cut.axis, [first, cut.count], &made)?;
                continue;
            }
            if made_of.cut.is_some() {
                // Rows, and columns too. The part so far becomes a picture.
                made_of = self.whole(made_of, &format!("{made}:{number}"))?;
            }
            made_of.cut = Some(Cut {
                axis: cut.axis,
                first,
                count: cut.count,
            });
        }
        Ok(Value::Picture(made_of))
    }

    /// Some planes of a picture, which are so many along a side.
    fn planes_of(
        &mut self,
        source: Tensor,
        axis: usize,
        [first, count]: [usize; 2],
        made: &str,
    ) -> Result<Tensor, Reason> {
        let [planes, height, width] = source.size;
        let Some(&[digit]) = source.layout.axes.get(axis).map(Vec::as_slice) else {
            return Err("it takes a part of a picture in an unknown way".to_owned());
        };
        if digit.side != Side::Plane || digit.size * digit.stride != planes || source.cut.is_some()
        {
            return Err("it takes a part of a picture in an unknown way".to_owned());
        }
        let first = first * digit.stride;
        let end = first + count * digit.stride;
        let numbers = [first, end, 1].map(|number| tables::row([number]).into());
        self.add("Slice", &source.name, numbers, HashMap::new(), made)?;
        let before = self.taken.get(&source.name).cloned();
        let before = before.unwrap_or(Planes {
            name: source.name,
            first: 0,
        });
        self.taken.insert(
            made.to_owned(),
            Planes {
                first: before.first + first,
                ..before
            },
        );
        let mut layout = source.layout;
        layout.axes[axis] = [Digit::new(Side::Plane, count, digit.stride)]
            .into_iter()
            .filter(|digit| digit.size > 1)
            .collect();
        Ok(Tensor {
            name: made.to_owned(),
            size: [count * digit.stride, height, width],
            layout,
            cut: None,
        })
    }

    fn split(&mut self, step: &'graph GraphStep) -> Result<(), Reason> {
        let source = self.picture(model::input(step, 0)?)?;
        let shape = source.shape();
        let axis = tables::axis(model::whole(step, "axis", 0)?, shape.len())?;
        let count = step.outputs.len();
        let parts = match self.table(step, 1)? {
            Some(parts) => Some(parts.wholes()?.to_vec()),
            None => model::wholes(step, "split")?.map(<[i64]>::to_vec),
        };
        let parts = match parts {
            Some(parts) => parts.into_iter().map(usize::try_from).collect(),
            None => Ok(vec![shape[axis] / count.max(1); count]),
        };
        let parts: Vec<usize> = parts.map_err(|_| "a part of it is less than nothing")?;
        let whole = parts
            .iter()
            .try_fold(0_usize, |sum, &part| sum.checked_add(part));
        if parts.len() != count || whole != Some(shape[axis]) || parts.contains(&0) {
            return Err("its parts are not the whole".to_owned());
        }
        let mut first = 0;
        for (name, count) in step.outputs.iter().zip(parts) {
            // Parts that nobody reads need no work.
            if self.uses.contains_key(name.as_str()) {
                let part = if count == shape[axis] {
                    source.clone()
                } else if source.rows_or_columns(axis).is_some() {
                    let cut = Some(Cut { axis, first, count });
                    Tensor {
                        cut,
                        ..source.clone()
                    }
                } else {
                    self.planes_of(source.clone(), axis, [first, count], name)?
                };
                self.known.insert(name, Value::Picture(part));
            }
            first += count;
        }
        Ok(())
    }

    fn join(&mut self, step: &GraphStep, made: &str) -> Result<Value, Reason> {
        let mut parts = Vec::new();
        for place in 0..step.inputs.len() {
            match self.value(step, place)? {
                Value::Picture(part) => parts.push(part.clone()),
                _ => return Err("it joins something else than pictures".to_owned()),
            }
        }
        let sides = parts.first().map_or(0, |part| part.shape().len());
        let axis = tables::axis(model::whole(step, "axis", 0)?, sides)?;
        if let [one, other] = parts.as_slice()
            && let Some(rolled) = rolled(one, other, axis)
        {
            return Ok(Value::Picture(rolled));
        }
        let mut names = Vec::new();
        let mut size: Option<[usize; 3]> = None;
        for place in 0..step.inputs.len() {
            let part = self.plain(step, place)?;
            let [planes, height, width] = part.size;
            size = match size {
                None => Some(part.size),
                Some([before, rows, columns]) if [rows, columns] == [height, width] => {
                    Some([before + planes, height, width])
                }
                Some(_) => return Err("its parts do not fit each other".to_owned()),
            };
            names.push(part.name);
        }
        let size = size.ok_or("it joins nothing")?;
        if axis != 1 {
            return Err("it does not join planes".to_owned());
        }
        self.push("Concat", names, step.settings.clone(), made);
        Ok(Value::Picture(Tensor::picture(made, size)?))
    }

    /// A number for each plane, from a table that is combined with a picture. A single number stays
    /// one.
    fn per_plane(&mut self, tensor: &Tensor, table: &Table) -> Result<String, Reason> {
        if let Some(number) = table.number() {
            return self.store(tables::single(number).into());
        }
        let of = tensor.shape();
        let wrong = || {
            let shape = &table.shape;
            format!("a table with the sides {shape:?} is combined with a picture of {of:?}")
        };
        let more = of.len().checked_sub(table.shape.len());
        let mut shape = vec![1; more.ok_or_else(wrong)?];
        shape.extend(&table.shape);
        let axes = tensor.layout.axes.iter().zip(&of).zip(&shape);
        for ((axis, &side), &other) in axes {
            let is_of_planes = axis.iter().all(|digit| digit.side == Side::Plane);
            if other != 1 && (other != side || !is_of_planes) {
                return Err(wrong());
            }
        }
        let numbers = table.floats()?;
        let place = |plane| tensor.layout.place_in(&shape, |_| plane);
        let planes = tensor.size[0];
        let numbers = (0..planes).map(|plane| numbers[place(plane)]).collect();
        let table = Table {
            shape: vec![planes, 1, 1],
            numbers: Numbers::Floats(numbers),
        };
        self.store(table.into())
    }

    fn combine(&mut self, step: &'graph GraphStep, made: &str) -> Result<Value, Reason> {
        if step.inputs.len() != 2 {
            return Err(format!("it combines {} things", step.inputs.len()));
        }
        let kind = step.kind.as_str();
        let values = [self.value(step, 0)?.clone(), self.value(step, 1)?.clone()];
        match values {
            [Value::Picture(_), Value::Picture(_)] => self.combine_pictures(step, made),
            [Value::Picture(_), Value::Table(table)] => self.with_table(step, &table, 1, made),
            [Value::Table(table), Value::Picture(_)] => self.with_table(step, &table, 0, made),
            [Value::Scores(scores), Value::Table(table)] => {
                self.changed_scores(*scores, kind, &table)
            }
            [Value::Table(table), Value::Scores(scores)] if ["Add", "Mul"].contains(&kind) => {
                self.changed_scores(*scores, kind, &table)
            }
            [Value::Curve(of, curve), Value::Table(table)]
            | [Value::Table(table), Value::Curve(of, curve)] => {
                let number = table.number();
                let is_half = kind == "Mul" && number == Some(0.5)
                    || kind == "Div" && number == Some(2.0) && self.is_table(step, 1);
                match curve {
                    Curve::Erf if kind == "Add" && number == Some(1.0) => {
                        Ok(Value::Curve(of, Curve::Raised))
                    }
                    Curve::Raised if is_half => Ok(Value::Curve(of, Curve::Halved)),
                    Curve::Doubled if is_half => Ok(self.curved(of, made)),
                    _ => Err("its curve is not known".to_owned()),
                }
            }
            [Value::Curve(of, curve), Value::Picture(tensor)]
            | [Value::Picture(tensor), Value::Curve(of, curve)]
                if kind == "Mul" && of == tensor =>
            {
                match curve {
                    Curve::Raised => Ok(Value::Curve(of, Curve::Doubled)),
                    Curve::Halved => Ok(self.curved(of, made)),
                    _ => Err("its curve is not known".to_owned()),
                }
            }
            _ => Err("it combines something else than pictures and tables".to_owned()),
        }
    }

    fn changed_scores(
        &mut self,
        mut scores: Scores,
        kind: &str,
        table: &Table,
    ) -> Result<Value, Reason> {
        match (kind, table.number()) {
            ("Mul", Some(number)) => scores.multiply(number),
            ("Div", Some(number)) => scores.multiply(1.0 / number),
            ("Add", _) => {
                self.count(scores.pairs_with(table))?;
                scores.add(table)?;
            }
            _ => return Err("it changes scores in an unknown way".to_owned()),
        }
        Ok(Value::Scores(Box::new(scores)))
    }

    fn is_table(&self, step: &GraphStep, place: usize) -> bool {
        matches!(self.value(step, place), Ok(Value::Table(_)))
    }

    fn curved(&mut self, of: Tensor, made: &str) -> Value {
        self.push("Gelu", vec![of.name.clone()], HashMap::new(), made);
        of.renamed(made)
    }

    fn erf(&mut self, step: &GraphStep) -> Result<Value, Reason> {
        let source = self.picture(model::input(step, 0)?)?;
        match self.scaled.get(&source.name) {
            Some((name, scale)) if (scale - FRAC_1_SQRT_2).abs() < 1e-4 => {
                let name = name.clone();
                Ok(Value::Curve(Tensor { name, ..source }, Curve::Erf))
            }
            _ => Err("it is only supported as a part of GELU".to_owned()),
        }
    }

    fn combine_pictures(&mut self, step: &GraphStep, made: &str) -> Result<Value, Reason> {
        let [one, other] = [
            self.picture(model::input(step, 0)?)?,
            self.picture(model::input(step, 1)?)?,
        ];
        if one.size != other.size || one.layout != other.layout {
            return Err("it combines pictures that do not lie alike".to_owned());
        }
        let inputs = vec![one.name.clone(), other.name];
        self.push(&step.kind, inputs, HashMap::new(), made);
        Ok(one.renamed(made))
    }

    /// Combines a picture with a table, which is the input `place`.
    fn with_table(
        &mut self,
        step: &GraphStep,
        table: &Table,
        place: usize,
        made: &str,
    ) -> Result<Value, Reason> {
        let name = model::input(step, 1 - place)?;
        let source = self.picture(name)?;
        let kind = step.kind.as_str();
        let stored = self.per_plane(&source, table)?;
        // The biases of the layer before it.
        let is_read_once = self.uses.get(name) == Some(&1);
        if kind == "Add"
            && is_read_once
            && name == source.name
            && table.number().is_none()
            && let Some(last) = self.made.steps.last_mut()
            && last.kind == "Conv"
            && last.inputs.len() == 2
            && last.outputs[0] == name
        {
            let table = self.made.tables.remove(&stored);
            let table = Arc::unwrap_or_clone(table.expect("it was just stored"));
            let biases = Table {
                shape: vec![source.size[0]],
                ..table
            };
            self.made.tables.insert(stored.clone(), biases.into());
            last.inputs.push(stored);
            last.outputs[0] = made.to_owned();
            return Ok(source.renamed(made));
        }
        if let Some(number) = table.number() {
            let scale = match kind {
                "Mul" => Some(number),
                "Div" if place == 1 => Some(1.0 / number),
                _ => None,
            };
            if let Some(scale) = scale {
                let scaled = (source.name.clone(), scale);
                self.scaled.insert(made.to_owned(), scaled);
            }
        }
        let mut inputs = vec![source.name.clone(), stored];
        if place == 0 {
            inputs.reverse();
        }
        self.push(kind, inputs, HashMap::new(), made);
        Ok(source.renamed(made))
    }

    fn multiply(&mut self, step: &GraphStep, made: &str) -> Result<Value, Reason> {
        let values = [self.value(step, 0)?.clone(), self.value(step, 1)?.clone()];
        match values {
            [Value::Picture(_), Value::Table(table)] => self.layer(step, &table, made),
            [Value::Picture(_), Value::Picture(_)] => self.scores(step),
            [Value::Shares(shares), Value::Picture(_)] => self.attend(step, &shares, made),
            _ => Err("it multiplies something else than pictures".to_owned()),
        }
    }

    /// Each plane becomes a sum of all planes, as in a layer with a window of one sample.
    fn layer(&mut self, step: &GraphStep, table: &Table, made: &str) -> Result<Value, Reason> {
        let source = self.picture(model::input(step, 0)?)?;
        let [planes, height, width] = source.size;
        if !source.layout.ends_with_planes(planes) {
            return Err("it multiplies something else than planes".to_owned());
        }
        let &[read, count] = table.shape.as_slice() else {
            return Err(format!("its table has the sides {:?}", table.shape));
        };
        if read != planes {
            return Err(format!(
                "its table is for {read} planes, and there are {planes}"
            ));
        }
        let turned = table.turned(&[1, 0])?;
        let weights = Table {
            shape: vec![count, read, 1, 1],
            ..turned
        };
        self.add("Conv", &source.name, [weights.into()], HashMap::new(), made)?;
        let size = [count, height, width];
        let mut layout = source.layout;
        layout.axes.pop();
        layout.axes.push(view::all(Side::Plane, count));
        // Checks the size.
        let tensor = Tensor::picture(made, size)?;
        Ok(Value::Picture(Tensor { layout, ..tensor }))
    }

    /// The planes that a picture was taken from, and what they were multiplied by.
    fn origin(&self, name: &str) -> (Planes, f32) {
        let (mut name, mut scale) = (name, 1.0);
        while let Some((before, times)) = self.scaled.get(name) {
            name = before;
            scale *= times;
        }
        let taken = self.taken.get(name);
        // Shaders read four planes at once.
        let taken = taken.filter(|planes| planes.first.is_multiple_of(FOUR));
        let planes = taken.cloned().unwrap_or_else(|| Planes {
            name: name.to_owned(),
            first: 0,
        });
        (planes, scale)
    }

    fn scores(&mut self, step: &GraphStep) -> Result<Value, Reason> {
        let wrong = || "it multiplies pictures in an unknown way".to_owned();
        let queries = self.picture(model::input(step, 0)?)?;
        let keys = self.picture(model::input(step, 1)?)?;
        let mut order: Vec<usize> = (0..keys.layout.axes.len()).collect();
        let last = order.len().checked_sub(2).ok_or_else(wrong)?;
        order.swap(last, last + 1);
        if keys.size != queries.size || keys.layout.turned(&order).as_ref() != Some(&queries.layout)
        {
            return Err(wrong());
        }
        let depth = queries
            .layout
            .axes
            .last()
            .map_or(1, |axis| view::length(axis));
        let (layout, window) = scores::layout(&queries.layout, depth).ok_or_else(wrong)?;
        let [planes, height, width] = queries.size;
        let heads = planes / depth;
        if window.iter().any(|&side| side > attention::MOST_SIDE) || heads > MOST_HEADS {
            return Err(format!("it has {heads} heads for windows of {window:?}"));
        }
        let (queries, scale) = self.origin(&queries.name);
        let (keys, other_scale) = self.origin(&keys.name);
        Ok(Value::Scores(Box::new(Scores {
            queries,
            keys,
            heads,
            depth,
            window,
            size: [width, height],
            scale: scale * other_scale,
            added: Vec::new(),
            is_parted: false,
            layout,
        })))
    }

    fn shares(&mut self, step: &GraphStep) -> Result<Value, Reason> {
        let Value::Scores(scores) = self.value(step, 0)? else {
            return Err("it is only supported for the scores of attention".to_owned());
        };
        let sides = scores.layout.axes.len();
        let axis = tables::axis(model::whole(step, "axis", -1)?, sides)?;
        let samples = scores.window[0] * scores.window[1];
        let is_last = axis + 1 == sides
            && scores.layout.axes[axis]
                .iter()
                .all(|digit| matches!(digit.side, Side::FromDown | Side::FromAcross))
            && view::length(&scores.layout.axes[axis]) == samples;
        if !is_last {
            return Err("its shares are not of a window".to_owned());
        }
        Ok(Value::Shares(scores.clone()))
    }

    /// Changes scores by a table that says which pairs of samples they are for.
    fn set(&mut self, step: &GraphStep) -> Result<Value, Reason> {
        let wrong = || "it chooses between something else than scores and a number".to_owned();
        let is_set = self.table(step, 0)?.ok_or_else(wrong)?;
        let values = [self.value(step, 1)?, self.value(step, 2)?];
        let (scores, number, is_kept) = match values {
            [Value::Table(number), Value::Scores(scores)] => (scores, number, false),
            [Value::Scores(scores), Value::Table(number)] => (scores, number, true),
            _ => return Err(wrong()),
        };
        let (mut scores, number) = (scores.clone(), Arc::clone(number));
        self.count(scores.pairs_with(&is_set))?;
        scores.set(&is_set, &number, is_kept)?;
        Ok(Value::Scores(scores))
    }

    fn attend(&mut self, step: &GraphStep, shares: &Scores, made: &str) -> Result<Value, Reason> {
        let values = self.picture(model::input(step, 1)?)?;
        let [planes, height, width] = values.size;
        let depth = planes / shares.heads;
        let layout = scores::layout(&values.layout, depth);
        if layout != Some((shares.layout.clone(), shares.window)) || [width, height] != shares.size
        {
            return Err("its shares are of other samples".to_owned());
        }
        if values.layout.roll != [0; 2] && !shares.is_parted {
            return Err("its windows look around the edges".to_owned());
        }
        let shift = [0, 1].map(|axis| values.layout.roll[axis] % shares.window[axis]);
        let (taken, scale) = self.origin(&values.name);
        // The result would have to be multiplied then.
        let taken = if scale == 1.0 {
            taken
        } else {
            Planes {
                name: values.name.clone(),
                first: 0,
            }
        };
        let parts = [&shares.queries, &shares.keys, &taken];
        let mut inputs: Vec<String> = parts.iter().map(|part| part.name.clone()).collect();
        if !shares.added.is_empty() {
            let samples = shares.window[0] * shares.window[1];
            let table = Table {
                shape: vec![shares.heads, samples, samples],
                numbers: Numbers::Floats(shares.added.clone()),
            };
            inputs.push(self.store(table.into())?);
        }
        let wholes = |numbers: &[usize]| {
            Setting::Wholes(numbers.iter().map(|&number| number as i64).collect())
        };
        let settings = [
            ("first", wholes(&parts.map(|part| part.first))),
            ("window", wholes(&shares.window)),
            ("shift", wholes(&shift)),
            ("depths", wholes(&[shares.heads, shares.depth, depth])),
            ("scale", Setting::Number(shares.scale)),
        ];
        let settings = settings.map(|(name, value)| (name.to_owned(), value));
        self.push(model::ATTENTION, inputs, settings.into(), made);
        Ok(values.renamed(made))
    }

    fn normalize(&mut self, step: &GraphStep, made: &str) -> Result<Value, Reason> {
        let source = self.picture(model::input(step, 0)?)?;
        let sides = source.layout.axes.len();
        let axis = tables::axis(model::whole(step, "axis", -1)?, sides)?;
        if axis + 1 != sides || !source.layout.ends_with_planes(source.size[0]) {
            return Err("it is not about the planes of each sample".to_owned());
        }
        let mut numbers = vec![self.table(step, 1)?.ok_or("it has no factors")?];
        numbers.extend(self.table(step, 2)?);
        let least = Setting::Number(model::number(step, "epsilon", 1e-5)?);
        let settings = HashMap::from([("epsilon".to_owned(), least)]);
        self.add(model::NORMALIZE, &source.name, numbers, settings, made)?;
        Ok(source.renamed(made))
    }
}

/// The picture of which two parts were swapped, along a side.
fn rolled(one: &Tensor, other: &Tensor, axis: usize) -> Option<Tensor> {
    let (behind, before) = (one.cut?, other.cut?);
    let whole = |tensor: &Tensor| Tensor {
        cut: None,
        ..tensor.clone()
    };
    let mut made = whole(one);
    let direction = made.rows_or_columns(axis)?;
    let side = view::length(&made.layout.axes[axis]);
    let fits = made == whole(other)
        && [behind.axis, before.axis] == [axis; 2]
        && before.first == 0
        && behind.first == before.count
        && behind.first + behind.count == side;
    let roll = &mut made.layout.roll[direction];
    *roll = (*roll + behind.first) % side;
    fits.then_some(made)
}

/// Leaves out the steps and tables that do not count for the result.
fn without_unread(mut graph: Graph) -> Graph {
    let mut read: HashSet<String> = graph.outputs.iter().cloned().collect();
    let mut steps = Vec::new();
    while let Some(step) = graph.steps.pop() {
        if step.outputs.iter().any(|name| read.contains(name)) {
            read.extend(step.inputs.iter().cloned());
            steps.push(step);
        }
    }
    steps.reverse();
    graph.steps = steps;
    graph.tables.retain(|name, _| read.contains(name));
    graph
}
