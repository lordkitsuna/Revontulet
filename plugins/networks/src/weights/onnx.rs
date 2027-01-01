//! The tables in files of the ONNX format. Only those, and the names of the steps, are read: each
//! network here is written by hand.
//!
//! Such a file is a message of Protocol Buffers: fields one after the other, each with a number
//! that says what it is.

use std::collections::HashMap;

use super::error::Unusable;
use super::pickle::MOST_TEXT;
use super::tensor::Tensor;

/// The first field of a file says which version of the format it has.
const START: u8 = 0x08;

/// More tables or steps than any network here has.
const MOST_PARTS: usize = 4096;

/// More sides than any table here has.
const MOST_SIDES: usize = 8;

// The numbers of the fields.
const MODEL_GRAPH: u64 = 7;
const GRAPH_STEP: u64 = 1;
const GRAPH_TABLE: u64 = 5;
const STEP_KIND: u64 = 4;
const TABLE_SIDES: u64 = 1;
const TABLE_TYPE: u64 = 2;
const TABLE_NAME: u64 = 8;
const TABLE_BYTES: u64 = 9;

/// The type of tables of 32-bit floats.
const FLOATS: u64 = 1;

/// What a file holds.
#[derive(Debug, Default)]
pub(super) struct Read {
    pub tensors: HashMap<String, Tensor>,
    /// What each step of the network does, in their order.
    pub steps: Vec<String>,
}

enum Value<'bytes> {
    Number(u64),
    Bytes(&'bytes [u8]),
    /// A number of 4 or 8 bytes, which nothing here needs.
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
                self.take(4)?;
                Value::Other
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

pub(super) fn read(bytes: &[u8]) -> Result<Read, Unusable> {
    let mut model = Fields(bytes);
    let mut graph = None;
    while let Some((field, value)) = model.next()? {
        if let (MODEL_GRAPH, Value::Bytes(bytes)) = (field, value)
            && graph.replace(bytes).is_some()
        {
            return Err(Unusable::new("it has two networks"));
        }
    }
    let graph = graph.ok_or_else(|| Unusable::new("it holds no network"))?;
    let mut read = Read::default();
    let mut graph = Fields(graph);
    while let Some((field, value)) = graph.next()? {
        match (field, value) {
            (GRAPH_STEP, Value::Bytes(bytes)) => read.steps.push(kind(bytes)?),
            (GRAPH_TABLE, Value::Bytes(bytes)) => {
                let (name, table) = table(bytes)?;
                if read.tensors.contains_key(&name) {
                    return Err(Unusable::new(format!("it has two tables {name}")));
                }
                read.tensors.insert(name, table);
            }
            _ => {}
        }
        if read.steps.len().max(read.tensors.len()) > MOST_PARTS {
            return Err(too_much());
        }
    }
    // Single numbers are settings of steps, such as black and white.
    read.tensors.retain(|_, table| !table.shape.is_empty());
    Ok(read)
}

fn text(bytes: &[u8]) -> Result<String, Unusable> {
    if bytes.len() > MOST_TEXT {
        return Err(too_much());
    }
    let text = str::from_utf8(bytes).map_err(|_| Unusable::new("a name in it is no text"))?;
    Ok(text.to_owned())
}

fn kind(bytes: &[u8]) -> Result<String, Unusable> {
    let mut step = Fields(bytes);
    let mut kind = String::new();
    while let Some((field, value)) = step.next()? {
        if let (STEP_KIND, Value::Bytes(bytes)) = (field, value) {
            kind = text(bytes)?;
        }
    }
    Ok(kind)
}

fn table(bytes: &[u8]) -> Result<(String, Tensor), Unusable> {
    let mut table = Fields(bytes);
    let mut name = String::new();
    let mut shape = Vec::new();
    let mut numbers: &[u8] = &[];
    let mut kind = 0;
    let mut add_side = |side: u64| {
        let side = usize::try_from(side).map_err(|_| Unusable::ends_early())?;
        shape.push(side);
        if shape.len() > MOST_SIDES {
            return Err(too_much());
        }
        Ok(())
    };
    while let Some((field, value)) = table.next()? {
        match (field, value) {
            (TABLE_SIDES, Value::Number(side)) => add_side(side)?,
            // All of them in one field.
            (TABLE_SIDES, Value::Bytes(bytes)) => {
                let mut sides = Fields(bytes);
                while !sides.0.is_empty() {
                    add_side(sides.number()?)?;
                }
            }
            (TABLE_TYPE, Value::Number(number)) => kind = number,
            (TABLE_NAME, Value::Bytes(bytes)) => name = text(bytes)?,
            (TABLE_BYTES, Value::Bytes(bytes)) => numbers = bytes,
            _ => {}
        }
    }
    if name.is_empty() {
        return Err(Unusable::new("it has a table without a name"));
    }
    if kind != FLOATS {
        return Err(Unusable::new(format!(
            "{name} has numbers of type {kind}, but only 32-bit floats are supported"
        )));
    }
    let (numbers, rest) = numbers.as_chunks::<4>();
    let count = shape
        .iter()
        .try_fold(1_usize, |count, &side| count.checked_mul(side));
    // Files can also keep their numbers elsewhere.
    if !rest.is_empty() || count != Some(numbers.len()) {
        return Err(Unusable::new(format!(
            "the numbers of {name} are not where they should be"
        )));
    }
    let numbers: Vec<f32> = numbers
        .iter()
        .map(|&bytes| f32::from_le_bytes(bytes))
        .collect();
    if let Some(number) = numbers.iter().find(|number| !number.is_finite()) {
        return Err(Unusable::new(format!("{name} has {number} in it")));
    }
    Ok((name, Tensor { shape, numbers }))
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

        let of_type = [b"\x10\x07".to_vec(), field(TABLE_NAME, b"a")].concat();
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
