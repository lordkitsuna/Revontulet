//! Finding motion.
//!
//! The picture is halved again and again. In the smallest one every vector around is tried. Each
//! larger one starts with what was found in the one before. Then all blocks at once try the
//! vectors of their neighbours and those next to their own, a few times over. MVTools goes
//! through the blocks one after the other instead, which a GPU cannot do.
//!
//! Only the brightness is searched. At the end the difference of the colours is added, so that
//! a block found in something of another colour counts as different.
//!
//! All of it is done in whole numbers, so that the CPU and the GPU find the same.

mod finder;
pub(crate) mod levels;
mod settings;
pub(crate) mod shaders;

use std::sync::Arc;

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::GpuFilter;
use revontulet_api::GpuFrame;
use revontulet_api::GpuInputs;
use revontulet_api::GpuPass;
use revontulet_api::GpuPicture;
use revontulet_api::GpuWork;
use revontulet_api::Inputs;
use revontulet_api::PlaneLayout;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::SampleFormat;

use crate::Motion;
use crate::blocks::Blocks;
use crate::frames;
use crate::motion::Field;
use crate::motion::NOTHING_THERE;
use finder::Finder;
use finder::Found;
use levels::Colours;
use levels::Level;
use levels::Plan;
use levels::Size;
pub use settings::Precision;
pub use settings::SearchSettings;
use shaders::LevelKind;
use shaders::Shaders;

const NAME: &str = "find_motion";

/// Finds the motion to one other frame.
struct Search {
    input: ClipInfo,
    output: ClipInfo,
    offset: isize,
    shared: Arc<Shared>,
}

/// The same for all frames.
struct Shared {
    settings: SearchSettings,
    plan: Plan,
    shaders: Shaders,
}

pub(crate) fn find_motion(clip: Clip, settings: &SearchSettings) -> Result<Motion> {
    settings.validate()?;
    let info = clip.info().clone();
    info.validate()?;
    if info.layout == PlaneLayout::Rgb {
        return Err(Error::InvalidArgument {
            filter: NAME,
            argument: "clip",
            reason: "it is RGB, but the search needs a plane for brightness".to_owned(),
        });
    }
    let blocks = Blocks::new(
        settings.block_size,
        settings.overlap,
        info.width,
        info.height,
    );
    let shape = FrameShape::new(
        SampleFormat::F32,
        PlaneLayout::Rgb,
        blocks.across,
        blocks.down,
    );
    let mut output = ClipInfo::try_new(shape, info.frame_count)?;
    output.frame_rate = info.frame_rate;
    let shared = Arc::new(Shared {
        plan: Plan::new(settings, info.width, info.height),
        shaders: Shaders::new(settings, info.sample, info.layout, &blocks),
        settings: settings.clone(),
    });
    let mut fields = Vec::new();
    for distance in 1..=settings.frames as isize {
        for offset in [-distance, distance] {
            let search = Search {
                input: info.clone(),
                output: output.clone(),
                offset,
                shared: Arc::clone(&shared),
            };
            fields.push(Field {
                offset,
                vectors: Clip::from_filter(vec![clip.clone()], search),
            });
        }
    }
    Ok(Motion {
        blocks,
        width: info.width,
        height: info.height,
        frame_count: info.frame_count,
        fields,
    })
}

impl Search {
    /// The frame to search in, if there is one.
    fn other(&self, n: usize) -> Option<usize> {
        frames::other(n, self.offset, self.input.frame_count)
    }

    fn found(&self, frame: &Frame, other: &Frame) -> Result<Found> {
        let Shared { settings, plan, .. } = &*self.shared;
        let colours = [Colours::new(frame)?, Colours::new(other)?];
        let current = Level::all(frame, plan)?;
        let other = Level::all(other, plan)?;
        let finder = Finder::new(settings, plan, self.input.layout);
        Ok(finder.find(&current, &other, &colours))
    }
}

