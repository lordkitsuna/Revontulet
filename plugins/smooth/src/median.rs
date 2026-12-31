//! The median of the samples in a square.

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::Result;
use revontulet_api::SampleFormat;

use crate::near::Near;
use crate::point_filter;
use crate::point_filter::Margin;
use crate::point_filter::Parts;
use crate::point_filter::Rows;
use crate::point_filter::Rule;
use crate::point_filter::SourceFrame;

const MAX_RADIUS: usize = 7;
const MAX_COUNT: usize = (2 * MAX_RADIUS + 1) * (2 * MAX_RADIUS + 1);

struct Median {
    radius: usize,
    sample: SampleFormat,
}

pub(crate) fn median(clip: Clip, radius: usize) -> Result<Clip> {
    const NAME: &str = "median";
    if !(1..=MAX_RADIUS).contains(&radius) {
        return Err(Error::InvalidArgument {
            filter: NAME,
            argument: "radius",
            reason: format!("it is {radius}, but must be from 1 to {MAX_RADIUS}"),
        });
    }
    let sample = clip.info().sample;
    let mut rules: Vec<Option<Box<dyn Rule>>> = Vec::new();
    for _ in 0..clip.info().plane_count() {
        rules.push(Some(Box::new(Median { radius, sample })));
    }
    let parts = Parts {
        name: NAME,
        others: &[],
        sources: vec![SourceFrame::CURRENT],
        margin: Margin::default(),
        rows: Rows::Mixed,
        rules,
    };
    point_filter::apply(vec![clip], parts)
}

impl Rule for Median {
    fn made(&self, near: &Near<'_>) -> f32 {
        let mut samples = [0.0; MAX_COUNT];
        let radius = self.radius.cast_signed();
        let mut count = 0;
        for down in -radius..=radius {
            for right in -radius..=radius {
                samples[count] = near.at(0, right, down);
                count += 1;
            }
        }
        let (_, median, _) = samples[..count].select_nth_unstable_by(count / 2, f32::total_cmp);
        *median
    }

    /// Finds the median bit by bit, from the highest: a bit is set if at most
    /// half of the samples are below the number made so far with it.
    fn text(&self) -> String {
        let bits = match self.sample.max_value() {
            Some(most) => u16::BITS - most.leading_zeros(),
            None => u32::BITS,
        };
        // Floats become integers of the same order.
        let (to_key, from_key) = match self.sample {
            SampleFormat::F32 => (
                "let bits = bitcast<u32>(sample);
    return select(bits | 0x80000000u, ~bits, bits >= 0x80000000u);",
                "return bitcast<f32>(select(~key, key & 0x7fffffffu, key >= 0x80000000u));",
            ),
            _ => ("return u32(sample);", "return f32(key);"),
        };
        format!(
            "
const RADIUS = {};
const SIDE = 2 * RADIUS + 1;
const COUNT = SIDE * SIDE;

fn to_key(sample: f32) -> u32 {{
    {to_key}
}}

fn from_key(key: u32) -> f32 {{
    {from_key}
}}

fn made(at: vec2<i32>) -> f32 {{
    var keys: array<u32, COUNT>;
    for (var number = 0; number < COUNT; number++) {{
        let shift = vec2(number % SIDE, number / SIDE) - RADIUS;
        keys[number] = to_key(frame0(at + shift));
    }}
    var median = 0u;
    for (var bit = {}; bit >= 0; bit--) {{
        let larger = median | (1u << u32(bit));
        var below = 0;
        for (var number = 0; number < COUNT; number++) {{
            below += select(0, 1, keys[number] < larger);
        }}
        if below <= COUNT / 2 {{ median = larger; }}
    }}
    return from_key(median);
}}
",
            self.radius,
            bits - 1,
        )
    }
}
