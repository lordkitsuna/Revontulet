//! The ways to choose where colours go that ordinary video cannot show.

use std::collections::BTreeMap;
use std::f64::consts::PI;

use crate::hdr::gamut;
use crate::hdr::gamut::Gamut;
use crate::hdr::gamut::MOST_COLOUR;
use crate::hdr::gamut::Peak;
use crate::hdr::light;

/// Where [`hdr_to_sdr`](crate::ColourExt::hdr_to_sdr) moves colours that ordinary video cannot show.
/// The names of libplacebo are in brackets. Its `absolute` is the same as [`Relative`](Self::Relative)
/// here, as both have the same white.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum HdrGamutMapping {
    /// Keeps pale colours, and moves strong ones closer together, so that they can still be told
    /// apart. The default (`perceptual`).
    Perceptual,
    /// Makes strong colours paler little by little, and shifts their hue to that of the same colour
    /// in ordinary video (`softclip`). The table for this takes a few seconds on a CPU, once at the
    /// start.
    SoftClip,
    /// Keeps all colours that ordinary video has, and moves the others to its edge: paler, and
    /// strong ones also darker or brighter. Different strong colours can become one (`relative`).
    Relative,
    /// The same, but only paler. Strong colours can lose much (`desaturate`).
    Desaturate,
    /// Makes the whole picture darker, so that fewer colours have to move, and then does the same as
    /// [`Relative`](Self::Relative) (`darken`).
    Darken,
    /// Makes all colours paler by the same factor, until nearly every one fits (`linear`).
    Linear,
    /// Takes the numbers of red, green and blue as they are, so the strongest colours become the
    /// strongest of ordinary video. All get paler and hues change (`saturation`).
    Saturation,
    /// Holds red, green and blue to what there is, each alone. This changes hues (`clip`).
    Clip,
    /// Shows which colours do not fit: brighter, and in the opposite hue (`highlight`).
    Highlight,
}

/// Colours less colourful than this part of the most there is stay as they are.
const KEPT: f64 = 0.3;
/// How far the most colourful ones move to what they would be if the two sets of primaries were
/// the same.
const STRENGTH: f64 = 0.8;
/// Light is squeezed above this part of white, and colours above this part of the most there is.
const KNEE: f64 = 0.7;
/// How much the squeezing of colours keeps to the edge at their intensity, and not to the strongest
/// colour of their hue.
const PALER: f64 = 0.35;
/// How fast the intensity moves to that of the strongest colour of the same hue.
const BEND: f64 = 1.8;
/// How many hues in one radian have a strongest colour of their own.
const HUES_IN_1: f64 = 1000.0;
/// Smaller shifts of the hue are left out.
const LEAST_SHIFT: f64 = 1e-3;

/// A colour by intensity, how colourful it is, and hue.
#[derive(Clone, Copy, Debug)]
pub(super) struct Colour {
    pub intensity: f64,
    pub colour: f64,
    pub hue: f64,
}

impl Colour {
    fn ipt(self) -> [f64; 3] {
        gamut::with_hue(self.intensity, self.colour, self.hue)
    }
}

/// The strongest colour of each hue that was asked for, as finding one takes long.
#[derive(Default)]
struct Peaks(BTreeMap<i32, Peak>);

impl Peaks {
    fn of(&mut self, gamut: &Gamut, hue: f64) -> Peak {
        let number = (hue * HUES_IN_1).round();
        *self
            .0
            .entry(number as i32)
            .or_insert_with(|| gamut.most_colourful(number / HUES_IN_1))
    }
}

pub(super) struct Mapper {
    mapping: HdrGamutMapping,
    source: Gamut,
    target: Gamut,
    source_peaks: Peaks,
    target_peaks: Peaks,
    /// What [`HdrGamutMapping::Darken`] multiplies light by, and [`HdrGamutMapping::Linear`] colours.
    gain: f64,
    shifts: HueShifts,
    /// What [`Mapper::edges`] found for the hue `edges_hue`, by the bits of the intensity.
    edges: BTreeMap<u64, [f64; 2]>,
    edges_hue: f64,
}

