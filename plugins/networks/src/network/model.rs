//! Making a [`Program`] from what a file says.

use std::collections::HashMap;
use std::sync::Arc;

use super::attention::Attention;
use super::attention::Normalize;
use super::attention::Part;
use super::builder;
use super::builder::Reason;
use super::layer::Bend;
use super::layer::FOUR;
use super::layer::Kind;
use super::layer::Layer;
use super::operation::Between;
use super::operation::Combine;
use super::operation::Form;
use super::operation::Operand;
use super::operation::Operation;
use super::operation::Padding;
use super::operation::Places;
use super::operation::Program;
use super::operation::Rearrange;
use super::operation::Resize;
use super::operation::Sign;
use super::operation::Warp;
use super::reduce;
use super::window::Window;
use crate::weights::onnx::Graph;
use crate::weights::onnx::GraphStep;
use crate::weights::onnx::Input;
use crate::weights::onnx::Numbers;
use crate::weights::onnx::Setting;
use crate::weights::onnx::Table;

/// More planes than any picture of a network here has.
const MOST_PLANES: usize = 4096;

/// Shaders get places as floats, which are exact up to here. These are 268 MB.
const MOST_FOURS: usize = 1 << 24;

/// More operations than any network has. One step for many batches becomes many of them.
const MOST_OPERATIONS: usize = 1 << 16;

/// The largest sides of a window, and its margins.
const MOST_WINDOW: usize = 64;

/// More pictures than a shader can read, less those for the weights.
const MOST_JOINED: usize = 12;

/// Steps that no file has: those of networks with attention become these.
pub(super) const ATTENTION: &str = "WindowAttention";
pub(super) const NORMALIZE: &str = "NormalizePlanes";

/// What a name in the file stands for.
#[derive(Clone, Debug)]
enum Known {
    Picture(Picture),
    Table(Arc<Table>),
}

#[derive(Clone, Copy, Debug)]
struct Picture {
    number: usize,
    form: Form,
    /// Whether its planes are the last side of the table that it would be.
    is_turned: bool,
}

struct Compiler<'graph> {
    known: HashMap<&'graph str, Known>,
    /// How many steps read a name.
    uses: HashMap<&'graph str, usize>,
    /// What the last layer makes is called this. Other names for it do not count, as they may be
    /// read elsewhere.
    last_made: &'graph str,
    program: Program,
    /// Become those of the program.
    numbers: Vec<f32>,
}

pub(crate) fn compile(graph: &Graph) -> Result<Program, Reason> {
    if !reduce::is_needed(graph) {
        return compile_steps(graph, 1);
    }
    let reduced = reduce::reduced(graph)?;
    compile_steps(&reduced.graph, reduced.step)
}

/// What an error says that is about a step.
pub(super) fn unusable(step: &GraphStep, reason: &str) -> Reason {
    format!("its step {} cannot be used: {reason}", step.kind)
}

/// `multiple` is what the sides of a frame have to be a multiple of, as far as the file says it.
fn compile_steps(graph: &Graph, multiple: usize) -> Result<Program, Reason> {
    let mut compiler = Compiler::new(graph)?;
    for step in &graph.steps {
        compiler
            .step(step)
            .map_err(|reason| unusable(step, &reason))?;
    }
    let [result] = graph.outputs.as_slice() else {
        return Err(format!(
            "it makes {} results, and not one",
            graph.outputs.len()
        ));
    };
    let result = compiler.picture(result)?;
    if result.is_turned || result.form.batches != 1 {
        return Err("its result is no picture".to_owned());
    }
    Ok(Program {
        result: result.number,
        numbers: compiler.numbers.into(),
        multiple,
        ..compiler.program
    })
}

impl<'graph> Compiler<'graph> {
    fn new(graph: &'graph Graph) -> Result<Self, Reason> {
        let mut known = HashMap::new();
        for (name, table) in &graph.tables {
            known.insert(name.as_str(), Known::Table(Arc::clone(table)));
        }
        let (input, channels) = input_of(graph)?;
        let form = Form {
            batches: 1,
            channels,
        };
        check_form(form)?;
        let picture = Picture {
            number: 0,
            form,
            is_turned: false,
        };
        known.insert(&input.name, Known::Picture(picture));
        let mut uses = HashMap::new();
        let read = graph.steps.iter().flat_map(|step| &step.inputs);
        for name in read.chain(&graph.outputs) {
            *uses.entry(name.as_str()).or_insert(0) += 1;
        }
        Ok(Self {
            known,
            uses,
            last_made: "",
            program: Program {
                operations: Vec::new(),
                forms: vec![form],
                result: 0,
                numbers: Vec::new().into(),
                multiple: 1,
            },
            // Nothing may be empty, not even the weights of a network without any.
            numbers: vec![0.0; FOUR],
        })
    }

    fn known(&self, name: &str) -> Result<&Known, Reason> {
        let known = self.known.get(name);
        known.ok_or_else(|| format!("it reads `{name}`, which no step before it makes"))
    }

    fn picture(&self, name: &str) -> Result<Picture, Reason> {
        match self.known(name)? {
            Known::Picture(picture) => Ok(*picture),
            Known::Table(_) => Err(format!("`{name}` is a table, and not a picture")),
        }
    }

    /// A picture whose planes are in their usual place.
    fn plain(&self, step: &GraphStep, place: usize) -> Result<Picture, Reason> {
        let picture = self.picture(input(step, place)?)?;
        if picture.is_turned {
            return Err("its planes are in another order".to_owned());
        }
        Ok(picture)
    }

    fn table(&self, step: &GraphStep, place: usize) -> Result<&Table, Reason> {
        match self.known(input(step, place)?)? {
            Known::Table(table) => Ok(table),
            Known::Picture(_) => Err("a setting of it depends on the picture".to_owned()),
        }
    }

    fn floats(&self, step: &GraphStep, place: usize) -> Result<(&[usize], &[f32]), Reason> {
        let table = self.table(step, place)?;
        match &table.numbers {
            Numbers::Floats(numbers) => Ok((&table.shape, numbers)),
            _ => Err("a table of it does not hold floats".to_owned()),
        }
    }

    fn wholes(&self, step: &GraphStep, place: usize) -> Result<&[i64], Reason> {
        match &self.table(step, place)?.numbers {
            Numbers::Wholes(numbers) => Ok(numbers),
            _ => Err("a table of it does not hold whole numbers".to_owned()),
        }
    }

    /// Whole numbers that are an input, or in files of older versions a setting. `None` if both
    /// are left out.
    fn wholes_or(
        &self,
        step: &GraphStep,
        place: usize,
        name: &str,
    ) -> Result<Option<Vec<i64>>, Reason> {
        if has(step, place) {
            return self.wholes(step, place).map(|found| Some(found.to_vec()));
        }
        wholes(step, name).map(|found| found.map(<[i64]>::to_vec))
    }

