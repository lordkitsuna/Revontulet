//! Filling in rows as `EEDI3` does.
//!
//! For each missing row it looks for the path of directions along the row for which the rows
//! above and below fit best, where changes of direction cost something. Then it checks each
//! direction against the rows made above and below.
//!
//! The original finds the path from one end of the row to the other. A GPU works on many places
//! at once, so here each block of [`paths::BLOCK`] samples gets its own path, which begins and
//! ends [`paths::MARGIN`] samples beyond it. By then paths from any beginning have nearly always
//! met. Costs are whole numbers, so that the CPU and the GPU take the same directions.

mod checked;
mod costs;
mod paths;
mod settings;
mod shaders;
mod value;

use revontulet_api::Clip;
use revontulet_api::GpuPass;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;
use revontulet_api::Result;

use crate::FilledRows;
use crate::filled;
use crate::filled::Input;
use crate::filled::Method;
use crate::kept::Content;
use crate::kept::Kept;
use checked::Limits;
use costs::Costs;
use value::Value;

pub use settings::Eedi3DirectionCheck;
pub use settings::Eedi3Settings;
pub use settings::Eedi3Strictness;

/// The original checks a row with the one above it after that one's own check, so one after the
/// other from the top. Here each round checks all rows with those of the round before. On most
/// test pictures nothing changed after the eighth. With a guide unlike the picture, 0.6 % of the
/// samples still did.
const ROUNDS: usize = 8;

struct Eedi3 {
    costs: Costs,
    limits: Option<Limits>,
    /// The largest sample of whole numbers.
    most: Option<u16>,
    shaders: Shaders,
}

struct Shaders {
    differences: GpuShader,
    windows: GpuShader,
    costs: GpuShader,
    paths: GpuShader,
    directions: GpuShader,
    made: GpuShader,
    checked: Option<GpuShader>,
    finish: GpuShader,
}

pub(crate) fn eedi3(clip: Clip, rows: &FilledRows, settings: &Eedi3Settings) -> Result<Clip> {
    settings.check()?;
    let content = Content::of(rows);
    let guide = settings.check.as_ref().and(settings.fallback.clone());
    let has_guide = guide.is_some();
    filled::filled(clip, guide, rows, |output| {
        let most = output.sample.max_value();
        let costs = Costs::new(settings, output.sample);
        let limits = settings.check.as_ref();
        let limits = limits.map(|check| Limits::new(check, most));
        let shaders = Shaders {
            differences: shaders::differences(content, &costs),
            windows: shaders::windows(&costs),
            costs: shaders::costs(content, &costs),
            paths: shaders::paths(&costs),
            directions: shaders::directions(),
            made: shaders::made(content, most),
            checked: limits.as_ref().map(|limits| {
                shaders::checked(content, limits, settings.most_reach, has_guide, most)
            }),
            finish: shaders::finish(content),
        };
        Eedi3 {
            costs,
            limits,
            most,
            shaders,
        }
    })
}

impl Eedi3 {
    fn fill<T: Value>(&self, kept: &Kept<'_, T>) -> Vec<T> {
        let (width, count) = (kept.rows[0].len(), kept.rows.len());
        let mut directions = Vec::with_capacity(width * count);
        let mut made = Vec::with_capacity(width * count);
        for missing in 0..count {
            let rows = kept.around(missing);
            let costs = self.costs.of_row(rows);
            let path = paths::path(&costs, width, &self.costs);
            let samples = path.iter().enumerate();
            made.extend(samples.map(|(x, &direction)| {
                T::made(checked::along(rows, x, direction), self.most).value()
            }));
            directions.extend(path);
        }
        if let Some(limits) = &self.limits {
            let first = made.clone();
            for _ in 0..ROUNDS {
                made = limits.round(kept, &directions, &first, &made, self.most);
            }
        }
        let made = made.into_iter();
        made.map(|sample| T::made(sample, self.most)).collect()
    }
}

impl Method for Eedi3 {
    const NAME: &'static str = "eedi3";
    type Pictures = ();

    fn fill_bytes(&self, _plane: usize, kept: &Kept<'_, u8>) -> Vec<u8> {
        self.fill(kept)
    }

    fn fill_words(&self, _plane: usize, kept: &Kept<'_, u16>) -> Vec<u16> {
        self.fill(kept)
    }

    fn fill_floats(&self, _plane: usize, kept: &Kept<'_, f32>) -> Vec<f32> {
        self.fill(kept)
    }

    fn run(&self, work: &mut GpuWork, plane: usize, input: &Input, _pictures: &mut ()) {
        let first_row = input.field.first_row() as f32;
        let (width, count) = input.size;
        let rows = count as f32;
        let shaders = &self.shaders;
        let wide = width + 2 * self.costs.reach();
        let held = self.costs.groups_held();
        let costs: Vec<_> = (0..self.costs.pictures())
            .map(|number| {
                let first = (4 * held * number) as f32;
                let differences = work.vector_scratch(wide, held * count);
                let pass = GpuPass::new(&shaders.differences, &differences).read(&input.picture);
                work.run(pass.number(first_row).number(first));
                let windows = work.vector_scratch(wide, held * count);
                work.run(GpuPass::new(&shaders.windows, &windows).read(&differences));
                let costs = work.vector_scratch(width, held * count);
                let pass = GpuPass::new(&shaders.costs, &costs).read(&input.picture);
                let pass = pass.read(&windows);
                work.run(pass.number(first_row).number(first));
                costs
            })
            .collect();
        let paths = work.vector_scratch(width.div_ceil(paths::BLOCK), count);
        let pass = GpuPass::new(&shaders.paths, &paths);
        let pass = costs.iter().fold(pass, GpuPass::read);
        work.run(pass.number(width as f32).number(rows));
        let directions = work.scratch(width, count);
        work.run(GpuPass::new(&shaders.directions, &directions).read(&paths));
        let first = work.scratch(width, count);
        let pass = GpuPass::new(&shaders.made, &first).read(&input.picture);
        work.run(pass.read(&directions).number(first_row));
        let mut made = first.clone();
        if let Some(checked) = &shaders.checked {
            for _ in 0..ROUNDS {
                let next = work.scratch(width, count);
                let pass = GpuPass::new(checked, &next).read(&input.picture);
                let pass = pass.read(&directions).read(&first).read(&made);
                let pass = input.guide.iter().fold(pass, GpuPass::read);
                work.run(pass.number(first_row));
                made = next;
            }
        }
        let pass = GpuPass::new(&shaders.finish, &GpuWork::output(plane)).read(&input.picture);
        work.run(pass.read(&made).number(first_row));
    }
}
