//! Files of the ONNX format: the steps of a network, and its tables of numbers.
//!
//! Such a file is a message of Protocol Buffers: fields one after the other, each with a number
//! that says what it is.

use std::collections::HashMap;
use std::sync::Arc;

use super::error::Unusable;
use super::pickle::MOST_TEXT;
use super::tensor::Tensor;

/// The first field of a file says which version of the format it has.
const START: u8 = 0x08;

/// More tables or steps than any network here has.
const MOST_PARTS: usize = 1 << 15;

/// More sides than any table here has.
const MOST_SIDES: usize = 8;

// The numbers of the fields.
const MODEL_GRAPH: u64 = 7;
const GRAPH_STEP: u64 = 1;
const GRAPH_TABLE: u64 = 5;
const GRAPH_INPUT: u64 = 11;
const GRAPH_OUTPUT: u64 = 12;
const STEP_INPUT: u64 = 1;
const STEP_OUTPUT: u64 = 2;
const STEP_KIND: u64 = 4;
const STEP_SETTING: u64 = 5;
const SETTING_NAME: u64 = 1;
const SETTING_NUMBER: u64 = 2;
const SETTING_WHOLE: u64 = 3;
const SETTING_TEXT: u64 = 4;
const SETTING_TABLE: u64 = 5;
const SETTING_NUMBERS: u64 = 7;
const SETTING_WHOLES: u64 = 8;
const TABLE_SIDES: u64 = 1;
const TABLE_TYPE: u64 = 2;
const TABLE_FLOATS: u64 = 4;
const TABLE_NARROW_WHOLES: u64 = 5;
const TABLE_WHOLES: u64 = 7;
const TABLE_NAME: u64 = 8;
const TABLE_BYTES: u64 = 9;

// The types of tables.
const FLOATS: u64 = 1;
const NARROW_WHOLES: u64 = 6;
const WHOLES: u64 = 7;
const TRUTHS: u64 = 9;
const HALF_FLOATS: u64 = 10;
const DOUBLE_FLOATS: u64 = 11;

/// What a file holds, for the networks that are written by hand.
#[derive(Debug, Default)]
pub(super) struct Read {
    pub tensors: HashMap<String, Tensor>,
    /// What each step of the network does, in their order.
    pub steps: Vec<String>,
}

/// A network as the file describes it.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Graph {
    pub steps: Vec<GraphStep>,
    pub tables: HashMap<String, Arc<Table>>,
    pub inputs: Vec<Input>,
    pub outputs: Vec<String>,
}

/// What a network gets.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Input {
    pub name: String,
    /// Its sides, as far as the file says them.
    pub sides: Vec<Option<usize>>,
}

/// One step. What it reads and makes has names.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct GraphStep {
    pub kind: String,
    /// Empty names stand for what is left out.
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
    pub settings: HashMap<String, Setting>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Setting {
    Number(f32),
    Whole(i64),
    Text(String),
    Table(Table),
    Numbers(Vec<f32>),
    Wholes(Vec<i64>),
    /// What no step here knows.
    Other,
}

/// Numbers in rows of rows. The last side of `shape` changes fastest.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Table {
    pub shape: Vec<usize>,
    pub numbers: Numbers,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Numbers {
    Floats(Vec<f32>),
    Wholes(Vec<i64>),
    /// Of a type with this number, which was not read.
    Other(u64),
}

enum Value<'bytes> {
    Number(u64),
    Bytes(&'bytes [u8]),
    /// A number of 4 bytes.
    Four([u8; 4]),
    /// A number of 8 bytes, which nothing here needs.
    Other,
}

/// The fields of a message that are left.
struct Fields<'bytes>(&'bytes [u8]);

impl<'bytes> Fields<'bytes> {
    fn take(&mut self, count: u64) -> Result<&'bytes [u8], Unusable> {
        let count = usize::try_from(count).map_err(|_| Unusable::ends_early())?;
        let (taken, rest) = self
            .0
            .split_at_checked(count)
            .ok_or_else(Unusable::ends_early)?;
        self.0 = rest;
        Ok(taken)
    }

    /// A number of up to 64 bits, seven of them in each byte. All but the last have the highest
    /// bit set.
    fn number(&mut self) -> Result<u64, Unusable> {
        let mut number = 0;
        for shift in (0..u64::BITS).step_by(7) {
            let byte = self.take(1)?[0];
            number |= u64::from(byte & 0x7F) << shift;
            if byte < 0x80 {
                return Ok(number);
            }
        }
        Err(Unusable::new("a number in it is too long"))
    }

    fn next(&mut self) -> Result<Option<(u64, Value<'bytes>)>, Unusable> {
        if self.0.is_empty() {
            return Ok(None);
        }
        let key = self.number()?;
        let value = match key & 7 {
            0 => Value::Number(self.number()?),
            1 => {
                self.take(8)?;
                Value::Other
            }
            2 => {
                let size = self.number()?;
                Value::Bytes(self.take(size)?)
            }
            5 => {
                let (bytes, _) = self.take(4)?.as_chunks::<4>();
                Value::Four(bytes[0])
            }
            _ => return Err(Unusable::new("it is no file of ONNX, or it is damaged")),
        };
        Ok(Some((key >> 3, value)))
    }
}