impl Mapper {
    pub(super) fn new(mapping: HdrGamutMapping, source: Gamut, target: Gamut) -> Self {
        let gain = match mapping {
            HdrGamutMapping::Darken => darkening(&source, &target),
            HdrGamutMapping::Linear => paling(&source, &target),
            _ => 1.0,
        };
        Self {
            mapping,
            shifts: HueShifts::new(&source, &target),
            source,
            target,
            source_peaks: Peaks::default(),
            target_peaks: Peaks::default(),
            gain,
            edges: BTreeMap::new(),
            edges_hue: 0.0,
        }
    }

    /// Where a colour goes, as intensity and two differences.
    pub(super) fn moved(&mut self, colour: Colour) -> [f64; 3] {
        let ipt = colour.ipt();
        match self.mapping {
            HdrGamutMapping::Perceptual => self.perceptual(colour),
            HdrGamutMapping::SoftClip => self.softly_clipped(colour),
            HdrGamutMapping::Relative => self.clipped(ipt, colour.hue, BEND),
            HdrGamutMapping::Desaturate => self.clipped(ipt, colour.hue, 0.0),
            HdrGamutMapping::Darken => {
                let light = self.target.to_rgb(ipt).map(|light| light * self.gain);
                let [intensity, p, t] = self.target.to_ipt(light);
                self.clipped([intensity, p, t], t.atan2(p), BEND)
            }
            HdrGamutMapping::Linear => {
                let [intensity, p, t] = ipt;
                [intensity, p * self.gain, t * self.gain]
            }
            HdrGamutMapping::Saturation => self.target.to_ipt(self.source.to_rgb(ipt)),
            HdrGamutMapping::Clip => ipt,
            HdrGamutMapping::Highlight => {
                if self.target.holds(ipt) {
                    return ipt;
                }
                let turned = |value: f64| (-1.2 * value).clamp(-MOST_COLOUR, MOST_COLOUR);
                [(ipt[0] + 0.1).min(1.0), turned(ipt[1]), turned(ipt[2])]
            }
        }
    }

    fn perceptual(&mut self, colour: Colour) -> [f64; 3] {
        let hue = colour.hue;
        let of_source = self.source_peaks.of(&self.source, hue).colour;
        let most = of_source.max(self.target_peaks.of(&self.target, hue).colour);
        let ipt = colour.ipt();
        let same_numbers = self.target.to_ipt(self.source.to_rgb(ipt));
        let part = STRENGTH * smooth_step(KEPT, 1.0, colour.colour / most);
        let mut mixed = ipt;
        for (value, same) in mixed.iter_mut().zip(same_numbers) {
            *value += (same - *value) * part;
        }
        let rgb = self.target.to_rgb(mixed);
        let highest = rgb[0].max(rgb[1]).max(rgb[2]);
        self.held(rgb, [highest; 3])
    }

    /// Squeezes light so that `highest` becomes white.
    fn held(&self, rgb: [f64; 3], highest: [f64; 3]) -> [f64; 3] {
        let mut held = rgb;
        for (light, highest) in held.iter_mut().zip(highest) {
            *light = squeezed(*light, highest, self.target.most).max(self.target.least);
        }
        self.target.to_ipt(held)
    }

    /// How colourful a hue gets in both gamuts at some intensity. The table asks for the same ones
    /// again with each step of colourfulness, so those of one hue are kept.
    fn edges(&mut self, intensity: f64, hue: f64) -> [f64; 2] {
        if self.edges_hue != hue {
            self.edges.clear();
            self.edges_hue = hue;
        }
        let gamuts = [&self.source, &self.target];
        *self
            .edges
            .entry(intensity.to_bits())
            .or_insert_with(|| gamuts.map(|gamut| gamut.reach(intensity, hue, MOST_COLOUR)))
    }

