//! The weights of the networks, as nnedi3 distributes them.
//!
//! The file has floats, lowest byte first: the older prescreener, three newer ones, and then
//! the predictors. Those are in order of training, neurons, window and which of two.

use super::predictor::Predictor;
use super::settings::Nnedi3Neurons;
use super::settings::Nnedi3Prescreen;
use super::settings::Nnedi3Settings;
use super::settings::Nnedi3TrainedFor;
use super::settings::Nnedi3Window;

static FILE: &[u8] = include_bytes!("../../data/nnedi3_weights.bin");

const NUMBER: usize = size_of::<f32>();
const OLDER: usize = 252;
const NEWER: usize = 280;

const WINDOWS: [Nnedi3Window; 7] = [
    Nnedi3Window::W8H6,
    Nnedi3Window::W16H6,
    Nnedi3Window::W32H6,
    Nnedi3Window::W48H6,
    Nnedi3Window::W8H4,
    Nnedi3Window::W16H4,
    Nnedi3Window::W32H4,
];
const NEURONS: [Nnedi3Neurons; 5] = [
    Nnedi3Neurons::N16,
    Nnedi3Neurons::N32,
    Nnedi3Neurons::N64,
    Nnedi3Neurons::N128,
    Nnedi3Neurons::N256,
];

impl Nnedi3Window {
    /// Columns and rows.
    pub(crate) fn size(self) -> (usize, usize) {
        match self {
            Self::W8H6 => (8, 6),
            Self::W16H6 => (16, 6),
            Self::W32H6 => (32, 6),
            Self::W48H6 => (48, 6),
            Self::W8H4 => (8, 4),
            Self::W16H4 => (16, 4),
            Self::W32H4 => (32, 4),
        }
    }
}

impl Nnedi3Neurons {
    pub(crate) fn count(self) -> usize {
        match self {
            Self::N16 => 16,
            Self::N32 => 32,
            Self::N64 => 64,
            Self::N128 => 128,
            Self::N256 => 256,
        }
    }
}

/// How many numbers one predictor has: a weight for each sample of the window and a bias, for
/// both kinds of neurons.
fn predictor_length(window: Nnedi3Window, neurons: Nnedi3Neurons) -> usize {
    let (columns, rows) = window.size();
    2 * neurons.count() * (columns * rows + 1)
}

fn read(start: usize, length: usize) -> Vec<f32> {
    let bytes = &FILE[start * NUMBER..(start + length) * NUMBER];
    let (numbers, _) = bytes.as_chunks();
    numbers.iter().copied().map(f32::from_le_bytes).collect()
}

/// The weights of a prescreener. `None` for [`Nnedi3Prescreen::Off`].
pub(crate) fn prescreener(prescreen: Nnedi3Prescreen) -> Option<Vec<f32>> {
    let level = match prescreen {
        Nnedi3Prescreen::Off => return None,
        Nnedi3Prescreen::Older => return Some(read(0, OLDER)),
        Nnedi3Prescreen::Level0 => 0,
        Nnedi3Prescreen::Level1 => 1,
        Nnedi3Prescreen::Level2 => 2,
    };
    Some(read(OLDER + level * NEWER, NEWER))
}

/// The one or two predictors that the settings ask for.
pub(crate) fn predictors(settings: &Nnedi3Settings) -> Vec<Predictor> {
    let every = NEURONS
        .iter()
        .flat_map(|&neurons| WINDOWS.map(|window| (window, neurons)));
    let length = |(window, neurons)| 2 * predictor_length(window, neurons);
    let mut start = OLDER + 3 * NEWER;
    if settings.trained_for == Nnedi3TrainedFor::SquaredError {
        start += every.clone().map(length).sum::<usize>();
    }
    let wanted = (settings.window, settings.neurons);
    start += every
        .take_while(|&place| place != wanted)
        .map(length)
        .sum::<usize>();
    let length = predictor_length(settings.window, settings.neurons);
    let count = if settings.both_networks { 2 } else { 1 };
    (0..count)
        .map(|number| {
            let weights = read(start + number * length, length);
            Predictor::new(&weights, settings.window, settings.neurons.count())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_predictor_ends_with_the_file() {
        let every = NEURONS
            .iter()
            .flat_map(|&neurons| WINDOWS.map(|window| 2 * predictor_length(window, neurons)));
        let numbers = OLDER + 3 * NEWER + 2 * every.sum::<usize>();
        assert_eq!(numbers * NUMBER, FILE.len());
    }
}