fn too_much() -> Unusable {
    Unusable::new("there is too much in it")
}

pub(super) fn is_onnx(bytes: &[u8]) -> bool {
    bytes.first() == Some(&START)
}

/// Reads only what the networks that are written by hand need.
pub(super) fn read(bytes: &[u8]) -> Result<Read, Unusable> {
    let graph = graph(bytes)?;
    let mut read = Read {
        steps: graph.steps.into_iter().map(|step| step.kind).collect(),
        ..Read::default()
    };
    for (name, table) in graph.tables {
        let table = Arc::unwrap_or_clone(table);
        let numbers = match table.numbers {
            Numbers::Floats(numbers) => numbers,
            Numbers::Wholes(_) => return Err(only_floats(&name, WHOLES)),
            Numbers::Other(kind) => return Err(only_floats(&name, kind)),
        };
        // Single numbers are settings of steps, such as black and white.
        if !table.shape.is_empty() {
            let shape = table.shape;
            read.tensors.insert(name, Tensor { shape, numbers });
        }
    }
    Ok(read)
}

fn only_floats(name: &str, kind: u64) -> Unusable {
    Unusable::new(format!(
        "{name} has numbers of type {kind}, but only 32-bit floats are supported"
    ))
}

/// Reads a whole network.
pub(crate) fn graph(bytes: &[u8]) -> Result<Graph, Unusable> {
    let mut model = Fields(bytes);
    let mut graph = None;
    while let Some((field, value)) = model.next()? {
        if let (MODEL_GRAPH, Value::Bytes(bytes)) = (field, value)
            && graph.replace(bytes).is_some()
        {
            return Err(Unusable::new("it has two networks"));
        }
    }
    let mut fields = Fields(graph.ok_or_else(|| Unusable::new("it holds no network"))?);
    let mut graph = Graph::default();
    while let Some((field, value)) = fields.next()? {
        match (field, value) {
            (GRAPH_STEP, Value::Bytes(bytes)) => graph.steps.push(step(bytes)?),
            (GRAPH_TABLE, Value::Bytes(bytes)) => {
                let (name, table) = table(bytes)?;
                if name.is_empty() {
                    return Err(Unusable::new("it has a table without a name"));
                }
                if graph.tables.contains_key(&name) {
                    return Err(Unusable::new(format!("it has two tables {name}")));
                }
                graph.tables.insert(name, table.into());
            }
            (GRAPH_INPUT, Value::Bytes(bytes)) => graph.inputs.push(input(bytes)?),
            (GRAPH_OUTPUT, Value::Bytes(bytes)) => graph.outputs.push(input(bytes)?.name),
            _ => {}
        }
        let parts = [
            graph.steps.len(),
            graph.tables.len(),
            graph.inputs.len(),
            graph.outputs.len(),
        ];
        if parts.iter().any(|&count| count > MOST_PARTS) {
            return Err(too_much());
        }
    }
    Ok(graph)
}

fn text(bytes: &[u8]) -> Result<String, Unusable> {
    if bytes.len() > MOST_TEXT {
        return Err(too_much());
    }
    let text = str::from_utf8(bytes).map_err(|_| Unusable::new("a name in it is no text"))?;
    Ok(text.to_owned())
}

