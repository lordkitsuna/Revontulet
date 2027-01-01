//! Showing motion as a picture.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameMut;
use revontulet_api::FrameShape;
use revontulet_api::GpuFilter;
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

use super::samples::Number;
use super::spread;
use super::spread::Spread;
use crate::Motion;
use crate::blocks::Blocks;
use crate::motion::NOTHING_THERE;

const NAME: &str = "motion_mask";

/// What [`motion_mask`](crate::MotionExt::motion_mask) shows.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct MotionMaskSettings {
    /// `Length(100.0)` by default.
    pub kind: MotionMaskKind,
    /// The motion to which frame, counted from this one. -1, the default, is the one before.
    pub offset: isize,
    /// A curve: below 1 small numbers get brighter, and above 1 darker. From 0.01 to 100, and
    /// 1 by default.
    pub gamma: f32,
    /// How bright the mask is if the other frame shows another scene or is not there, from 0
    /// to 1. 0 by default. [`MotionMaskKind::OtherScene`] does not use it.
    pub other_scene: f32,
}

/// A kind of mask. The numbers say what gives white, from 0.001 to 100000. Nothing gives
/// black.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum MotionMaskKind {
    /// How far things move, in samples.
    Length(f32),
    /// How much blocks differ from where they were found. This is a sum over 64 samples of all
    /// planes, in steps of 8-bit video.
    Difference(f32),
    /// Where things come together on the way to the other frame, so that one covers the other.
    /// With a later frame, that is what gets covered next. With an earlier one, it is what has
    /// just been uncovered. The number is by how much they come together, as a share of the way
    /// from one block to the next.
    Covered(f32),
    /// All white if the other frame shows another scene or is not there, and else black.
    OtherScene,
}

impl Default for MotionMaskSettings {
    fn default() -> Self {
        Self {
            kind: MotionMaskKind::Length(100.0),
            offset: -1,
            gamma: 1.0,
            other_scene: 0.0,
        }
    }
}

impl MotionMaskSettings {
    fn validate(&self) -> Result<()> {
        let check = |argument, is_valid: bool, reason: &str| {
            if is_valid {
                return Ok(());
            }
            Err(Error::invalid_argument(NAME, argument, reason))
        };
        let is_valid = match self.kind {
            MotionMaskKind::Length(white)
            | MotionMaskKind::Difference(white)
            | MotionMaskKind::Covered(white) => (0.001..=100_000.0).contains(&white),
            MotionMaskKind::OtherScene => true,
        };
        check("kind", is_valid, "its number must be from 0.001 to 100000")?;
        let is_valid = (0.01..=100.0).contains(&self.gamma);
        check("gamma", is_valid, "it must be from 0.01 to 100")?;
        let is_valid = (0.0..=1.0).contains(&self.other_scene);
        check("other_scene", is_valid, "it must be from 0 to 1")
    }

    /// The brightness for another scene.
    fn missing(&self) -> f32 {
        if self.kind == MotionMaskKind::OtherScene {
            1.0
        } else {
            self.other_scene
        }
    }
}

/// Input 0 is the clip, and 1 the vectors.
struct Mask {
    info: ClipInfo,
    settings: MotionMaskSettings,
    blocks: Blocks,
    sides: [Spread; 2],
    level: GpuShader,
    enlarged: GpuShader,
}

pub(crate) fn motion_mask(
    clip: Clip,
    motion: &Motion,
    settings: &MotionMaskSettings,
) -> Result<Clip> {
    settings.validate()?;
    motion.check(&clip, NAME, "motion")?;
    let field = motion.field(settings.offset, NAME)?;
    let input = clip.info();
    let shape = FrameShape::new(input.sample, PlaneLayout::Grey, input.width, input.height);
    let mut info = ClipInfo::try_new(shape, input.frame_count)?;
    info.frame_rate = input.frame_rate;
    let sides = Spread::both(&motion.blocks, [1, 1]);
    let filter = Mask {
        level: level_shader(settings, &motion.blocks),
        enlarged: enlarged_shader(&sides, info.sample),
        sides,
        settings: settings.clone(),
        blocks: motion.blocks.clone(),
        info,
    };
    Ok(Clip::from_filter(vec![clip, field.vectors.clone()], filter))
}

