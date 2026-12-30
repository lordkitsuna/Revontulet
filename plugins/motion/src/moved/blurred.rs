//! Blurring things along their motion, as a shutter that stays open does.
//!
//! Half of the time that the shutter is open is before the moment of a frame, and half after it.
//! For each half, vectors are chosen for its middle. Those say what passes a sample then, which
//! is not always what the frame shows there: things that move also blur over what is around
//! them.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameMut;
use revontulet_api::GpuFilter;
use revontulet_api::GpuFrame;
use revontulet_api::GpuInputs;
use revontulet_api::GpuPass;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;
use revontulet_api::Inputs;
use revontulet_api::PlaneLayout;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::SampleFormat;

use super::choice::Choice;
use super::choice::Chooser;
use super::choice::Vectors;
use super::choice::Way;
use super::plane::Plane;
use super::samples::Number;
use super::spread;
use super::spread::Between;
use super::spread::Spread;
use crate::Motion;
use crate::blocks;
use crate::blocks::Blocks;
use crate::frames;
use crate::motion::NOTHING_THERE;
use crate::search::levels::Level;

const NAME: &str = "motion_blur";

/// At most this many samples are read each way. For longer ways they are farther apart.
const MOST_READS: i32 = 64;

/// How [`motion_blur`](crate::MotionExt::motion_blur) blurs.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct BlurSettings {
    /// How long the shutter is open, as a share of the time from one frame to the next. From 0
    /// to 2, and 0.5 by default, as is common for films.
    pub shutter: f32,
    /// How far apart the samples are at most that are read along the way, from 0.25 to 16. 1 by
    /// default. More is faster, and rougher. Ways longer than 64 times this have 64 reads.
    pub step: f32,
}

impl Default for BlurSettings {
    fn default() -> Self {
        Self {
            shutter: 0.5,
            step: 1.0,
        }
    }
}

impl BlurSettings {
    fn validate(&self) -> Result<()> {
        let check = |argument, value: f32, least: f32, most: f32| {
            if (least..=most).contains(&value) {
                return Ok(());
            }
            Err(Error::InvalidArgument {
                filter: NAME,
                argument,
                reason: format!("it is {value}, but must be from {least} to {most}"),
            })
        };
        check("shutter", self.shutter, 0.0, 2.0)?;
        check("step", self.step, 0.25, 16.0)
    }
}

/// The inputs.
const CLIP: usize = 0;
/// From each frame to the next.
const FORWARD: usize = 1;
/// From each frame to the one before.
const BACK: usize = 2;

struct Blurred {
    info: ClipInfo,
    blocks: Blocks,
    planes: Vec<PlaneBlur>,
    /// The moments that vectors are chosen for: how far they are on the way from the frame
    /// before to this one, and from this one to the next. Of 1024.
    steps: [i32; 2],
    chooser: Chooser,
    is_usable: GpuShader,
}

/// How to blur one plane.
struct PlaneBlur {
    sides: [Spread; 2],
    /// Turns vectors that are spread into samples of this plane, to the end of one side's way.
    scale: [f32; 2],
    /// How many reads a sample of the way takes.
    density: f32,
    shader: GpuShader,
}

pub(crate) fn motion_blur(clip: Clip, motion: &Motion, settings: &BlurSettings) -> Result<Clip> {
    settings.validate()?;
    motion.check(&clip, NAME)?;
    let info = clip.info().clone();
    if info.layout == PlaneLayout::Rgb {
        return Err(Error::InvalidArgument {
            filter: NAME,
            argument: "clip",
            reason: "it is RGB, but the search needs a plane for brightness".to_owned(),
        });
    }
    if settings.shutter == 0.0 {
        return Ok(clip);
    }
    let [forward, back] = [1, -1].map(|offset| motion.field(offset, NAME));
    let inputs = vec![clip, forward?.vectors.clone(), back?.vectors.clone()];
    // Half of the shutter's time is on each side, and the middle of that is a quarter of it.
    let middle = (settings.shutter * 256.0).round() as i32;
    let planes = (0..info.plane_count()).map(|plane| {
        let ratios = blocks::ratios(info.layout, plane);
        PlaneBlur::new(&motion.blocks, ratios, settings, info.sample)
    });
    let filter = Blurred {
        planes: planes.collect(),
        blocks: motion.blocks.clone(),
        steps: [1024 - middle, middle],
        chooser: Chooser::new(&motion.blocks, info.sample, info.width, info.height),
        is_usable: usable_shader(),
        info,
    };
    Ok(Clip::from_filter(inputs, filter))
}