/// The name and sides of what the network gets or makes.
fn input(bytes: &[u8]) -> Result<Input, Unusable> {
    /// The first message in `bytes` that is in `field`.
    fn inner(bytes: &[u8], field: u64) -> Result<&[u8], Unusable> {
        let mut fields = Fields(bytes);
        while let Some((found, value)) = fields.next()? {
            if let Value::Bytes(bytes) = value
                && found == field
            {
                return Ok(bytes);
            }
        }
        Ok(&[])
    }

    let mut input = Input {
        name: text(inner(bytes, 1)?)?,
        ..Input::default()
    };
    // A type holds a table, a table a shape, and a shape its sides.
    let mut sides = Fields(inner(inner(inner(bytes, 2)?, 1)?, 2)?);
    while let Some((_, value)) = sides.next()? {
        let Value::Bytes(bytes) = value else { continue };
        let side = match Fields(bytes).next()? {
            // Without a limit, it is 0 or less.
            Some((1, Value::Number(side))) => usize::try_from(side.cast_signed()).ok(),
            _ => None,
        };
        input.sides.push(side.filter(|&side| side > 0));
        if input.sides.len() > MOST_SIDES {
            return Err(too_much());
        }
    }
    Ok(input)
}

fn step(bytes: &[u8]) -> Result<GraphStep, Unusable> {
    let mut fields = Fields(bytes);
    let mut step = GraphStep::default();
    while let Some((field, value)) = fields.next()? {
        let Value::Bytes(bytes) = value else { continue };
        match field {
            STEP_INPUT => step.inputs.push(text(bytes)?),
            STEP_OUTPUT => step.outputs.push(text(bytes)?),
            STEP_KIND => step.kind = text(bytes)?,
            STEP_SETTING => {
                let (name, setting) = setting(bytes)?;
                step.settings.insert(name, setting);
            }
            _ => {}
        }
    }
    Ok(step)
}

fn setting(bytes: &[u8]) -> Result<(String, Setting), Unusable> {
    let mut fields = Fields(bytes);
    let mut name = String::new();
    let mut setting = Setting::Other;
    while let Some((field, value)) = fields.next()? {
        match (field, value) {
            (SETTING_NAME, Value::Bytes(bytes)) => name = text(bytes)?,
            (SETTING_NUMBER, Value::Four(bytes)) => {
                setting = Setting::Number(f32::from_le_bytes(bytes));
            }
            (SETTING_WHOLE, Value::Number(number)) => {
                setting = Setting::Whole(number.cast_signed());
            }
            (SETTING_TEXT, Value::Bytes(bytes)) => setting = Setting::Text(text(bytes)?),
            (SETTING_TABLE, Value::Bytes(bytes)) => setting = Setting::Table(table(bytes)?.1),
            (SETTING_NUMBERS, value) => {
                let mut numbers = match setting {
                    Setting::Numbers(numbers) => numbers,
                    _ => Vec::new(),
                };
                add_floats(&mut numbers, &value);
                setting = Setting::Numbers(numbers);
            }
            (SETTING_WHOLES, value) => {
                let mut numbers = match setting {
                    Setting::Wholes(numbers) => numbers,
                    _ => Vec::new(),
                };
                add_wholes(&mut numbers, &value)?;
                setting = Setting::Wholes(numbers);
            }
            _ => {}
        }
    }
    Ok((name, setting))
}

/// Adds the numbers of a field, which can hold one or all of them.
fn add_floats(numbers: &mut Vec<f32>, value: &Value<'_>) {
    match value {
        Value::Four(bytes) => numbers.push(f32::from_le_bytes(*bytes)),
        Value::Bytes(bytes) => {
            let (all, _) = bytes.as_chunks::<4>();
            numbers.extend(all.iter().map(|&bytes| f32::from_le_bytes(bytes)));
        }
        Value::Number(_) | Value::Other => {}
    }
}

fn add_wholes(numbers: &mut Vec<i64>, value: &Value<'_>) -> Result<(), Unusable> {
    match value {
        Value::Number(number) => numbers.push(number.cast_signed()),
        Value::Bytes(bytes) => {
            let mut all = Fields(bytes);
            while !all.0.is_empty() {
                numbers.push(all.number()?.cast_signed());
            }
        }
        Value::Four(_) | Value::Other => {}
    }
    Ok(())
}