impl Mask {
    /// How bright each block is, from 0 to 1.
    fn levels(&self, vectors: &Frame) -> Result<Vec<f32>> {
        let plane = |plane| -> Result<Vec<f32>> {
            Ok(vectors.rows::<f32>(plane)?.flatten().copied().collect())
        };
        let (right, down, differences) = (plane(0)?, plane(1)?, plane(2)?);
        let (across, count) = (self.blocks.across, self.blocks.across * self.blocks.down);
        let level = |at: usize| {
            if differences[at] >= NOTHING_THERE {
                return self.settings.missing();
            }
            let part = match self.settings.kind {
                MotionMaskKind::Length(white) => {
                    let length = (right[at] * right[at] + down[at] * down[at]).sqrt();
                    length * (0.25 / white)
                }
                MotionMaskKind::Difference(white) => differences[at] * (1.0 / white),
                MotionMaskKind::Covered(white) => {
                    let column = at % across;
                    let left = if column > 0 { at - 1 } else { at };
                    let next = if column + 1 < across { at + 1 } else { at };
                    let above = if at >= across { at - across } else { at };
                    let below = if at + across < count { at + across } else { at };
                    let nearer = (right[left] - right[at]).max(right[at] - right[next]);
                    let nearer = nearer.max(down[above] - down[at]);
                    let nearer = nearer.max(down[at] - down[below]);
                    nearer.max(0.0) * (0.25 / (white * self.blocks.step as f32))
                }
                MotionMaskKind::OtherScene => 0.0,
            };
            if self.settings.gamma == 1.0 {
                part.min(1.0)
            } else {
                part.min(1.0).powf(self.settings.gamma)
            }
        };
        Ok((0..count).map(level).collect())
    }

    fn enlarge<T: Number>(&self, levels: &[f32], output: &mut FrameMut) -> Result<()> {
        let most = self.info.sample.max_value().map_or(1.0, f32::from);
        let [across, down] = self.sides;
        let scale = 1.0 / (across.parts() * across.parts()) as f32;
        for (y, row) in output.rows_mut::<T>(0)?.enumerate() {
            let rows = down.at(y);
            let [first, second] = [rows.first, rows.second].map(|row| {
                let start = row * self.blocks.across;
                &levels[start..][..self.blocks.across]
            });
            let low = (down.parts() - rows.part) as f32;
            for (x, to) in row.iter_mut().enumerate() {
                let columns = across.at(x);
                let left = (across.parts() - columns.part) as f32;
                let mix = |row: &[f32]| {
                    row[columns.first] * left + row[columns.second] * columns.part as f32
                };
                let sum = mix(first) * low + mix(second) * rows.part as f32;
                *to = T::from_float(sum * scale * most, most);
            }
        }
        Ok(())
    }
}

impl Filter for Mask {
    fn name(&self) -> &'static str {
        NAME
    }

    fn output(&self) -> &ClipInfo {
        &self.info
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(0, n);
        requests.frame(1, n);
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let levels = self.levels(inputs.get(1, n)?)?;
        let mut output = context.new_frame();
        *output.properties_mut() = inputs.get(0, n)?.properties().clone();
        match self.info.sample {
            SampleFormat::U8 => self.enlarge::<u8>(&levels, &mut output)?,
            SampleFormat::F32 => self.enlarge::<f32>(&levels, &mut output)?,
            _ => self.enlarge::<u16>(&levels, &mut output)?,
        }
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for Mask {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let vectors = inputs.get(1, n)?;
        let mut work = GpuWork::new(inputs.get(0, n)?.properties().clone());
        let levels = work.scratch(self.blocks.across, self.blocks.down);
        let pass = GpuPass::new(&self.level, &levels)
            .read(&vectors.plane(0))
            .read(&vectors.plane(1))
            .read(&vectors.plane(2));
        work.run(pass);
        work.run(GpuPass::new(&self.enlarged, &GpuWork::output(0)).read(&levels));
        Ok(work)
    }
}

/// As `Mask::levels`.
fn level_shader(settings: &MotionMaskSettings, blocks: &Blocks) -> GpuShader {
    let part = match settings.kind {
        MotionMaskKind::Length(white) => {
            let scale = 0.25 / white;
            format!("sqrt(right(at) * right(at) + down(at) * down(at)) * {scale:?}")
        }
        MotionMaskKind::Difference(white) => format!("difference(at) * {:?}", 1.0 / white),
        MotionMaskKind::Covered(white) => {
            let scale = 0.25 / (white * blocks.step as f32);
            format!("nearer(at) * {scale:?}")
        }
        MotionMaskKind::OtherScene => "0.0".to_owned(),
    };
    let level = if settings.gamma == 1.0 {
        "part".to_owned()
    } else {
        // The power of 0 is not certain on every GPU.
        format!("select(0.0, pow(part, {:?}), part > 0.0)", settings.gamma)
    };
    let missing = settings.missing();
    let text = format!(
        "
// Reading beyond the last block gives that one again, so nothing gets nearer there.
fn nearer(at: vec2<i32>) -> f32 {{
    let x = max(right(at - vec2(1, 0)) - right(at), right(at) - right(at + vec2(1, 0)));
    let y = max(down(at - vec2(0, 1)) - down(at), down(at) - down(at + vec2(0, 1)));
    return max(max(x, y), 0.0);
}}
fn pixel(at: vec2<i32>) -> f32 {{
    if difference(at) >= {NOTHING_THERE:?} {{ return {missing:?}; }}
    let part = min({part}, 1.0);
    return {level};
}}
"
    );
    GpuShader::new(text)
        .source("right")
        .source("down")
        .source("difference")
}

