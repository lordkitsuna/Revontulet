//! The two Retinex filters and their settings.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;

use super::builder::Builder;
use crate::levels::Levels;
use crate::recolour::Brightness;
use crate::recolour::Followed;
use crate::recolour::Light;
use crate::recolour::Restored;
use crate::recolour::Written;
use crate::step_filter::Source;
use crate::step_filter::Target;

const NAME: &str = "retinex";
const NAME_RGB: &str = "retinex_rgb";

/// How to compare places with their surroundings.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct RetinexSettings {
    /// The sizes of the surroundings: standard deviations in samples, from 0.5 to 1000. From 1 to 8
    /// of them. Small ones bring out details, large ones keep the mood. 25, 80 and 250 by default.
    pub sizes: Vec<f32>,
    /// The part of all samples that becomes black, from 0 to 0.4. 0.001 by default.
    pub cut_dark: f32,
    /// The part of all samples that becomes white, from 0 to 0.4. 0.001 by default.
    pub cut_bright: f32,
    /// How much U and V are kept from getting too strong, from 1 for not at all to 100. 1.2 by
    /// default.
    pub chroma_protect: f32,
}

impl Default for RetinexSettings {
    fn default() -> Self {
        Self {
            sizes: vec![25.0, 80.0, 250.0],
            cut_dark: 0.001,
            cut_bright: 0.001,
            chroma_protect: 1.2,
        }
    }
}

/// How [`retinex_rgb`](crate::ColourExt::retinex_rgb) compares places with their surroundings.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct RetinexRgbSettings {
    /// The same as for [`RetinexSettings::sizes`].
    pub sizes: Vec<f32>,
    /// The part of all samples that becomes black, from 0 to 0.4. 0.001 by default.
    pub cut_dark: f32,
    /// The part of all samples that becomes white, from 0 to 0.4. 0.001 by default.
    pub cut_bright: f32,
    /// How much to bring back of the colour that is lost, from 0.1 to 10000. 125 by default.
    pub restore: f32,
}

impl Default for RetinexRgbSettings {
    fn default() -> Self {
        let RetinexSettings {
            sizes,
            cut_dark,
            cut_bright,
            ..
        } = RetinexSettings::default();
        Self {
            sizes,
            cut_dark,
            cut_bright,
            restore: 125.0,
        }
    }
}

impl RetinexSettings {
    fn check(&self, filter: &'static str, info: &ClipInfo) -> Result<()> {
        info.validate()?;
        let invalid = |argument, reason| Err(Error::invalid_argument(filter, argument, reason));
        if matches!(info.layout, PlaneLayout::Yuv420 | PlaneLayout::Yuv422) {
            let reason = "its U and V have other sizes: convert it to 4:4:4 first";
            return invalid("clip", reason.to_owned());
        }
        if self.sizes.is_empty() || self.sizes.len() > 8 {
            let reason = format!("there are {}, but must be from 1 to 8", self.sizes.len());
            return invalid("sizes", reason);
        }
        let sizes = self.sizes.iter().map(|&size| ("sizes", size, 0.5, 1000.0));
        let others = [
            ("cut_dark", self.cut_dark, 0.0, 0.4),
            ("cut_bright", self.cut_bright, 0.0, 0.4),
            ("chroma_protect", self.chroma_protect, 1.0, 100.0),
        ];
        for (argument, value, least, most) in sizes.chain(others) {
            if !(least..=most).contains(&value) {
                let reason = format!("{value} is not from {least} to {most}");
                return invalid(argument, reason);
            }
        }
        Ok(())
    }
}

pub(crate) fn retinex(clip: Clip, settings: &RetinexSettings) -> Result<Clip> {
    let info = clip.info().clone();
    settings.check(NAME, &info)?;
    let levels = Levels::new(&info);
    let is_rgb = info.layout == PlaneLayout::Rgb;
    let mut builder = Builder::new(&info, settings);
    let (light, sources) = if is_rgb {
        (Light::Colours(3), (0..3).map(Source::Plane).collect())
    } else {
        let (lowest, highest) = builder.add_extremes(Source::Plane(0));
        (Light::Luma, vec![Source::Plane(0), lowest, highest])
    };
    let rule = Brightness {
        filter: NAME,
        levels,
        light,
    };
    let before = builder.add_whole(Box::new(rule), sources);
    let compared = builder.add_comparison(before);
    let after = builder.add_balance(compared, before);
    let first_colour = if is_rgb {
        0
    } else {
        let rule = Written {
            filter: NAME,
            levels,
        };
        builder.add(Box::new(rule), vec![after], Target::Plane(0));
        1
    };
    let colours = first_colour..info.plane_count();
    for plane in colours.clone() {
        let mut sources = vec![before, after, Source::Plane(plane)];
        sources.extend(colours.clone().map(Source::Plane));
        let rule = Followed {
            filter: NAME,
            levels,
            planes: colours.len(),
            chroma_protect: settings.chroma_protect,
        };
        builder.add(Box::new(rule), sources, Target::Plane(plane));
    }
    Ok(builder.apply(NAME, clip))
}

pub(crate) fn retinex_rgb(clip: Clip, settings: &RetinexRgbSettings) -> Result<Clip> {
    let info = clip.info().clone();
    let restore = settings.restore;
    let compared = RetinexSettings {
        sizes: settings.sizes.clone(),
        cut_dark: settings.cut_dark,
        cut_bright: settings.cut_bright,
        ..RetinexSettings::default()
    };
    compared.check(NAME_RGB, &info)?;
    let invalid = |argument, reason| Err(Error::invalid_argument(NAME_RGB, argument, reason));
    if info.layout != PlaneLayout::Rgb {
        return invalid("clip", "it is not RGB: convert it first".to_owned());
    }
    if !(0.1..=10_000.0).contains(&restore) {
        let reason = format!("it is {restore}, but must be from 0.1 to 10000");
        return invalid("restore", reason);
    }
    let levels = Levels::new(&info);
    let written = Written {
        filter: NAME_RGB,
        levels,
    };
    let mut builder = Builder::new(&info, &compared);
    for plane in 0..3 {
        let source = Source::Plane(plane);
        let rule = Brightness {
            filter: NAME_RGB,
            levels,
            light: Light::Colours(1),
        };
        let before = builder.add_whole(Box::new(rule), vec![source]);
        let compared = builder.add_comparison(before);
        let mut sources = vec![compared, source];
        sources.extend((0..3).map(Source::Plane));
        let restored = builder.add_whole(Box::new(Restored(restore)), sources);
        let after = builder.add_balance(restored, before);
        builder.add(Box::new(written), vec![after], Target::Plane(plane));
    }
    Ok(builder.apply(NAME_RGB, clip))
}