impl Filter for Search {
    fn name(&self) -> &'static str {
        NAME
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(0, n);
        if let Some(other) = self.other(n) {
            requests.frame(0, other);
        }
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let frame = inputs.get(0, n)?;
        frames::refuse_interlaced(NAME, frame.properties())?;
        let mut output = context.new_frame();
        let other = self
            .other(n)
            .map(|other| inputs.get(0, other))
            .transpose()?;
        let found = match other {
            Some(other) if frames::can_be_mixed(other.properties(), frame.properties()) => {
                self.found(frame, other)?
            }
            _ => Found::nothing(&self.output),
        };
        for (plane, numbers) in [&found.right, &found.down, &found.differences]
            .into_iter()
            .enumerate()
        {
            let rows = numbers.chunks_exact(self.output.width);
            for (to, from) in output.rows_mut::<f32>(plane)?.zip(rows) {
                to.copy_from_slice(from);
            }
        }
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for Search {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let frame = inputs.get(0, n)?;
        frames::refuse_interlaced(NAME, frame.properties())?;
        let mut work = GpuWork::new(FrameProperties::default());
        let shaders = &self.shared.shaders;
        let other = self
            .other(n)
            .map(|other| inputs.get(0, other))
            .transpose()?;
        let other =
            other.filter(|other| frames::can_be_mixed(other.properties(), frame.properties()));
        let Some(other) = other else {
            for (plane, number) in [0.0, 0.0, NOTHING_THERE].into_iter().enumerate() {
                let pass = GpuPass::new(&shaders.nothing, &GpuWork::output(plane));
                work.run(pass.number(number));
            }
            return Ok(work);
        };
        self.run(&mut work, &frame, &other);
        Ok(work)
    }
}

impl Search {
    fn run(&self, work: &mut GpuWork, frame: &GpuFrame, other: &GpuFrame) {
        let Shared {
            settings,
            plan,
            shaders,
        } = &*self.shared;
        let mut sizes = [frame, other].map(|frame| {
            let mut pictures: Vec<GpuPicture> = Vec::new();
            for level in &plan.levels {
                let picture = work.scratch(level.width, level.height);
                let pass = match pictures.last() {
                    None => GpuPass::new(&shaders.prepared, &picture).read(&frame.plane(0)),
                    Some(larger) => GpuPass::new(&shaders.halved, &picture).read(larger),
                };
                work.run(pass);
                pictures.push(picture);
            }
            pictures
        });
        let packed_size =
            |level: &Size| shaders::packed_size(&level.blocks, level.width, level.height);
        let largest = sizes[1][0].clone();
        for pictures in &mut sizes {
            for (picture, level) in pictures.iter_mut().zip(&plan.levels) {
                let [width, height] = packed_size(level);
                let packed = work.vector_scratch(width, height);
                work.run(GpuPass::new(&shaders.packed, &packed).read(picture));
                *picture = packed;
            }
        }
        let [current, others] = sizes;
        let mut coarse: Option<GpuPicture> = None;
        for (number, level) in plan.levels.iter().enumerate().rev() {
            let (across, down) = (level.blocks.across, level.blocks.down);
            let mut vectors = work.vector_scratch(across, down);
            let mut spare = work.vector_scratch(across, down);
            let pass = match &coarse {
                None => GpuPass::new(&shaders.around, &vectors),
                Some(_) => GpuPass::new(&shaders.start, &vectors),
            };
            let with_level = |pass: GpuPass, other: &GpuPicture| {
                let pass = pass.read(&current[number]).read(other);
                pass.number(level.width as f32).number(level.height as f32)
            };
            let with_coarse = |pass: GpuPass| match &coarse {
                None => pass,
                Some(coarse) => pass.read(coarse),
            };
            work.run(with_coarse(with_level(pass, &others[number])));
            let level_kind = if coarse.is_none() {
                LevelKind::Smallest
            } else {
                LevelKind::Larger
            };
            for _ in 0..levels::rounds(number) {
                let pass = GpuPass::new(shaders.round.of(level_kind), &spare);
                work.run(with_coarse(
                    with_level(pass, &others[number]).read(&vectors),
                ));
                std::mem::swap(&mut vectors, &mut spare);
            }
            if number == 0 {
                // One unit is a sample until here, and a quarter of one from here on.
                let mut scale = 4.0;
                if settings.precision != Precision::Whole {
                    let [width, height] = packed_size(level);
                    let between = shaders.packed_between.each_ref().map(|shader| {
                        let packed = work.vector_scratch(width, height);
                        work.run(GpuPass::new(shader, &packed).read(&largest));
                        packed
                    });
                    for &step in settings.precision.steps() {
                        let pass = GpuPass::new(shaders.finer.of(level_kind), &spare);
                        let pass = with_level(pass, &others[0]);
                        let pass = between.iter().fold(pass, GpuPass::read).read(&vectors);
                        let pass = with_coarse(pass);
                        work.run(pass.number(scale).number(step as f32));
                        std::mem::swap(&mut vectors, &mut spare);
                        scale = 1.0;
                    }
                }
                if self.input.plane_count() > 1 {
                    let pass = GpuPass::new(&shaders.coloured, &spare).read(&vectors);
                    let planes = [(frame, 1), (frame, 2), (other, 1), (other, 2)];
                    let pass = planes.into_iter().fold(pass, |pass, (frame, plane)| {
                        let size = self.input.plane_size(plane).expect("the plane exists");
                        let picture = work.scratch(size.width, size.height);
                        let prepared = GpuPass::new(&shaders.prepared_colours, &picture);
                        work.run(prepared.read(&frame.plane(plane)));
                        pass.read(&picture)
                    });
                    work.run(pass.number(scale));
                    std::mem::swap(&mut vectors, &mut spare);
                    scale = 1.0;
                }
                self.finish(work, &vectors, scale);
            }
            coarse = Some(vectors);
        }
    }

