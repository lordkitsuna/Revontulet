//! Opening pictures, and video with the three colours next to each other.

use std::fs;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;
use std::process::Stdio;

use revontulet::Clip;
use revontulet::ColourRange;
use revontulet::Frame;
use revontulet::PlaneLayout;
use revontulet::SampleFormat;
use revontulet::source;
use revontulet::source::IndexCache;
use revontulet::source::Indexing;
use revontulet::source::SourceSettings;

const WIDTH: usize = 34;
const HEIGHT: usize = 18;

/// A sample in 16 bits. Neighbours have nothing in common.
fn number(channel: usize, at: usize) -> u16 {
    let mixed = (at * 4 + channel) * 40_503 % 65_536;
    u16::try_from(mixed ^ (mixed >> 7)).expect("16 bits")
}

/// Has FFmpeg write a file of samples in a pixel format.
fn write(name: &str, pixel_format: &str, samples: &[u8]) -> PathBuf {
    let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let size = format!("{WIDTH}x{HEIGHT}");
    let mut command = Command::new("ffmpeg");
    command.args(["-v", "error", "-y", "-f", "rawvideo", "-s", &size]);
    command.args(["-pix_fmt", pixel_format, "-i", "-"]);
    if name.contains("ffv1") {
        command.args(["-c:v", "ffv1"]);
    } else if name.ends_with("nut") {
        command.args(["-c:v", "rawvideo"]);
    }
    command.arg(&file).stdin(Stdio::piped());
    let mut ffmpeg = command.spawn().expect("ffmpeg starts");
    let mut input = ffmpeg.stdin.take().expect("it was asked for");
    input.write_all(samples).expect("ffmpeg reads all");
    drop(input);
    assert!(ffmpeg.wait().expect("it ends").success(), "{name}");
    file
}

fn open(file: &Path) -> Clip {
    let mut settings = SourceSettings::default();
    settings.index_cache = IndexCache::Off;
    source::open_with(file, &settings).expect("it opens")
}

fn plane(frame: &Frame, plane: usize) -> Vec<u16> {
    if frame.shape().sample == SampleFormat::U8 {
        let rows = frame.rows::<u8>(plane).expect("8 bits");
        rows.flatten().copied().map(u16::from).collect()
    } else {
        let rows = frame.rows::<u16>(plane).expect("16 bits");
        rows.flatten().copied().collect()
    }
}

struct Case {
    name: &'static str,
    /// How the file stores pixels.
    pixel_format: &'static str,
    /// What a pixel has, in order: 0 to 2 for red, green and blue or Y, U and V, 0 alone for grey,
    /// and 3 for transparency.
    channels: &'static [usize],
    bits: usize,
}

impl Case {
    const fn new(
        name: &'static str,
        pixel_format: &'static str,
        channels: &'static [usize],
        bits: usize,
    ) -> Self {
        Self {
            name,
            pixel_format,
            channels,
            bits,
        }
    }

    fn sample(&self, channel: usize, at: usize) -> u16 {
        number(channel, at) >> (16 - self.bits)
    }

    /// The file's samples, each channel on its own or all of a pixel together.
    fn stored(&self) -> Vec<u8> {
        let mut samples = Vec::new();
        let mut push = |channel, at| {
            let sample = self.sample(channel, at);
            if self.bits == 8 {
                samples.extend(u8::try_from(sample));
            } else if self.pixel_format.ends_with("be") {
                samples.extend(sample.to_be_bytes());
            } else {
                samples.extend(sample.to_le_bytes());
            }
        };
        let is_planar = ["gbr", "yuv"]
            .iter()
            .any(|start| self.pixel_format.starts_with(start));
        if is_planar {
            for &channel in self.channels {
                for at in 0..WIDTH * HEIGHT {
                    push(channel, at);
                }
            }
        } else {
            for at in 0..WIDTH * HEIGHT {
                for &channel in self.channels {
                    push(channel, at);
                }
            }
        }
        samples
    }

