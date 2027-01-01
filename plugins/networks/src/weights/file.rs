//! `Weights`: the tables of a file, by their names.

use std::collections::HashMap;
use std::fmt;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;

use revontulet_api::Error;
use revontulet_api::Result;

use super::archive::Archive;
use super::error::Unusable;
use super::onnx;
use super::onnx::Read as Found;
use super::saved;
use super::tensor::Tensor;

/// Larger files are refused. The largest that a network here needs has 131 MB.
const MOST_BYTES: u64 = 1 << 30;

/// The trained numbers of a network, from a file that you have. It is not part of this plugin.
///
/// ```no_run
/// use revontulet_networks::Weights;
///
/// let weights = Weights::open("ffdnet_color.pth")?;
/// # Ok::<(), revontulet_api::Error>(())
/// ```
///
/// Files of PyTorch (`.pth`) can be programs that do anything. This reader runs nothing: a file
/// that asks for more than tables and plain values is an error. Of files of ONNX (`.onnx`) it takes
/// the tables.
#[derive(Clone)]
pub struct Weights {
    tensors: Arc<HashMap<String, Tensor>>,
    /// What each step of the network does. Only files of ONNX say that.
    steps: Arc<[String]>,
    path: PathBuf,
}

impl fmt::Debug for Weights {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut shown = formatter.debug_struct("Weights");
        shown.field("path", &self.path);
        shown.field("tables", &self.tensors.len());
        shown.finish()
    }
}