    /// Writes the output, unless too many blocks differ.
    fn finish(&self, work: &mut GpuWork, vectors: &GpuPicture, scale: f32) {
        let shaders = &self.shared.shaders;
        let (mut width, mut height) = (self.output.width, self.output.height);
        let mut count = work.scratch(width, height);
        work.run(GpuPass::new(&shaders.differing, &count).read(vectors));
        while width > 1 || height > 1 {
            width = width.div_ceil(8);
            height = height.div_ceil(8);
            let sum = work.scratch(width, height);
            work.run(GpuPass::new(&shaders.summed, &sum).read(&count));
            count = sum;
        }
        for plane in 0..3 {
            let pass = GpuPass::new(&shaders.finish, &GpuWork::output(plane))
                .read(vectors)
                .read(&count);
            work.run(pass.number(plane as f32).number(scale));
        }
    }
}

#[cfg(test)]
mod tests {
    use revontulet_api::ColourRange;
    use revontulet_api::FieldOrder;
    use revontulet_api::Rational;
    use revontulet_testkit::Position;

    use super::*;
    use crate::DegrainSettings;
    use crate::MotionExt;

    /// Soft waves without a pattern, from 0 to 1.
    fn waves(x: f32, y: f32) -> f32 {
        let sum = (x * 0.31).sin()
            + (y * 0.23 + x * 0.05).cos()
            + (x * 0.071 - y * 0.113 + 1.0).sin()
            + (x * 0.017 + y * 0.029).cos()
            + ((x * 0.013).sin() * 9.0 + (y * 0.011).cos() * 7.0).sin();
        0.5 + sum * 0.09
    }

    fn painted(
        shape: FrameShape,
        frames: usize,
        paint: impl Fn(Position) -> f32 + Send + Sync + 'static,
    ) -> Clip {
        let info = ClipInfo::try_new(shape, frames).expect("a valid clip");
        let most = shape.sample.max_value().map_or(1.0, f32::from);
        let paint = move |at: Position| most * paint(at);
        revontulet_testkit::painted_clip(info, FrameProperties::default(), paint)
    }

