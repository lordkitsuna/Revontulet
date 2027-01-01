//! Filling in rows as `SangNom` does.
//!
//! For each missing sample it compares the rows above and below in nine directions. The
//! differences are smoothed, and the mean along the direction with the least is taken.
//!
//! The original smooths a row of differences with the smoothed row before, so each depends on
//! all above it. A GPU cannot make them one after the other. But the share of a row that is `n`
//! rows away is only `(7 / 16)^n`, so here eight rows count, which a few passes can add up.
//! All of that is done in whole numbers, so that the CPU and the GPU take the same directions.

mod directions;
mod shaders;
mod smoothed;

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::GpuPass;
use revontulet_api::GpuPicture;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;
use revontulet_api::Result;

use crate::FilledRows;
use crate::KeptField;
use crate::filled;
use crate::filled::Input;
use crate::filled::Method;
use crate::kept::Content;
use crate::kept::Kept;
use directions::DIRECTIONS;
pub(crate) use directions::Exact;
pub(crate) use directions::Levels;
use shaders::GROUPS;
use smoothed::Smoothed;

/// How [`sangnom`](crate::DoublingExt::sangnom) fills in rows.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct SangnomSettings {
    /// Which rows to fill in.
    pub rows: FilledRows,
    /// How much the rows above and below may differ along an edge, for each plane, from 0 to
    /// 128. Where they differ more in every direction, the mean of the samples right above
    /// and below is taken. By default 48 each.
    pub threshold: [f32; 3],
}

impl Default for SangnomSettings {
    fn default() -> Self {
        Self {
            rows: FilledRows::default(),
            threshold: [48.0; 3],
        }
    }
}

struct Sangnom {
    levels: Levels,
    /// The largest smoothed difference to follow, in [`Levels::unit`]s.
    limits: [i32; 3],
    /// The largest sample of whole numbers.
    most: u16,
    differences: [GpuShader; GROUPS],
    /// Each adds twice as many rows as the one before.
    sums: [GpuShader; 3],
    finish: GpuShader,
}

pub(crate) fn sangnom(clip: Clip, settings: &SangnomSettings) -> Result<Clip> {
    let is_wrong = |strength: &&f32| !(0.0..=128.0).contains(*strength);
    if let Some(strength) = settings.threshold.iter().find(is_wrong) {
        return Err(Error::invalid_argument(
            Sangnom::NAME,
            "threshold",
            format!("one is {strength}, but they must be from 0 to 128"),
        ));
    }
    let content = Content::of(&settings.rows);
    let strength = settings.threshold;
    filled::filled(clip, None, &settings.rows, |output| {
        let levels = Levels::new(output.sample);
        Sangnom {
            limits: strength.map(|strength| levels.limit(strength)),
            most: output.sample.max_value().unwrap_or(u16::MAX),
            differences: std::array::from_fn(|group| shaders::differences(group, content, &levels)),
            sums: [1, 2, 4].map(shaders::sum),
            finish: shaders::finish(content, &levels, output.sample.max_value()),
            levels,
        }
    })
}

/// Pictures for planes of one size.
pub(crate) struct Pictures {
    size: (usize, usize),
    sums: [GpuPicture; GROUPS],
    spare: GpuPicture,
}

impl Sangnom {
    fn fill<T: Exact>(&self, plane: usize, kept: &Kept<'_, T>) -> Vec<T> {
        let width = kept.rows[0].len();
        // Between how many pairs of rows samples are missing.
        let gaps = kept.rows.len() - 1;
        let mut least = vec![i32::MAX; width * gaps];
        let mut best = vec![0_u8; width * gaps];
        let mut smoothed = Smoothed::new(width, gaps);
        for (number, direction) in (0..).zip(DIRECTIONS) {
            self.levels.differences(direction, kept, &mut smoothed);
            smoothed.smooth(self.levels.shift());
            // Of equal ones the first counts.
            let found = smoothed.numbers().iter().zip(least.iter_mut());
            for ((&difference, least), best) in found.zip(&mut best) {
                *best = if difference < *least { number } else { *best };
                *least = difference.min(*least);
            }
        }
        let mut made = Vec::with_capacity(width * kept.rows.len());
        // The row at the edge has only one beside it.
        if kept.field == KeptField::Bottom {
            made.extend_from_slice(kept.rows[0]);
        }
        for (gap, rows) in kept.rows.windows(2).enumerate() {
            for x in 0..width {
                let at = gap * width + x;
                let is_unclear = least[at] > self.limits[plane];
                let best = if is_unclear { 0 } else { best[at] };
                let direction = DIRECTIONS[usize::from(best)];
                made.push(direction.mean([rows[0], rows[1]], x, self.most));
            }
        }
        if kept.field == KeptField::Top {
            made.extend_from_slice(kept.rows[gaps]);
        }
        made
    }
}

impl Method for Sangnom {
    const NAME: &'static str = "sangnom";
    type Pictures = Vec<Pictures>;

    fn fill_bytes(&self, plane: usize, kept: &Kept<'_, u8>) -> Vec<u8> {
        self.fill(plane, kept)
    }

    fn fill_words(&self, plane: usize, kept: &Kept<'_, u16>) -> Vec<u16> {
        self.fill(plane, kept)
    }

    fn fill_floats(&self, plane: usize, kept: &Kept<'_, f32>) -> Vec<f32> {
        self.fill(plane, kept)
    }

    fn run(&self, work: &mut GpuWork, plane: usize, input: &Input, pictures: &mut Self::Pictures) {
        let first_row = input.field.first_row() as f32;
        let size = input.size;
        let known = pictures.iter().position(|pictures| pictures.size == size);
        let place = known.unwrap_or_else(|| {
            let mut picture = || work.vector_scratch(size.0, size.1);
            pictures.push(Pictures {
                size,
                sums: std::array::from_fn(|_| picture()),
                spare: picture(),
            });
            pictures.len() - 1
        });
        let Pictures { sums, spare, .. } = &pictures[place];
        for (sum, differences) in sums.iter().zip(&self.differences) {
            let pass = GpuPass::new(differences, spare).read(&input.picture);
            work.run(pass.number(first_row));
            // Each reads what the one before has written.
            for (shader, [from, to]) in
                self.sums
                    .iter()
                    .zip([[spare, sum], [sum, spare], [spare, sum]])
            {
                work.run(GpuPass::new(shader, to).read(from));
            }
        }
        let mut pass = GpuPass::new(&self.finish, &GpuWork::output(plane)).read(&input.picture);
        for sum in sums {
            pass = pass.read(sum);
        }
        work.run(pass.number(first_row).number(self.limits[plane] as f32));
    }
}
