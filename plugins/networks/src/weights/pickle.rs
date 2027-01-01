//! The small programs of Python's `pickle`, as far as tables need them.
//!
//! A program puts values on a stack and makes others of them. It may ask for any function of
//! Python by its name. Here that gives only the name, and [`Machine::call`] knows three.

use super::error::Unusable;

/// More values than any network here needs.
const MOST_VALUES: usize = 200_000;

/// Longer texts are no names. PyTorch writes about 30 characters.
pub(super) const MOST_TEXT: usize = 1024;

/// More sides than any table here has.
const MOST_SIDES: usize = 8;

/// Where the numbers of a table are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Table {
    /// The name of the store that holds them.
    pub store: String,
    /// How many numbers the whole store has.
    pub store_size: usize,
    /// The first one that belongs to the table.
    pub first: usize,
    pub shape: Vec<usize>,
}

/// The number of a value. They stay until the end, since a program can use them again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Id(usize);

#[derive(Clone, Debug)]
pub(super) enum Value {
    /// Nothing that matters: none, true, false or a fraction.
    Other,
    Integer(i64),
    /// Too large for an `Integer`, with its bytes.
    Long(Vec<u8>),
    Text(String),
    /// Something of Python, by its module and name.
    Named(String),
    List(Vec<Id>),
    /// Keys and values.
    Dictionary(Vec<[Id; 2]>),
    Store {
        name: String,
        size: usize,
    },
    Table(Table),
}

/// Runs programs one after the other.
pub(super) struct Machine<'bytes> {
    bytes: &'bytes [u8],
    at: usize,
    values: Vec<Value>,
}

/// What a single program has.
#[derive(Default)]
struct Program {
    stack: Vec<Id>,
    /// How large the stack was at each mark.
    marks: Vec<usize>,
    /// Values that the program has put aside.
    kept: Vec<Option<Id>>,
}

impl Program {
    fn push(&mut self, value: Id) -> Result<(), Unusable> {
        if self.stack.len() == MOST_VALUES {
            return Err(too_much());
        }
        self.stack.push(value);
        Ok(())
    }

    fn mark(&mut self) -> Result<(), Unusable> {
        if self.marks.len() == MOST_VALUES {
            return Err(too_much());
        }
        self.marks.push(self.stack.len());
        Ok(())
    }

    fn pop(&mut self) -> Result<Id, Unusable> {
        self.stack.pop().ok_or_else(damaged)
    }

    fn pop_marked(&mut self) -> Result<Vec<Id>, Unusable> {
        let mark = self.marks.pop().ok_or_else(damaged)?;
        if mark > self.stack.len() {
            return Err(damaged());
        }
        Ok(self.stack.split_off(mark))
    }

    fn top(&self) -> Result<Id, Unusable> {
        self.stack.last().copied().ok_or_else(damaged)
    }

    fn keep(&mut self, place: usize) -> Result<(), Unusable> {
        let top = self.top()?;
        if place >= MOST_VALUES {
            return Err(damaged());
        }
        if place >= self.kept.len() {
            self.kept.resize(place + 1, None);
        }
        self.kept[place] = Some(top);
        Ok(())
    }

    fn kept(&self, place: usize) -> Result<Id, Unusable> {
        self.kept.get(place).copied().flatten().ok_or_else(damaged)
    }
}

fn damaged() -> Unusable {
    Unusable::new("it is damaged, or no file of PyTorch")
}

fn too_much() -> Unusable {
    Unusable::new("there is too much in it")
}

fn pairs(values: &[Id]) -> Result<impl Iterator<Item = [Id; 2]>, Unusable> {
    let (pairs, rest) = values.as_chunks::<2>();
    if rest.is_empty() {
        Ok(pairs.iter().copied())
    } else {
        Err(damaged())
    }
}

impl<'bytes> Machine<'bytes> {
    pub(super) fn new(bytes: &'bytes [u8]) -> Self {
        Self {
            bytes,
            at: 0,
            values: Vec::new(),
        }
    }

    pub(super) fn value(&self, id: Id) -> &Value {
        &self.values[id.0]
    }