    fn grey(sample: SampleFormat, width: usize, height: usize) -> FrameShape {
        FrameShape::new(sample, PlaneLayout::Grey, width, height)
    }

    /// Waves that move by so much from frame to frame.
    fn moving(shape: FrameShape, right: f32, down: f32) -> Clip {
        painted(shape, 2, move |at| {
            let frame = at.frame as f32;
            waves(at.x as f32 - right * frame, at.y as f32 - down * frame)
        })
    }

    /// The planes of the vectors to the frame `offset` after `n`.
    fn found(clip: Clip, settings: &SearchSettings, n: usize, offset: isize) -> [Vec<f32>; 3] {
        let motion = find_motion(clip, settings).expect("valid");
        let mut fields = motion.fields.iter();
        let field = fields.find(|field| field.offset == offset);
        let vectors = &field.expect("it was searched").vectors;
        revontulet_testkit::check_gpu(vectors, 0.0);
        let frame = revontulet_testkit::render_frame(vectors, n).expect("it renders");
        [0, 1, 2].map(|plane| {
            let rows = frame.rows::<f32>(plane).expect("floats");
            rows.flatten().copied().collect()
        })
    }

    /// How many of the blocks have exactly this vector, from 0 to 1.
    fn share(found: &[Vec<f32>; 3], right: f32, down: f32) -> f32 {
        let pairs = found[0].iter().zip(&found[1]);
        let count = pairs.filter(|&(&x, &y)| x == right && y == down).count();
        count as f32 / found[0].len() as f32
    }

    /// Both add up whole numbers, so nothing may differ.
    #[test]
    fn the_gpu_finds_the_same_vectors() {
        for (sample, block_size, overlap) in [
            (SampleFormat::U8, 8, 4),
            (SampleFormat::U16, 4, 2),
            (SampleFormat::F32, 16, 6),
            (SampleFormat::U10, 32, 0),
        ] {
            // It moves out of the picture on two sides.
            let clip = painted(grey(sample, 86, 58), 3, |at| {
                let (x, y) = (at.x + 90 - 6 * at.frame, at.y + 4 * at.frame);
                let noise = (at.x * 7919 + at.y * 104_729 + at.frame * 31) % 1009;
                waves(x as f32, y as f32) + noise as f32 / 10_000.0
            });
            for precision in [Precision::Whole, Precision::Half, Precision::Quarter] {
                let settings = SearchSettings {
                    block_size,
                    overlap,
                    precision,
                    ..SearchSettings::default()
                };
                let motion = find_motion(clip.clone(), &settings).expect("valid");
                for field in &motion.fields {
                    revontulet_testkit::check_gpu(&field.vectors, 0.0);
                }
            }
        }
    }

