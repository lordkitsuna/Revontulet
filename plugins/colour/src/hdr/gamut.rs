//! Where each colour goes that ordinary video cannot show.
//!
//! Colours are held as intensity, how colourful they are, and hue (IPT with the curve of PQ).
//! Working one out takes long, so there is a table, with straight lines in between.

use std::f64::consts::PI;
use std::sync::OnceLock;

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameShape;
use revontulet_api::Inputs;
use revontulet_api::PlaneLayout;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::SampleFormat;

use crate::hdr::filter::HdrGamut;
use crate::hdr::filter::NAME;
use crate::hdr::light;

/// Steps of the table. Those of colourfulness follow each other in a row, each with all its steps
/// of intensity. Each row has a hue.
pub(crate) const INTENSITIES: usize = 48;
pub(crate) const COLOURS: usize = 32;
pub(crate) const HUES: usize = 256;
/// The most colourful that the table has.
pub(crate) const MOST_COLOUR: f64 = 0.5;

/// Colours less colourful than this part of the most there is stay as they are.
const KEPT: f64 = 0.3;
/// How far the most colourful ones move to what they would be if the two sets of primaries were
/// the same.
const STRENGTH: f64 = 0.8;
/// Light is squeezed above this part of white.
const KNEE: f64 = 0.7;

pub(crate) type Matrix = [[f64; 3]; 3];

pub(crate) fn apply(matrix: &Matrix, [x, y, z]: [f64; 3]) -> [f64; 3] {
    matrix.map(|[a, b, c]| a * x + b * y + c * z)
}

fn product(left: &Matrix, right: &Matrix) -> Matrix {
    let mut columns = [[0.0; 3]; 3];
    for (n, column) in columns.iter_mut().enumerate() {
        *column = apply(left, right.map(|row| row[n]));
    }
    transposed(&columns)
}

fn transposed(matrix: &Matrix) -> Matrix {
    let mut turned = [[0.0; 3]; 3];
    for (y, row) in matrix.iter().enumerate() {
        for (x, value) in row.iter().enumerate() {
            turned[x][y] = *value;
        }
    }
    turned
}

fn inverse(matrix: &Matrix) -> Matrix {
    let [a, b, c] = *matrix;
    let cross = |u: [f64; 3], v: [f64; 3]| {
        [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ]
    };
    let columns = [cross(b, c), cross(c, a), cross(a, b)];
    let size = a[0] * columns[0][0] + a[1] * columns[0][1] + a[2] * columns[0][2];
    transposed(&columns.map(|column| column.map(|value| value / size)))
}

/// The three kinds of cones of the eye to IPT, for samples in PQ.
pub(crate) const TO_IPT: Matrix = [
    [0.4, 0.4, 0.2],
    [4.455, -4.851, 0.396],
    [0.8056, 0.3572, -1.1628],
];

pub(crate) fn from_ipt() -> Matrix {
    inverse(&TO_IPT)
}

/// The CIE 1931 x and y of red, green and blue. White is D65 for all.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Primaries {
    Bt709,
    Bt2020,
    DisplayP3,
}

impl Primaries {
    fn coordinates(self) -> [[f64; 2]; 3] {
        match self {
            Self::Bt709 => [[0.64, 0.33], [0.3, 0.6], [0.15, 0.06]],
            Self::Bt2020 => [[0.708, 0.292], [0.17, 0.797], [0.131, 0.046]],
            Self::DisplayP3 => [[0.68, 0.32], [0.265, 0.69], [0.15, 0.06]],
        }
    }

    /// From light in these primaries to the cones.
    pub(crate) fn light_to_cones(self) -> Matrix {
        let xyz = |[x, y]: [f64; 2]| [x / y, 1.0, (1.0 - x - y) / y];
        let columns = transposed(&self.coordinates().map(xyz));
        let brightness = apply(&inverse(&columns), xyz([0.3127, 0.329]));
        let to_xyz = columns.map(|[r, g, b]| {
            let [red, green, blue] = brightness;
            [r * red, g * green, b * blue]
        });
        // Hunt, Pointer and Estevez, with 4 % of each cone in the others.
        let cones = [
            [0.40024, 0.7076, -0.08081],
            [-0.2263, 1.16532, 0.0457],
            [0.0, 0.0, 0.91822],
        ];
        let mixed = [[0.92, 0.04, 0.04], [0.04, 0.92, 0.04], [0.04, 0.04, 0.92]];
        product(&product(&mixed, &cones), &to_xyz)
    }