    fn softly_clipped(&mut self, colour: Colour) -> [f64; 3] {
        let Colour {
            intensity,
            colour,
            mut hue,
        } = colour;
        if intensity <= self.target.darkest {
            return [intensity, 0.0, 0.0];
        }
        if colour <= 0.01 {
            return gamut::with_hue(intensity, colour, hue);
        }
        let mut margin = 1.0;
        let shift = self.shifts.of(hue);
        if shift.abs() >= LEAST_SHIFT {
            let [edge, edge_after] = self.edges(intensity, hue);
            let part = smooth_step(edge_after * KNEE, edge, colour);
            if part > 0.0 {
                hue += shift * part;
                // The shifted hue can be less colourful at the most.
                let shifted = self.source.reach(intensity, hue, MOST_COLOUR);
                if shifted > 0.0 {
                    margin = (edge / shifted).max(1.0);
                }
            }
        }
        let most = self.source_peaks.of(&self.source, hue).colour;
        let most_after = self.target_peaks.of(&self.target, hue).colour;
        let edge = self.target.reach(intensity, hue, most_after);
        let most_after = most_after + (edge - most_after) * PALER;
        let colour = squeezed(colour, margin * most, most_after);
        let light = |colour| self.target.to_rgb(gamut::with_hue(intensity, colour, hue));
        self.held(light(colour), light(most_after))
    }

    /// Moves a colour to the edge, if it is beyond: along a curve to the intensity of the strongest
    /// colour of its hue, or only paler if `bend` is 0.
    fn clipped(&mut self, ipt: [f64; 3], hue: f64, bend: f64) -> [f64; 3] {
        let [intensity, p, t] = ipt;
        if intensity <= self.target.darkest {
            return [self.target.darkest, 0.0, 0.0];
        }
        if self.target.holds(ipt) {
            return ipt;
        }
        let colour = p.hypot(t);
        if bend == 0.0 {
            let edge = self.target.reach(intensity, hue, colour);
            return gamut::with_hue(intensity.min(self.target.brightest), edge, hue);
        }
        let peak = self.target_peaks.of(&self.target, hue);
        let darkest = self.target.darkest;
        // Dark and pale colours stay closer to their intensity, or noise would get brighter.
        let height = ((intensity - darkest) / (peak.intensity - darkest)).max(0.0);
        let bend = bend * height.powi(3) * (colour / peak.colour).min(1.0);
        let at = |part: f64| {
            let intensity = peak.intensity + (intensity - peak.intensity) * part.powf(bend);
            gamut::with_hue(intensity, colour * part, hue)
        };
        let (mut inside, mut outside) = (0.0, 1.0);
        while outside - inside > (intensity * 5e-5).max(1e-7) {
            let middle = f64::midpoint(inside, outside);
            if self.target.holds(at(middle)) {
                inside = middle;
            } else {
                outside = middle;
            }
        }
        at(f64::midpoint(inside, outside))
    }
}

fn smooth_step(from: f64, to: f64, value: f64) -> f64 {
    if from >= to {
        return if value >= from { 1.0 } else { 0.0 };
    }
    let part = ((value - from) / (to - from)).clamp(0.0, 1.0);
    part * part * (3.0 - 2.0 * part)
}

