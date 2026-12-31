//! Filling in rows as EEDI2 does.
//!
//! It finds the edges in the rows that are there and the direction of each, tidies those up,
//! carries them over to the missing rows, and takes the mean along them. Everywhere else it
//! takes the mean of the rows above and below.
//!
//! All of it is done in whole numbers, so that the CPU and the GPU do the same.

mod corners;
mod directions;
mod edges;
mod gaps;
mod grid;
mod numbers;
mod settings;
mod shaders;
mod tidied;

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::GpuPass;
use revontulet_api::GpuPicture;
use revontulet_api::GpuWork;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;
use revontulet_api::Sample;

use crate::Field;
use crate::filled;
use crate::filled::Input;
use crate::filled::Method;
use crate::kept::Content;
use crate::kept::Kept;
use grid::Grid;
use numbers::Numbers;
pub use settings::Eedi2Settings;
use shaders::Shaders;

struct Eedi2 {
    settings: Eedi2Settings,
    /// For the first plane, and for the others.
    numbers: [Numbers; 2],
    shaders: Shaders,
}

pub(crate) fn eedi2(clip: Clip, settings: &Eedi2Settings) -> Result<Clip> {
    settings.validate()?;
    let info = clip.info();
    let Some(most) = info.sample.max_value() else {
        return Err(Error::InvalidArgument {
            filter: Eedi2::NAME,
            argument: "clip",
            reason: "it has floats, but only whole numbers work: convert it first".to_owned(),
        });
    };
    let content = Content::of(&settings.rows);
    // Columns take the place of rows then, and those of 4:2:2 have all their samples.
    let is_narrow = match info.layout {
        PlaneLayout::Yuv420 => true,
        PlaneLayout::Yuv422 => content != Content::Columns,
        _ => false,
    };
    let numbers = [false, is_narrow].map(|is_narrow| Numbers::new(settings, most, is_narrow));
    filled::filled(clip, None, &settings.rows, |_| Eedi2 {
        settings: settings.clone(),
        shaders: Shaders::new(settings, &numbers[0], content),
        numbers,
    })
}

impl Eedi2 {
    fn fill<T: Sample + Into<i32>>(
        &self,
        plane: usize,
        kept: &Kept<'_, T>,
        to_sample: impl Fn(i32) -> T,
    ) -> Vec<T> {
        let numbers = &self.numbers[plane.min(1)];
        let source = Grid::read(&kept.rows, numbers.none);
        let edges = edges::found(&source, numbers);
        let mut map = directions::found(&source, &edges, numbers);
        map = tidied::filtered(&map, &tidied::Edges::Rows(&edges), numbers);
        map = tidied::expanded(&map, &tidied::Edges::Rows(&edges), numbers);
        let map = directions::checked(&map, &edges, numbers);

        // From here on the rows are the gaps between those of the source.
        let between = tidied::Edges::Gaps(&edges);
        let mut wide = tidied::carried_over(&map, &edges, numbers);
        wide = tidied::filtered(&wide, &between, numbers);
        wide = tidied::expanded(&wide, &between, numbers);
        for _ in 0..2 {
            wide = gaps::filled(&wide, &edges, numbers);
        }
        let interpolated = gaps::interpolated(&source, &map, &wide, numbers);
        let (mut made, wide) = (interpolated.samples, interpolated.used);
        let plain = |x, y| gaps::mean_above_below(&source, x, y);
        if self.settings.checks_directions {
            let mut tidy = tidied::filtered(&wide, &between, numbers);
            tidy = tidied::expanded(&tidy, &between, numbers);
            made = Grid::made(made.width, made.height, |x, y| {
                if tidied::has_changed(wide.at(x, y), tidy.at(x, y), numbers) {
                    plain(x, y)
                } else {
                    made.at(x, y)
                }
            });
        }
        if self.settings.checks_corners {
            let slopes = corners::slopes(&source, numbers);
            made = Grid::made(made.width, made.height, |x, y| {
                if corners::is_corner(&slopes, &wide, x, y, numbers) {
                    plain(x, y)
                } else {
                    made.at(x, y)
                }
            });
        }

        let last = kept.rows.len() - 1;
        let mut samples = Vec::with_capacity(source.width * kept.rows.len());
        // The row at the edge has only one beside it.
        if kept.field == Field::Bottom {
            samples.extend_from_slice(kept.rows[0]);
        }
        samples.extend(made.numbers().iter().map(|&number| to_sample(number)));
        if kept.field == Field::Top {
            samples.extend_from_slice(kept.rows[last]);
        }
        samples
    }
}

