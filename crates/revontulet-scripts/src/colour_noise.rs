//! Removing noise from colours by comparing whole colours, not single planes. After `CCD` of
//! zsmooth (MIT, Austin Dworaczyk Wiltshire), which goes back to the Camcorder Color Denoiser by
//! Sergey Stolyarevsky.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::Read;
use revontulet_filters::ResizeKernel;

use crate::floats;

const NAME: &str = "remove_colour_noise";

/// Which places are compared, in samples of a picture 240 rows high.
const NEAR: [[f32; 2]; 4] = [[-4.0, -4.0], [4.0, -4.0], [-4.0, 4.0], [4.0, 4.0]];
const MIDDLE: [[f32; 2]; 8] = [
    [-8.0, -8.0],
    [0.0, -8.0],
    [8.0, -8.0],
    [-8.0, 0.0],
    [8.0, 0.0],
    [-8.0, 8.0],
    [0.0, 8.0],
    [8.0, 8.0],
];
const FAR: [[f32; 2]; 12] = [
    [-12.0, -12.0],
    [-4.0, -12.0],
    [4.0, -12.0],
    [12.0, -12.0],
    [-12.0, -4.0],
    [12.0, -4.0],
    [-12.0, 4.0],
    [12.0, 4.0],
    [-12.0, 12.0],
    [-4.0, 12.0],
    [4.0, 12.0],
    [12.0, 12.0],
];

/// More than sums of squares in floats are off, for each step of the threshold. Without it, a colour
/// at exactly the threshold would be mixed or not by chance.
const ROUNDING: f32 = 4e-5;

/// The rows of the pictures that the places above were made for.
const USUAL_ROWS: f32 = 240.0;

/// How much the frames before and after count in comparing, next to 1 for the current one. The
/// original takes the root of 1/2 and the sine of 3/4.
const WEIGHT_BEFORE: f32 = std::f32::consts::FRAC_1_SQRT_2;
const WEIGHT_AFTER: f32 = 0.681_638_8;

/// How [`remove_colour_noise`](crate::ScriptsExt::remove_colour_noise) works.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct ColourNoiseSettings {
    /// How far apart two colours may be to be mixed, from 0 to 255. 4 by default, which suits very
    /// weak noise. About 7 times the standard deviation of the noise, in steps of 8-bit video,
    /// removes most of it: 15 for noise of 2 steps, 40 for 6.
    ///
    /// It is not a difference in one plane. The squares of the differences in Y, U and V are added,
    /// the one in Y four times, and the sum has to be below a third of the square of this. So 25
    /// allows 14 steps in U alone, and 7 in Y alone. In RGB all planes count once.
    pub threshold: f32,
    /// How far from each sample to look. By default [`near`](PlacesToCompare::near) and
    /// [`middle`](PlacesToCompare::middle).
    pub places: PlacesToCompare,
    /// Moves the places apart, from 1 to 100. `None`, the default, takes the rows of the plane that
    /// is cleaned divided by 240, but at least 1.
    pub scale: Option<f32>,
    /// How many frames before and after to compare as well, 0 or 1. 0 by default. The place in all
    /// three frames is compared with the current sample, and the differences are averaged. Only
    /// samples of the current frame are mixed. That removes more noise where the picture stands
    /// still, but smears the edges of colours that move.
    pub frames: usize,
    /// A clip of the same format, size and length in which the colours are compared, such as one
    /// whose noise was removed by other means. That helps a lot, with a lower threshold. `None`,
    /// the default, is the clip itself. Samples of the clip that are no number spread to the ones
    /// around them if the guide has numbers there.
    pub guide: Option<Clip>,
}

/// Up to three rings of places around each sample. Distances are in samples of the whole picture with
/// a [`scale`](ColourNoiseSettings::scale) of 1. In colour planes of half the size they are half.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct PlacesToCompare {
    /// Four places about 6 samples away.
    pub near: bool,
    /// Eight places 8 to 11 samples away.
    pub middle: bool,
    /// Twelve places 13 to 17 samples away.
    pub far: bool,
}

impl Default for PlacesToCompare {
    fn default() -> Self {
        Self {
            near: true,
            middle: true,
            far: false,
        }
    }
}

impl Default for ColourNoiseSettings {
    fn default() -> Self {
        Self {
            threshold: 4.0,
            places: PlacesToCompare::default(),
            scale: None,
            frames: 0,
            guide: None,
        }
    }
}

fn invalid(argument: &'static str, reason: String) -> Error {
    Error::InvalidArgument {
        filter: NAME,
        argument,
        reason,
    }
}