    /// Fails if there are too many. The same table can be read by many steps, so a small file could
    /// otherwise ask for more memory than there is.
    fn store(&mut self, numbers: &[f32]) -> Result<usize, Reason> {
        let start = self.numbers.len() / FOUR;
        self.numbers.extend_from_slice(numbers);
        // Shaders read weights by the matrix, so each table begins with a new one.
        let end = self.numbers.len().next_multiple_of(FOUR * FOUR);
        self.numbers.resize(end, 0.0);
        if end / FOUR > MOST_FOURS {
            return Err("it has too many numbers".to_owned());
        }
        Ok(start)
    }

    /// Adds an operation that makes a picture of this form.
    fn add(&mut self, operation: Operation, form: Form) -> Result<Picture, Reason> {
        check_form(form)?;
        if self.program.operations.len() == MOST_OPERATIONS {
            return Err("it has too many steps before it".to_owned());
        }
        self.program.operations.push(operation);
        self.program.forms.push(form);
        Ok(Picture {
            number: self.program.operations.len(),
            form,
            is_turned: false,
        })
    }

    fn name(&mut self, step: &'graph GraphStep, known: Known) -> Result<(), Reason> {
        let name = step.outputs.first().ok_or("it makes nothing")?;
        self.known.insert(name, known);
        Ok(())
    }

    fn step(&mut self, step: &'graph GraphStep) -> Result<(), Reason> {
        let count = self.program.operations.len();
        let made = match step.kind.as_str() {
            "Constant" => {
                let table = constant(step)?;
                return self.name(step, Known::Table(table.into()));
            }
            "Identity" => {
                let known = self.known(input(step, 0)?)?.clone();
                return self.name(step, known);
            }
            "Split" => return self.split(step),
            "Conv" | "ConvTranspose" => self.layer(step)?,
            "Relu" => self.bend(step, Bend::Limited)?,
            "Sigmoid" => self.bend(step, Bend::Share)?,
            "LeakyRelu" => self.bend(step, Bend::Leaking(number(step, "alpha", 0.01)?))?,
            "PRelu" => {
                let slopes = self.per_plane(step, 1, self.plain(step, 0)?.form)?;
                self.bend(step, slopes.map_or_else(Bend::Leaking, Bend::Slopes))?
            }
            "Gelu" => self.bend(step, Bend::Bulged)?,
            "Clip" => self.clip(step)?,
            "Add" => self.combine(step, Sign::Plus)?,
            "Sub" => self.combine(step, Sign::Minus)?,
            "Mul" => self.combine(step, Sign::Times)?,
            "Div" => self.combine(step, Sign::Over)?,
            "Min" => self.combine(step, Sign::Smaller)?,
            "Max" => self.combine(step, Sign::Larger)?,
            "Concat" => self.join(step)?,
            "Slice" => self.slice(step)?,
            "Pad" => self.pad(step)?,
            "GlobalAveragePool" => self.mean(step)?,
            "ReduceMean" => {
                let axes = self.wholes_or(step, 1, "axes")?;
                let axes = axes.ok_or("it is the mean of everything")?;
                let mut axes: Vec<_> = axes.iter().map(|&axis| side(axis)).collect();
                axes.sort_unstable();
                if axes != [Some(2), Some(3)] || whole(step, "keepdims", 1)? != 1 {
                    return Err("it is not the mean of each plane".to_owned());
                }
                self.mean(step)?
            }
            "Resize" | "Upsample" => self.resize(step)?,
            "DepthToSpace" | "SpaceToDepth" => self.rearrange(step)?,
            "GridSample" => self.warp(step)?,
            ATTENTION => self.attend(step)?,
            NORMALIZE => self.normalize(step)?,
            "Reshape" => self.reshape(step)?,
            "Transpose" => self.turn(step)?,
            _ => return Err("it is not supported".to_owned()),
        };
        let has_grown = self.program.operations.len() > count;
        if let Some(name) = step.outputs.first()
            && made.number == self.program.operations.len()
            && (has_grown || step.inputs.iter().any(|name| name == self.last_made))
            && !["Reshape", "Transpose", "Slice", "Resize"].contains(&step.kind.as_str())
        {
            self.last_made = name;
        }
        self.name(step, Known::Picture(made))
    }

    fn layer(&mut self, step: &GraphStep) -> Result<Picture, Reason> {
        let source = self.plain(step, 0)?;
        let is_spread = step.kind == "ConvTranspose";
        if whole(step, "group", 1)? != 1 {
            return Err("its planes are in groups".to_owned());
        }
        let (shape, numbers) = self.floats(step, 1)?;
        let &[first, second, rows, columns] = shape else {
            return Err(format!("its weights have the sides {shape:?}"));
        };
        let (made, read) = if is_spread {
            (second, first)
        } else {
            (first, second)
        };
        if read != source.form.channels {
            return Err(format!(
                "its weights are for {read} planes, and there are {}",
                source.form.channels
            ));
        }
        let form = Form {
            batches: 1,
            channels: made,
        };
        check_form(form)?;
        let window = window(step, [columns, rows])?;
        let kind = if is_spread {
            Kind::Spread(window)
        } else {
            Kind::Gather(window)
        };
        let (fours_in, fours_out) = (read.div_ceil(FOUR), made.div_ceil(FOUR));
        if fours_in * fours_out * window.taps() * FOUR > MOST_FOURS {
            return Err("it has too many numbers".to_owned());
        }
        let weights = builder::ordered(numbers, kind, made, read);
        let biases = if has(step, 2) {
            let (shape, biases) = self.floats(step, 2)?;
            if shape != [made] {
                return Err(format!("its biases have the sides {shape:?}"));
            }
            Some(biases.to_vec())
        } else {
            None
        };
        let biases = biases.map(|biases| self.store(&biases)).transpose()?;
        let mut layer = Layer {
            kind,
            fours_in,
            fours_out,
            source: source.number,
            added_before: None,
            added_after: None,
            bend: Bend::Straight,
            biases,
            weights: self.store(&weights)?,
        };
        let mut made = Vec::new();
        for batch in 0..source.form.batches {
            layer.source = self.take(source, true, batch, 1)?.number;
            made.push(self.add(Operation::Layer(layer.clone()), form)?);
        }
        self.joined(&made, source.form.batches)
    }