    /// The tests below only look at vectors that are plain to see. This one notices any other
    /// change. If one is meant, look whether the results are better, and put in the new number.
    #[test]
    fn all_vectors_are_those_of_before() {
        let info = ClipInfo::try_new(grey(SampleFormat::U8, 150, 110), 2).expect("valid");
        let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), |at| {
            // Two layers of squares that move apart, in whole numbers.
            let frame = at.frame as i32;
            let (x, y) = (at.x as i32 + 200, at.y as i32 + 200);
            let square = |x: i32, y: i32| (x * x * 31 + y * y * 17 + x * y * 7) % 97;
            let back = square((x - 5 * frame) / 5, (y + 2 * frame) / 4);
            let front = square((x + 9 * frame) / 3, (y - 7 * frame) / 6);
            let noise = square(x + 50 * frame, y) / 8;
            let is_front = (x / 40 + y / 40) % 3 == 0;
            (40 + noise + if is_front { front } else { back }) as f32
        });
        let found = found(clip, &SearchSettings::default(), 0, 1);
        let bytes: Vec<u8> = found
            .iter()
            .flatten()
            .flat_map(|at| at.to_le_bytes())
            .collect();
        assert_eq!(revontulet_testkit::crc_32(&bytes), 0xd266_d59f);
    }

    /// The same with colours, which are read between their samples.
    #[test]
    fn all_differences_of_colours_are_those_of_before() {
        let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Yuv420, 90, 70);
        let info = ClipInfo::try_new(shape, 2).expect("valid");
        let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), |at| {
            // Squares that move in whole numbers, by odd ones for the colours.
            let scale = if at.plane == 0 { 1 } else { 2 };
            let x = (at.x * scale + 200 - 5 * at.frame) / 7;
            let y = (at.y * scale + 3 * at.frame) / 6;
            let square = (x * x * 31 + y * y * 17 + x * y * 7 + 40 * at.plane) % 97;
            (80 + square + (at.x * 5 + at.y * 3 + at.frame) % 7) as f32
        });
        let settings = SearchSettings {
            precision: Precision::Quarter,
            ..SearchSettings::default()
        };
        let found = found(clip, &settings, 0, 1);
        let bytes: Vec<u8> = found[2].iter().flat_map(|at| at.to_le_bytes()).collect();
        assert_eq!(revontulet_testkit::crc_32(&bytes), 0x2980_42ac);
    }

    /// U changes by 4 steps and V by 8, both above and below the middle.
    #[test]
    fn colours_count_as_much_as_they_differ() {
        for (layout, expected) in [
            (PlaneLayout::Yuv420, 128.0),
            (PlaneLayout::Yuv422, 192.0),
            (PlaneLayout::Yuv444, 256.0),
        ] {
            for sample in [SampleFormat::U8, SampleFormat::U10, SampleFormat::F32] {
                for start in [64.0, 192.0] {
                    let shape = FrameShape::new(sample, layout, 64, 48);
                    let info = ClipInfo::try_new(shape, 2).expect("a valid clip");
                    let paint = move |at: Position| {
                        let changes = [0.0, 4.0, 8.0];
                        let level = start + changes[at.plane] * at.frame as f32;
                        match sample {
                            SampleFormat::U8 => level,
                            SampleFormat::F32 if at.plane == 0 => 0.5,
                            SampleFormat::F32 => (level - 128.0) / 256.0,
                            _ => level * 4.0,
                        }
                    };
                    let stated = FrameProperties::default();
                    let clip = revontulet_testkit::painted_clip(info, stated, paint);
                    // Blocks that differ by just that much are still the same scene.
                    for (limit, is_same) in [(expected as u16, true), (expected as u16 - 1, false)]
                    {
                        let settings = SearchSettings {
                            scene_difference: limit,
                            ..SearchSettings::default()
                        };
                        let found = found(clip.clone(), &settings, 0, 1);
                        let expected = if is_same { expected } else { NOTHING_THERE };
                        assert!(
                            found[2].iter().all(|&at| (at - expected).abs() < 0.01),
                            "{layout:?}, {sample:?}, {start}, {limit}: {}",
                            found[2][0]
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn long_ways_are_found() {
        let settings = SearchSettings::default();
        let shape = grey(SampleFormat::U8, 256, 192);
        for (right, down) in [(40.0, -24.0), (-35.0, 9.0)] {
            let found = found(moving(shape, right, down), &settings, 0, 1);
            let share = share(&found, 4.0 * right, 4.0 * down);
            assert!(share > 0.6, "{right}, {down}: {share}");
        }
    }

    #[test]
    fn parts_of_a_sample_are_found() {
        let shape = grey(SampleFormat::U16, 128, 96);
        for (precision, right, down) in [
            (Precision::Half, 2.0, -6.0),
            (Precision::Quarter, 1.0, 7.0),
            (Precision::Quarter, -3.0, 2.0),
        ] {
            let settings = SearchSettings {
                precision,
                ..SearchSettings::default()
            };
            let clip = moving(shape, right / 4.0, down / 4.0);
            let found = found(clip, &settings, 0, 1);
            let share = share(&found, right, down);
            assert!(share > 0.75, "{precision:?}, {right}, {down}: {share}");
        }
    }

    /// Something still in front of what moves.
    #[test]
    fn still_things_are_found_in_a_moving_picture() {
        let clip = painted(grey(SampleFormat::U8, 192, 128), 2, |at| {
            let frame = at.frame as f32;
            let is_logo = (90..98).contains(&at.x) && (60..68).contains(&at.y);
            if is_logo {
                (at.x * 5 + at.y * 3) as f32 % 11.0 / 11.0
            } else {
                waves(at.x as f32 - 20.0 * frame, at.y as f32)
            }
        });
        let settings = SearchSettings {
            overlap: 2,
            ..SearchSettings::default()
        };
        // Blocks begin every 6 samples, so one is exactly there.
        let [right, down, differences] = found(clip, &settings, 0, 1);
        let at = 10 * 32 + 15;
        assert_eq!((right[at], down[at], differences[at]), (0.0, 0.0, 0.0));
        assert_eq!(right[at - 5], 80.0);
    }

    /// Flat blocks cannot say where they move, but those around them can.
    #[test]
    fn smoothness_leads_flat_blocks() {
        let clip = painted(grey(SampleFormat::U8, 192, 128), 2, |at| {
            let x = at.x as f32 - 6.0 * at.frame as f32;
            let noise = (at.x * 7919 + at.y * 104_729 + at.frame * 7) % 1009;
            let noise = noise as f32 / 40_000.0;
            if (60.0..130.0).contains(&x) && (40..90).contains(&at.y) {
                0.5 + noise
            } else {
                waves(x, at.y as f32) + noise
            }
        });
        let share_of = |smoothness| {
            let settings = SearchSettings {
                smoothness,
                ..SearchSettings::default()
            };
            share(&found(clip.clone(), &settings, 0, 1), 24.0, 0.0)
        };
        let (without, with) = (share_of(0), share_of(16));
        assert!(without < with, "{without}, {with}");
    }

    /// 4 steps of 8-bit video apart are 256 for 64 samples, whatever the format and block.
    #[test]
    fn differences_are_the_same_in_all_formats() {
        for sample in [
            SampleFormat::U8,
            SampleFormat::U10,
            SampleFormat::U12,
            SampleFormat::U16,
            SampleFormat::F32,
        ] {
            for block_size in [4, 32] {
                let info = ClipInfo::try_new(grey(sample, 40, 40), 2).expect("a valid clip");
                let steps = sample
                    .max_value()
                    .map_or(256.0, |most| f32::from(most) + 1.0);
                let step = steps / 256.0;
                let step = if sample == SampleFormat::F32 {
                    step / 256.0
                } else {
                    step
                };
                let paint = move |at: Position| step * (100 + 4 * at.frame) as f32;
                let clip =
                    revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
                let settings = SearchSettings {
                    block_size,
                    overlap: 0,
                    ..SearchSettings::default()
                };
                let [_, _, differences] = found(clip, &settings, 0, 1);
                assert!(
                    differences.iter().all(|&found| found == 256.0),
                    "{sample:?}"
                );
            }
        }
    }

    /// Whites brighter than white are white to the search.
    #[test]
    fn floats_beyond_the_range_are_held() {
        let clip = painted(grey(SampleFormat::F32, 32, 32), 2, |at| {
            if at.frame == 0 { 1.0 } else { 7.0 }
        });
        let [_, _, differences] = found(clip, &SearchSettings::default(), 0, 1);
        assert!(differences.iter().all(|&found| found == 0.0));
        let clip = painted(grey(SampleFormat::F32, 32, 32), 2, |at| -(at.frame as f32));
        let [_, _, differences] = found(clip, &SearchSettings::default(), 0, 1);
        assert!(differences.iter().all(|&found| found == 0.0));
    }

    #[test]
    fn a_share_of_all_blocks_never_ends_a_scene() {
        let clip = painted(grey(SampleFormat::U8, 32, 32), 2, |at| at.frame as f32);
        for (scene_share, expected) in [(1.0, 255.0 * 64.0), (0.99, NOTHING_THERE)] {
            let settings = SearchSettings {
                scene_share,
                ..SearchSettings::default()
            };
            let [_, _, differences] = found(clip.clone(), &settings, 0, 1);
            assert!(differences.iter().all(|&found| found == expected));
        }
    }

    #[test]
    fn there_is_no_motion_to_frames_that_do_not_fit() {
        let painted = |change: fn(&mut FrameProperties), sample: f32| {
            let mut properties = FrameProperties::default();
            change(&mut properties);
            let info = ClipInfo::try_new(grey(SampleFormat::U8, 32, 32), 1).expect("valid");
            revontulet_testkit::painted_clip(info, properties, move |_| sample)
        };
        let part = |change| painted(change, 9.0);
        let brighter = painted(|_| (), 11.0);
        let mut info = ClipInfo::try_new(grey(SampleFormat::U8, 32, 32), 3).expect("valid");
        info.frame_rate = Some(Rational::new(25, 1));
        let paint = |_: Position| 9.0;
        let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
        let motion = find_motion(clip.clone(), &SearchSettings::default()).expect("valid");
        let rate = motion.fields[0].vectors.info().frame_rate;
        assert_eq!(rate, Some(Rational::new(25, 1)));
        let differences = &found(clip, &SearchSettings::default(), 1, -1)[2];
        assert!(differences.iter().all(|&found| found == 0.0));

        let interlaced: fn(&mut FrameProperties) =
            |properties| properties.field_order = FieldOrder::BottomFirst;
        let coloured: fn(&mut FrameProperties) =
            |properties| properties.colour.range = ColourRange::Full;
        for change in [interlaced, coloured] {
            let clip = joined(painted(change, 11.0), part(|_| ()));
            // Motion that is known from another clip is not used either.
            let plain = joined(brighter.clone(), part(|_| ()));
            let motion = find_motion(plain.clone(), &SearchSettings::default()).expect("valid");
            for (clip, expected) in [(plain, 10), (clip.clone(), 9)] {
                let made = clip
                    .degrain(&motion, &DegrainSettings::default())
                    .expect("valid");
                // It refuses frame 0 if that is the interlaced one.
                if revontulet_testkit::render_frame(&made, 0).is_ok() {
                    revontulet_testkit::check_gpu(&made, 0.0);
                }
                let frame = revontulet_testkit::render_frame(&made, 1).expect("it renders");
                let mut samples = frame.rows::<u8>(0).expect("8 bits").flatten();
                assert!(samples.all(|&found| found == expected));
            }
            let motion = find_motion(clip, &SearchSettings::default()).expect("valid");
            let vectors = &motion.fields[0].vectors;
            let frame = revontulet_testkit::render_frame(vectors, 1).expect("it renders");
            let mut differences = frame.rows::<f32>(2).expect("floats").flatten();
            assert!(differences.all(|&found| found == NOTHING_THERE));
        }
        let clip = joined(part(|_| ()), part(interlaced));
        let motion = find_motion(clip, &SearchSettings::default()).expect("valid");
        let vectors = &motion.fields[0].vectors;
        let error = revontulet_testkit::render_frame(vectors, 1).expect_err("interlaced");
        assert!(error.to_string().contains("interlaced"), "{error}");
        revontulet_testkit::check_gpu_refuses(vectors, 1, "interlaced");
    }

    /// The frame of the first clip, and then that of the second.
    fn joined(first: Clip, second: Clip) -> Clip {
        struct Joined(ClipInfo);
        impl Filter for Joined {
            fn name(&self) -> &'static str {
                "joined"
            }
            fn output(&self) -> &ClipInfo {
                &self.0
            }
            fn request(&self, n: usize, requests: &mut Requests) {
                requests.frame(n, 0);
            }
            fn render(&self, n: usize, inputs: &Inputs, _: &RenderContext<'_>) -> Result<Frame> {
                Ok(inputs.get(n, 0)?.clone())
            }
        }
        let mut info = first.info().clone();
        info.frame_count = 2;
        Clip::from_filter(vec![first, second], Joined(info))
    }
}
