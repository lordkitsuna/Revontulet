//! The numbers of the original, for the CPU and as text for shaders.
//!
//! The planes are X (red against green), Y (brightness) and B (blue), in this order.

use std::fmt::Write as _;

use crate::blur::Blur;
use crate::blur::Edges;

/// How much of red, green and blue each kind of cone sees.
pub(super) const CONES: [[f32; 3]; 3] = [
    [0.299_565_5, 0.633_730_9, 0.077_705_62],
    [0.221_586_91, 0.693_913_9, 0.098_731_36],
    [0.02, 0.02, 0.204_801_29],
];

/// What each reports in the dark.
pub(super) const DARK: [f32; 3] = [1.755_748_4, 1.755_748_4, 12.226_455];

/// The response to light: a factor of the logarithm, and what to add before and after it.
pub(super) const RESPONSE: [f32; 3] = [19.245_013, 9.971_064, -23.160_463];

/// No cone is less sensitive than this.
pub(super) const LEAST_SENSITIVITY: f32 = 1e-4;

/// Factors for slow changes.
pub(super) const LOW_GAINS: [f32; 3] = [33.832_836, 14.458_268, 49.879_845];

/// How much of Y is added to B for those.
pub(super) const LOW_Y_IN_B: f32 = -0.362_267_05;

/// Middle values of X lose this much, and those of Y gain it.
pub(super) const MIDDLE_CUT: f32 = 0.29;
pub(super) const MIDDLE_LIFT: f32 = 0.1;

/// Detail of X is seen less where Y has much: how much always stays, and where the rest halves.
pub(super) const COLOUR_KEPT: f32 = 0.653_020_56;
pub(super) const COLOUR_HALVES: f32 = 46.0;

/// The same as for the middle, for detail and the finest detail.
pub(super) const HIGH_CUT: f32 = 1.5;
pub(super) const HIGH_LIFT: f32 = 0.132;
pub(super) const FINEST_CUT: f32 = 0.04;

/// Beyond these, values of Y grow more slowly, by `LIMIT_SLOPE`.
pub(super) const HIGH_LIMIT: f32 = 28.469_18;
pub(super) const FINEST_LIMIT: f32 = 5.191_753;
pub(super) const LIMIT_SLOPE: f32 = 0.724_216_16;

/// Factors for Y.
pub(super) const HIGH_GAIN: f32 = 2.155;
pub(super) const FINEST_GAIN: f32 = 2.693_137_6;

/// What squared differences count.
pub(super) const LOW_WEIGHTS: [f32; 3] = [29.235_38, 0.844_627, 0.703_646_6];
pub(super) const MIDDLE_WEIGHTS: [f32; 3] = [2150.0, 10.619_543, 16.217_604];
pub(super) const HIGH_WEIGHTS: [f32; 2] = [400.0, 1.508_157];

/// How much X and Y of detail count when it hides errors.
pub(super) const HIDING_WEIGHTS: [f32; 2] = [2.5, 0.4];

/// The square root that is taken of it: a factor, and what is added.
pub(super) const HIDING_ROOT: [f32; 2] = [6.194_241, 12.610_506];

/// How much another amount of detail counts.
pub(super) const HIDING_WEIGHT: f32 = 10.0;

/// What the smallest three amounts nearby count.
pub(super) const SMALLEST_WEIGHTS: [f32; 3] = [0.45, 0.3, 0.25];

/// How detail hides errors: a factor, a divisor and what is added to it. For slow changes, and
/// for all others.
pub(super) const HIDING_LOW: [f32; 3] = [0.505_054_53, 3.874_494_2, 0.200_255_8];
pub(super) const HIDING_REST: [f32; 3] = [2.548_594_5, 0.451_936_93, 0.829_591_75];

/// Makes 1 the difference that people just see.
pub(super) const OVERALL: f32 = 0.070_922_24;

/// How much of the map stays when that of half the size is mixed in, and how much of that.
pub(super) const MIXED: [f32; 2] = [0.85, 0.5];

/// The blurs that split the bands, and others.
pub(super) struct Blurs {
    /// What the eye adapts to.
    pub adapted: Blur,
    pub low: Blur,
    pub middle: Blur,
    pub high: Blur,
    /// How far detail hides errors.
    pub hiding: Blur,
}