/// Squeezes `value` so that `highest` becomes `most`, but leaves it below the knee.
fn squeezed(value: f64, highest: f64, most: f64) -> f64 {
    if most == 0.0 {
        return 0.0;
    }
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

/// Red, green, blue and their mixtures as parts of white, for the strongest colours.
const CORNERS: [[f64; 3]; 6] = [
    [1.0, 0.0, 0.0],
    [0.0, 1.0, 0.0],
    [0.0, 0.0, 1.0],
    [0.0, 1.0, 1.0],
    [1.0, 0.0, 1.0],
    [1.0, 1.0, 0.0],
];

/// How dark white has to be for the strongest colours to be no brighter than white.
fn darkening(source: &Gamut, target: &Gamut) -> f64 {
    let mut gain: f64 = 1.0;
    for corner in CORNERS {
        let light = corner.map(|part| part * source.most);
        for light in target.to_rgb(source.to_ipt(light)) {
            gain = gain.min(source.most / light.max(source.most));
        }
    }
    gain
}

/// How much paler colours have to be for the strongest of 63 hues to fit.
fn paling(source: &Gamut, target: &Gamut) -> f64 {
    let mut gain: f64 = 1.0;
    for step in 0..63 {
        let hue = f64::from(step) * 0.1 - PI;
        gain = gain.min(target.most_colourful(hue).colour / source.most_colourful(hue).colour);
    }
    gain
}

/// How many colours [`HueShifts`] knows, and two that close the circle.
const KNOWN: usize = 14;

/// How far each hue is from that of the same numbers in the other primaries: a smooth curve through
/// twelve colours.
struct HueShifts {
    hues: [f64; KNOWN],
    shifts: [f64; KNOWN],
    /// The second derivatives of the curve.
    bends: [f64; KNOWN],
}

impl HueShifts {
    fn new(source: &Gamut, target: &Gamut) -> Self {
        let (black, white) = (light::BLACK, light::WHITE);
        let middle = f64::midpoint(black, white);
        let mut known = Vec::with_capacity(KNOWN);
        let mut add = |rgb: [f64; 3]| {
            let hue = |gamut: &Gamut| {
                let [_, p, t] = gamut.to_ipt(rgb);
                t.atan2(p)
            };
            let (from, to) = (hue(source), hue(target));
            // The shorter way round.
            known.push((from, (to - from + PI).rem_euclid(2.0 * PI) - PI));
        };
        for corner in CORNERS {
            add(corner.map(|part| if part > 0.0 { white } else { black }));
        }
        for rgb in [
            [black, white, middle],
            [white, black, middle],
            [white, middle, black],
            [black, middle, white],
            [middle, black, white],
            [middle, white, black],
        ] {
            add(rgb);
        }
        known.sort_by(|one, other| one.0.total_cmp(&other.0));
        let (mut hues, mut shifts) = ([0.0; KNOWN], [0.0; KNOWN]);
        for (n, &(hue, shift)) in known.iter().enumerate() {
            (hues[n + 1], shifts[n + 1]) = (hue, shift);
        }
        (hues[0], shifts[0]) = (hues[KNOWN - 2] - 2.0 * PI, shifts[KNOWN - 2]);
        (hues[KNOWN - 1], shifts[KNOWN - 1]) = (hues[1] + 2.0 * PI, shifts[1]);
        Self {
            bends: bends(&hues, &shifts),
            hues,
            shifts,
        }
    }

    fn of(&self, hue: f64) -> f64 {
        let after = self.hues.partition_point(|&known| known <= hue);
        let after = after.clamp(1, KNOWN - 1);
        let before = after - 1;
        let wide = self.hues[after] - self.hues[before];
        let (left, right) = (hue - self.hues[before], self.hues[after] - hue);
        let line = (self.shifts[before] * right + self.shifts[after] * left) / wide;
        let bend = self.bends[before] * (right * right / wide - wide) * right
            + self.bends[after] * (left * left / wide - wide) * left;
        line + bend / 6.0
    }
}

/// The second derivatives of a natural cubic spline, which are 0 at both ends.
fn bends(at: &[f64; KNOWN], values: &[f64; KNOWN]) -> [f64; KNOWN] {
    let wide = |n: usize| at[n + 1] - at[n];
    let slope = |n: usize| (values[n + 1] - values[n]) / wide(n);
    let (mut factors, mut rests) = ([0.0; KNOWN], [0.0; KNOWN]);
    for n in 1..KNOWN - 1 {
        let whole = 2.0 * (wide(n - 1) + wide(n)) - wide(n - 1) * factors[n - 1];
        factors[n] = wide(n) / whole;
        rests[n] = (6.0 * (slope(n) - slope(n - 1)) - wide(n - 1) * rests[n - 1]) / whole;
    }
    let mut bends = [0.0; KNOWN];
    for n in (1..KNOWN - 1).rev() {
        bends[n] = rests[n] - factors[n] * bends[n + 1];
    }
    bends
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hdr::gamut::Primaries;

    /// The primaries, the mapping, a colour by intensity, colourfulness and hue, and where
    /// `pl_gamut_map_sample` of libplacebo 7.349 moved it, as intensity and two differences.
    const NUMBERS: &str = include_str!("../../tests/data/hdr_gamut.txt");

    #[test]
    fn colours_go_where_the_original_moves_them() {
        let mappings = [
            HdrGamutMapping::Perceptual,
            HdrGamutMapping::SoftClip,
            HdrGamutMapping::Relative,
            HdrGamutMapping::Desaturate,
            HdrGamutMapping::Darken,
            HdrGamutMapping::Linear,
            HdrGamutMapping::Saturation,
            HdrGamutMapping::Highlight,
        ];
        let mut count = 0;
        for primaries in [Primaries::DisplayP3, Primaries::Bt2020] {
            for mapping in mappings {
                let (source, target) = (Gamut::new(primaries), Gamut::new(Primaries::Bt709));
                let mut mapper = Mapper::new(mapping, source, target);
                let start = format!("{primaries:?} {mapping:?} ");
                for line in NUMBERS.lines() {
                    let Some(rest) = line.strip_prefix(&start) else {
                        continue;
                    };
                    let numbers: Vec<f64> = rest
                        .split(' ')
                        .map(|number| number.parse().expect("a number"))
                        .collect();
                    let made = mapper.moved(Colour {
                        intensity: numbers[0],
                        colour: numbers[1],
                        hue: numbers[2],
                    });
                    for (made, expected) in made.iter().zip(&numbers[3..]) {
                        assert!((made - expected).abs() < 0.0012, "{line}: {made}");
                    }
                    count += 1;
                }
            }
        }
        assert_eq!(count, NUMBERS.lines().count(), "every line was compared");
    }

    #[test]
    fn grey_stays() {
        let mappings = [
            HdrGamutMapping::Perceptual,
            HdrGamutMapping::SoftClip,
            HdrGamutMapping::Relative,
            HdrGamutMapping::Desaturate,
            HdrGamutMapping::Linear,
            HdrGamutMapping::Saturation,
            HdrGamutMapping::Clip,
            HdrGamutMapping::Highlight,
        ];
        for mapping in mappings {
            let (source, target) = (Gamut::new(Primaries::Bt2020), Gamut::new(Primaries::Bt709));
            let greys = [target.darkest, 0.3, target.brightest];
            let mut mapper = Mapper::new(mapping, source, target);
            for intensity in greys {
                let [made, p, t] = mapper.moved(Colour {
                    intensity,
                    colour: 0.0,
                    hue: 1.0,
                });
                let is_same = (made - intensity).abs() < 1e-4 && p.abs().max(t.abs()) < 1e-4;
                assert!(is_same, "{mapping:?}: {intensity} became {made}, {p}, {t}");
            }
        }
    }

    #[test]
    fn what_ordinary_video_has_stays() {
        let (source, target) = (Gamut::new(Primaries::Bt2020), Gamut::new(Primaries::Bt709));
        let mut mapper = Mapper::new(HdrGamutMapping::Relative, source, target);
        for hue in [-3.0, -1.0, 0.0, 1.5, 3.0] {
            let colour = Colour {
                intensity: 0.4,
                colour: 0.05,
                hue,
            };
            assert_eq!(mapper.moved(colour), colour.ipt(), "{hue}");
        }
    }
}