/// The numbers of a file come as bytes, or as fields of their own.
fn table(bytes: &[u8]) -> Result<(String, Table), Unusable> {
    let mut table = Fields(bytes);
    let mut name = String::new();
    let mut sides = Vec::new();
    let mut raw: &[u8] = &[];
    let mut floats = Vec::new();
    let mut wholes = Vec::new();
    let mut narrow_wholes = Vec::new();
    let mut kind = 0;
    while let Some((field, value)) = table.next()? {
        match (field, value) {
            (TABLE_SIDES, value) => {
                add_wholes(&mut sides, &value)?;
                if sides.len() > MOST_SIDES {
                    return Err(too_much());
                }
            }
            (TABLE_TYPE, Value::Number(number)) => kind = number,
            (TABLE_NAME, Value::Bytes(bytes)) => name = text(bytes)?,
            (TABLE_BYTES, Value::Bytes(bytes)) => raw = bytes,
            (TABLE_FLOATS, value) => add_floats(&mut floats, &value),
            (TABLE_WHOLES, value) => add_wholes(&mut wholes, &value)?,
            // Some files hold other numbers in the field of another type.
            (TABLE_NARROW_WHOLES, value) => add_wholes(&mut narrow_wholes, &value)?,
            _ => {}
        }
    }
    let misplaced = || {
        Unusable::new(format!(
            "the numbers of {name} are not where they should be"
        ))
    };
    let shape: Result<Vec<usize>, _> = sides.into_iter().map(usize::try_from).collect();
    let shape = shape.map_err(|_| misplaced())?;
    let (numbers, rest) = match kind {
        FLOATS => {
            let (all, rest) = raw.as_chunks::<4>();
            floats.extend(all.iter().map(|&bytes| f32::from_le_bytes(bytes)));
            (Numbers::Floats(floats), rest)
        }
        HALF_FLOATS => {
            let (all, rest) = raw.as_chunks::<2>();
            let bits = all.iter().map(|&bytes| u16::from_le_bytes(bytes));
            let bits = bits.chain(
                narrow_wholes
                    .iter()
                    .filter_map(|&bits| u16::try_from(bits).ok()),
            );
            (Numbers::Floats(bits.map(half).collect()), rest)
        }
        #[expect(clippy::cast_possible_truncation, reason = "the GPU has 32-bit floats")]
        DOUBLE_FLOATS => {
            let (all, rest) = raw.as_chunks::<8>();
            let all = all.iter().map(|&bytes| f64::from_le_bytes(bytes) as f32);
            (Numbers::Floats(all.collect()), rest)
        }
        WHOLES => {
            let (all, rest) = raw.as_chunks::<8>();
            wholes.extend(all.iter().map(|&bytes| i64::from_le_bytes(bytes)));
            (Numbers::Wholes(wholes), rest)
        }
        TRUTHS => {
            narrow_wholes.extend(raw.iter().map(|&byte| i64::from(byte)));
            (Numbers::Wholes(narrow_wholes), &[][..])
        }
        NARROW_WHOLES => {
            let (all, rest) = raw.as_chunks::<4>();
            narrow_wholes.extend(
                all.iter()
                    .map(|&bytes| i64::from(i32::from_le_bytes(bytes))),
            );
            (Numbers::Wholes(narrow_wholes), rest)
        }
        kind => {
            return Ok((
                name,
                Table {
                    shape,
                    numbers: Numbers::Other(kind),
                },
            ));
        }
    };
    let found = match &numbers {
        Numbers::Floats(numbers) => numbers.len(),
        Numbers::Wholes(numbers) => numbers.len(),
        Numbers::Other(_) => 0,
    };
    let count = shape
        .iter()
        .try_fold(1_usize, |count, &side| count.checked_mul(side));
    // Files can also keep their numbers elsewhere.
    if !rest.is_empty() || count != Some(found) {
        return Err(misplaced());
    }
    if let Numbers::Floats(numbers) = &numbers
        && let Some(number) = numbers.iter().find(|number| !number.is_finite())
    {
        return Err(Unusable::new(format!("{name} has {number} in it")));
    }
    Ok((name, Table { shape, numbers }))
}