/// Pictures for planes of one size.
pub(crate) struct Pictures {
    size: (usize, usize),
    edges: [GpuPicture; 2],
    maps: [GpuPicture; 2],
    wide: [GpuPicture; 2],
    /// Samples made, and the directions used for them.
    made: GpuPicture,
    /// Only to check corners.
    slopes: Option<[GpuPicture; 2]>,
}

impl Method for Eedi2 {
    const NAME: &'static str = "eedi2";
    type Pictures = Vec<Pictures>;

    // Means of samples are never beyond the largest one.
    fn fill_bytes(&self, plane: usize, kept: &Kept<'_, u8>) -> Vec<u8> {
        self.fill(plane, kept, |number| number as u8)
    }

    fn fill_words(&self, plane: usize, kept: &Kept<'_, u16>) -> Vec<u16> {
        self.fill(plane, kept, |number| number as u16)
    }

    fn fill_floats(&self, _plane: usize, _kept: &Kept<'_, f32>) -> Vec<f32> {
        unreachable!("clips of floats are refused")
    }

    fn run(&self, work: &mut GpuWork, plane: usize, input: &Input, pictures: &mut Self::Pictures) {
        let (width, height) = input.size;
        let known = pictures
            .iter()
            .position(|pictures| pictures.size == input.size);
        let place = known.unwrap_or_else(|| {
            let mut pair = || [(); 2].map(|()| work.scratch(width, height));
            let (edges, maps, wide) = (pair(), pair(), pair());
            let made = work.vector_scratch(width, height);
            let slopes = self
                .settings
                .checks_corners
                .then(|| [(); 2].map(|()| work.vector_scratch(width, height)));
            pictures.push(Pictures {
                size: input.size,
                edges,
                maps,
                wide,
                made,
                slopes,
            });
            pictures.len() - 1
        });
        let all = &pictures[place];
        let shaders = &self.shaders;
        let first_row = input.field.first_row() as f32;
        let source = &input.picture;
        let numbers = &self.numbers[plane.min(1)];

        let [edges, spare_edges] = &all.edges;
        work.run(
            GpuPass::new(&shaders.edges, edges)
                .read(source)
                .number(first_row),
        );
        work.run(GpuPass::new(&shaders.eroded, spare_edges).read(edges));
        work.run(GpuPass::new(&shaders.dilated, edges).read(spare_edges));
        work.run(GpuPass::new(&shaders.eroded, spare_edges).read(edges));
        work.run(GpuPass::new(&shaders.joined, edges).read(spare_edges));

        let [map, spare] = &all.maps;
        let pass = GpuPass::new(&shaders.directions, map)
            .read(source)
            .read(edges);
        work.run(pass.number(first_row).number(numbers.reach as f32));
        work.run(GpuPass::new(&shaders.filtered, spare).read(map).read(edges));
        work.run(GpuPass::new(&shaders.expanded, map).read(spare).read(edges));
        work.run(GpuPass::new(&shaders.checked, spare).read(map).read(edges));
        let map = spare;

        let [wide, spare] = &all.wide;
        for (shader, from, to) in [
            (&shaders.carried_over, map, wide),
            (&shaders.wide_filtered, wide, spare),
            (&shaders.wide_expanded, spare, wide),
            (&shaders.gaps, wide, spare),
            (&shaders.gaps, spare, wide),
        ] {
            work.run(GpuPass::new(shader, to).read(from).read(edges));
        }
        let pass = GpuPass::new(&shaders.interpolated, &all.made)
            .read(source)
            .read(map)
            .read(wide);
        work.run(pass.number(first_row).number(numbers.near as f32));

        let mut finish = GpuPass::new(&shaders.finish, &GpuWork::output(plane))
            .read(source)
            .read(&all.made);
        if self.settings.checks_directions {
            work.run(GpuPass::new(&shaders.used, wide).read(&all.made));
            for (shader, from, to) in [
                (&shaders.wide_filtered, wide, spare),
                (&shaders.wide_expanded, spare, wide),
            ] {
                work.run(GpuPass::new(shader, to).read(from).read(edges));
            }
            finish = finish.read(wide);
        }
        if let Some([slopes, spare]) = &all.slopes {
            let pass = GpuPass::new(&shaders.blurred_rows, slopes).read(source);
            work.run(pass.number(first_row));
            work.run(GpuPass::new(&shaders.blurred_columns, spare).read(slopes));
            work.run(GpuPass::new(&shaders.slopes, slopes).read(spare));
            work.run(GpuPass::new(&shaders.wide_blurred_rows, spare).read(slopes));
            work.run(GpuPass::new(&shaders.wide_blurred_columns, slopes).read(spare));
            finish = finish.read(slopes);
        }
        work.run(finish.number(first_row));
    }
}
