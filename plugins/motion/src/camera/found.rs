//! The filter that finds the movement of the camera from that of the blocks.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameShape;
use revontulet_api::Inputs;
use revontulet_api::PlaneLayout;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::SampleFormat;

use super::exact;
use super::fit;
use super::fit::Movement;
use super::fit::Moving;
use super::settings::CameraMoves;
use super::settings::CameraSettings;
use super::slopes;
use super::slopes::CELL;
use crate::blocks::Blocks;
use crate::motion::Motion;
use crate::motion::NOTHING_THERE;

pub(super) const NAME: &str = "find_camera";

/// How many times to make the movement more exact.
const ROUNDS: usize = 2;

/// How the camera moves, to and from the frames around each frame. Any clip of the same size and
/// length can use it.
#[derive(Clone, Debug)]
pub struct Camera {
    /// The motion it was found from. Its fields hold the camera's numbers in place of vectors.
    pub(super) motion: Motion,
}

/// What each sample of a frame of numbers is.
pub(super) const RIGHT: usize = 0;
pub(super) const DOWN: usize = 1;
pub(super) const ALONG: usize = 2;
pub(super) const ACROSS: usize = 3;
/// 1, or 0 if the movement is not known.
pub(super) const IS_KNOWN: usize = 4;
pub(super) const NUMBERS: usize = 5;

pub(crate) fn find_camera(
    clip: &Clip,
    motion: &Motion,
    settings: &CameraSettings,
) -> Result<Camera> {
    if !(0.0..=1.0).contains(&settings.share) {
        return Err(Error::InvalidArgument {
            filter: NAME,
            argument: "share",
            reason: format!("it is {}, but must be from 0 to 1", settings.share),
        });
    }
    motion.check(clip, NAME, "motion")?;
    if clip.info().layout == PlaneLayout::Rgb {
        return Err(Error::UnsupportedLayout {
            filter: NAME,
            found: PlaneLayout::Rgb,
        });
    }
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, NUMBERS, 1);
    let info = ClipInfo::try_new(shape, motion.frame_count)?;
    let size = [motion.width, motion.height];
    let mut camera = Camera {
        motion: motion.clone(),
    };
    let slopes = slopes::of_frames(clip.clone())?;
    for field in &mut camera.motion.fields {
        let filter = Finder {
            info: info.clone(),
            blocks: motion.blocks.clone(),
            size,
            moves: settings.moves,
            share: settings.share,
        };
        field.vectors = Clip::from_filter(vec![field.vectors.clone(), slopes.clone()], filter);
    }
    for _ in 0..ROUNDS {
        for field in &mut camera.motion.fields {
            let sums = slopes::between_frames(clip.clone(), field.vectors.clone(), field.offset)?;
            let filter = Improver {
                info: info.clone(),
                size,
                moves: settings.moves,
            };
            field.vectors = Clip::from_filter(vec![field.vectors.clone(), sums], filter);
        }
    }
    Ok(camera)
}

pub(super) fn read(numbers: &Frame) -> Result<Option<Movement>> {
    let numbers: Vec<f32> = numbers.rows::<f32>(0)?.flatten().copied().collect();
    Ok((numbers[IS_KNOWN] != 0.0).then(|| Movement {
        shift: [numbers[RIGHT].into(), numbers[DOWN].into()],
        along: numbers[ALONG].into(),
        across: numbers[ACROSS].into(),
    }))
}

pub(super) fn written(movement: Option<Movement>, context: &RenderContext<'_>) -> Result<Frame> {
    let mut numbers = [0.0; NUMBERS];
    if let Some(movement) = movement {
        numbers[RIGHT] = movement.shift[0] as f32;
        numbers[DOWN] = movement.shift[1] as f32;
        numbers[ALONG] = movement.along as f32;
        numbers[ACROSS] = movement.across as f32;
        numbers[IS_KNOWN] = 1.0;
    }
    let mut output = context.new_frame();
    for row in output.rows_mut::<f32>(0)? {
        row.copy_from_slice(&numbers);
    }
    Ok(output.finish())
}

