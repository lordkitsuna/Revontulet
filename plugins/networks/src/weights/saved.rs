//! The two formats in which PyTorch saves tables.

use std::collections::HashMap;
use std::collections::HashSet;

use super::archive::Archive;
use super::error::Unusable;
use super::pickle::Id;
use super::pickle::Machine;
use super::pickle::Table;
use super::pickle::Value;
use super::tensor::Tensor;

/// The number with which files of the older format begin.
const MAGIC: [u8; 10] = [0x6C, 0xFC, 0x9C, 0x46, 0xF9, 0x20, 0x6A, 0xA8, 0x50, 0x19];

type Tensors = HashMap<String, Tensor>;

/// An archive has the program in one file, and each store in another.
pub(super) fn from_archive(archive: &Archive<'_>) -> Result<Tensors, Unusable> {
    let program = archive.file("data.pkl");
    let program = program.ok_or_else(|| Unusable::new("it is an archive, but not of PyTorch"))?;
    if archive
        .file("byteorder")
        .is_some_and(|order| order != b"little")
    {
        return Err(Unusable::new(
            "the bytes of its numbers are in another order",
        ));
    }
    let mut machine = Machine::new(program);
    let made = machine.run()?;
    let tables = tables(&machine, made)?;
    tensors(tables, |name| archive.file(&format!("data/{name}")))
}

/// The older format has several programs, then the names of the stores, and then the stores.
pub(super) fn from_stream(bytes: &[u8]) -> Result<Tensors, Unusable> {
    let mut machine = Machine::new(bytes);
    let magic = machine.run()?;
    if !matches!(machine.value(magic), Value::Long(bytes) if bytes[..] == MAGIC) {
        return Err(Unusable::new("it is no file of PyTorch"));
    }
    // The version and facts about the computer.
    machine.run()?;
    machine.run()?;
    let made = machine.run()?;
    let tables = tables(&machine, made)?;
    let names = machine.run()?;
    let names = machine.list(names)?.to_vec();
    let mut stores = HashMap::new();
    for name in names {
        let name = machine.text(name)?.to_owned();
        let size = machine.take(8)?.try_into();
        let size = u64::from_le_bytes(size.map_err(|_| Unusable::ends_early())?);
        let size = usize::try_from(size)
            .ok()
            .and_then(|size| size.checked_mul(4));
        let store = machine.take(size.ok_or_else(Unusable::ends_early)?)?;
        stores.insert(name, store);
    }
    tensors(tables, |name| stores.get(name).copied())
}

/// The tables of a dictionary, by their names. It may have other things too.
fn tables(machine: &Machine<'_>, made: Id) -> Result<Vec<(String, Table)>, Unusable> {
    let Value::Dictionary(entries) = machine.value(made) else {
        return Err(Unusable::new("it holds no list of tables"));
    };
    let mut tables = Vec::new();
    let mut names = HashSet::new();
    for &[name, value] in entries {
        if let Value::Table(table) = machine.value(value) {
            let name = machine.text(name)?;
            if !names.insert(name) {
                return Err(Unusable::new(format!("it has two tables {name}")));
            }
            tables.push((name.to_owned(), table.clone()));
        }
    }
    Ok(tables)
}

fn tensors<'bytes>(
    tables: Vec<(String, Table)>,
    store: impl Fn(&str) -> Option<&'bytes [u8]>,
) -> Result<Tensors, Unusable> {
    let mut tensors = HashMap::new();
    let mut names: Vec<&str> = tables
        .iter()
        .map(|(_, table)| table.store.as_str())
        .collect();
    names.sort_unstable();
    names.dedup();
    let sizes = names.iter().filter_map(|name| store(name));
    let mut left: usize = sizes.map(<[u8]>::len).sum();
    for (name, table) in tables {
        let bytes = store(&table.store);
        let numbers = bytes.and_then(|bytes| numbers(bytes, &table));
        let numbers = numbers.ok_or_else(|| {
            Unusable::new(format!(
                "the numbers of {name} are not where they should be"
            ))
        })?;
        if let Some(number) = numbers.iter().find(|number| !number.is_finite()) {
            return Err(Unusable::new(format!("{name} has {number} in it")));
        }
        // Many tables could name the same numbers.
        left = left
            .checked_sub(numbers.len() * 4)
            .ok_or_else(|| Unusable::new("its tables overlap"))?;
        let shape = table.shape;
        tensors.insert(name, Tensor { shape, numbers });
    }
    Ok(tensors)
}

fn numbers(store: &[u8], table: &Table) -> Option<Vec<f32>> {
    let (store, rest) = store.as_chunks::<4>();
    if !rest.is_empty() || store.len() != table.store_size {
        return None;
    }
    let mut sides = table.shape.iter();
    let count = sides.try_fold(1_usize, |count, &side| count.checked_mul(side))?;
    let bytes = store.get(table.first..table.first.checked_add(count)?)?;
    Some(
        bytes
            .iter()
            .map(|&bytes| f32::from_le_bytes(bytes))
            .collect(),
    )
}