/// The number that a float of 16 bits stands for.
fn half(bits: u16) -> f32 {
    let sign = if bits >> 15 == 1 { -1.0 } else { 1.0 };
    let exponent = i32::from(bits >> 10 & 0x1F);
    let fraction = f32::from(bits & 0x3FF) / 1024.0;
    sign * match exponent {
        0 => fraction * 2.0_f32.powi(-14),
        31 if fraction == 0.0 => f32::INFINITY,
        31 => f32::NAN,
        _ => (1.0 + fraction) * 2.0_f32.powi(exponent - 15),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A field with bytes, which must be fewer than 2^14.
    fn field(number: u64, bytes: &[u8]) -> Vec<u8> {
        let size = [bytes.len() as u8 | 0x80, (bytes.len() >> 7) as u8];
        [&[(number << 3 | 2) as u8], &size[..], bytes].concat()
    }

    /// A table of these sides, with the numbers 0, 1, 2 and so on.
    fn table(name: &str, sides: &[u8], count: usize) -> Vec<u8> {
        let numbers: Vec<u8> = (0..count)
            .flat_map(|number| (number as f32).to_le_bytes())
            .collect();
        let sides = sides.iter().flat_map(|&side| [0x08, side]);
        let parts = [
            sides.collect(),
            b"\x10\x01".to_vec(),
            field(TABLE_NAME, name.as_bytes()),
            field(TABLE_BYTES, &numbers),
        ];
        field(GRAPH_TABLE, &parts.concat())
    }

    fn file(parts: &[Vec<u8>]) -> Vec<u8> {
        // Its graph can have more bytes than `field` takes.
        let graph = parts.concat();
        let size = [
            graph.len() as u8 | 0x80,
            (graph.len() >> 7) as u8 | 0x80,
            (graph.len() >> 14) as u8,
        ];
        [b"\x08\x0A\x3A".as_slice(), &size, &graph].concat()
    }

    fn reason(bytes: &[u8]) -> String {
        match read(bytes) {
            Ok(read) => panic!("it was read: {read:?}"),
            Err(unusable) => unusable.to_string(),
        }
    }

    #[test]
    fn tables_and_steps_are_read() {
        let step = |kind: &[u8]| field(GRAPH_STEP, &field(STEP_KIND, kind));
        // Sides in one field, and fields with numbers of 8 and of 4 bytes, which are left out.
        let numbers = [1.5_f32, -2.0].map(f32::to_le_bytes);
        let packed = [
            field(TABLE_SIDES, &[2, 1]),
            b"\x51ABCDEFGH\x5DABCD\x10\x01".to_vec(),
            field(TABLE_NAME, b"packed"),
            field(TABLE_BYTES, numbers.as_flattened()),
        ];
        let parts = [
            step(b"Conv"),
            table("plain", &[2, 3], 6),
            field(GRAPH_TABLE, &packed.concat()),
            table("black", &[], 1),
            step(b"Relu"),
        ];
        let read = read(&file(&parts)).expect("a good file");
        assert_eq!(read.steps, ["Conv", "Relu"]);
        assert_eq!(read.tensors.len(), 2, "a single number is no table");
        let plain = &read.tensors["plain"];
        assert_eq!(plain.shape, [2, 3]);
        assert_eq!(plain.numbers, [0.0, 1.0, 2.0, 3.0, 4.0, 5.0]);
        let packed = &read.tensors["packed"];
        assert_eq!(packed.shape, [2, 1]);
        assert_eq!(packed.numbers, [1.5, -2.0]);
    }

    #[test]
    fn only_the_numbers_of_its_type_count() {
        let numbers = |kind| {
            let parts = [
                b"\x08\x02\x10".to_vec(),
                vec![kind],
                field(5, &[2, 3]),
                field(7, &[0, 1]),
            ];
            super::table(&parts.concat())
                .expect("a good table")
                .1
                .numbers
        };
        assert_eq!(numbers(6), Numbers::Wholes(vec![2, 3]));
        assert_eq!(numbers(7), Numbers::Wholes(vec![0, 1]));
    }

    #[test]
    fn halves_are_floats_too() {
        for (bits, expected) in [
            (0x3C00, 1.0),
            (0xC000, -2.0),
            (0x3555, 0.333_251_95),
            (0x0001, 5.960_464_5e-8),
            (0x7BFF, 65504.0),
            (0x8000, 0.0),
        ] {
            assert_eq!(half(bits), expected, "{bits:#x}");
        }
        assert_eq!(half(0x7C00), f32::INFINITY);
        assert!(half(0x7E00).is_nan());
    }

    #[test]
    fn steps_have_names_and_settings() {
        let settings = [
            [
                field(SETTING_NAME, b"alpha"),
                b"\x15\x00\x00\x00\x3F".to_vec(),
            ]
            .concat(),
            [
                field(SETTING_NAME, b"axis"),
                [0x18].into_iter().chain([0xFF; 9]).chain([1]).collect(),
            ]
            .concat(),
            [field(SETTING_NAME, b"mode"), field(SETTING_TEXT, b"linear")].concat(),
            // One after the other, or all in one field.
            [field(SETTING_NAME, b"pads"), b"\x40\x01\x40\x02".to_vec()].concat(),
            [
                field(SETTING_NAME, b"strides"),
                field(SETTING_WHOLES, &[3, 4]),
            ]
            .concat(),
        ];
        let mut step = [
            field(STEP_INPUT, b"a"),
            field(STEP_INPUT, b""),
            field(STEP_OUTPUT, b"b"),
            field(STEP_KIND, b"Resize"),
        ]
        .concat();
        for setting in &settings {
            step.extend(field(STEP_SETTING, setting));
        }
        // Batches of any size, 3 planes, any height, and a width without a name.
        let sides = [&b"\x12\x01n"[..], b"\x08\x03", b"\x12\x01h", b""];
        let sides: Vec<u8> = sides.iter().flat_map(|side| field(1, side)).collect();
        let kind = field(2, &field(1, &[b"\x08\x01", &field(2, &sides)[..]].concat()));
        let input = [field(1, b"a"), kind].concat();
        let parts = [
            field(GRAPH_STEP, &step),
            field(GRAPH_INPUT, &input),
            field(GRAPH_OUTPUT, &field(1, b"b")),
        ];
        let graph = graph(&file(&parts)).expect("a good file");
        let step = &graph.steps[0];
        assert_eq!(step.inputs, ["a", ""]);
        assert_eq!(step.outputs, ["b"]);
        assert_eq!(step.settings["alpha"], Setting::Number(0.5));
        assert_eq!(step.settings["axis"], Setting::Whole(-1));
        assert_eq!(step.settings["mode"], Setting::Text("linear".to_owned()));
        assert_eq!(step.settings["pads"], Setting::Wholes(vec![1, 2]));
        assert_eq!(step.settings["strides"], Setting::Wholes(vec![3, 4]));
        assert_eq!(graph.inputs[0].name, "a");
        assert_eq!(graph.inputs[0].sides, [None, Some(3), None, None]);
        assert_eq!(graph.outputs, ["b"]);
    }

    #[test]
    fn what_is_wrong_is_said() {
        let good = || table("a", &[2], 2);
        assert_eq!(
            reason(&file(&[good(), good()])),
            "it has two tables a",
            "one would hide the other"
        );
        let two = [file(&[good()]), file(&[good()])].concat();
        assert_eq!(reason(&two), "it has two networks");
        assert_eq!(reason(b"\x08\x0A"), "it holds no network");
        assert_eq!(
            reason(&file(&[table("", &[2], 2)])),
            "it has a table without a name"
        );
        let endless = [b"\x08".as_slice(), &[0xFF; 11]].concat();
        assert_eq!(reason(&endless), "a number in it is too long");

        let misplaced = "the numbers of a are not where they should be";
        for (sides, count) in [(&[3][..], 2), (&[1], 2), (&[2, 2], 0)] {
            assert_eq!(reason(&file(&[table("a", sides, count)])), misplaced);
        }
        // 2^63 times 2 is 0 if nobody looks.
        let half = [[0x80; 9].as_slice(), &[1]].concat();
        let sides = field(TABLE_SIDES, &[&half[..], &[2]].concat());
        let huge = [sides, b"\x10\x01".to_vec(), field(TABLE_NAME, b"a")].concat();
        assert_eq!(reason(&file(&[field(GRAPH_TABLE, &huge)])), misplaced);

        // No sides stand for one number.
        let eight = field(TABLE_BYTES, &[0; 8]);
        let of_type = [b"\x10\x07".to_vec(), field(TABLE_NAME, b"a"), eight].concat();
        assert_eq!(
            reason(&file(&[field(GRAPH_TABLE, &of_type)])),
            "a has numbers of type 7, but only 32-bit floats are supported"
        );
        let numbers = f32::NAN.to_le_bytes();
        let none = [
            b"\x08\x01\x10\x01".to_vec(),
            field(TABLE_NAME, b"a"),
            field(TABLE_BYTES, &numbers),
        ];
        let none = file(&[field(GRAPH_TABLE, &none.concat())]);
        assert_eq!(reason(&none), "a has NaN in it");
    }

    #[test]
    fn small_files_cannot_ask_for_much() {
        let too_much = "there is too much in it";
        let sides = [1; MOST_SIDES + 1];
        assert!(read(&file(&[table("a", &sides[1..], 1)])).is_ok());
        assert_eq!(reason(&file(&[table("a", &sides, 1)])), too_much);

        let steps = vec![field(GRAPH_STEP, b""); MOST_PARTS + 1];
        assert!(read(&file(&steps[1..])).is_ok());
        assert_eq!(reason(&file(&steps)), too_much);

        let name = "a".repeat(MOST_TEXT + 1);
        assert!(read(&file(&[table(&name[1..], &[1], 1)])).is_ok());
        assert_eq!(reason(&file(&[table(&name, &[1], 1)])), too_much);
    }
}