/// Which sides of a frame there are.
const SIDES: [Side; 2] = [Side::Before, Side::After];

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Before,
    After,
}

impl Side {
    /// Vectors lead from the earlier frame to the later one. What passes a sample before this
    /// frame is farther along in it, and what does so later is not there yet.
    fn sign(self) -> f32 {
        match self {
            Self::Before => 1.0,
            Self::After => -1.0,
        }
    }
}

impl PlaneBlur {
    fn new(
        blocks: &Blocks,
        ratios: [usize; 2],
        settings: &BlurSettings,
        sample: SampleFormat,
    ) -> Self {
        let sides = Spread::both(blocks, ratios);
        let parts = (sides[0].parts() * sides[0].parts()) as f32;
        // From quarters of a sample, for half of the shutter's time.
        let scale = ratios.map(|ratio| settings.shutter / (8.0 * ratio as f32 * parts));
        let density = 1.0 / settings.step;
        Self {
            shader: blur_shader(&sides, scale, density, sample),
            sides,
            scale,
            density,
        }
    }

    /// Between the vectors of four blocks. In whole numbers, so that the GPU gets the same.
    fn spread(
        &self,
        vectors: &[[i32; 2]],
        across: usize,
        column: Between,
        row: Between,
    ) -> [i32; 2] {
        let parts = self.sides[0].parts();
        [0, 1].map(|side| {
            let mix = |row: usize| {
                let row = &vectors[row * across..][..across];
                let (first, second) = (row[column.first][side], row[column.second][side]);
                first * (parts - column.part) + second * column.part
            };
            mix(row.first) * (parts - row.part) + mix(row.second) * row.part
        })
    }

    /// The way of the samples until the end of one side, in samples of this plane.
    fn way(&self, vector: [i32; 2], side: Side) -> [f32; 2] {
        [0, 1].map(|at| vector[at] as f32 * (side.sign() * self.scale[at]))
    }

    /// The mean along both ways. Each gets as many reads, as the shutter is open for as long.
    fn blurred(&self, source: &Plane, at: [usize; 2], ways: [[f32; 2]; 2]) -> f32 {
        let own = source.samples[at[1] * source.width + at[0]];
        let lengths = ways.map(|way| way[0].abs().max(way[1].abs()));
        let count = (lengths[0].max(lengths[1]) * self.density).ceil() as i32;
        let count = count.min(MOST_READS);
        if count == 0 {
            return own;
        }
        let mut sum = own;
        for read in 1..=count {
            let share = read as f32 / count as f32;
            for way in ways {
                sum += source.between(at, way.map(|way| way * share));
            }
        }
        sum / (1 + 2 * count) as f32
    }

    fn render<T: Number>(
        &self,
        source: &Plane,
        vectors: &[Vec<[i32; 2]>; 2],
        across: usize,
        most: f32,
        (y, row): (usize, &mut [T]),
    ) {
        let rows = self.sides[1].at(y);
        for (x, to) in row.iter_mut().enumerate() {
            let columns = self.sides[0].at(x);
            let ways = SIDES.map(|side| {
                let vector = self.spread(&vectors[side as usize], across, columns, rows);
                self.way(vector, side)
            });
            *to = T::from_float(self.blurred(source, [x, y], ways), most);
        }
    }
}

impl Blurred {
    /// Whether there is a frame on both sides.
    fn has_neighbours(&self, n: usize) -> bool {
        n > 0 && n + 1 < self.info.frame_count
    }

    fn render_as<T: Number>(
        &self,
        input: &Frame,
        vectors: &[Vec<[i32; 2]>; 2],
        output: &mut FrameMut,
    ) -> Result<()> {
        let most = self.info.sample.max_value().map_or(1.0, f32::from);
        for (number, plane) in self.planes.iter().enumerate() {
            let source = Plane::new::<T>(input, number)?;
            for row in output.rows_mut::<T>(number)?.enumerate() {
                plane.render(&source, vectors, self.blocks.across, most, row);
            }
        }
        Ok(())
    }
}

