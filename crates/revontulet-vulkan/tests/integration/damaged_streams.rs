//! Damaged streams give errors or pictures, never a panic or endless work.
//! Only the stream states run: damaged data might hang a GPU.

use std::fs;

use revontulet_vulkan::av1::Av1Stream;
use revontulet_vulkan::h264::H264Stream;
use revontulet_vulkan::hevc::HevcStream;
use revontulet_vulkan::vp9::Vp9Stream;

use crate::common;

/// Damaged copies of each stream.
const COPIES: usize = 40;
/// Enough for the headers and several pictures.
const LONGEST: usize = 60_000;

/// Xorshift: the same damage in every run.
struct Random(u32);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as usize % limit
    }

    /// Changes a few bytes, half of them near the start, where the headers are.
    fn damage(&mut self, data: &mut Vec<u8>) {
        for _ in 0..=self.below(8) {
            let range = if self.below(2) == 0 { 200 } else { data.len() };
            let position = self.below(range.min(data.len()));
            data[position] = match self.below(3) {
                0 => 0xFF,
                1 => 0,
                _ => data[position] ^ (1 << self.below(8)),
            };
        }
        if self.below(4) == 0 {
            data.truncate(1 + self.below(data.len()));
        }
    }
}

/// Feeds damaged copies of every stream with this file extension. `packets`
/// reads a stream by its name, `decode` gets the packets of one copy.
fn check(extension: &str, packets: fn(&str) -> Vec<Vec<u8>>, decode: fn(&[Vec<u8>])) {
    let mut random = Random(0x9E37_79B9);
    let mut count = 0;
    let folder = common::fixture("any", "file");
    let folder = folder.parent().expect("the folder of the streams");
    let mut files: Vec<_> = fs::read_dir(folder)
        .expect("the test streams are there")
        .map(|entry| entry.expect("a readable folder").path())
        .collect();
    files.sort();
    for file in files {
        if file.extension().is_none_or(|found| found != extension) {
            continue;
        }
        count += 1;
        let name = file.file_stem().and_then(|name| name.to_str());
        let sound = packets(name.expect("plain names"));
        for _ in 0..COPIES {
            let mut damaged = sound.clone();
            for _ in 0..=random.below(3) {
                // The first packet holds the headers.
                let packet = random.below(2) * random.below(damaged.len());
                if !damaged[packet].is_empty() {
                    random.damage(&mut damaged[packet]);
                }
            }
            decode(&damaged);
        }
    }
    assert!(count > 0, "no streams with {extension}");
}

/// The start of a stream, as one packet.
fn whole(name: &str, extension: &str) -> Vec<Vec<u8>> {
    let mut data = fs::read(common::fixture(name, extension)).expect("a test stream");
    data.truncate(LONGEST);
    vec![data]
}

macro_rules! decode_with {
    ($stream:ty) => {
        |packets| {
            let mut stream = <$stream>::default();
            for (number, packet) in (0..).zip(packets) {
                if stream.push(number, packet).is_err() {
                    return;
                }
                while stream.next_event().is_some() {}
            }
            // An error at the end is as good as one before.
            let _ = stream.finish();
        }
    };
}

#[test]
fn h264() {
    check("h264", |name| whole(name, "h264"), decode_with!(H264Stream));
}

#[test]
fn hevc() {
    check("hevc", |name| whole(name, "hevc"), decode_with!(HevcStream));
}

#[test]
fn av1() {
    check("obu", |name| whole(name, "obu"), decode_with!(Av1Stream));
}

#[test]
fn vp9() {
    let packets = |name: &str| {
        let packets = common::ivf_packets(name).into_iter().take(12);
        packets.map(|packet| packet.data).collect()
    };
    check("ivf", packets, decode_with!(Vp9Stream));
}