    /// The planes of pictures one after the other, as so many batches.
    fn joined(&mut self, pictures: &[Picture], batches: usize) -> Result<Picture, Reason> {
        let planes = |numbers: &[usize], forms: &[Form]| -> usize {
            numbers.iter().map(|&number| forms[number].planes()).sum()
        };
        let mut numbers: Vec<usize> = pictures.iter().map(|picture| picture.number).collect();
        // A shader reads only so many at once.
        while numbers.len() > MOST_JOINED {
            let some: Vec<usize> = numbers.drain(..MOST_JOINED).collect();
            let form = Form {
                batches: 1,
                channels: planes(&some, &self.program.forms),
            };
            numbers.insert(0, self.add(Operation::Join(some), form)?.number);
        }
        let form = Form {
            batches,
            channels: planes(&numbers, &self.program.forms) / batches,
        };
        if let [picture] = pictures {
            return Ok(Picture { form, ..*picture });
        }
        self.add(Operation::Join(numbers), form)
    }

    /// One batch is used for all of the other side.
    fn with_batches(&mut self, picture: Picture, batches: usize) -> Result<Picture, Reason> {
        if picture.form.batches != 1 || batches == 1 || picture.form.planes() == 1 {
            return Ok(picture);
        }
        check_form(Form {
            batches,
            ..picture.form
        })?;
        self.joined(&vec![picture; batches], batches)
    }

    /// The last operation, if it is a layer that made `name`, and nothing else reads that.
    fn last_layer(&mut self, name: &str) -> Option<&mut Layer> {
        let last = self.program.operations.len();
        let made = self.picture(name).ok()?;
        if made.number != last || name != self.last_made || self.uses.get(name) != Some(&1) {
            return None;
        }
        match self.program.operations.last_mut() {
            Some(Operation::Layer(layer)) if layer.bend == Bend::Straight => Some(layer),
            _ => None,
        }
    }

    fn bend(&mut self, step: &GraphStep, bend: Bend) -> Result<Picture, Reason> {
        let source = self.plain(step, 0)?;
        if let Some(layer) = self.last_layer(input(step, 0)?) {
            layer.bend = bend;
            return Ok(source);
        }
        let operation = Operation::Bend {
            source: source.number,
            bend,
        };
        self.add(operation, source.form)
    }

    fn clip(&mut self, step: &GraphStep) -> Result<Picture, Reason> {
        let mut limits = [f32::MIN, f32::MAX];
        for (place, name) in ["min", "max"].into_iter().enumerate() {
            limits[place] = if has(step, place + 1) {
                match self.floats(step, place + 1)?.1 {
                    &[limit] => limit,
                    _ => return Err("a limit of it is not one number".to_owned()),
                }
            } else {
                number(step, name, limits[place])?
            };
        }
        self.bend(step, Bend::Within(limits[0], limits[1]))
    }

    /// A table with one number, or with one for each plane: then where they are.
    fn per_plane(
        &mut self,
        step: &GraphStep,
        place: usize,
        form: Form,
    ) -> Result<Result<usize, f32>, Reason> {
        let (shape, numbers) = self.floats(step, place)?;
        if let &[number] = numbers {
            return Ok(Err(number));
        }
        // Sides of a table count from the last one.
        let planes = match shape {
            [planes, 1, 1] | [1, planes, 1, 1] => *planes,
            _ => return Err(format!("a table of it has the sides {shape:?}")),
        };
        if planes != form.channels {
            return Err(format!(
                "a table of it is for {planes} planes, and there are {}",
                form.channels
            ));
        }
        let all: Vec<f32> = (0..form.batches).flat_map(|_| numbers).copied().collect();
        self.store(&all).map(Ok)
    }

    fn combine(&mut self, step: &GraphStep, sign: Sign) -> Result<Picture, Reason> {
        if step.inputs.len() != 2 {
            return Err(format!("it combines {} things", step.inputs.len()));
        }
        let mut pictures = [0, 1].map(|place| self.plain(step, place).ok());
        if let [Some(left), Some(right)] = &mut pictures {
            let batches = left.form.batches.max(right.form.batches);
            for side in [left, right] {
                *side = self.with_batches(*side, batches)?;
            }
        }
        let form = match pictures {
            [Some(left), Some(right)] => wider(left.form, right.form)?,
            [Some(one), None] | [None, Some(one)] => one.form,
            [None, None] => return self.plain(step, 0),
        };
        if sign == Sign::Plus
            && let [Some(left), Some(right)] = pictures
            && left.form == right.form
            && let Some(made) = self.added_to_layer(step, [left, right])?
        {
            return Ok(made);
        }
        let mut operands = [Operand::Number(0.0); 2];
        for (place, operand) in operands.iter_mut().enumerate() {
            *operand = match pictures[place] {
                Some(picture) => Operand::Picture(picture.number),
                None => self
                    .per_plane(step, place, form)?
                    .map_or_else(Operand::Number, Operand::PerPlane),
            };
        }
        let [left, right] = operands;
        self.add(Operation::Combine(Combine { sign, left, right }), form)
    }

    /// Lets the layer before it add a picture to its result, which saves a step. Only if it is
    /// known that both have the same size: each comes from the other without a change of it.
    fn added_to_layer(
        &mut self,
        step: &GraphStep,
        pictures: [Picture; 2],
    ) -> Result<Option<Picture>, Reason> {
        for (this, other) in [(0, 1), (1, 0)] {
            let (made, other) = (pictures[this], pictures[other]);
            if made.number <= other.number || !self.has_size_of(made.number, other.number) {
                continue;
            }
            if let Some(layer) = self.last_layer(input(step, this)?)
                && layer.added_after.is_none()
            {
                layer.added_after = Some(other.number);
                return Ok(Some(made));
            }
        }
        Ok(None)
    }

    /// Whether a picture is made from another by steps that keep the size.
    fn has_size_of(&self, mut number: usize, other: usize) -> bool {
        while number > other {
            number = match &self.program.operations[number - 1] {
                Operation::Layer(layer) => {
                    let window = layer.kind.window();
                    let keeps = (0..2).all(|axis| {
                        let margins = window.before[axis] + window.behind[axis];
                        window.stride[axis] == 1 && margins + 1 == window.sides[axis]
                    });
                    if !keeps {
                        return false;
                    }
                    layer.source
                }
                Operation::Bend { source, .. } | Operation::Take { source, .. } => *source,
                Operation::Attend(attention) => attention.values.source,
                Operation::Normalize(normalize) => normalize.source,
                _ => return false,
            };
        }
        number == other
    }

    fn join(&mut self, step: &GraphStep) -> Result<Picture, Reason> {
        let count = step.inputs.len();
        let pictures: Result<Vec<Picture>, Reason> =
            (0..count).map(|place| self.plain(step, place)).collect();
        let pictures = pictures?;
        let first = pictures.first().ok_or("it joins nothing")?.form;
        let is_alike = |side: fn(Form) -> usize| {
            let mut forms = pictures.iter().map(|picture| picture.form);
            forms.all(|form| side(form) == side(first))
        };
        match side(whole(step, "axis", 1)?) {
            Some(0) if is_alike(|form| form.channels) => {
                let batches = pictures.iter().map(|picture| picture.form.batches).sum();
                self.joined(&pictures, batches)
            }
            Some(1) if is_alike(|form| form.batches) => {
                let mut parts = Vec::new();
                for batch in 0..first.batches {
                    for &picture in &pictures {
                        parts.push(self.take(picture, true, batch, 1)?);
                    }
                }
                self.joined(&parts, first.batches)
            }
            Some(0 | 1) => Err("its parts do not fit each other".to_owned()),
            _ => Err("it does not join planes".to_owned()),
        }
    }