impl Filter for Blurred {
    fn name(&self) -> &'static str {
        NAME
    }

    fn output(&self) -> &ClipInfo {
        &self.info
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(CLIP, n);
        if self.has_neighbours(n) {
            for first in [n - 1, n] {
                requests.frame(CLIP, first);
                requests.frame(CLIP, first + 1);
                requests.frame(FORWARD, first);
                requests.frame(BACK, first + 1);
            }
        }
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let input = inputs.get(CLIP, n)?;
        frames::refuse_interlaced(NAME, input.properties())?;
        if !self.has_neighbours(n) {
            return Ok(input.clone());
        }
        let [before, after] = [inputs.get(CLIP, n - 1)?, inputs.get(CLIP, n + 1)?];
        let can_be_mixed =
            |other: &&Frame| frames::can_be_mixed(other.properties(), input.properties());
        if ![before, after].iter().all(can_be_mixed) {
            return Ok(input.clone());
        }
        let mut vectors = [Vec::new(), Vec::new()];
        for side in SIDES {
            let (first, frames) = match side {
                Side::Before => (n - 1, [before, input]),
                Side::After => (n, [input, after]),
            };
            let known = [
                Vectors::new(inputs.get(FORWARD, first)?, Way::Forward)?,
                Vectors::new(inputs.get(BACK, first + 1)?, Way::Back)?,
            ];
            if !known.iter().all(|vectors| vectors.are_usable) {
                return Ok(input.clone());
            }
            let choice = Choice {
                blocks: &self.blocks,
                levels: [Level::first(frames[0])?, Level::first(frames[1])?],
                steps: self.steps[side as usize],
            };
            vectors[side as usize] = choice.vectors(&known);
        }
        let mut output = context.new_frame_like(input);
        match self.info.sample {
            SampleFormat::U8 => self.render_as::<u8>(input, &vectors, &mut output)?,
            SampleFormat::F32 => self.render_as::<f32>(input, &vectors, &mut output)?,
            _ => self.render_as::<u16>(input, &vectors, &mut output)?,
        }
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for Blurred {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let input = inputs.get(CLIP, n)?;
        frames::refuse_interlaced(NAME, input.properties())?;
        if !self.has_neighbours(n) {
            return Ok(GpuWork::same(&input, input.properties().clone()));
        }
        let [before, after] = [inputs.get(CLIP, n - 1)?, inputs.get(CLIP, n + 1)?];
        let can_be_mixed =
            |other: &GpuFrame| frames::can_be_mixed(other.properties(), input.properties());
        if !can_be_mixed(&before) || !can_be_mixed(&after) {
            return Ok(GpuWork::same(&input, input.properties().clone()));
        }
        let forward = [inputs.get(FORWARD, n - 1)?, inputs.get(FORWARD, n)?];
        let back = [inputs.get(BACK, n)?, inputs.get(BACK, n + 1)?];
        let mut work = GpuWork::new(input.properties().clone());
        let is_usable = work.scratch(1, 1);
        let pass = GpuPass::new(&self.is_usable, &is_usable);
        let vectors = forward.iter().chain(&back);
        work.run(vectors.fold(pass, |pass, vectors| pass.read(&vectors.plane(2))));
        let levels = [&before, &input, &after].map(|frame| self.chooser.level(&mut work, frame));
        let vectors = SIDES.map(|side| {
            let side = side as usize;
            self.chooser.run(
                &mut work,
                [&levels[side], &levels[side + 1]],
                [&forward[side], &back[side]],
                self.steps[side],
            )
        });
        for (number, plane) in self.planes.iter().enumerate() {
            let pass = GpuPass::new(&plane.shader, &GpuWork::output(number))
                .read(&input.plane(number))
                .read(&vectors[0])
                .read(&vectors[1])
                .read(&is_usable);
            work.run(pass);
        }
        Ok(work)
    }
}

/// Whether both frames show the same scene as this one, by the vectors from and to them.
fn usable_shader() -> GpuShader {
    let text = format!(
        "
fn pixel(at: vec2<i32>) -> f32 {{
    let most = max(max(forward_first(at), forward(at)), max(back(at), back_last(at)));
    return select(0.0, 1.0, most < {NOTHING_THERE:?});
}}
"
    );
    GpuShader::new(text)
        .source("forward_first")
        .source("forward")
        .source("back")
        .source("back_last")
}