    /// The other way.
    pub(crate) fn cones_to_light(self) -> Matrix {
        inverse(&self.light_to_cones())
    }
}

/// All colours that some primaries make between black and white of ordinary video.
struct Gamut {
    to_cones: Matrix,
    from_cones: Matrix,
    from_ipt: Matrix,
    /// In PQ.
    darkest: f64,
    brightest: f64,
    /// In light.
    least: f64,
    most: f64,
}

impl Gamut {
    fn new(primaries: Primaries) -> Self {
        // So that rounding does not move colours at the edge out.
        let rounding = 1e-6;
        Self {
            to_cones: primaries.light_to_cones(),
            from_cones: primaries.cones_to_light(),
            from_ipt: from_ipt(),
            darkest: light::to_pq(light::BLACK),
            brightest: light::to_pq(light::WHITE),
            least: light::BLACK - rounding,
            most: light::WHITE + rounding,
        }
    }

    fn to_rgb(&self, ipt: [f64; 3]) -> [f64; 3] {
        apply(
            &self.from_cones,
            apply(&self.from_ipt, ipt).map(light::from_pq),
        )
    }

    fn to_ipt(&self, rgb: [f64; 3]) -> [f64; 3] {
        apply(&TO_IPT, apply(&self.to_cones, rgb).map(light::to_pq))
    }

    fn holds(&self, ipt: [f64; 3]) -> bool {
        let cones = apply(&self.from_ipt, ipt);
        let is_seen = |cone: &f64| (self.darkest..=self.brightest).contains(cone);
        let is_made = |light: &f64| (self.least..=self.most).contains(light);
        cones.iter().all(is_seen)
            && apply(&self.from_cones, cones.map(light::from_pq))
                .iter()
                .all(is_made)
    }

    /// How colourful a hue can get at some intensity.
    fn reach(&self, intensity: f64, hue: f64) -> f64 {
        if intensity <= self.darkest || intensity >= self.brightest {
            return 0.0;
        }
        let (mut inside, mut outside) = (0.0, MOST_COLOUR);
        while outside - inside > intensity * 5e-5 {
            let middle = f64::midpoint(inside, outside);
            if self.holds(with_hue(intensity, middle, hue)) {
                inside = middle;
            } else {
                outside = middle;
            }
        }
        f64::midpoint(inside, outside)
    }

    /// How colourful a hue can get at all. Colourfulness grows up to one intensity and then falls,
    /// so this narrows down where that is, by the golden ratio.
    fn most_colourful(&self, hue: f64) -> f64 {
        let ratio = (5.0_f64.sqrt() - 1.0) / 2.0;
        let (mut low, mut high) = (self.darkest, self.brightest);
        let mut left = high - ratio * (high - low);
        let mut right = low + ratio * (high - low);
        let mut reaches = [self.reach(left, hue), self.reach(right, hue)];
        while high - low > 5e-5 {
            if reaches[0] > reaches[1] {
                high = right;
                right = left;
                left = high - ratio * (high - low);
                reaches = [self.reach(left, hue), reaches[0]];
            } else {
                low = left;
                left = right;
                right = low + ratio * (high - low);
                reaches = [reaches[1], self.reach(right, hue)];
            }
        }
        reaches[0].max(reaches[1])
    }
}

pub(crate) fn with_hue(intensity: f64, colour: f64, hue: f64) -> [f64; 3] {
    [intensity, colour * hue.cos(), colour * hue.sin()]
}

/// Squeezes `value` so that `highest` becomes `most`, but leaves it below the knee.
fn squeezed(value: f64, highest: f64, most: f64) -> f64 {
    let peak = highest / most;
    let x = (value / most).min(peak);
    if x <= KNEE || peak <= 1.0 {
        return value;
    }
    let square = KNEE * KNEE;
    let a = -square * (peak - 1.0) / (square - 2.0 * KNEE + peak);
    let b = (square - 2.0 * KNEE * peak + peak) / (peak - 1.0).max(1e-6);
    let scale = (b * b + 2.0 * b * KNEE + square) / (b - a);
    scale * (x + a) / (x + b) * most
}