    /// Takes the planes `first..first + count`, or as many batches.
    fn take(
        &mut self,
        source: Picture,
        is_batches: bool,
        first: usize,
        count: usize,
    ) -> Result<Picture, Reason> {
        let Form { batches, channels } = source.form;
        let (whole, form, first_plane) = if is_batches {
            let form = Form {
                batches: count,
                channels,
            };
            (batches, form, first * channels)
        } else if batches == 1 {
            let form = Form {
                batches,
                channels: count,
            };
            (channels, form, first)
        } else {
            let mut parts = Vec::new();
            for batch in 0..batches {
                let batch = self.take(source, true, batch, 1)?;
                parts.push(self.take(batch, false, first, count)?);
            }
            return self.joined(&parts, batches);
        };
        if count == 0 || first + count > whole {
            return Err("it takes more than there is".to_owned());
        }
        if count == whole {
            return Ok(source);
        }
        let operation = Operation::Take {
            source: source.number,
            first: first_plane,
        };
        self.add(operation, form)
    }

    fn split(&mut self, step: &'graph GraphStep) -> Result<(), Reason> {
        let source = self.plain(step, 0)?;
        let (is_batches, whole) = match side(whole(step, "axis", 0)?) {
            Some(0) => (true, source.form.batches),
            Some(1) => (false, source.form.channels),
            _ => return Err("it does not split planes".to_owned()),
        };
        let count = step.outputs.len();
        let parts = match self.wholes_or(step, 1, "split")? {
            Some(parts) => parts.iter().map(|&part| margin_of(part, whole)).collect(),
            None if count > 0 && whole.is_multiple_of(count) => Ok(vec![whole / count; count]),
            None => Err("its parts are not equal".to_owned()),
        }?;
        if parts.len() != count || parts.iter().sum::<usize>() != whole {
            return Err("its parts are not the whole".to_owned());
        }
        let mut first = 0;
        for (name, count) in step.outputs.iter().zip(parts) {
            // Parts that nobody reads need no work.
            if self.uses.contains_key(name.as_str()) {
                let part = self.take(source, is_batches, first, count)?;
                self.known.insert(name, Known::Picture(part));
            }
            first += count;
        }
        Ok(())
    }

    fn slice(&mut self, step: &GraphStep) -> Result<Picture, Reason> {
        let mut source = self.plain(step, 0)?;
        let starts = self
            .wholes_or(step, 1, "starts")?
            .ok_or("it has no start")?;
        let ends = self.wholes_or(step, 2, "ends")?.ok_or("it has no end")?;
        let axes = match self.wholes_or(step, 3, "axes")? {
            Some(axes) => axes,
            None => (0..).take(starts.len()).collect(),
        };
        if has(step, 4) && self.wholes(step, 4)?.iter().any(|&step| step != 1) {
            return Err("it leaves out samples in between".to_owned());
        }
        if ends.len() != starts.len() || axes.len() != starts.len() {
            return Err("its starts and ends do not fit each other".to_owned());
        }
        let (mut before, mut behind) = ([0; 2], [0; 2]);
        for ((&start, &end), &axis) in starts.iter().zip(&ends).zip(&axes) {
            let axis = side(axis).ok_or("it cuts another side")?;
            if axis < 2 {
                let whole = [source.form.batches, source.form.channels][axis];
                let place = |place: i64| {
                    let whole = i64::try_from(whole).unwrap_or(i64::MAX);
                    let place = if place < 0 {
                        place.saturating_add(whole)
                    } else {
                        place
                    };
                    usize::try_from(place.clamp(0, whole)).unwrap_or_default()
                };
                let (start, end) = (place(start), place(end));
                let count = end.saturating_sub(start);
                source = self.take(source, axis == 0, start, count)?;
                continue;
            }
            // What is counted from the other edge would depend on the size.
            let axis = 3 - axis;
            before[axis] = usize::try_from(start).map_err(|_| "it starts at the far edge")?;
            behind[axis] = match end {
                i64::MIN..0 => usize::try_from(end.unsigned_abs()).unwrap_or(usize::MAX),
                // Files write the largest number for the end, in one of two sizes.
                end if end >= i64::from(i32::MAX) => 0,
                _ => return Err("it ends at a fixed place".to_owned()),
            };
        }
        if before == [0; 2] && behind == [0; 2] {
            return Ok(source);
        }
        let operation = Operation::Cut {
            source: source.number,
            before,
            behind,
        };
        self.add(operation, source.form)
    }

    fn pad(&mut self, step: &GraphStep) -> Result<Picture, Reason> {
        let source = self.plain(step, 0)?;
        let pads = self
            .wholes_or(step, 1, "pads")?
            .ok_or("it has no margins")?;
        let &[0, 0, top, left, 0, 0, bottom, right] = pads.as_slice() else {
            return Err("it does not only widen a picture".to_owned());
        };
        let value = if has(step, 2) {
            match self.floats(step, 2)?.1 {
                &[value] => value,
                _ => return Err("it is filled with several numbers".to_owned()),
            }
        } else {
            number(step, "value", 0.0)?
        };
        let padding = match choice(step, "mode", "constant")? {
            "constant" => Padding::Constant(value),
            "reflect" => Padding::Mirror,
            "edge" => Padding::Repeat,
            mode => return Err(format!("its mode is {mode}")),
        };
        let operation = Operation::Pad {
            source: source.number,
            before: [margin(left)?, margin(top)?],
            behind: [margin(right)?, margin(bottom)?],
            padding,
        };
        self.add(operation, source.form)
    }

    fn mean(&mut self, step: &GraphStep) -> Result<Picture, Reason> {
        let source = self.plain(step, 0)?;
        let operation = Operation::Mean {
            source: source.number,
        };
        self.add(operation, source.form)
    }

