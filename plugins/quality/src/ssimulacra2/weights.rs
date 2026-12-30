//! The numbers of SSIMULACRA2 2.1.

use crate::blur::Blur;
use crate::blur::Edges;

/// How many sizes of the picture are compared, each half as large as the one before.
pub(super) const SCALES: usize = 6;

/// What the errors of one size count. The rows are the kinds of errors, in the order of
/// [`Errors`](super::errors::Errors), and the columns X, Y and B.
pub(super) struct ScaleWeights {
    /// Of the mean error.
    pub means: [[f64; 3]; 3],
    /// Of the fourth root of the mean of its fourth power, which tells the worst places.
    pub fourths: [[f64; 3]; 3],
}

/// The weights of all errors as the original has them: for X, then Y, then B, those of each
/// size. For a size there are three of means, and three of fourth roots.
const WEIGHTS: [f64; 108] = [
    0.0,
    0.0007376606707406586,
    0.0,
    0.0,
    0.0007793481682867309,
    0.0,
    0.0,
    0.0004371155730107379,
    0.0,
    1.1041726426657346,
    0.00066284834129271,
    0.00015231632783718752,
    0.0,
    0.0016406437456599754,
    0.0,
    1.8422455520539298,
    11.441172603757666,
    0.0,
    0.0007989109436015163,
    0.000176816438078653,
    0.0,
    1.8787594979546387,
    10.94906990605142,
    0.0,
    0.0007289346991508072,
    0.9677937080626833,
    0.0,
    0.00014003424285435884,
    0.9981766977854967,
    0.00031949755934435053,
    0.0004550992113792063,
    0.0,
    0.0,
    0.0013648766163243398,
    0.0,
    0.0,
    0.0,
    0.0,
    0.0,
    7.466890328078848,
    0.0,
    17.445833984131262,
    0.0006235601634041466,
    0.0,
    0.0,
    6.683678146179332,
    0.00037724407979611296,
    1.027889937768264,
    225.20515300849274,
    0.0,
    0.0,
    19.213238186143016,
    0.0011401524586618361,
    0.001237755635509985,
    176.39317598450694,
    0.0,
    0.0,
    24.43300999870476,
    0.28520802612117757,
    0.0004485436923833408,
    0.0,
    0.0,
    0.0,
    34.77906344483772,
    44.835625328877896,
    0.0,
    0.0,
    0.0,
    0.0,
    0.0,
    0.0,
    0.0,
    0.0,
    0.0008680556573291698,
    0.0,
    0.0,
    0.0,
    0.0,
    0.0,
    0.0005313191874358747,
    0.0,
    0.00016533814161379112,
    0.0,
    0.0,
    0.0,
    0.0,
    0.0,
    0.0004179171803251336,
    0.0017290828234722833,
    0.0,
    0.0020827005846636437,
    0.0,
    0.0,
    8.826982764996862,
    23.19243343998926,
    0.0,
    95.1080498811086,
    0.9863978034400682,
    0.9834382792465353,
    0.0012286405048278493,
    171.2667255897307,
    0.9807858872435379,
    0.0,
    0.0,
    0.0,
    0.0005130064588990679,
    0.0,
    0.00010854057858411537,
];

pub(super) fn blur() -> Blur {
    Blur::new(&BLUR, Edges::Nothing)
}

impl ScaleWeights {
    /// Those of one of `count` sizes, from the largest. The original counts its weights up, one
    /// for each error. So if a picture is too small for all sizes, most errors get weights that
    /// are meant for others. Its scores for small pictures come out that way, so it stays.
    pub(super) fn new(scale: usize, count: usize) -> Self {
        let weight = |plane: usize, norm: usize, kind: usize| {
            WEIGHTS[(plane * count + scale) * 6 + norm * 3 + kind]
        };
        let norm = |norm| [0, 1, 2].map(|kind| [0, 1, 2].map(|plane| weight(plane, norm, kind)));
        Self {
            means: norm(0),
            fourths: norm(1),
        }
    }
}

/// The blur, from the sample itself outwards. The original has a filter that goes from sample
/// to sample, which gives the same. It is close to a bell curve with a deviation of 1.5. Beyond
/// the edges there is nothing.
const BLUR: [f32; 5] = [
    0.264_621_1,
    0.212_928_6,
    0.109_335_37,
    0.036_011_115,
    0.009_414_367,
];

/// How much of red, green and blue each kind of cone sees.
pub(super) const CONES: [[f32; 3]; 3] = [
    [0.3, 0.622, 0.078],
    [0.23, 0.692, 0.078],
    [0.243_422_69, 0.204_767_44, 0.551_809_87],
];

/// Added to what cones see, before the cube root.
pub(super) const CONE_BIAS: f32 = 0.003_793_073_3;

/// Keeps small differences between flat blocks from counting much.
pub(super) const STABILISER: f32 = 0.0009;

/// The score for all errors together. 100 for none.
pub(super) fn score(errors: f64) -> f64 {
    let scaled = errors * SCORE[0];
    let curved = scaled * (SCORE[1] + scaled * (SCORE[2] + scaled * SCORE[3]));
    if curved > 0.0 {
        100.0 - 10.0 * curved.powf(SCORE[4])
    } else {
        100.0
    }
}

/// The curve from errors to a score: a factor, three of a cubic curve, and an exponent.
pub(super) const SCORE: [f64; 5] = [
    0.956_238_261_683_484_4,
    2.326_765_642_916_932,
    -0.020_884_521_182_843_837,
    6.248_496_625_763_138e-5,
    0.627_633_646_783_138_7,
];
