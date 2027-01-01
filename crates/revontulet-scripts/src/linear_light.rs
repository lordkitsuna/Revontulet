//! Filters on values proportional to light, after `LinearLight` of vs-jetpack, and a good way to
//! resize with that, after `good_resize` of soifunc.

use revontulet_api::ChromaLocation;
use revontulet_api::Clip;
use revontulet_api::ColourDescription;
use revontulet_api::ColourRange;
use revontulet_api::Error;
use revontulet_api::MatrixCoefficients;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;
use revontulet_api::SampleFormat;
use revontulet_api::TransferFunction;
use revontulet_doubling::DoublingExt;
use revontulet_doubling::EnlargeSettings;
use revontulet_doubling::Enlarger;
use revontulet_doubling::Neurons;
use revontulet_doubling::Nnedi3Settings;
use revontulet_doubling::Prescreen;
use revontulet_doubling::Sides;
use revontulet_doubling::Window;
use revontulet_filters::Conversion;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::ResizeKernel;

use crate::doubler::Doubler;

/// Soft, and without any ringing.
const HERMITE: ResizeKernel = ResizeKernel::Bicubic { b: 0.0, c: 0.0 };

/// White, as formulas see it.
const WHITE: f32 = 255.0;

/// For [`good_resize`](crate::ScriptsExt::good_resize).
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct GoodResizeSettings {
    /// The transfer function of the result. Take that of the frames, or the clip is converted.
    pub transfer: TransferFunction,
    /// The range of the result, which also is best that of the frames. Floats have none: use
    /// `Unspecified`.
    pub range: ColourRange,
    /// What enlarges the brightness before the last step. By default `nnedi3` with its strongest
    /// settings. [`Doubler::ArtCnn`] comes closer to the original, but does not take RGB.
    pub doubler: Doubler,
}

impl GoodResizeSettings {
    /// The defaults, for a result with this transfer function and range.
    #[must_use]
    pub fn new(transfer: TransferFunction, range: ColourRange) -> Self {
        Self {
            transfer,
            range,
            doubler: Doubler::AlongEdges(Enlarger::Nnedi3(strong_network())),
        }
    }
}

/// For [`in_linear_light`](crate::ScriptsExt::in_linear_light).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct LinearLightSettings {
    /// Bends the light so that dark and bright edges ring alike, which is good for enlarging and
    /// for sharp kernels. Light below black and above white is cut off then. `None` by default.
    pub sigmoid: Option<Sigmoid>,
}

/// The shape of an S that light is bent to.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Sigmoid {
    /// How steep it is, from 1 to 20. 6.5 by default.
    pub slope: f32,
    /// The light in the middle of it, from 0 to 1. 0.75 by default.
    pub centre: f32,
}

impl Default for Sigmoid {
    fn default() -> Self {
        Self {
            slope: 6.5,
            centre: 0.75,
        }
    }
}

impl Sigmoid {
    fn check(&self, filter: &'static str) -> Result<()> {
        let numbers = [
            ("slope", self.slope, [1.0, 20.0]),
            ("centre", self.centre, [0.0, 1.0]),
        ];
        for (argument, number, [least, most]) in numbers {
            if !(least..=most).contains(&number) {
                return Err(Error::InvalidArgument {
                    filter,
                    argument,
                    reason: format!("it is {number}, but must be from {least} to {most}"),
                });
            }
        }
        Ok(())
    }

    /// Where the curve is without light, how far it is from its top at white, and how much higher
    /// it is there than without light.
    fn ends(&self) -> [f32; 3] {
        let below = 1.0 / (1.0 + (self.slope * self.centre).exp());
        let above = 1.0 / (1.0 + (self.slope * (1.0 - self.centre)).exp());
        [below, above, 1.0 - above - below]
    }

    fn bent(&self) -> Formula {
        let [below, above, height] = self.ends();
        let light = (Formula::clip(0) / WHITE).clamp(0.0, 1.0);
        // 1 minus the lower part would lose all digits of a steep curve at white.
        let upper = (Formula::from(1.0) - &light) * height + above;
        let odds = upper / (light * height + below);
        (Formula::from(self.centre) - odds.ln() / self.slope) * WHITE
    }

    fn unbent(&self) -> Formula {
        let [below, _, height] = self.ends();
        let bent = (Formula::clip(0) / WHITE).clamp(0.0, 1.0);
        let power = ((Formula::from(self.centre) - bent) * self.slope).exp();
        (Formula::from(1.0) / (power + 1.0) - below) / height * WHITE
    }
}

pub(crate) fn in_linear_light(
    clip: Clip,
    colour: ColourDescription,
    settings: &LinearLightSettings,
    filter: impl FnOnce(Clip) -> Result<Clip>,
) -> Result<Clip> {
    let sample = clip.info().sample;
    filtered("in_linear_light", clip, sample, colour, settings, filter)
}