    fn resize(&mut self, step: &GraphStep) -> Result<Picture, Reason> {
        let source = self.plain(step, 0)?;
        // `Upsample` and the first `Resize` have no second input.
        let place = if step.inputs.len() == 2 { 1 } else { 2 };
        if !has(step, place) {
            return Err("it states a size, and not how many times as large".to_owned());
        }
        let &[1.0, 1.0, down, across] = self.floats(step, place)?.1 else {
            return Err("it does not only resize a picture".to_owned());
        };
        let scale = [across, down].map(f64::from);
        if scale
            .iter()
            .any(|scale| !(1.0 / 256.0..=256.0).contains(scale))
        {
            return Err(format!("it makes {across} by {down} samples of one"));
        }
        let usual = if step.inputs.len() == 2 {
            "asymmetric"
        } else {
            "half_pixel"
        };
        let places = match choice(step, "coordinate_transformation_mode", usual)? {
            "half_pixel" | "pytorch_half_pixel" => Places::Corners,
            "asymmetric" => Places::Starts,
            "align_corners" => Places::Ends,
            mode => return Err(format!("its samples lie as in {mode}")),
        };
        let between = match choice(step, "mode", "nearest")? {
            "linear" => Between::Line,
            "nearest" => match choice(step, "nearest_mode", "round_prefer_floor")? {
                "floor" => Between::Before,
                "round_prefer_floor" if step.inputs.len() == 2 => Between::Before,
                "round_prefer_floor" => Between::Nearest,
                mode => return Err(format!("it rounds places as in {mode}")),
            },
            mode => return Err(format!("its mode is {mode}")),
        };
        if scale == [1.0; 2] {
            return Ok(source);
        }
        let resize = Resize {
            scale,
            between,
            places,
        };
        let operation = Operation::Resize {
            source: source.number,
            resize,
        };
        self.add(operation, source.form)
    }

    fn rearrange(&mut self, step: &GraphStep) -> Result<Picture, Reason> {
        let source = self.plain(step, 0)?;
        let is_into_planes = step.kind == "SpaceToDepth";
        let block = usize::try_from(whole(step, "blocksize", 0)?).unwrap_or_default();
        if !(1..=MOST_WINDOW).contains(&block) || source.form.batches != 1 {
            return Err(format!("its blocks have sides of {block}"));
        }
        let is_block_first = match choice(step, "mode", "DCR")? {
            "CRD" if !is_into_planes => true,
            "DCR" => false,
            mode => return Err(format!("its mode is {mode}")),
        };
        let channels = if is_into_planes {
            source.form.channels * block * block
        } else {
            let (channels, rest) = (
                source.form.channels / (block * block),
                source.form.channels % (block * block),
            );
            if rest != 0 {
                return Err("its planes do not fill the blocks".to_owned());
            }
            channels
        };
        let operation = Operation::Rearrange {
            source: source.number,
            rearrange: Rearrange {
                block,
                is_into_planes,
                is_block_first,
            },
        };
        self.add(
            operation,
            Form {
                batches: 1,
                channels,
            },
        )
    }

    fn warp(&mut self, step: &GraphStep) -> Result<Picture, Reason> {
        let source = self.plain(step, 0)?;
        let places = self.picture(input(step, 1)?)?;
        let is_pairs = places.form.channels == 2 && places.form.batches == source.form.batches;
        if !places.is_turned || !is_pairs {
            return Err("its places are not pairs of planes".to_owned());
        }
        let mode = choice(step, "mode", "bilinear")?;
        if mode != "bilinear" && mode != "linear" {
            return Err(format!("its mode is {mode}"));
        }
        let has_zeros = match choice(step, "padding_mode", "zeros")? {
            "zeros" => true,
            "border" => false,
            mode => return Err(format!("beyond the edges it is {mode}")),
        };
        let warp = Warp {
            is_to_middles: whole(step, "align_corners", 0)? != 0,
            has_zeros,
        };
        let operation = Operation::Warp {
            source: source.number,
            places: places.number,
            warp,
        };
        self.add(operation, source.form)
    }

    fn attend(&mut self, step: &GraphStep) -> Result<Picture, Reason> {
        fn list<const COUNT: usize>(
            step: &GraphStep,
            name: &str,
        ) -> Result<[usize; COUNT], Reason> {
            let numbers = wholes(step, name)?.unwrap_or_default().iter();
            let numbers: Result<Vec<_>, _> = numbers.map(|&one| usize::try_from(one)).collect();
            let numbers = numbers.ok().and_then(|numbers| numbers.try_into().ok());
            numbers.ok_or_else(|| format!("its setting {name} is wrong"))
        }
        let pictures = [
            self.plain(step, 0)?,
            self.plain(step, 1)?,
            self.plain(step, 2)?,
        ];
        let first: [usize; 3] = list(step, "first")?;
        let part = |place: usize| Part {
            source: pictures[place].number,
            first: first[place],
        };
        let [heads, depth, value_depth] = list(step, "depths")?;
        let attention = Attention {
            queries: part(0),
            keys: part(1),
            values: part(2),
            heads,
            depth,
            value_depth,
            window: list(step, "window")?,
            shift: list(step, "shift")?,
            scale: number(step, "scale", 1.0)?,
            added: None,
        };
        if !attention.is_sound() {
            return Err("its windows are too large, or of no size".to_owned());
        }
        for (place, depth) in [depth, depth, value_depth].into_iter().enumerate() {
            let end = heads
                .checked_mul(depth)
                .and_then(|planes| planes.checked_add(first[place]));
            let form = pictures[place].form;
            if form.batches != 1 || end.is_none_or(|end| end > form.channels) {
                return Err("it takes more planes than there are".to_owned());
            }
        }
        let form = Form {
            batches: 1,
            channels: heads * value_depth,
        };
        let samples = attention.samples();
        check_form(Form {
            batches: heads,
            channels: samples,
        })?;
        let added = if has(step, 3) {
            let (shape, numbers) = self.floats(step, 3)?;
            if shape != [heads, samples, samples] {
                return Err(format!("the table for its scores has the sides {shape:?}"));
            }
            // The numbers for each sample begin with a new four.
            let mut padded = Vec::new();
            for row in numbers.chunks_exact(samples) {
                padded.extend_from_slice(row);
                padded.resize(padded.len().next_multiple_of(FOUR), 0.0);
            }
            Some(self.store(&padded)?)
        } else {
            None
        };
        self.add(Operation::Attend(Attention { added, ..attention }), form)
    }

    fn normalize(&mut self, step: &GraphStep) -> Result<Picture, Reason> {
        let source = self.plain(step, 0)?;
        let least = number(step, "epsilon", 1e-5)?;
        if source.form.batches != 1 || least <= 0.0 {
            return Err("it is not for one picture".to_owned());
        }
        let mut stored = [None; 2];
        for (place, stored) in stored.iter_mut().enumerate() {
            if !has(step, place + 1) {
                continue;
            }
            let (shape, numbers) = self.floats(step, place + 1)?;
            if shape != [source.form.channels] {
                return Err(format!("a table of it has the sides {shape:?}"));
            }
            let numbers = numbers.to_vec();
            *stored = Some(self.store(&numbers)?);
        }
        let [factors, biases] = stored;
        let normalize = Normalize {
            source: source.number,
            factors: factors.ok_or("it has no factors")?,
            biases,
            least,
        };
        self.add(Operation::Normalize(normalize), source.form)
    }