/// As `PlaneBlur::render`.
fn blur_shader(
    sides: &[Spread; 2],
    scale: [f32; 2],
    density: f32,
    sample: SampleFormat,
) -> GpuShader {
    let spread = spread::text(sides);
    let [scale_x, scale_y] = scale;
    let most = sample.max_value().map_or(1.0, f32::from);
    // Floats can be beyond black and white, and colours are around 0.
    let result = if sample == SampleFormat::F32 {
        "mean".to_owned()
    } else {
        format!("clamp(mean, 0.0, {most:?})")
    };
    let text = format!(
        "
{spread}
const SCALE = vec2<f32>({scale_x:?}, {scale_y:?});
// Between the vectors of four blocks. The last number says by how much, across and down.
fn four(a: vec4<f32>, b: vec4<f32>, c: vec4<f32>, d: vec4<f32>, part: vec2<i32>) -> vec2<i32> {{
    let above = vec2<i32>(a.xy) * (PARTS - part.x) + vec2<i32>(b.xy) * part.x;
    let below = vec2<i32>(c.xy) * (PARTS - part.x) + vec2<i32>(d.xy) * part.x;
    return above * (PARTS - part.y) + below * part.y;
}}
fn between(at: vec2<i32>, way: vec2<f32>) -> f32 {{
    let whole = floor(way);
    let part = way - whole;
    let start = at + vec2<i32>(whole);
    let above = mix(plane(start), plane(start + vec2(1, 0)), part.x);
    let below = mix(plane(start + vec2(0, 1)), plane(start + vec2(1, 1)), part.x);
    return mix(above, below, part.y);
}}
fn pixel(at: vec2<i32>) -> f32 {{
    let own = plane(at);
    if is_usable(vec2(0, 0)) == 0.0 {{ return own; }}
    let a = spread_block(at);
    let b = a + vec2(1, 0);
    let c = a + vec2(0, 1);
    let d = a + vec2(1, 1);
    let part = spread_part(at);
    let to_before = four(before(a), before(b), before(c), before(d), part);
    let to_after = four(after(a), after(b), after(c), after(d), part);
    let first = vec2<f32>(to_before) * SCALE;
    let last = vec2<f32>(to_after) * -SCALE;
    let longest = max(max(abs(first.x), abs(first.y)), max(abs(last.x), abs(last.y)));
    let count = min(i32(ceil(longest * {density:?})), {MOST_READS});
    if count == 0 {{ return own; }}
    var sum = own;
    for (var read = 1; read <= count; read++) {{
        let share = f32(read) / f32(count);
        sum += between(at, first * share) + between(at, last * share);
    }}
    let mean = sum / f32(1 + 2 * count);
    return {result};
}}
"
    );
    GpuShader::new(text)
        .source("plane")
        .vector_source("before")
        .vector_source("after")
        .source("is_usable")
}

#[cfg(test)]
mod tests {
    use revontulet_api::ColourRange;
    use revontulet_api::FieldOrder;
    use revontulet_api::FrameProperties;
    use revontulet_api::FrameShape;

    use super::*;
    use crate::MotionExt;
    use crate::SearchSettings;

    /// Shows a frame of each of its clips.
    struct Joined {
        info: ClipInfo,
    }

    impl Filter for Joined {
        fn name(&self) -> &'static str {
            "joined"
        }

        fn output(&self) -> &ClipInfo {
            &self.info
        }

        fn request(&self, n: usize, requests: &mut Requests) {
            requests.frame(n, n);
        }