/// As `Mask::enlarge`.
fn enlarged_shader(sides: &[Spread; 2], sample: SampleFormat) -> GpuShader {
    let most = sample.max_value().map_or(1.0, f32::from);
    let spread = spread::text(sides);
    let scale = 1.0 / (sides[0].parts() * sides[0].parts()) as f32;
    let text = format!(
        "
{spread}
fn pixel(at: vec2<i32>) -> f32 {{
    let block = spread_block(at);
    let part = vec2<f32>(spread_part(at));
    let rest = f32(PARTS) - part;
    let above = level(block) * rest.x + level(block + vec2(1, 0)) * part.x;
    let below = level(block + vec2(0, 1)) * rest.x + level(block + vec2(1, 1)) * part.x;
    return (above * rest.y + below * part.y) * {scale:?} * {most:?};
}}
"
    );
    GpuShader::new(text).source("level")
}

#[cfg(test)]
mod tests {
    use revontulet_api::FrameProperties;
    use revontulet_api::Rational;

    use super::*;

    /// The first sample of a mask of blocks of 16 samples that share 8. Those in the first
    /// two columns move by 4 samples to the right, and the others stay.
    fn first_sample(settings: &MotionMaskSettings, difference: f32) -> f32 {
        let blocks = Blocks::new(16, 8, 48, 32);
        let motion = Motion::painted(blocks, [48, 32], 1, move |_, at| match at.plane {
            0 if at.x < 2 => 16.0,
            2 => difference,
            _ => 0.0,
        });
        let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, 48, 32);
        let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
        let clip = revontulet_testkit::generated_clip(info);
        let made = motion_mask(clip, &motion, settings).expect("valid");
        revontulet_testkit::check_gpu(&made, 1e-4);
        let frame = revontulet_testkit::render_frame(&made, 0).expect("it renders");
        // In the middle of the second block, where that counts almost alone.
        let row = frame.rows::<f32>(0).expect("floats").next().expect("a row");
        f32::midpoint(row[15], row[16])
    }

    #[test]
    fn numbers_say_what_gives_white() {
        for (kind, gamma, expected) in [
            (MotionMaskKind::Length(8.0), 1.0, 0.5),
            (MotionMaskKind::Length(8.0), 2.0, 0.25),
            // White is the most, whatever the curve.
            (MotionMaskKind::Length(1.0), 0.5, 1.0),
            (MotionMaskKind::Difference(400.0), 1.0, 0.25),
            // Four samples of the eight between blocks.
            (MotionMaskKind::Covered(1.0), 1.0, 0.5),
        ] {
            let settings = MotionMaskSettings {
                kind,
                gamma,
                ..MotionMaskSettings::default()
            };
            let found = first_sample(&settings, 100.0);
            // The next block has another number for some, and counts a 32nd.
            assert!((found - expected).abs() < 0.04, "{settings:?}: {found}");
        }
    }

    #[test]
    fn the_curve_leaves_other_scenes_alone() {
        let settings = MotionMaskSettings {
            other_scene: 0.4,
            gamma: 2.0,
            ..MotionMaskSettings::default()
        };
        let found = first_sample(&settings, NOTHING_THERE);
        assert!((found - 0.4).abs() < 1e-5, "{found}");
    }

    #[test]
    fn a_mask_keeps_what_frames_state() {
        let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Yuv420, 32, 32);
        let mut info = ClipInfo::try_new(shape, 1).expect("a valid clip");
        info.frame_rate = Some(Rational::new(25, 1));
        let mut stated = FrameProperties::default();
        stated.timestamp = Some(Rational::new(7, 25));
        let clip = revontulet_testkit::painted_clip(info, stated.clone(), |_| 0.0);
        let blocks = Blocks::new(8, 4, 32, 32);
        let motion = Motion::painted(blocks, [32, 32], 1, |_, _| 0.0);
        let made = motion_mask(clip, &motion, &MotionMaskSettings::default()).expect("valid");
        assert_eq!(made.info().frame_rate, Some(Rational::new(25, 1)));
        let frame = revontulet_testkit::render_frame(&made, 0).expect("it renders");
        assert_eq!(frame.properties(), &stated);
        revontulet_testkit::check_gpu(&made, 0.0);
    }

    #[test]
    fn the_defaults_are_those_of_the_original() {
        let settings = MotionMaskSettings::default();
        assert_eq!(settings.kind, MotionMaskKind::Length(100.0));
        assert_eq!((settings.offset, settings.gamma), (-1, 1.0));
        assert_eq!(settings.other_scene, 0.0);
    }
}
