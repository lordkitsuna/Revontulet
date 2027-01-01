//! Removing the second ring of a halo.

use revontulet_api::Clip;
use revontulet_api::Result;
use revontulet_filters::Blur;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::SampleRead;

use super::parts;
use super::settings;

const NAME: &str = "fine_dehalo2";

/// How [`fine_dehalo2`](crate::ScriptsExt::fine_dehalo2) works.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct FineDehalo2Settings {
    /// How wide the second ring is, from 1 to 8 samples. The samples from `radius + 1` to
    /// `2 * radius` away count as the line that made it. 2 by default.
    pub radius: usize,
    /// How much of bright rings to remove, from 0 to 1. 1 by default.
    pub bright: f32,
    /// How much of dark rings to remove, from 0 to 1. 1 by default.
    pub dark: f32,
}

impl Default for FineDehalo2Settings {
    fn default() -> Self {
        Self {
            radius: 2,
            bright: 1.0,
            dark: 1.0,
        }
    }
}

/// Which way to look from a sample.
#[derive(Clone, Copy)]
enum Way {
    Across,
    Down,
}

impl Way {
    fn read(self, distance: i32) -> Formula {
        let own = SampleRead::clip(0);
        Formula::from(match self {
            Self::Across => own.shifted(distance, 0),
            Self::Down => own.shifted(0, distance),
        })
    }
}

pub(crate) fn fine_dehalo2(clip: Clip, settings: &FineDehalo2Settings) -> Result<Clip> {
    settings::check(NAME, "radius", settings.radius as f32, [1.0, 8.0])?;
    settings::check(NAME, "bright", settings.bright, [0.0, 1.0])?;
    settings::check(NAME, "dark", settings.dark, [0.0, 1.0])?;
    settings::check_layout(NAME, &clip)?;
    let brightness = clip.clone().plane(0)?;
    let mut made = brightness.clone();
    // Beside upright lines, and then above and below level ones.
    for way in [Way::Across, Way::Down] {
        let mask = beside_lines(brightness.clone(), way)?;
        let fixed = without_ring(way, settings.radius as i32);
        let fixed = brightness
            .clone()
            .calculate([], &PlaneFormulas::all(fixed))?;
        made = parts::mixed(made, fixed, mask)?;
    }
    let change = Formula::clip(1) - Formula::clip(0);
    let part = change.is_above(0.0).choose(settings.dark, settings.bright);
    let formula = Formula::clip(0) + change * part;
    clip.calculate([made], &PlaneFormulas::first(formula))
}

/// Takes the samples of a line away from those that it made darker or brighter.
fn without_ring(way: Way, radius: i32) -> Formula {
    let own = 10.0 * (radius + 2) as f32;
    let mut sum = way.read(0) * own;
    let mut weights = own;
    for step in 1..=radius {
        // The farthest one counts once, and each nearer one once more.
        let weight = step as f32;
        let distance = 2 * radius + 1 - step;
        sum = sum - (way.read(distance) + way.read(-distance)) * weight;
        weights -= 2.0 * weight;
    }
    sum / weights
}

/// White next to lines that go across `way`, but not on them, except close to their ends.
fn beside_lines(clip: Clip, way: Way) -> Result<Clip> {
    let sides = [1.0, 0.0, -1.0];
    let level = SampleRead::clip(0).weighted(sides.map(|side| [side, 2.0 * side, side]));
    let upright =
        SampleRead::clip(0).weighted([1.0, 2.0, 1.0].map(|row| sides.map(|side| row * side)));
    let [level, upright] = [level, upright].map(|edge| edge.abs() / 4.0);
    let edge = match way {
        Way::Across => upright * 3.0 - level,
        Way::Down => level * 3.0 - upright,
    };
    let edge = clip.calculate([], &PlaneFormulas::all(edge.clamp(0.0, 255.0)))?;
    // First the gap between both sides of a line closes.
    let closed = extreme(extreme(edge, way, Formula::max)?, way, Formula::min)?;
    let grown = extreme(closed, way, Formula::max)?;
    let around = extreme(grown.clone(), way, Formula::max)?;
    let ring = Formula::clip(0) - Formula::clip(1);
    let ring = around.calculate([grown], &PlaneFormulas::all(ring))?;
    let ring = ring.blur(Blur::Binomial(1), Blur::Binomial(1))?;
    let mask = (Formula::clip(0) * 1.8).min(255.0);
    ring.calculate([], &PlaneFormulas::all(mask))
}

/// The largest or smallest of a sample and its two neighbours along a way.
fn extreme(clip: Clip, way: Way, chosen: fn(&Formula, Formula) -> Formula) -> Result<Clip> {
    let found = chosen(&chosen(&way.read(0), way.read(1)), way.read(-1));
    clip.calculate([], &PlaneFormulas::all(found))
}