    /// The next bytes, after the last program.
    pub(super) fn take(&mut self, count: usize) -> Result<&'bytes [u8], Unusable> {
        let end = self
            .at
            .checked_add(count)
            .ok_or_else(Unusable::ends_early)?;
        let taken = self.bytes.get(self.at..end);
        let taken = taken.ok_or_else(Unusable::ends_early)?;
        self.at = end;
        Ok(taken)
    }

    pub(super) fn text(&self, id: Id) -> Result<&str, Unusable> {
        match self.value(id) {
            Value::Text(text) => Ok(text),
            _ => Err(damaged()),
        }
    }

    pub(super) fn list(&self, id: Id) -> Result<&[Id], Unusable> {
        match self.value(id) {
            Value::List(list) => Ok(list),
            _ => Err(damaged()),
        }
    }

    fn size(&self, id: Id) -> Result<usize, Unusable> {
        match self.value(id) {
            Value::Integer(number) => usize::try_from(*number).map_err(|_| damaged()),
            _ => Err(damaged()),
        }
    }

    fn sizes(&self, id: Id) -> Result<Vec<usize>, Unusable> {
        let list = self.list(id)?;
        if list.len() > MOST_SIDES {
            return Err(damaged());
        }
        list.iter().map(|&id| self.size(id)).collect()
    }

    fn array<const COUNT: usize>(&mut self) -> Result<[u8; COUNT], Unusable> {
        let bytes = self.take(COUNT)?;
        bytes.try_into().map_err(|_| Unusable::ends_early())
    }

    fn byte(&mut self) -> Result<usize, Unusable> {
        self.array::<1>().map(|[byte]| usize::from(byte))
    }

    fn long_size(&mut self) -> Result<usize, Unusable> {
        let size = u32::from_le_bytes(self.array()?);
        usize::try_from(size).map_err(|_| damaged())
    }

    fn take_text(&mut self, size: usize) -> Result<Value, Unusable> {
        if size > MOST_TEXT {
            return Err(too_much());
        }
        let text = std::str::from_utf8(self.take(size)?).map_err(|_| damaged())?;
        Ok(Value::Text(text.to_owned()))
    }

    fn line(&mut self) -> Result<&'bytes str, Unusable> {
        let rest = &self.bytes[self.at..];
        let size = rest.iter().position(|&byte| byte == b'\n');
        let size = size.ok_or_else(Unusable::ends_early)?;
        if size > MOST_TEXT {
            return Err(too_much());
        }
        let line = self.take(size)?;
        self.at += 1;
        std::str::from_utf8(line).map_err(|_| damaged())
    }

    fn add(&mut self, value: Value) -> Result<Id, Unusable> {
        if self.values.len() == MOST_VALUES {
            return Err(too_much());
        }
        self.values.push(value);
        Ok(Id(self.values.len() - 1))
    }

    /// Runs the program that comes next, and returns what it makes.
    pub(super) fn run(&mut self) -> Result<Id, Unusable> {
        let mut program = Program::default();
        loop {
            let [step] = self.array()?;
            if step == b'.' {
                return program.pop();
            }
            if let Some(value) = self.simple(step)? {
                let id = self.add(value)?;
                program.push(id)?;
            } else {
                self.step(step, &mut program)?;
            }
        }
    }

    /// Steps that only add a value.
    fn simple(&mut self, step: u8) -> Result<Option<Value>, Unusable> {
        Ok(Some(match step {
            b'N' | 0x88 | 0x89 => Value::Other,
            b'G' => {
                self.take(8)?;
                Value::Other
            }
            b'K' => Value::Integer(i64::from(self.array::<1>()?[0])),
            b'M' => Value::Integer(i64::from(u16::from_le_bytes(self.array()?))),
            b'J' => Value::Integer(i64::from(i32::from_le_bytes(self.array()?))),
            0x8A => {
                let count = self.byte()?;
                let bytes = self.take(count)?;
                if count > 8 {
                    Value::Long(bytes.to_owned())
                } else {
                    let sign = bytes.last().is_some_and(|&last| last >= 0x80);
                    let mut all = [if sign { 0xFF } else { 0 }; 8];
                    all[..count].copy_from_slice(bytes);
                    Value::Integer(i64::from_le_bytes(all))
                }
            }
            b'X' => {
                let size = self.long_size()?;
                self.take_text(size)?
            }
            0x8C => {
                let size = self.byte()?;
                self.take_text(size)?
            }
            b'c' => Value::Named(format!("{}.{}", self.line()?, self.line()?)),
            b']' | b')' => Value::List(Vec::new()),
            b'}' => Value::Dictionary(Vec::new()),
            _ => return Ok(None),
        }))
    }

    /// All other steps.
    fn step(&mut self, step: u8, program: &mut Program) -> Result<(), Unusable> {
        let made = match step {
            // The version, and how long a part of the program is.
            0x80 => {
                self.take(1)?;
                return Ok(());
            }
            0x95 => {
                self.take(8)?;
                return Ok(());
            }
            b'(' => return program.mark(),
            b'q' => return program.keep(self.byte()?),
            b'r' => return program.keep(self.long_size()?),
            0x94 => return program.keep(program.kept.len()),
            b'h' => program.kept(self.byte()?)?,
            b'j' => program.kept(self.long_size()?)?,
            b't' => {
                let list = program.pop_marked()?;
                self.add(Value::List(list))?
            }
            0x85..=0x87 => {
                let count = usize::from(step - 0x84);
                let start = program.stack.len().checked_sub(count);
                let list = program.stack.split_off(start.ok_or_else(damaged)?);
                self.add(Value::List(list))?
            }
            b'a' => {
                let item = program.pop()?;
                return self.append(program.top()?, &[item]);
            }
            b'e' => {
                let items = program.pop_marked()?;
                return self.append(program.top()?, &items);
            }
            b's' => {
                let value = program.pop()?;
                let key = program.pop()?;
                return self.set(program.top()?, &[key, value]);
            }
            b'u' => {
                let items = program.pop_marked()?;
                return self.set(program.top()?, &items);
            }
            // Extra data for what was made last, such as versions.
            b'b' => {
                program.pop()?;
                program.top()?;
                return Ok(());
            }
            b'Q' => {
                let id = program.pop()?;
                let store = self.store(id)?;
                self.add(store)?
            }
            b'R' => {
                let arguments = program.pop()?;
                let function = program.pop()?;
                self.call(function, arguments)?
            }
            other => {
                return Err(Unusable::new(format!(
                    "it is damaged, or does more than hold numbers (step {other:#04x})"
                )));
            }
        };
        program.push(made)
    }

    fn append(&mut self, list: Id, items: &[Id]) -> Result<(), Unusable> {
        match &mut self.values[list.0] {
            Value::List(list) if list.len() + items.len() <= MOST_VALUES => {
                list.extend_from_slice(items);
            }
            Value::List(_) => return Err(too_much()),
            _ => return Err(damaged()),
        }
        Ok(())
    }

    fn set(&mut self, dictionary: Id, items: &[Id]) -> Result<(), Unusable> {
        match &mut self.values[dictionary.0] {
            Value::Dictionary(entries) if entries.len() + items.len() <= MOST_VALUES => {
                entries.extend(pairs(items)?);
            }
            Value::Dictionary(_) => return Err(too_much()),
            _ => return Err(damaged()),
        }
        Ok(())
    }

    /// What a note about a store says: a word, its type, its name, its device and its size.
    fn store(&self, note: Id) -> Result<Value, Unusable> {
        let &[_, kind, name, _, size, ..] = self.list(note)? else {
            return Err(damaged());
        };
        match self.value(kind) {
            Value::Named(kind) if kind == "torch.FloatStorage" => {}
            Value::Named(kind) => {
                return Err(Unusable::new(format!(
                    "its numbers are in a {kind}, but only torch.FloatStorage is supported"
                )));
            }
            _ => return Err(damaged()),
        }
        Ok(Value::Store {
            name: self.text(name)?.to_owned(),
            size: self.size(size)?,
        })
    }

    fn call(&mut self, function: Id, arguments: Id) -> Result<Id, Unusable> {
        let Value::Named(name) = self.value(function) else {
            return Err(damaged());
        };
        let arguments = self.list(arguments)?;
        match (name.as_str(), arguments) {
            ("collections.OrderedDict", []) => self.add(Value::Dictionary(Vec::new())),
            ("torch._utils._rebuild_parameter", &[table, ..]) => Ok(table),
            ("torch._utils._rebuild_tensor_v2", &[store, first, shape, steps, ..]) => {
                let table = self.table(store, first, shape, steps)?;
                self.add(Value::Table(table))
            }
            (name, _) => Err(Unusable::new(format!(
                "it wants to call {name}, which tables of numbers do not need"
            ))),
        }
    }

    fn table(&self, store: Id, first: Id, shape: Id, steps: Id) -> Result<Table, Unusable> {
        let Value::Store { name, size } = self.value(store) else {
            return Err(damaged());
        };
        let shape = self.sizes(shape)?;
        let mut expected = 1_usize;
        for (&side, step) in shape.iter().zip(self.sizes(steps)?).rev() {
            if side > 1 && step != expected {
                return Err(Unusable::new("a table in it is not stored in order"));
            }
            expected = expected.checked_mul(side).ok_or_else(damaged)?;
        }
        Ok(Table {
            store: name.clone(),
            store_size: *size,
            first: self.size(first)?,
            shape,
        })
    }
}