/// Input 0 is the vectors, and 1 the slopes of the clip. It works on the CPU, as shaders cannot add
/// up what is spread over a picture, and blocks are few compared with samples.
struct Finder {
    info: ClipInfo,
    blocks: Blocks,
    /// Of the clip that was searched.
    size: [usize; 2],
    moves: CameraMoves,
    share: f32,
}

impl Finder {
    /// The blocks that tell how they move, and that are in the picture as a whole if there are
    /// such.
    fn blocks(&self, vectors: &Frame, slopes: &[f32]) -> Result<Vec<Moving>> {
        let plane = |plane| -> Result<Vec<f32>> {
            Ok(vectors.rows::<f32>(plane)?.flatten().copied().collect())
        };
        let (right, down, differences) = (plane(0)?, plane(1)?, plane(2)?);
        let Blocks {
            size, step, across, ..
        } = self.blocks;
        let ends = |at: usize| [at % across, at / across].map(|block| block * step + size);
        let is_whole = |at: &usize| {
            let [right, bottom] = ends(*at);
            right <= self.size[0] && bottom <= self.size[1]
        };
        let is_there = |at: &usize| differences[*at] < NOTHING_THERE;
        let mut chosen: Vec<usize> = (0..right.len()).filter(is_whole).collect();
        if chosen.is_empty() {
            chosen = (0..right.len()).collect();
        }
        let textures = slopes::textures(slopes);
        let cells = slopes::cells(self.size);
        let is_textured = |at: &usize| {
            let cell = |side: usize| ((ends(*at)[side] - size / 2) / CELL).min(cells[side] - 1);
            textures[cell(1) * cells[0] + cell(0)].is_some()
        };
        let block = |at: usize| {
            let ends = ends(at);
            let place = |side: usize| (ends[side] as f64) - (size + self.size[side]) as f64 / 2.0;
            Moving {
                place: [place(0), place(1)],
                by: [right[at], down[at]].map(|by| f64::from(by) / 4.0),
            }
        };
        let chosen = chosen.into_iter().filter(is_there).filter(is_textured);
        Ok(chosen.map(block).collect())
    }
}

impl Filter for Finder {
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
        let slopes: Vec<f32> = inputs
            .get(1, n)?
            .rows::<f32>(0)?
            .flatten()
            .copied()
            .collect();
        let blocks = self.blocks(inputs.get(0, n)?, &slopes)?;
        written(fit::fit(&blocks, self.moves, self.share), context)
    }
}

/// Input 0 is the movement so far, and 1 the sums over the picture that it gives.
struct Improver {
    info: ClipInfo,
    size: [usize; 2],
    moves: CameraMoves,
}

impl Filter for Improver {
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
        let known = read(inputs.get(0, n)?)?;
        let sums: Vec<f32> = inputs
            .get(1, n)?
            .rows::<f32>(0)?
            .flatten()
            .copied()
            .collect();
        let better = known.map(|known| exact::exact(known, &sums, self.size, self.moves));
        written(better, context)
    }
}

#[cfg(test)]
mod tests {
    use revontulet_testkit::Position;

    use super::*;

    /// The camera for a clip whose blocks stand still and differ by so much from the next frame.
    fn is_known(difference: f32) -> bool {
        let blocks = Blocks::new(16, 0, 64, 64);
        let vectors = move |_, at: Position| if at.plane == 2 { difference } else { 0.0 };
        let motion = Motion::painted(blocks, [64, 64], 2, vectors);
        let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 64, 64);
        let info = ClipInfo::try_new(shape, 2).expect("a valid clip");
        let clip = revontulet_testkit::generated_clip(info);
        let camera = find_camera(&clip, &motion, &CameraSettings::default()).expect("valid");
        let numbers = camera
            .motion
            .field(1, NAME)
            .expect("it was searched")
            .vectors
            .clone();
        let numbers = revontulet_testkit::render_frame(&numbers, 0).expect("it renders");
        read(&numbers).expect("floats").is_some()
    }

    #[test]
    fn another_scene_tells_nothing() {
        assert!(is_known(900.0), "blocks can differ much");
        assert!(!is_known(NOTHING_THERE), "it is another scene");
    }
}