    /// Only for other batches: the planes lie as before then.
    fn reshape(&mut self, step: &GraphStep) -> Result<Picture, Reason> {
        let source = self.plain(step, 0)?;
        let other = || "it makes something else than a picture of the same size".to_owned();
        let &[batches, channels, 0, 0] = self.wholes(step, 1)? else {
            return Err(other());
        };
        let planes = source.form.planes();
        let known = |side: i64, whole: usize| match side {
            0 => Some(whole),
            side => usize::try_from(side).ok(),
        };
        let batches = known(batches, source.form.batches);
        let channels = known(channels, source.form.channels);
        let form = match (batches, channels) {
            (Some(batches), Some(channels)) => Form { batches, channels },
            (Some(batches @ 1..), None) => Form {
                batches,
                channels: planes / batches,
            },
            (None, Some(channels @ 1..)) => Form {
                batches: planes / channels,
                channels,
            },
            _ => return Err(other()),
        };
        if form.batches.checked_mul(form.channels) != Some(planes) {
            return Err(other());
        }
        Ok(Picture { form, ..source })
    }

    fn turn(&mut self, step: &GraphStep) -> Result<Picture, Reason> {
        let source = self.picture(input(step, 0)?)?;
        let is_turned = match (source.is_turned, wholes(step, "perm")?) {
            (_, Some([0, 1, 2, 3])) => source.is_turned,
            (false, Some([0, 2, 3, 1])) => true,
            (true, Some([0, 3, 1, 2])) => false,
            (_, order) => return Err(format!("it puts the sides in the order {order:?}")),
        };
        Ok(Picture {
            is_turned,
            ..source
        })
    }
}

fn check_form(form: Form) -> Result<(), Reason> {
    let planes = form.batches.saturating_mul(form.channels);
    if (1..=MOST_PLANES).contains(&planes) {
        Ok(())
    } else {
        Err(format!("a picture of it would have {planes} planes"))
    }
}

/// The picture that a network takes, and how many planes that has.
pub(super) fn input_of(graph: &Graph) -> Result<(&Input, usize), Reason> {
    // Older files list the tables among the inputs too.
    let is_input = |name: &str| !graph.tables.contains_key(name);
    let inputs: Vec<_> = graph
        .inputs
        .iter()
        .filter(|input| is_input(&input.name))
        .collect();
    let [input] = inputs.as_slice() else {
        return Err(format!("it takes {} inputs, and not one", inputs.len()));
    };
    let channels = match input.sides.as_slice() {
        [_, Some(channels), _, _] => *channels,
        [_, None, _, _] => {
            first_planes(graph, &input.name).ok_or("it does not say how many planes it takes")?
        }
        _ => return Err("it does not take pictures".to_owned()),
    };
    Ok((input, channels))
}

/// The planes that the first layer takes which reads `name`.
fn first_planes(graph: &Graph, name: &str) -> Option<usize> {
    let step = graph.steps.iter().find(|step| {
        step.kind == "Conv" && step.inputs.first().is_some_and(|input| input == name)
    })?;
    graph.tables.get(step.inputs.get(1)?)?.shape.get(1).copied()
}

/// The form of two pictures together. One plane counts for all of the other.
fn wider(left: Form, right: Form) -> Result<Form, Reason> {
    if left == right || right.planes() == 1 {
        Ok(left)
    } else if left.planes() == 1 {
        Ok(right)
    } else {
        Err(format!(
            "it combines {} planes with {}",
            left.channels, right.channels
        ))
    }
}

/// How the window of a layer moves, whose sides across and down are these.
pub(super) fn window(step: &GraphStep, [columns, rows]: [usize; 2]) -> Result<Window, Reason> {
    if wholes(step, "dilations")?.is_some_and(|wide| wide.iter().any(|&side| side != 1)) {
        return Err("its window has gaps".to_owned());
    }
    let mut window = Window {
        sides: [columns, rows],
        stride: pair(wholes(step, "strides")?, [1, 1])?,
        before: [0; 2],
        behind: [0; 2],
    };
    if [columns, rows]
        .iter()
        .any(|&side| !(1..=MOST_WINDOW).contains(&side))
    {
        return Err(format!("its window has the sides {columns}x{rows}"));
    }
    if let Some(Setting::Text(how)) = step.settings.get("auto_pad")
        && how != "NOTSET"
        && how != "VALID"
    {
        // So that the result has the size of the picture. With other strides, what is missing
        // depends on the size.
        if step.kind != "Conv" || window.stride != [1, 1] {
            return Err("its margins follow from the size".to_owned());
        }
        let less = window.sides.map(|side| (side - 1) / 2);
        let more = window.sides.map(|side| side / 2);
        [window.before, window.behind] = match how.as_str() {
            "SAME_UPPER" => [less, more],
            "SAME_LOWER" => [more, less],
            _ => return Err(format!("its margins are {how}")),
        };
        return Ok(window);
    }
    if let Some(pads) = wholes(step, "pads")? {
        let &[top, left, bottom, right] = pads else {
            return Err("it has other margins than four".to_owned());
        };
        window.before = [margin(left)?, margin(top)?];
        window.behind = [margin(right)?, margin(bottom)?];
    }
    if step.kind == "ConvTranspose" {
        if step.settings.contains_key("output_shape") {
            return Err("it states a size".to_owned());
        }
        // Rows and columns that no margin takes away.
        let more = pair(wholes(step, "output_padding")?, [0, 0])?;
        for (behind, more) in window.behind.iter_mut().zip(more) {
            *behind = behind
                .checked_sub(more)
                .ok_or("it makes more than it covers")?;
        }
    }
    Ok(window)
}

pub(super) fn has(step: &GraphStep, place: usize) -> bool {
    step.inputs.get(place).is_some_and(|name| !name.is_empty())
}

pub(super) fn input(step: &GraphStep, place: usize) -> Result<&str, Reason> {
    let name = step.inputs.get(place).filter(|name| !name.is_empty());
    name.map(String::as_str)
        .ok_or_else(|| "it reads too little".to_owned())
}

/// Sides count from the first, or with negative numbers from the last of four.
fn side(axis: i64) -> Option<usize> {
    let axis = if axis < 0 { axis.checked_add(4)? } else { axis };
    usize::try_from(axis).ok().filter(|&axis| axis < 4)
}

fn margin(number: i64) -> Result<usize, Reason> {
    margin_of(number, MOST_WINDOW * 16)
}

fn margin_of(number: i64, most: usize) -> Result<usize, Reason> {
    let margin = usize::try_from(number)
        .ok()
        .filter(|&number| number <= most);
    margin.ok_or_else(|| format!("{number} is no size of a part or a margin"))
}

