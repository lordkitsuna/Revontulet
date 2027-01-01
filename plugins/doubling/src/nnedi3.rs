//! Filling in rows with the neural networks of nnedi3.
//!
//! A small network, the prescreener, first decides where a cubic guess is good enough. All
//! other samples come from a larger one, the predictor. It looks at a window around the
//! sample, less its mean and at a contrast of 1. Half of its neurons each make a guess, and the
//! other half say how much that guess counts.

mod predictor;
mod prescreener;
mod settings;
mod shaders;
mod weights;
mod wide;

use revontulet_api::Clip;
use revontulet_api::GpuPass;
use revontulet_api::GpuPicture;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;
use revontulet_api::Result;
use revontulet_api::Sample;

use crate::FilledRows;
use crate::filled;
use crate::filled::Input;
use crate::filled::Method;
use crate::kept::Content;
use crate::kept::Kept;
use predictor::Predictor;
use prescreener::Prescreener;
pub use settings::Nnedi3Neurons;
pub use settings::Nnedi3Prescreen;
pub use settings::Nnedi3Settings;
pub use settings::Nnedi3TrainedFor;
pub use settings::Nnedi3Window;
use wide::Wide;

struct Nnedi3 {
    /// `None` if the predictor makes every sample.
    prescreener: Option<Prescreener>,
    /// The result is the mean of theirs.
    predictors: Vec<Predictor>,
    /// Marks the samples that need the predictor.
    screen: Option<GpuShader>,
    /// Brings the weights of a predictor into a picture.
    pack: GpuShader,
    finish: GpuShader,
    /// The largest sample of whole numbers.
    most: u16,
}

/// What the planes of a frame share.
#[derive(Default)]
pub(crate) struct Pictures {
    /// For each size of a plane.
    marks: Vec<Marks>,
    /// The weights of each predictor.
    weights: Vec<GpuPicture>,
}

struct Marks {
    size: (usize, usize),
    picture: GpuPicture,
}

pub(crate) fn nnedi3(clip: Clip, rows: &FilledRows, settings: &Nnedi3Settings) -> Result<Clip> {
    let content = Content::of(rows);
    filled::filled(clip, None, rows, |output| {
        let most = output.sample.max_value();
        let prescreener = Prescreener::new(settings.prescreen, most);
        let predictors = weights::predictors(settings);
        Nnedi3 {
            screen: prescreener
                .as_ref()
                .map(|prescreener| shaders::screen(content, prescreener)),
            finish: shaders::finish(content, prescreener.as_ref(), &predictors),
            pack: shaders::pack(),
            prescreener,
            predictors,
            most: most.unwrap_or(u16::MAX),
        }
    })
}

/// The mean of the two rows beside a missing one, less some of those further away.
fn cubic(near: f32, far: f32) -> f32 {
    near * (19.0 / 32.0) - far * (3.0 / 32.0)
}

impl Nnedi3 {
    /// `to_sample` turns a number of the sample format into a sample.
    fn fill<T: Sample + Into<f32>>(
        &self,
        kept: &Kept<'_, T>,
        to_sample: impl Fn(f32) -> T,
    ) -> Vec<T> {
        let wide = Wide::new(kept);
        let width = kept.rows[0].len();
        let mut made = Vec::with_capacity(width * kept.rows.len());
        let mut needs_network = vec![true; width];
        let mut window = Vec::new();
        for missing in 0..kept.rows.len() {
            let above = wide.above(missing, kept.field);
            if let Some(prescreener) = &self.prescreener {
                prescreener.screen(&wide, above, &mut needs_network);
            }
            let rows = [-1, 0, 1, 2].map(|row| wide.row(above + row));
            for (x, &needs_network) in needs_network.iter().enumerate() {
                let number = if needs_network {
                    let guesses = self
                        .predictors
                        .iter()
                        .map(|predictor| predictor.guess(&wide, above, x, &mut window));
                    guesses.sum::<f32>() / self.predictors.len() as f32
                } else {
                    let [far_above, near_above, near_below, far_below] =
                        rows.map(|row| row[wide::REACH + x]);
                    cubic(near_above + near_below, far_above + far_below)
                };
                made.push(to_sample(number));
            }
        }
        made
    }
}

impl Method for Nnedi3 {
    const NAME: &'static str = "nnedi3";
    type Pictures = Pictures;

    // Casts hold numbers to the range of the type.
    fn fill_bytes(&self, _plane: usize, kept: &Kept<'_, u8>) -> Vec<u8> {
        self.fill(kept, |number| (number + 0.5) as u8)
    }

    fn fill_words(&self, _plane: usize, kept: &Kept<'_, u16>) -> Vec<u16> {
        self.fill(kept, |number| ((number + 0.5) as u16).min(self.most))
    }

    fn fill_floats(&self, _plane: usize, kept: &Kept<'_, f32>) -> Vec<f32> {
        self.fill(kept, |number| number)
    }

    fn run(&self, work: &mut GpuWork, plane: usize, input: &Input, pictures: &mut Pictures) {
        let first_row = input.field.first_row() as f32;
        if pictures.weights.is_empty() {
            for predictor in &self.predictors {
                let picture = work.vector_scratch(predictor.pair_length() / 4, predictor.count());
                work.run(GpuPass::new(&self.pack, &picture).table(predictor.table()));
                pictures.weights.push(picture);
            }
        }
        let mut finish = GpuPass::new(&self.finish, &GpuWork::output(plane)).read(&input.picture);
        if let (Some(shader), Some(prescreener)) = (&self.screen, &self.prescreener) {
            // Four samples in one.
            let size = (input.size.0.div_ceil(4), input.size.1);
            let known = pictures.marks.iter().position(|marks| marks.size == size);
            let place = known.unwrap_or_else(|| {
                let picture = work.vector_scratch(size.0, size.1);
                pictures.marks.push(Marks { size, picture });
                pictures.marks.len() - 1
            });
            let marks = &pictures.marks[place].picture;
            let pass = GpuPass::new(shader, marks).read(&input.picture);
            work.run(pass.number(first_row).table(prescreener.table()));
            finish = finish.read(marks);
        }
        for weights in &pictures.weights {
            finish = finish.read(weights);
        }
        work.run(finish.number(first_row));
    }
}