    fn layout(&self) -> PlaneLayout {
        if self.pixel_format.starts_with("yuv") {
            PlaneLayout::Yuv444
        } else if self.channels.contains(&1) {
            PlaneLayout::Rgb
        } else {
            PlaneLayout::Grey
        }
    }
}

const CASES: [Case; 31] = [
    Case::new("rgb.png", "rgb24", &[0, 1, 2], 8),
    Case::new("rgba.png", "rgba", &[0, 1, 2, 3], 8),
    Case::new("rgb48.png", "rgb48be", &[0, 1, 2], 16),
    Case::new("rgba64.png", "rgba64be", &[0, 1, 2, 3], 16),
    Case::new("grey.png", "gray", &[0], 8),
    Case::new("grey16.png", "gray16be", &[0], 16),
    Case::new("grey_alpha.png", "ya8", &[0, 3], 8),
    Case::new("grey_alpha16.png", "ya16be", &[0, 3], 16),
    Case::new("rgb.tiff", "rgb24", &[0, 1, 2], 8),
    Case::new("rgb.bmp", "bgr24", &[2, 1, 0], 8),
    Case::new("rgb.ffv1.mkv", "bgr0", &[2, 1, 0, 3], 8),
    Case::new("planes.ffv1.mkv", "gbrap16le", &[1, 2, 0, 3], 16),
    Case::new("planes10.ffv1.mkv", "gbrap10le", &[1, 2, 0, 3], 10),
    Case::new("planes12.ffv1.mkv", "gbrap12le", &[1, 2, 0, 3], 12),
    Case::new("yuva.ffv1.mkv", "yuva444p10le", &[0, 1, 2, 3], 10),
    Case::new("bgra.nut", "bgra", &[2, 1, 0, 3], 8),
    Case::new("argb.nut", "argb", &[3, 0, 1, 2], 8),
    Case::new("abgr.nut", "abgr", &[3, 2, 1, 0], 8),
    Case::new("rgb0.nut", "rgb0", &[0, 1, 2, 3], 8),
    Case::new("0rgb.nut", "0rgb", &[3, 0, 1, 2], 8),
    Case::new("0bgr.nut", "0bgr", &[3, 2, 1, 0], 8),
    Case::new("rgb48le.nut", "rgb48le", &[0, 1, 2], 16),
    Case::new("bgr48le.nut", "bgr48le", &[2, 1, 0], 16),
    Case::new("bgr48be.nut", "bgr48be", &[2, 1, 0], 16),
    Case::new("rgba64le.nut", "rgba64le", &[0, 1, 2, 3], 16),
    Case::new("bgra64le.nut", "bgra64le", &[2, 1, 0, 3], 16),
    Case::new("bgra64be.nut", "bgra64be", &[2, 1, 0, 3], 16),
    Case::new("gbrap.nut", "gbrap", &[1, 2, 0, 3], 8),
    Case::new("gbrap10be.nut", "gbrap10be", &[1, 2, 0, 3], 10),
    Case::new("gbrap12be.nut", "gbrap12be", &[1, 2, 0, 3], 12),
    Case::new("gbrap16be.nut", "gbrap16be", &[1, 2, 0, 3], 16),
];

#[test]
fn every_sample_stays_as_it_is() {
    for case in &CASES {
        let name = case.name;
        let file = write(name, case.pixel_format, &case.stored());
        let clip = open(&file);
        let info = clip.info();
        let size = [info.width, info.height, info.frame_count];
        assert_eq!(size, [WIDTH, HEIGHT, 1], "{name}");
        assert_eq!(info.layout, case.layout(), "{name}");
        let sample = match case.bits {
            8 => SampleFormat::U8,
            10 => SampleFormat::U10,
            12 => SampleFormat::U12,
            _ => SampleFormat::U16,
        };
        assert_eq!(info.sample, sample, "{name}");
        let frame = revontulet_testkit::render_frame(&clip, 0).expect("it decodes");
        if info.layout == PlaneLayout::Rgb {
            let range = frame.properties().colour.range;
            assert_ne!(range, ColourRange::Limited, "{name}");
        }
        for channel in 0..info.plane_count() {
            let expected = (0..WIDTH * HEIGHT).map(|at| case.sample(channel, at));
            let expected: Vec<u16> = expected.collect();
            let is_same = plane(&frame, channel) == expected;
            assert!(is_same, "{name}, plane {channel}");
        }
        fs::remove_file(file).expect("it is there");
    }
}