/// Numbers for the sides down and across, in the other order.
fn pair(numbers: Option<&[i64]>, usual: [usize; 2]) -> Result<[usize; 2], Reason> {
    let Some(numbers) = numbers else {
        return Ok(usual);
    };
    let &[down, across] = numbers else {
        return Err("it is not for pictures".to_owned());
    };
    let pair = [margin(across)?, margin(down)?];
    // Strides.
    if usual[0] > 0 && pair.contains(&0) {
        return Err("its window does not move".to_owned());
    }
    Ok(pair)
}

pub(super) fn number(step: &GraphStep, name: &str, usual: f32) -> Result<f32, Reason> {
    match step.settings.get(name) {
        None => Ok(usual),
        Some(Setting::Number(number)) if number.is_finite() => Ok(*number),
        Some(_) => Err(format!("its setting {name} is no number")),
    }
}

pub(super) fn whole(step: &GraphStep, name: &str, usual: i64) -> Result<i64, Reason> {
    match step.settings.get(name) {
        None => Ok(usual),
        Some(Setting::Whole(number)) => Ok(*number),
        Some(_) => Err(format!("its setting {name} is no whole number")),
    }
}

pub(super) fn wholes<'step>(
    step: &'step GraphStep,
    name: &str,
) -> Result<Option<&'step [i64]>, Reason> {
    match step.settings.get(name) {
        None => Ok(None),
        Some(Setting::Wholes(numbers)) => Ok(Some(numbers)),
        Some(_) => Err(format!("its setting {name} holds no whole numbers")),
    }
}

pub(super) fn choice<'step>(
    step: &'step GraphStep,
    name: &str,
    usual: &'static str,
) -> Result<&'step str, Reason> {
    match step.settings.get(name) {
        None => Ok(usual),
        Some(Setting::Text(text)) => Ok(text),
        Some(_) => Err(format!("its setting {name} is no text")),
    }
}