/// The result has samples of the format `sample`.
fn filtered(
    name: &'static str,
    clip: Clip,
    sample: SampleFormat,
    colour: ColourDescription,
    settings: &LinearLightSettings,
    filter: impl FnOnce(Clip) -> Result<Clip>,
) -> Result<Clip> {
    if let Some(sigmoid) = &settings.sigmoid {
        sigmoid.check(name)?;
    }
    let layout = clip.info().layout;
    let layout_within = match layout {
        PlaneLayout::Grey => PlaneLayout::Grey,
        PlaneLayout::Rgb | PlaneLayout::Yuv444 => PlaneLayout::Rgb,
        _ => {
            // The colours would be scaled twice.
            return Err(Error::UnsupportedLayout {
                filter: name,
                found: layout,
            });
        }
    };
    check_colour(name, sample, layout, colour)?;
    let mut to_light = Conversion::default();
    to_light.sample = Some(SampleFormat::F32);
    to_light.layout = Some(layout_within);
    to_light.colour.transfer = TransferFunction::Linear;
    let mut light = clip.convert(&to_light)?;
    if let Some(sigmoid) = &settings.sigmoid {
        light = light.calculate([], &PlaneFormulas::all(sigmoid.bent()))?;
    }
    let mut made = filter(light)?;
    if let Some(sigmoid) = &settings.sigmoid {
        made = made.calculate([], &PlaneFormulas::all(sigmoid.unbent()))?;
    }
    let mut from_light = Conversion::default();
    from_light.sample = Some(sample);
    from_light.layout = Some(layout);
    from_light.colour = colour;
    // Only smaller colour planes have one, and no layout here has those.
    from_light.colour.chroma_location = ChromaLocation::Unspecified;
    made.convert(&from_light)
}

fn check_colour(
    filter: &'static str,
    sample: SampleFormat,
    layout: PlaneLayout,
    colour: ColourDescription,
) -> Result<()> {
    let is_whole = sample != SampleFormat::F32;
    let missing = if colour.transfer == TransferFunction::Unspecified {
        "a transfer function"
    } else if is_whole && colour.range == ColourRange::Unspecified {
        "a range, as the result has whole numbers"
    } else if layout == PlaneLayout::Yuv444 && colour.matrix == MatrixCoefficients::Unspecified {
        "a matrix, as the result is YUV"
    } else {
        return Ok(());
    };
    Err(Error::InvalidArgument {
        filter,
        argument: "colour",
        reason: format!("it has to state {missing}"),
    })
}

pub(crate) fn good_resize(
    clip: Clip,
    width: usize,
    height: usize,
    settings: &GoodResizeSettings,
) -> Result<Clip> {
    let sample = clip.info().sample;
    let mut colour = ColourDescription::default();
    (colour.transfer, colour.range) = (settings.transfer, settings.range);
    check_colour("good_resize", sample, PlaneLayout::Grey, colour)?;
    // Brightness and colours take different ways, so both have to be stored alike before. This
    // changes nothing if they are.
    let mut stored = Conversion::default();
    stored.colour = colour;
    let clip = clip.convert(&stored)?;
    let has_colours = !matches!(clip.info().layout, PlaneLayout::Grey | PlaneLayout::Rgb);
    // Fails for sizes that cannot be made, so it comes first.
    let plain = clip.clone().resize(width, height, ResizeKernel::Spline36)?;
    let brightness = if has_colours { clip.plane(0)? } else { clip };
    let detail = enlarged(brightness, [width, height], settings)?;
    let settings = LinearLightSettings {
        sigmoid: Some(Sigmoid::default()),
    };
    let scaled = |light: Clip| light.resize(width, height, HERMITE);
    let detail = filtered("good_resize", detail, sample, colour, &settings, scaled)?;
    if has_colours {
        plain.calculate([detail], &PlaneFormulas::first(Formula::clip(1)))
    } else {
        Ok(detail)
    }
}

/// Makes a side that has to grow as long as needed, or longer, by doubling.
fn enlarged(
    clip: Clip,
    [width, height]: [usize; 2],
    settings: &GoodResizeSettings,
) -> Result<Clip> {
    let GoodResizeSettings {
        transfer, doubler, ..
    } = settings;
    let info = clip.info();
    let [wider, higher] = [width.div_ceil(info.width), height.div_ceil(info.height)];
    let times = |growth: usize| growth.next_power_of_two().min(8);
    if wider.max(higher) < 2 {
        return Ok(clip);
    }
    let mut exact = Conversion::default();
    exact.sample = Some(SampleFormat::F32);
    let clip = clip.convert(&exact)?;
    match doubler {
        Doubler::AlongEdges(method) => {
            let mut clip = clip;
            for (sides, growth) in [(Sides::Width, wider), (Sides::Height, higher)] {
                if growth > 1 {
                    let mut enlarge = EnlargeSettings::default();
                    enlarge.times = times(growth);
                    enlarge.sides = sides;
                    enlarge.method = method.clone();
                    clip = clip.enlarge(&enlarge)?;
                }
            }
            Ok(clip)
        }
        // It always doubles both.
        Doubler::ArtCnn(_) => {
            if *transfer == TransferFunction::Linear {
                return Err(Error::InvalidArgument {
                    filter: "good_resize",
                    argument: "transfer",
                    reason: "it is linear, but ArtCNN was trained with the curves of video"
                        .to_owned(),
                });
            }
            doubler.enlarged(clip, times(wider.max(higher)))
        }
    }
}

/// As vs-jetpack has it by default, and `good_resize`.
pub(crate) fn strong_network() -> Nnedi3Settings {
    let mut settings = Nnedi3Settings::default();
    settings.window = Window::W8H6;
    settings.neurons = Neurons::N256;
    settings.both_networks = true;
    settings.prescreen = Prescreen::Level2;
    settings
}