#[test]
fn one_bit_is_black_or_white() {
    for (name, format, white) in [("one.png", "monob", 1), ("one.nut", "monow", 0)] {
        let is_set = |at: usize| (at * 5 / 3) % 3 == 0;
        let mut samples = vec![0_u8; WIDTH.div_ceil(8) * HEIGHT];
        for at in (0..WIDTH * HEIGHT).filter(|&at| is_set(at)) {
            let (x, y) = (at % WIDTH, at / WIDTH);
            samples[y * WIDTH.div_ceil(8) + x / 8] |= 0x80 >> (x % 8);
        }
        let file = write(name, format, &samples);
        let frame = revontulet_testkit::render_frame(&open(&file), 0).expect("it decodes");
        let shade = |at| if is_set(at) == (white == 1) { 255 } else { 0 };
        let expected: Vec<u16> = (0..WIDTH * HEIGHT).map(shade).collect();
        assert!(plane(&frame, 0) == expected, "{name}");
        fs::remove_file(file).expect("it is there");
    }
}

/// Four colours, which are numbers in a list.
#[test]
fn colours_from_a_list_are_looked_up() {
    let colours: [[u8; 4]; 4] = [
        [200, 31, 7, 255],
        [1, 99, 250, 255],
        [0, 0, 0, 255],
        [254, 255, 253, 255],
    ];
    let index = |at: usize| (at * 7 / 3) % 4;
    // FFmpeg's order is blue, green, red and then transparency, after all numbers.
    let mut samples: Vec<u8> = (0..WIDTH * HEIGHT).map(|at| index(at) as u8).collect();
    for entry in 0..256 {
        let [red, green, blue, alpha] = colours[entry % 4];
        samples.extend([blue, green, red, alpha]);
    }
    let file = write("list.png", "pal8", &samples);
    let frame = revontulet_testkit::render_frame(&open(&file), 0).expect("it decodes");
    assert_eq!(
        frame.shape().layout,
        PlaneLayout::Rgb,
        "red, green and blue"
    );
    for channel in 0..3 {
        let of_list = colours.map(|colour| u16::from(colour[channel]));
        let expected: Vec<u16> = (0..WIDTH * HEIGHT).map(|at| of_list[index(at)]).collect();
        assert!(plane(&frame, channel) == expected, "plane {channel}");
    }
    fs::remove_file(file).expect("it is there");
}

#[test]
fn a_name_is_that_of_one_file() {
    let other = write("shot1.png", "gray", &[9; WIDTH * HEIGHT]);
    for name in ["shot%d.png", "shot%1d%%.png", "shot%d.mkv"] {
        // FFmpeg would write a series, too.
        let plain = write(&name.replace('%', "_"), "gray", &[200; WIDTH * HEIGHT]);
        let file = plain.with_file_name(name);
        fs::rename(plain, &file).expect("the same folder");
        for indexing in [Indexing::default(), Indexing::Decode] {
            let mut settings = SourceSettings::default();
            settings.index_cache = IndexCache::Off;
            settings.indexing = indexing;
            let clip = source::open_with(&file, &settings).expect(name);
            let frame = revontulet_testkit::render_frame(&clip, 0).expect("it decodes");
            let near = |sample: &u16| sample.abs_diff(200) < 9;
            assert!(plane(&frame, 0).iter().all(near), "{name}");
        }
        fs::remove_file(file).expect("it is there");
    }
    fs::remove_file(other).expect("it is there");
}