impl Blurs {
    pub(super) fn new() -> Self {
        Self {
            adapted: Blur::bell(1.2, Edges::Mirrored),
            low: Blur::bell(7.155_933_4, Edges::LeftOut),
            middle: Blur::bell(3.224_899, Edges::LeftOut),
            high: Blur::bell(1.564_163_3, Edges::LeftOut),
            hiding: Blur::bell(2.7, Edges::LeftOut),
        }
    }
}

/// How differences between two samples of one plane and band count along lines.
#[derive(Clone, Copy)]
pub(super) struct LineWeights {
    /// Larger samples than about this count less.
    pub large: f32,
    /// Of the difference.
    pub difference: f32,
    /// Of what is missing below 0.55 times the original, or goes beyond 1.05 times.
    pub excess: f32,
}

impl LineWeights {
    /// `kind` is a factor for the kind of lines.
    fn new(kind: f64, weight: f64, large: f64) -> Self {
        let scaled = |share: f64| (kind * (share * weight).sqrt() / 8.5 * large) as f32;
        Self {
            large: large as f32,
            difference: scaled(0.5),
            excess: scaled(0.33),
        }
    }

    /// For X and Y of detail, then X and Y of the middle.
    pub(super) fn coarse() -> [Self; 4] {
        let weights = [
            (6_923.994_761_09, 8_051.158_332_47),
            (18.723_741_438_7, 4_498_534.452_32),
            (8_246.753_213_53, 1_009_002.705_82),
            (37.081_987_039_9, 130_262_059.556),
        ];
        weights.map(|(weight, large)| Self::new(0.611_612_573_796, weight, large))
    }

    /// For X and Y of the finest detail.
    pub(super) fn fine() -> [Self; 2] {
        let weights = [(173.5, 5.0), (1.100_390_325_55, 71.780_027_516_9)];
        weights.map(|(weight, large)| Self::new(0.399_058_176_37, weight, large))
    }
}

/// Declares the numbers for shaders.
pub(super) fn declared() -> String {
    let [long, medium, short] = CONES;
    let names: [(&str, &[f32]); 30] = [
        ("LONG", &long),
        ("MEDIUM", &medium),
        ("SHORT", &short),
        ("DARK", &DARK),
        ("RESPONSE", &RESPONSE),
        ("LEAST_SENSITIVITY", &[LEAST_SENSITIVITY]),
        ("LOW_GAINS", &LOW_GAINS),
        ("LOW_Y_IN_B", &[LOW_Y_IN_B]),
        ("MIDDLE_CUT", &[MIDDLE_CUT]),
        ("MIDDLE_LIFT", &[MIDDLE_LIFT]),
        ("COLOUR_KEPT", &[COLOUR_KEPT]),
        ("COLOUR_HALVES", &[COLOUR_HALVES]),
        ("HIGH_CUT", &[HIGH_CUT]),
        ("HIGH_LIFT", &[HIGH_LIFT]),
        ("FINEST_CUT", &[FINEST_CUT]),
        ("HIGH_LIMIT", &[HIGH_LIMIT]),
        ("FINEST_LIMIT", &[FINEST_LIMIT]),
        ("LIMIT_SLOPE", &[LIMIT_SLOPE]),
        ("HIGH_GAIN", &[HIGH_GAIN]),
        ("FINEST_GAIN", &[FINEST_GAIN]),
        ("LOW_WEIGHTS", &LOW_WEIGHTS),
        ("MIDDLE_WEIGHTS", &MIDDLE_WEIGHTS),
        ("HIGH_WEIGHTS", &HIGH_WEIGHTS),
        ("HIDING_WEIGHTS", &HIDING_WEIGHTS),
        ("HIDING_ROOT", &HIDING_ROOT),
        ("HIDING_WEIGHT", &[HIDING_WEIGHT]),
        ("SMALLEST_WEIGHTS", &SMALLEST_WEIGHTS),
        ("HIDING_LOW", &HIDING_LOW),
        ("HIDING_REST", &HIDING_REST),
        ("OVERALL", &[OVERALL]),
    ];
    let mut text = String::new();
    for (name, numbers) in names {
        writeln!(text, "const {name} = {};", vector(numbers)).expect("a string takes all");
    }
    text
}

/// One to four numbers in a shader.
pub(super) fn vector(numbers: &[f32]) -> String {
    match numbers {
        [number] => format!("{number:?}"),
        _ => {
            let listed: Vec<String> = numbers.iter().map(|number| format!("{number:?}")).collect();
            format!("vec{}({})", numbers.len(), listed.join(", "))
        }
    }
}
