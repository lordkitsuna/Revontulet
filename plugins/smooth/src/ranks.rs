//! The samples of a square in order of size, on the CPU and in shaders.

use revontulet_api::Error;
use revontulet_api::Result;
use revontulet_api::SampleFormat;

use crate::near::Near;

/// A shader compares every sample with every other one.
const MAX_RADIUS: usize = 3;
const MAX_COUNT: usize = (2 * MAX_RADIUS + 1) * (2 * MAX_RADIUS + 1);

/// Whether the sample in the middle is one of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Middle {
    Counts,
    LeftOut,
}

pub(crate) fn check_radius(filter: &'static str, radius: usize) -> Result<()> {
    if (1..=MAX_RADIUS).contains(&radius) {
        return Ok(());
    }
    Err(Error::InvalidArgument {
        filter,
        argument: "radius",
        reason: format!("it is {radius}, but must be from 1 to {MAX_RADIUS}"),
    })
}

/// Calls `make` with the samples in a square, the smallest first.
pub(crate) fn sorted(
    near: &Near<'_>,
    radius: usize,
    middle: Middle,
    make: impl FnOnce(&[f32]) -> f32,
) -> f32 {
    let mut samples = [0.0; MAX_COUNT];
    let radius = radius.cast_signed();
    let mut count = 0;
    for down in -radius..=radius {
        for right in -radius..=radius {
            if middle == Middle::LeftOut && right == 0 && down == 0 {
                continue;
            }
            samples[count] = near.at(0, right, down);
            count += 1;
        }
    }
    let samples = &mut samples[..count];
    samples.sort_unstable_by(f32::total_cmp);
    make(samples)
}

/// The WGSL functions `to_key`, which gives integers of the same order as the samples, and
/// `from_key`.
pub(crate) fn keys_text(sample: SampleFormat) -> String {
    let (to_key, from_key) = match sample {
        SampleFormat::F32 => (
            "let bits = bitcast<u32>(sample);
    return select(bits | 0x80000000u, ~bits, bits >= 0x80000000u);",
            "return bitcast<f32>(select(~key, key & 0x7fffffffu, key >= 0x80000000u));",
        ),
        _ => ("return u32(sample);", "return f32(key);"),
    };
    format!(
        "
fn to_key(sample: f32) -> u32 {{
    {to_key}
}}

fn from_key(key: u32) -> f32 {{
    {from_key}
}}
"
    )
}

/// The WGSL function `rank(at, number)`: how many samples of the square around `at` come before
/// the one with that number, which goes from 0 to `COUNT - 1`. Before it, `read_square(at)` has to have
/// filled `keys`.
pub(crate) fn ranks_text(sample: SampleFormat, radius: usize, middle: Middle) -> String {
    let side = 2 * radius + 1;
    let left_out = usize::from(middle == Middle::LeftOut);
    format!(
        "{}
const SIDE = {side};
const COUNT = {};
var<private> keys: array<u32, COUNT>;

fn read_square(at: vec2<i32>) {{
    for (var number = 0; number < COUNT; number++) {{
        let place = number + select(0, {left_out}, number >= SIDE * SIDE / 2);
        keys[number] = to_key(frame0(at + vec2(place % SIDE, place / SIDE) - {radius}));
    }}
}}

fn rank(number: i32) -> i32 {{
    let key = keys[number];
    var rank = 0;
    for (var other = 0; other < COUNT; other++) {{
        // Equal ones keep their order.
        rank += select(0, 1, keys[other] < key || (keys[other] == key && other < number));
    }}
    return rank;
}}
",
        keys_text(sample),
        side * side - left_out,
    )
}