impl Weights {
    /// Reads a file of ONNX, or one that PyTorch has saved, in its present format or that before
    /// version 1.6.
    ///
    /// # Errors
    /// If the file cannot be read, has more than 1 GiB, asks for anything but tables and plain
    /// values, or has tables of other numbers than 32-bit floats.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let bytes = read(path)?;
        let found = found(&bytes).map_err(|unusable| Error::Open {
            file: path.to_owned(),
            reason: unusable.to_string(),
        })?;
        Ok(Self {
            tensors: Arc::new(found.tensors),
            steps: found.steps.into(),
            path: path.to_owned(),
        })
    }

    pub(crate) fn tensor(&self, name: &str) -> Option<&Tensor> {
        self.tensors.get(name)
    }

    pub(crate) fn steps(&self) -> &[String] {
        &self.steps
    }

    pub(crate) fn count(&self) -> usize {
        self.tensors.len()
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

fn read(path: &Path) -> Result<Vec<u8>> {
    let failed = |source| Error::Io {
        action: "reading the weights of a network",
        source: Arc::new(source),
    };
    let file = File::open(path).map_err(failed)?;
    let mut bytes = Vec::new();
    // One more, to see that there are more.
    let mut limited = file.take(MOST_BYTES + 1);
    limited.read_to_end(&mut bytes).map_err(failed)?;
    if bytes.len() as u64 > MOST_BYTES {
        return Err(Error::Open {
            file: path.to_owned(),
            reason: "it has more than 1 GiB, which no network here needs".to_owned(),
        });
    }
    Ok(bytes)
}

fn found(bytes: &[u8]) -> std::result::Result<Found, Unusable> {
    if onnx::is_onnx(bytes) {
        return onnx::read(bytes);
    }
    Ok(Found {
        tensors: saved(bytes)?,
        steps: Vec::new(),
    })
}

fn saved(bytes: &[u8]) -> std::result::Result<HashMap<String, Tensor>, Unusable> {
    if Archive::is_archive(bytes) {
        saved::from_archive(&Archive::new(bytes)?)
    } else {
        saved::from_stream(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OLD: &[u8] = include_bytes!("../../tests/data/ffdnet_color.pth");
    const NEW: &[u8] = include_bytes!("../../tests/data/ffdnet_gray.pth");

    const ONNX: &[u8] = include_bytes!("../../tests/data/artcnn_small.onnx");

    fn reason(bytes: &[u8]) -> String {
        match found(bytes) {
            Ok(found) => panic!("it was read, with {} tables", found.tensors.len()),
            Err(unusable) => unusable.to_string(),
        }
    }

    #[test]
    fn files_that_end_early_are_refused() {
        for file in [OLD, NEW, ONNX] {
            assert!(found(file).is_ok());
            for size in 0..file.len() {
                assert!(found(&file[..size]).is_err(), "{size} bytes are enough");
            }
        }
    }

    /// Whatever is in a file, reading it ends, and without a panic.
    #[test]
    fn damaged_files_do_no_harm() {
        for file in [OLD, NEW, ONNX] {
            let mut damaged = file.to_vec();
            for at in 0..file.len() {
                for change in [0x01, 0x80, 0xFF] {
                    damaged[at] ^= change;
                    // It may still be a good file, with another number in it.
                    drop(found(&damaged));
                    damaged[at] = file[at];
                }
            }
        }
    }

    /// The start of a file of the older format, up to the tables.
    const START: &[u8] = b"\x80\x02\x8A\x0A\x6C\xFC\x9C\x46\xF9\x20\x6A\xA8\x50\x19.K\x01.K\x01.";

    #[test]
    fn programs_are_not_run() {
        let program = [START, b"cos\nsystem\nX\x04\x00\x00\x00true\x85R."].concat();
        assert_eq!(
            reason(&program),
            "it wants to call os.system, which tables of numbers do not need"
        );
        // Other ways to make something of a class.
        for step in [b"o", b"i", b"\x81", b"\x93"] {
            let program = [START, b"(cos\nsystem\n)", step, b"."].concat();
            assert!(reason(&program).contains("does more than hold numbers"));
        }
    }

    #[test]
    fn small_files_cannot_ask_for_much() {
        // A list that is added to itself again and again.
        let mut program = [START, b"]q\x00".as_slice()].concat();
        program.extend(b"h\x00a".repeat(300_000));
        assert_eq!(reason(&program), "there is too much in it");
        for step in [b"(", b"K"] {
            let many = [START, &step.repeat(500_000)].concat();
            assert_eq!(reason(&many), "there is too much in it");
        }
        let long = [START, b"X\xFF\xFF\xFF\xFF".as_slice()].concat();
        assert_eq!(reason(&long), "there is too much in it");
    }

    /// A name, the number of the store, the first number there, the sides, and the steps from one
    /// to the next.
    type Table<'text> = (&'text str, u8, u8, [u8; 2], [u8; 2]);

    /// A file of the older format with stores of these numbers.
    fn file(tables: &[Table<'_>], stores: &[&[f32]]) -> Vec<u8> {
        let text = |text: &str| [b"\x8C", &[text.len() as u8], text.as_bytes()].concat();
        let mut file = [START, b"}"].concat();
        for &(name, store, first, [rows, columns], [down, across]) in tables {
            let size = stores[usize::from(store)].len() as u8;
            file.extend(text(name));
            file.extend(
                b"ctorch._utils\n_rebuild_parameter\n(ctorch._utils\n_rebuild_tensor_v2\n(",
            );
            file.extend([b"(", text("storage").as_slice(), b"ctorch\nFloatStorage\n"].concat());
            file.extend(
                [
                    text(&store.to_string()),
                    text("cpu"),
                    vec![b'K', size, b't', b'Q'],
                ]
                .concat(),
            );
            file.extend([b'K', first, b'K', rows, b'K', columns, 0x86]);
            file.extend([
                b'K', down, b'K', across, 0x86, b't', b'R', 0x89, b't', b'R', b's',
            ]);
        }
        file.extend(b".](");
        for store in 0..stores.len() {
            file.extend(text(&store.to_string()));
        }
        file.extend(b"e.");
        for store in stores {
            file.extend((store.len() as u64).to_le_bytes());
            file.extend(store.iter().flat_map(|number| number.to_le_bytes()));
        }
        file
    }

    #[test]
    fn tables_can_share_a_store() -> std::result::Result<(), Unusable> {
        let numbers: Vec<f32> = (0..10_u8).map(f32::from).collect();
        let tables = [("a", 0, 0, [2, 2], [2, 1]), ("b", 0, 4, [2, 3], [3, 1])];
        let read = found(&file(&tables, &[&numbers]))?.tensors;
        assert_eq!(read["a"].numbers, numbers[..4]);
        assert_eq!(read["b"].numbers, numbers[4..]);
        assert_eq!(read["b"].shape, [2, 3]);
        Ok(())
    }

    #[test]
    fn tables_that_do_not_fit_are_refused() {
        let numbers = [0.0; 6];
        let refused = |tables: &[_]| reason(&file(tables, &[&numbers]));
        let whole = ("a", 0, 0, [2, 3], [3, 1]);
        assert_eq!(
            refused(&[("a", 0, 0, [2, 3], [1, 2])]),
            "a table in it is not stored in order"
        );
        assert_eq!(
            refused(&[("a", 0, 1, [2, 3], [3, 1])]),
            "the numbers of a are not where they should be"
        );
        assert_eq!(
            refused(&[whole, ("b", 0, 0, [2, 3], [3, 1])]),
            "its tables overlap"
        );
        assert_eq!(refused(&[whole, whole]), "it has two tables a");
    }

    /// An archive without compression. Each file has a name, its content, and the number of the
    /// file whose content it shows.
    fn archive(files: &[(&str, &[u8], usize)], method: u8) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut starts = Vec::new();
        for (name, content, _) in files {
            starts.push(bytes.len() as u32);
            bytes.extend([b"PK\x03\x04".as_slice(), &[0; 22]].concat());
            bytes.extend([name.len() as u8, 0, 0, 0]);
            bytes.extend([name.as_bytes(), content].concat());
        }
        let list = bytes.len() as u32;
        for (name, _, shown) in files {
            bytes.extend([b"PK\x01\x02".as_slice(), &[0; 6], &[method, 0], &[0; 12]].concat());
            bytes.extend((files[*shown].1.len() as u32).to_le_bytes());
            bytes.extend([&[name.len() as u8, 0], [0; 12].as_slice()].concat());
            bytes.extend(starts[*shown].to_le_bytes());
            bytes.extend(name.as_bytes());
        }
        bytes.extend(
            [
                b"PK\x05\x06".as_slice(),
                &[0; 6],
                &[files.len() as u8, 0],
                &[0; 4],
            ]
            .concat(),
        );
        bytes.extend([list.to_le_bytes().as_slice(), &[0; 2]].concat());
        bytes
    }

    #[test]
    fn archives_with_tricks_are_refused() {
        let nothing: &[u8] = b"\x80\x02}.";
        assert!(found(&archive(&[("x/data.pkl", nothing, 0)], 0)).is_ok());
        assert_eq!(
            reason(&archive(&[("x/data.pkl", nothing, 0)], 8)),
            "x/data.pkl in it is compressed, which PyTorch does not do"
        );
        let store = [0; 1000];
        let shared = [
            ("x/data.pkl", nothing, 0),
            ("x/data/0", store.as_slice(), 1),
            ("x/data/1", &[], 1),
        ];
        assert_eq!(reason(&archive(&shared, 0)), "the files in it overlap");
        let turned = [("x/data.pkl", nothing, 0), ("x/byteorder", b"big", 1)];
        assert_eq!(
            reason(&archive(&turned, 0)),
            "the bytes of its numbers are in another order"
        );
        assert_eq!(
            reason(&archive(&[("x/other", nothing, 0)], 0)),
            "it is an archive, but not of PyTorch"
        );
    }

    #[test]
    fn other_numbers_are_refused() {
        let text = |bytes: &[u8], from: &[u8], to: &[u8]| -> Vec<u8> {
            let at = bytes.windows(from.len()).position(|part| part == from);
            let at = at.expect("it is in the file");
            [&bytes[..at], to, &bytes[at + from.len()..]].concat()
        };
        let doubles = text(OLD, b"FloatStorage", b"DoubleStorage");
        assert_eq!(
            reason(&doubles),
            "its numbers are in a torch.DoubleStorage, but only torch.FloatStorage is supported"
        );
        let mut infinite = OLD.to_vec();
        let end = infinite.len();
        infinite[end - 4..].copy_from_slice(&f32::INFINITY.to_le_bytes());
        assert_eq!(reason(&infinite), "model.4.bias has inf in it");
    }
}