        fn render(&self, n: usize, inputs: &Inputs, _: &RenderContext<'_>) -> Result<Frame> {
            Ok(inputs.get(n, n)?.clone())
        }
    }

    /// Five frames that move by 6 samples, of which number `changed` states something else.
    /// From number `scene` on they are brighter.
    fn moving(changed: usize, change: fn(&mut FrameProperties), scene: usize) -> Clip {
        let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 64, 64);
        let info = ClipInfo::try_new(shape, 5).expect("a valid clip");
        let clips = (0..5).map(|n| {
            let mut properties = FrameProperties::default();
            if n == changed {
                change(&mut properties);
            }
            revontulet_testkit::painted_clip(info.clone(), properties, move |at| {
                let x = at.x as f32 - 6.0 * at.frame as f32;
                let light = if at.frame >= scene { 180.0 } else { 60.0 };
                light + 25.0 * ((x * 0.4).sin() + (at.y as f32 * 0.3 + x * 0.1).cos())
            })
        });
        Clip::from_filter(clips.collect(), Joined { info })
    }

    fn blurred(clip: Clip) -> Clip {
        let motion = moving(9, |_| {}, 9).find_motion(&SearchSettings::default());
        let motion = motion.expect("valid");
        clip.motion_blur(&motion, &BlurSettings::default())
            .expect("valid")
    }

    fn samples(clip: &Clip, n: usize) -> Vec<u8> {
        let frame = revontulet_testkit::render_frame(clip, n).expect("it renders");
        let rows = frame.rows::<u8>(0).expect("8 bits");
        rows.flatten().copied().collect()
    }

    fn unchanged(made: &Clip, clip: &Clip) -> Vec<usize> {
        let numbers = 0..clip.info().frame_count;
        numbers
            .filter(|&n| samples(made, n) == samples(clip, n))
            .collect()
    }

    #[test]
    fn frames_next_to_other_scenes_stay_as_they_are() {
        let clip = moving(9, |_| {}, 9);
        let made = blurred(clip.clone());
        assert_eq!(unchanged(&made, &clip), [0, 4]);
        let clip = moving(9, |_| {}, 3);
        let motion = clip.clone().find_motion(&SearchSettings::default());
        let made = clip
            .clone()
            .motion_blur(&motion.expect("valid"), &BlurSettings::default())
            .expect("valid");
        assert_eq!(unchanged(&made, &clip), [0, 2, 3, 4]);
        revontulet_testkit::check_gpu(&made, 1.0);
    }

    /// The motion can be of another clip, so the search has not left them out yet.
    #[test]
    fn frames_that_state_other_colours_are_left_out() {
        let clip = moving(1, |stated| stated.colour.range = ColourRange::Full, 9);
        let made = blurred(clip.clone());
        assert_eq!(unchanged(&made, &clip), [0, 1, 2, 4]);
        revontulet_testkit::check_gpu(&made, 1.0);
        let clip = moving(3, |stated| stated.colour.range = ColourRange::Full, 9);
        let made = blurred(clip.clone());
        assert_eq!(unchanged(&made, &clip), [0, 2, 3, 4]);
        revontulet_testkit::check_gpu(&made, 1.0);
    }

    #[test]
    fn interlaced_frames_are_refused() {
        for n in [0, 2] {
            // The first one would not be blurred either way.
            let interlaced = |stated: &mut FrameProperties| {
                stated.field_order = FieldOrder::TopFirst;
            };
            let made = blurred(moving(n, interlaced, 9));
            let error = revontulet_testkit::render_frame(&made, n).expect_err("interlaced");
            assert!(error.to_string().contains("interlaced"), "{error}");
            revontulet_testkit::check_gpu_refuses(&made, n, "interlaced");
        }
    }

    #[test]
    fn rgb_is_refused() {
        let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Rgb, 64, 64);
        let info = ClipInfo::try_new(shape, 5).expect("a valid clip");
        let motion = moving(9, |_| {}, 9).find_motion(&SearchSettings::default());
        let clip = revontulet_testkit::generated_clip(info);
        let error = clip.motion_blur(&motion.expect("valid"), &BlurSettings::default());
        assert!(error.expect_err("RGB").to_string().contains("RGB"));
    }

    /// The way is 300 samples long, more than are read.
    #[test]
    fn long_ways_have_fewer_reads() {
        let blocks = Blocks::new(8, 4, 64, 64);
        let plane = PlaneBlur::new(&blocks, [1, 1], &BlurSettings::default(), SampleFormat::F32);
        let source = Plane {
            width: 1000,
            height: 1,
            samples: (0..1000).map(|x| if x < 500 { 0.0 } else { 1.0 }).collect(),
        };
        // Half of the reads to the right are at 500 or later, and none of those to the left.
        let found = plane.blurred(&source, [350, 0], [[300.0, 0.0], [-300.0, 0.0]]);
        assert_eq!(found, 33.0 / 129.0);
    }

    fn blur(shutter: f32, step: f32) -> BlurSettings {
        BlurSettings { shutter, step }
    }

    /// White from 4 rows below on.
    #[test]
    fn reads_are_at_most_a_step_apart() {
        let source = Plane {
            width: 1,
            height: 60,
            samples: (0..60).map(|y| if y < 24 { 0.0 } else { 1.0 }).collect(),
        };
        let (down, up, still) = ([0.0, 8.0], [0.0, -8.0], [0.0, 0.0]);
        for (step, ways, expected) in [
            (1.0, [down, up], 5.0 / 17.0),
            (1.0, [still, down], 5.0 / 17.0),
            // At 24 and 28.
            (4.0, [down, up], 2.0 / 5.0),
            // At 22.7, 25.3 and 28.
            (3.0, [down, up], 2.0 / 7.0),
            (16.0, [down, up], 1.0 / 3.0),
            // Three are between the rows 23 and 24.
            (0.25, [down, up], 18.5 / 65.0),
        ] {
            let blocks = Blocks::new(8, 4, 64, 64);
            let plane = PlaneBlur::new(&blocks, [1, 1], &blur(1.0, step), SampleFormat::F32);
            let found = plane.blurred(&source, [0, 20], ways);
            assert!((found - expected).abs() < 1e-5, "{step}: {found}");
        }
    }

    #[test]
    fn ways_are_in_samples_of_their_plane() {
        let blocks = Blocks::new(8, 4, 64, 64);
        let plane = PlaneBlur::new(&blocks, [2, 1], &blur(0.5, 1.0), SampleFormat::U8);
        // 4 samples to the right and 8 down, times the parts between blocks.
        let vector = [16 * 64, 32 * 64];
        assert_eq!(plane.way(vector, Side::Before), [0.5, 2.0]);
        assert_eq!(plane.way(vector, Side::After), [-0.5, -2.0]);
    }

    /// Things that move by 20 samples, whatever the frames show.
    fn fast(missing: Option<(isize, usize)>, frame_count: usize) -> Motion {
        let blocks = Blocks::new(8, 4, 64, 64);
        Motion::painted(blocks, [64, 64], frame_count, move |offset, at| {
            match at.plane {
                0 => 80.0 * offset as f32,
                2 if missing == Some((offset, at.frame)) => NOTHING_THERE,
                _ => 0.0,
            }
        })
    }

    #[test]
    fn each_way_can_show_another_scene() {
        let clip = moving(9, |_| {}, 9);
        for (missing, expected) in [
            (None, vec![0, 4]),
            (Some((1, 1)), vec![0, 1, 2, 4]),
            (Some((-1, 2)), vec![0, 1, 2, 4]),
        ] {
            let motion = fast(missing, 5);
            let made = clip.clone().motion_blur(&motion, &blur(2.0, 0.25));
            let made = made.expect("valid");
            assert_eq!(unchanged(&made, &clip), expected, "{missing:?}");
            revontulet_testkit::check_gpu(&made, 1.0);
        }
    }

    #[test]
    fn floats_can_be_beyond_black_and_white() {
        let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Yuv420, 64, 64);
        let info = ClipInfo::try_new(shape, 3).expect("a valid clip");
        let colours = [1.25, -0.375, 0.25];
        let paint = move |at: revontulet_testkit::Position| colours[at.plane];
        let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
        let made = clip.motion_blur(&fast(None, 3), &BlurSettings::default());
        let made = made.expect("valid");
        let frame = revontulet_testkit::render_frame(&made, 1).expect("it renders");
        for (plane, colour) in colours.into_iter().enumerate() {
            let mut rows = frame.rows::<f32>(plane).expect("floats");
            assert!(rows.all(|row| row.iter().all(|sample| (sample - colour).abs() < 1e-5)));
        }
        revontulet_testkit::check_gpu(&made, 1e-5);
    }

    /// These ways would take 80 reads. Each sample differs from the next, so their number
    /// shows.
    #[test]
    fn the_gpu_stops_at_the_most_reads_too() {
        let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, 64, 64);
        let info = ClipInfo::try_new(shape, 3).expect("a valid clip");
        let paint = |at: revontulet_testkit::Position| {
            ((at.x * 7919 + at.y * 104_729 + at.x * at.y * 31) % 191) as f32 / 191.0
        };
        let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
        let made = clip.motion_blur(&fast(None, 3), &blur(2.0, 0.25));
        revontulet_testkit::check_gpu(&made.expect("valid"), 1e-4);
    }

    #[test]
    fn half_of_the_time_is_the_default() {
        let settings = BlurSettings::default();
        assert_eq!((settings.shutter, settings.step), (0.5, 1.0));
    }
}