pub(super) fn constant(step: &GraphStep) -> Result<Table, Reason> {
    let single = |numbers| Table {
        shape: Vec::new(),
        numbers,
    };
    let row = |count, numbers| Table {
        shape: vec![count],
        numbers,
    };
    match step.settings.values().next() {
        Some(Setting::Table(table)) => Ok(table.clone()),
        Some(Setting::Number(number)) => Ok(single(Numbers::Floats(vec![*number]))),
        Some(Setting::Whole(number)) => Ok(single(Numbers::Wholes(vec![*number]))),
        Some(Setting::Numbers(numbers)) => Ok(row(numbers.len(), Numbers::Floats(numbers.clone()))),
        Some(Setting::Wholes(numbers)) => Ok(row(numbers.len(), Numbers::Wholes(numbers.clone()))),
        _ => Err("it holds no numbers".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::Fit;
    use crate::weights::onnx;

    const UNET: &[u8] = include_bytes!("../../tests/data/steps_unet.onnx");
    const COMPACT: &[u8] = include_bytes!("../../tests/data/steps_compact.onnx");
    const FLOW: &[u8] = include_bytes!("../../tests/data/steps_flow.onnx");
    const BETWEEN: &[u8] = include_bytes!("../../tests/data/steps_between.onnx");
    const WINDOWS: &[u8] = include_bytes!("../../tests/data/steps_windows.onnx");
    const BLOCKS: &[u8] = include_bytes!("../../tests/data/steps_blocks.onnx");

    fn graph(file: &[u8]) -> Graph {
        onnx::graph(file).expect("a good file")
    }

    /// What is wrong with a network after a change.
    fn reason(file: &[u8], change: impl FnOnce(&mut Graph)) -> Reason {
        let mut graph = graph(file);
        change(&mut graph);
        let made = compile(&graph).and_then(|program| program.fit());
        made.expect_err("it cannot be used")
    }

    /// The first step of a kind.
    fn step<'graph>(graph: &'graph mut Graph, kind: &str) -> &'graph mut GraphStep {
        let mut steps = graph.steps.iter_mut();
        steps.find(|step| step.kind == kind).expect("it has one")
    }

    fn set(graph: &mut Graph, kind: &str, name: &str, value: Setting) {
        step(graph, kind).settings.insert(name.to_owned(), value);
    }

    #[test]
    fn layers_take_over_what_follows() {
        let program = compile(&graph(COMPACT)).expect("it can be used");
        let layers: Vec<&Layer> = program
            .operations
            .iter()
            .filter_map(|operation| match operation {
                Operation::Layer(layer) => Some(layer),
                _ => None,
            })
            .collect();
        assert!(matches!(layers[1].bend, Bend::Slopes(_)), "{layers:?}");
        assert_eq!(layers[2].bend, Bend::Within(-0.5, 0.75));
        // Only the sixth gets what is added to its result, so both have the same size for sure.
        let added: Vec<_> = layers.iter().map(|layer| layer.added_after).collect();
        let before = layers[5].source;
        assert_eq!(added, [None, None, None, None, None, Some(before), None]);
        let program = compile(&graph(UNET)).expect("it can be used");
        let bends = |operation: &Operation| matches!(operation, Operation::Bend { .. });
        assert!(!program.operations.iter().any(bends), "{program:?}");
    }

    #[test]
    fn networks_say_what_frames_they_take() {
        let fit = |file| compile(&graph(file)).and_then(|program| program.fit());
        let unet = Fit {
            step: 2,
            least: 6,
            enlarges: 2,
            reach: Some(4),
        };
        assert_eq!(fit(UNET), Ok(unet));
        let flow = fit(FLOW).expect("it can be used");
        assert_eq!((flow.step, flow.enlarges, flow.reach), (2, 1, None));
    }

    #[test]
    fn what_cannot_be_used_is_said() {
        let reason_of =
            |kind: &str, name: &str, value| reason(UNET, |graph| set(graph, kind, name, value));
        for (found, part) in [
            (
                reason(UNET, |graph| step(graph, "Relu").kind = "Tanh".to_owned()),
                "its step Tanh cannot be used: it is not supported",
            ),
            (reason_of("Conv", "group", Setting::Whole(3)), "in groups"),
            (
                reason_of("Conv", "dilations", Setting::Wholes(vec![2, 2])),
                "has gaps",
            ),
            (
                reason_of("Conv", "strides", Setting::Wholes(vec![0, 1])),
                "does not move",
            ),
            (
                reason_of("Conv", "pads", Setting::Wholes(vec![-1, 0, 0, 0])),
                "-1 is no size",
            ),
            (
                reason_of(
                    "ConvTranspose",
                    "auto_pad",
                    Setting::Text("SAME_UPPER".to_owned()),
                ),
                "its margins follow from the size",
            ),
            (
                reason_of("Conv", "auto_pad", Setting::Text("SAME".to_owned())),
                "its margins are SAME",
            ),
            (
                reason_of("Pad", "mode", Setting::Text("wrap".to_owned())),
                "its mode is wrap",
            ),
            (
                reason(UNET, |graph| step(graph, "Conv").inputs[0].clear()),
                "reads too little",
            ),
            (
                reason(UNET, |graph| {
                    step(graph, "Conv").inputs[0] = "nothing".to_owned();
                }),
                "`nothing`, which no step before it makes",
            ),
            (reason(UNET, |graph| graph.inputs.clear()), "takes 0 inputs"),
            (
                reason(UNET, |graph| graph.outputs.push("input".to_owned())),
                "makes 2 results",
            ),
            (
                reason(UNET, |graph| {
                    graph.steps.pop();
                    graph.outputs = graph.steps[0].outputs.clone();
                }),
                "a whole number of times larger",
            ),
        ] {
            assert!(found.contains(part), "{found}");
        }
    }

    #[test]
    fn attention_becomes_few_operations() {
        for (file, step, windows) in [(WINDOWS, 4, [[4, 4], [4, 2]]), (BLOCKS, 8, [[4, 4]; 2])] {
            let graph = graph(file);
            let program = compile(&graph).expect("it can be used");
            assert_eq!(program.fit().map(|fit| fit.step), Ok(step));
            let count = program.operations.len();
            assert!(count * 5 < graph.steps.len(), "{count}: {program:?}");
            let attended: Vec<&Attention> = program
                .operations
                .iter()
                .filter_map(|operation| match operation {
                    Operation::Attend(attention) => Some(attention),
                    _ => None,
                })
                .collect();
            let found: Vec<_> = attended.iter().map(|one| one.window).collect();
            assert_eq!(found, windows, "the windows are not square");
            let shifts: Vec<_> = attended.iter().map(|one| one.shift).collect();
            assert_eq!(shifts[0], [0, 0], "only the second is shifted");
            assert!(shifts[1].iter().all(|&shift| shift > 0), "{shifts:?}");
        }
    }

    #[test]
    fn unknown_kinds_of_attention_are_refused() {
        let other = |kind: &str| {
            let kind = kind.to_owned();
            move |graph: &mut Graph| step(graph, &kind).kind = "Identity".to_owned()
        };
        for (found, part) in [
            // What is hidden is not what comes from the other side.
            (reason(BLOCKS, other("Not")), "leave out other samples"),
            (reason(BLOCKS, other("Softmax")), "MatMul cannot be used"),
            (
                reason(BLOCKS, |graph| {
                    set(graph, "Softmax", "axis", Setting::Whole(3))
                }),
                "not of a window",
            ),
            (
                reason(BLOCKS, |graph| {
                    set(graph, "LayerNormalization", "axis", Setting::Whole(1));
                }),
                "planes of each sample",
            ),
            // One table that many steps read.
            (
                reason(BLOCKS, |graph| {
                    let large = Table {
                        shape: vec![10, 1 << 16],
                        numbers: Numbers::Floats(vec![0.0; 10 << 16]),
                    };
                    graph.tables.insert("large".to_owned(), Arc::new(large));
                    let of = step(graph, "MatMul").inputs[0].clone();
                    let more = (0..200).map(|number| GraphStep {
                        kind: "MatMul".to_owned(),
                        inputs: vec![of.clone(), "large".to_owned()],
                        outputs: vec![format!("more_{number}")],
                        ..GraphStep::default()
                    });
                    let first = graph.steps.iter().position(|step| step.kind == "MatMul");
                    let first = first.expect("it has one");
                    graph.steps.splice(first..first, more);
                }),
                "too many numbers",
            ),
            (
                reason(BLOCKS, |graph| {
                    let text = Setting::Text("tanh".to_owned());
                    set(graph, "Gelu", "approximate", text);
                }),
                "another one",
            ),
            (
                reason(WINDOWS, |graph| {
                    step(graph, "Erf").inputs[0] = "input".to_owned();
                }),
                "only supported as a part of GELU",
            ),
        ] {
            assert!(found.contains(part), "{found}");
        }
    }

    /// The steps of networks with attention are followed, so a damaged number can lead anywhere.
    #[test]
    fn damaged_networks_with_attention_do_no_harm() {
        for file in [WINDOWS, BLOCKS] {
            let mut damaged = file.to_vec();
            // The steps are first, and then the tables, of which the last ones are small.
            for at in (0..file.len()).step_by(997) {
                damaged[at] ^= 0x41;
                if let Ok(graph) = onnx::graph(&damaged) {
                    drop(compile(&graph).and_then(|program| program.fit()));
                }
                damaged[at] = file[at];
            }
        }
    }

    /// A small file can have one large table, and many steps that read it.
    #[test]
    fn small_files_cannot_ask_for_much() {
        let found = reason(COMPACT, |graph| {
            let weights = Table {
                shape: vec![1024, 1024, 1, 1],
                numbers: Numbers::Floats(vec![0.0; 1 << 20]),
            };
            graph.tables.insert("large".to_owned(), Arc::new(weights));
            let sides = vec![1024, 1, 1, 1];
            let first = Table {
                shape: sides,
                numbers: Numbers::Floats(vec![0.0; 1024]),
            };
            graph.tables.insert("first".to_owned(), Arc::new(first));
            let conv = |source: &str, table: &str, made: &str| GraphStep {
                kind: "Conv".to_owned(),
                inputs: vec![source.to_owned(), table.to_owned()],
                outputs: vec![made.to_owned()],
                ..GraphStep::default()
            };
            graph.steps = vec![conv("input", "first", "made")];
            graph
                .steps
                .extend((0..100).map(|_| conv("made", "large", "made")));
        });
        assert!(found.contains("too many numbers"), "{found}");
    }

    /// Whatever is in a file, it ends, and without a panic.
    #[test]
    fn damaged_files_do_no_harm() {
        for file in [UNET, COMPACT, FLOW, BETWEEN] {
            let mut damaged = file.to_vec();
            // Most of a file are weights, whose numbers do not matter.
            let end = 2500.min(file.len());
            for at in (0..end).chain((end..file.len()).step_by(37)) {
                for change in [0x01, 0x80, 0xFF] {
                    damaged[at] ^= change;
                    // It may still be a good file, with another number in it.
                    if let Ok(graph) = onnx::graph(&damaged) {
                        drop(compile(&graph).and_then(|program| program.fit()));
                    }
                    damaged[at] = file[at];
                }
            }
        }
    }

    /// A file of some kilobytes could otherwise fill the memory.
    #[test]
    fn there_is_a_limit_for_steps() {
        let why = reason(BETWEEN, |graph| {
            let more = (0..MOST_OPERATIONS).map(|number| GraphStep {
                kind: "Sigmoid".to_owned(),
                inputs: vec!["input".to_owned()],
                outputs: vec![format!("more_{number}")],
                ..GraphStep::default()
            });
            graph.steps.extend(more);
        });
        assert!(why.contains("too many steps"), "{why}");
    }
}