/// Where a colour goes. `most` is how colourful its hue gets in either gamut.
fn moved(source: &Gamut, target: &Gamut, ipt: [f64; 3], colour: f64, most: f64) -> [f64; 3] {
    let same_numbers = target.to_ipt(source.to_rgb(ipt));
    let part = ((colour / most - KEPT) / (1.0 - KEPT)).clamp(0.0, 1.0);
    let part = STRENGTH * part * part * (3.0 - 2.0 * part);
    let mut mixed = ipt;
    for (value, same) in mixed.iter_mut().zip(same_numbers) {
        *value += (same - *value) * part;
    }
    let rgb = target.to_rgb(mixed);
    let highest = rgb[0].max(rgb[1]).max(rgb[2]);
    target.to_ipt(rgb.map(|light| squeezed(light, highest, target.most).max(target.least)))
}

struct Table {
    output: ClipInfo,
    gamut: HdrGamut,
    /// It is the same each time.
    made: OnceLock<Frame>,
}

/// A clip of one frame, whose three planes are what [`moved`] makes.
pub(crate) fn table(gamut: HdrGamut) -> Result<Clip> {
    let width = INTENSITIES * COLOURS;
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Rgb, width, HUES);
    let filter = Table {
        output: ClipInfo::try_new(shape, 1)?,
        gamut,
        made: OnceLock::new(),
    };
    Ok(Clip::from_filter(Vec::new(), filter))
}

/// Where step `n` of `steps` lies between two ends.
fn step(n: usize, steps: usize, [from, to]: [f64; 2]) -> f64 {
    from + (to - from) * n as f64 / (steps - 1) as f64
}

impl Filter for Table {
    fn name(&self) -> &'static str {
        NAME
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, _n: usize, _requests: &mut Requests) {}

    fn render(&self, _n: usize, _inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        if let Some(made) = self.made.get() {
            return Ok(made.clone());
        }
        let source = Gamut::new(match self.gamut {
            HdrGamut::Bt2020 => Primaries::Bt2020,
            HdrGamut::DisplayP3 => Primaries::DisplayP3,
        });
        let target = Gamut::new(Primaries::Bt709);
        let mut samples = [const { Vec::new() }; 3];
        for hue in 0..HUES {
            let hue = step(hue, HUES, [-PI, PI]);
            let most = source.most_colourful(hue).max(target.most_colourful(hue));
            for colour in 0..COLOURS {
                let colour = step(colour, COLOURS, [0.0, MOST_COLOUR]);
                for intensity in 0..INTENSITIES {
                    let ends = [target.darkest, target.brightest];
                    let ipt = with_hue(step(intensity, INTENSITIES, ends), colour, hue);
                    let ipt = moved(&source, &target, ipt, colour, most);
                    for (samples, value) in samples.iter_mut().zip(ipt) {
                        samples.push(value as f32);
                    }
                }
            }
        }
        let mut output = context.new_frame();
        for (plane, samples) in samples.iter().enumerate() {
            let (rows, _) = samples.as_chunks::<{ INTENSITIES * COLOURS }>();
            for (to, from) in output.rows_mut::<f32>(plane)?.zip(rows) {
                to.copy_from_slice(from);
            }
        }
        Ok(self.made.get_or_init(|| output.finish()).clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primaries_are_the_published_ones() {
        // To BT.709, rounded to four digits. The first is from ITU-R BT.2087.
        let expected = [
            (
                Primaries::Bt2020,
                [
                    [1.6605, -0.5876, -0.0728],
                    [-0.1246, 1.1329, -0.0083],
                    [-0.0182, -0.1006, 1.1187],
                ],
            ),
            (
                Primaries::DisplayP3,
                [
                    [1.2249, -0.2249, 0.0],
                    [-0.0421, 1.0421, 0.0],
                    [-0.0196, -0.0786, 1.0983],
                ],
            ),
        ];
        for (primaries, expected) in expected {
            let to_709 = Primaries::Bt709.cones_to_light();
            let found = product(&to_709, &primaries.light_to_cones());
            for (found, expected) in found.iter().flatten().zip(expected.iter().flatten()) {
                assert!(
                    (found - expected).abs() < 2e-4,
                    "{primaries:?}: {found}, {expected}"
                );
            }
        }
    }
}
