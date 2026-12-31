//! Holding each sample to a pair of opposite ones around it, in three frames. After DegrainMedian
//! by Fizick, in the version of zsmooth (MIT, Austin Dworaczyk Wiltshire).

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

const NAME: &str = "degrain_median";

/// The frames in the order of the sources.
const CURRENT: usize = 0;
const BEFORE: usize = 1;
const AFTER: usize = 2;

/// How `degrain_median` works.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct DegrainMedianSettings {
    /// From 0, which changes the most, to 5, which changes the least. 1 by default.
    ///
    /// Each sample is held to one pair of opposite samples. 0 takes the pair that is most alike. 5
    /// takes the one that changes the sample least. 1 to 4 weigh both: 1 counts how unlike the pair
    /// is four times, 2 twice and 3 once. 4 counts the change twice.
    pub mode: u8,
    /// How far a sample may change, from 0 to 255 in steps of 8-bit video. 4 by default. Rounded down in
    /// whole numbers. 0 leaves the plane alone.
    pub limit: f32,
    /// The same for U and V.
    pub chroma_limit: f32,
    /// Whether the samples to the left and right in the current frame are a pair too. True by
    /// default. False also removes noise that runs along rows, and with it thin level lines that move.
    pub same_row: bool,
    /// Takes the rows above and below from the same field, for interlaced frames. False by
    /// default, and then interlaced frames are refused.
    pub interlaced: bool,
}

impl Default for DegrainMedianSettings {
    fn default() -> Self {
        Self {
            mode: 1,
            limit: 4.0,
            chroma_limit: 4.0,
            same_row: true,
            interlaced: false,
        }
    }
}

/// Two samples opposite each other: a frame, and a place in it.
type Pair = [(usize, [i32; 2]); 2];

struct DegrainMedian {
    mode: u8,
    limit: f32,
    /// The largest number of the format, at which costs end.
    most: f32,
    /// In the order they are looked at. Of equal ones the last counts.
    pairs: Vec<Pair>,
}

fn pairs(settings: &DegrainMedianSettings) -> Vec<Pair> {
    let far = if settings.interlaced { 2 } else { 1 };
    let within = |place: [i32; 2]| [(CURRENT, place), (CURRENT, place.map(|number| -number))];
    let across = |place: [i32; 2]| [(AFTER, place), (BEFORE, place.map(|number| -number))];
    let mut pairs_within = vec![within([-1, -far]), within([1, -far]), within([0, -far])];
    if settings.same_row {
        pairs_within.push(within([-1, 0]));
    }
    let pairs_across = [
        [-1, -far],
        [1, -far],
        [-1, far],
        [1, far],
        [0, far],
        [0, -far],
        [-1, 0],
        [1, 0],
        [0, 0],
    ];
    let pairs_across = pairs_across.map(across);
    if settings.mode == 0 {
        [&pairs_across[..], &pairs_within].concat()
    } else {
        [&pairs_within, &pairs_across[..]].concat()
    }
}

pub(crate) fn degrain_median(clip: Clip, settings: &DegrainMedianSettings) -> Result<Clip> {
    let invalid = |argument, reason| {
        Err(Error::InvalidArgument {
            filter: NAME,
            argument,
            reason,
        })
    };
    if settings.mode > 5 {
        let reason = format!("it is {}, but must be from 0 to 5", settings.mode);
        return invalid("mode", reason);
    }
    for (argument, limit) in [
        ("limit", settings.limit),
        ("chroma_limit", settings.chroma_limit),
    ] {
        if !(0.0..=255.0).contains(&limit) {
            let reason = format!("it is {limit}, but must be from 0 to 255");
            return invalid(argument, reason);
        }
    }
    let sample = clip.info().sample;
    let most = f32::from(sample.max_value().unwrap_or(1));
    let mut rules: Vec<Option<Box<dyn Rule>>> = Vec::new();
    for plane in 0..clip.info().plane_count() {
        let is_chroma = point_filter::is_chroma(clip.info(), plane);
        let limit = if is_chroma {
            settings.chroma_limit
        } else {
            settings.limit
        };
        // Multiplied first, so that whole numbers stay exact.
        let limit = limit * most / 255.0;
        let limit = if sample == SampleFormat::F32 {
            limit
        } else {
            limit.floor()
        };
        if limit == 0.0 {
            rules.push(None);
            continue;
        }
        rules.push(Some(Box::new(DegrainMedian {
            mode: settings.mode,
            limit,
            most,
            pairs: pairs(settings),
        })));
    }
    let parts = Parts {
        name: NAME,
        others: &[],
        sources: vec![
            SourceFrame::CURRENT,
            SourceFrame::later(-1),
            SourceFrame::later(1),
        ],
        margin: Margin {
            columns: 1,
            rows: if settings.interlaced { 2 } else { 1 },
        },
        rows: if settings.interlaced {
            Rows::Apart
        } else {
            Rows::Mixed
        },
        rules,
    };
    point_filter::apply(vec![clip], parts)
}

impl DegrainMedian {
    /// How much the change of the sample and the difference of the pair count.
    fn costs(&self) -> [f32; 2] {
        match self.mode {
            0 => [0.0, 1.0],
            1 => [1.0, 4.0],
            2 => [1.0, 2.0],
            3 => [1.0, 1.0],
            4 => [2.0, 1.0],
            _ => [1.0, 0.0],
        }
    }
}

/// A difference that does not count may be infinite.
fn weighted(difference: f32, weight: f32) -> f32 {
    if weight == 0.0 {
        return 0.0;
    }
    difference.abs() * weight
}

impl Rule for DegrainMedian {
    fn made(&self, near: &Near<'_>) -> f32 {
        let value = near.current();
        let [change, unlike] = self.costs();
        let (mut best, mut least) = (value, self.most);
        for pair in &self.pairs {
            let [a, b] =
                pair.map(|(source, [right, down])| near.at(source, right as isize, down as isize));
            let held = value.max(a.min(b)).min(a.max(b));
            let cost = weighted(held - value, change) + weighted(a - b, unlike);
            let cost = cost.min(self.most);
            if cost <= least {
                (best, least) = (held, cost);
            }
        }
        best.max(value - self.limit).min(value + self.limit)
    }

    fn text(&self) -> String {
        let [change, unlike] = self.costs();
        let mut steps = String::new();
        for pair in &self.pairs {
            let [a, b] = pair.map(|(source, [right, down])| {
                format!("frame{source}(at + vec2({right}, {down}))")
            });
            steps.push_str(&format!("    look({a}, {b});\n"));
        }
        let mut costs = Vec::new();
        for (difference, weight) in [("held - value", change), ("a - b", unlike)] {
            if weight != 0.0 {
                costs.push(format!("abs({difference}) * {weight:?}"));
            }
        }
        let cost = costs.join(" + ");
        format!(
            "
var<private> value: f32;
var<private> best: f32;
var<private> least: f32;

fn look(a: f32, b: f32) {{
    let held = min(max(value, min(a, b)), max(a, b));
    let cost = min({cost}, {:?});
    if cost <= least {{
        best = held;
        least = cost;
    }}
}}

fn made(at: vec2<i32>) -> f32 {{
    value = frame0(at);
    best = value;
    least = {:?};
{steps}    return min(max(best, value - {limit:?}), value + {limit:?});
}}
",
            self.most,
            self.most,
            limit = self.limit,
        )
    }
}