impl ColourNoiseSettings {
    fn validate(&self, info: &ClipInfo) -> Result<()> {
        if !(0.0..=255.0).contains(&self.threshold) {
            let reason = format!("it is {}, but must be from 0 to 255", self.threshold);
            return Err(invalid("threshold", reason));
        }
        if let Some(scale) = self.scale
            && !(1.0..=100.0).contains(&scale)
        {
            let reason = format!("it is {scale}, but must be from 1 to 100");
            return Err(invalid("scale", reason));
        }
        // A formula can read 14 pictures: three planes for each frame, and one more.
        if self.frames > 1 {
            let reason = format!("it is {}, but must be 0 or 1", self.frames);
            return Err(invalid("frames", reason));
        }
        let PlacesToCompare { near, middle, far } = self.places;
        if !(near || middle || far) {
            return Err(invalid("places", "there are none".to_owned()));
        }
        if let Some(guide) = &self.guide {
            let found = guide.info();
            if found.shape() != info.shape() || found.frame_count != info.frame_count {
                let reason = "it needs the format, size and length of the clip".to_owned();
                return Err(invalid("guide", reason));
            }
        }
        Ok(())
    }
}

pub(crate) fn remove_colour_noise(clip: Clip, settings: &ColourNoiseSettings) -> Result<Clip> {
    let info = clip.info().clone();
    settings.validate(&info)?;
    let Some(size) = info.plane_size(1) else {
        return Err(Error::UnsupportedLayout {
            filter: NAME,
            found: info.layout,
        });
    };
    let scale = (size.height as f32 / USUAL_ROWS).max(1.0);
    let scale = settings.scale.unwrap_or(scale);
    let shrinks = [info.width / size.width, info.height / size.height];
    let places = places(settings.places, shrinks, scale);

    let guide = settings.guide.clone().unwrap_or_else(|| clip.clone());
    let is_rgb = info.layout == PlaneLayout::Rgb;
    let mut others = vec![guide.clone()];
    if Some(size) != info.plane_size(0) {
        // The brightness as large as the colours, in floats, as rounding it would change what is
        // alike.
        let brightness = floats::of(guide.plane(0)?)?;
        others.push(brightness.resize(size.width, size.height, ResizeKernel::Bilinear)?);
    }
    let brightness = others.len();

    let brightness_counts = if is_rgb { 1.0 } else { 4.0 };
    let difference = |frame: isize, [right, down]: [i32; 2]| {
        let planes = [(brightness, 0), (1, 1), (1, 2)].map(|(number, plane)| {
            let read = Read::clip(number).plane(plane);
            let there = Formula::from(read.later(frame).shifted(right, down));
            let change = there - Formula::from(read);
            &change * &change
        });
        let [brightness, u, v] = planes;
        brightness * brightness_counts + u + v
    };
    let limit = settings.threshold * settings.threshold / 3.0 - settings.threshold * ROUNDING;
    let made = |plane: usize| {
        let own = || Formula::from(Read::clip(0).plane(plane));
        let (mut sum, mut count) = (Formula::from(0.0), Formula::from(1.0));
        for &place in &places {
            let mut apart = difference(0, place);
            if settings.frames == 1 {
                let before = difference(-1, place) * WEIGHT_BEFORE;
                let after = difference(1, place) * WEIGHT_AFTER;
                apart = (apart + before + after) / 3.0;
            }
            let is_alike = apart.is_below(limit);
            let there = Formula::from(Read::clip(0).plane(plane).shifted(place[0], place[1]));
            sum = sum + is_alike.choose(there - own(), 0.0);
            count = count + is_alike.choose(1.0, 0.0);
        }
        Some(own() + sum / count)
    };
    let formulas = [is_rgb.then(|| made(0)).flatten(), made(1), made(2)];
    clip.calculate(others, &PlaneFormulas::new(formulas))
}

/// The places to compare, for planes that are smaller by `shrinks`.
fn places(rings: PlacesToCompare, shrinks: [usize; 2], scale: f32) -> Vec<[i32; 2]> {
    let mut all = Vec::new();
    for (is_used, ring) in [
        (rings.near, &NEAR[..]),
        (rings.middle, &MIDDLE[..]),
        (rings.far, &FAR[..]),
    ] {
        if is_used {
            all.extend(ring);
        }
    }
    let placed = |place: &[f32; 2]| {
        let [across, down] = [0, 1].map(|axis| place[axis] / shrinks[axis] as f32 * scale);
        [across.round() as i32, down.round() as i32]
    };
    all.iter().map(placed).collect()
}
