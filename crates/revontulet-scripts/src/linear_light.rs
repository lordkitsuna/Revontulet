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

/// Soft, and without any ringing.
const HERMITE: ResizeKernel = ResizeKernel::Bicubic { b: 0.0, c: 0.0 };

/// White, as formulas see it.
const WHITE: f32 = 255.0;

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
    transfer: TransferFunction,
    range: ColourRange,
) -> Result<Clip> {
    let sample = clip.info().sample;
    let mut colour = ColourDescription::default();
    (colour.transfer, colour.range) = (transfer, range);
    check_colour("good_resize", sample, PlaneLayout::Grey, colour)?;
    // Brightness and colours take different ways, so both have to be stored alike before. This
    // changes nothing if they are.
    let mut stored = Conversion::default();
    stored.colour = colour;
    let clip = clip.convert(&stored)?;
    let has_colours = !matches!(clip.info().layout, PlaneLayout::Grey | PlaneLayout::Rgb);
    // Fails for sizes that cannot be made, so it comes first.
    let plain = clip.clone().resize(width, height, ResizeKernel::Spline36)?;
    let mut detail = if has_colours { clip.plane(0)? } else { clip };
    let info = detail.info();
    let sides = [
        (Sides::Width, width.div_ceil(info.width)),
        (Sides::Height, height.div_ceil(info.height)),
    ];
    for (sides, growth) in sides.into_iter().filter(|&(_, growth)| growth > 1) {
        let mut exact = Conversion::default();
        exact.sample = Some(SampleFormat::F32);
        let mut enlarge = EnlargeSettings::default();
        enlarge.times = growth.next_power_of_two().min(8);
        enlarge.sides = sides;
        enlarge.method = Enlarger::Nnedi3(strong_network());
        detail = detail.convert(&exact)?.enlarge(&enlarge)?;
    }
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

/// As vs-jetpack has it by default, and `good_resize`.
pub(crate) fn strong_network() -> Nnedi3Settings {
    let mut settings = Nnedi3Settings::default();
    settings.window = Window::W8H6;
    settings.neurons = Neurons::N256;
    settings.both_networks = true;
    settings.prescreen = Prescreen::Level2;
    settings
}
