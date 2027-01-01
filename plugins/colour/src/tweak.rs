//! Hue, saturation, brightness and contrast. After Tweak from adjust (WTFPL).

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::FrameProperties;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;

use crate::levels::Levels;
use crate::near::Near;
use crate::step_filter;
use crate::step_filter::Parts;
use crate::step_filter::Rule;
use crate::step_filter::Source;
use crate::step_filter::Step;
use crate::step_filter::Target;

const NAME: &str = "tweak";

/// How to change colours. The default changes nothing.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct TweakSettings {
    /// How far to turn all colours around the colour circle, in degrees from -360 to 360. 0 by
    /// default.
    pub hue: f32,
    /// How strong colours are, from 0 for none to 100. 1, the default, leaves them alone.
    pub saturation: f32,
    /// What to add, in steps of 8-bit video, from -255 to 255. 0 by default.
    pub brightness: f32,
    /// How far samples are from black, from 0 to 100. 1, the default, leaves them alone.
    pub contrast: f32,
    /// Holds changed planes to black and white, and U and V to the colours between. Otherwise
    /// samples of limited range may use the room beyond. Does nothing to floats, which are always
    /// held to that. On by default.
    pub holds_range: bool,
}

impl Default for TweakSettings {
    fn default() -> Self {
        Self {
            hue: 0.0,
            saturation: 1.0,
            brightness: 0.0,
            contrast: 1.0,
            holds_range: true,
        }
    }
}

/// `sample * scale + other * other_scale + offset`, held to a range. The numbers are
/// the offset and both ends of the range.
#[derive(Clone, Debug)]
struct Mix {
    levels: Levels,
    /// For source 0, the plane itself.
    scale: f32,
    /// For source 1, the other chroma plane. `None` for luma.
    other_scale: Option<f32>,
    settings: TweakSettings,
}

impl Rule for Mix {
    fn made(&self, near: &Near<'_>) -> f32 {
        let mut sum = near.at(0, 0, 0) * self.scale + near.numbers[0];
        if let Some(scale) = self.other_scale {
            sum += near.at(1, 0, 0) * scale;
        }
        sum.clamp(near.numbers[1], near.numbers[2])
    }

    fn number_count(&self) -> usize {
        3
    }

    fn numbers(&self, properties: &FrameProperties) -> Result<Vec<f32>> {
        let levels = self.levels.of(NAME, properties)?;
        let beyond = |least, most| {
            if levels.is_limited && !self.settings.holds_range {
                [0.0, self.levels.most()]
            } else {
                [least, most]
            }
        };
        let (offset, [least, most]) = if let Some(other_scale) = self.other_scale {
            let neutral = self.levels.neutral();
            let ends = beyond(neutral - levels.chroma_reach, neutral + levels.chroma_reach);
            (neutral * (1.0 - self.scale - other_scale), ends)
        } else {
            let added = self.settings.brightness * self.levels.step();
            let offset = levels.black * (1.0 - self.scale) + added;
            (offset, beyond(levels.black, levels.white))
        };
        Ok(vec![offset, least, most])
    }

    fn text(&self) -> String {
        let other = match self.other_scale {
            Some(scale) => format!("source1(at) * {scale:?}"),
            None => "0.0".to_owned(),
        };
        format!(
            "
fn pixel(at: vec2<i32>) -> f32 {{
    let sum = source0(at) * {:?} + number0() + {other};
    return clamp(sum, number1(), number2());
}}
",
            self.scale
        )
    }
}

pub(crate) fn tweak(clip: Clip, settings: &TweakSettings) -> Result<Clip> {
    let info = clip.info().clone();
    info.validate()?;
    let invalid = |argument, reason| Error::invalid_argument(NAME, argument, reason);
    if info.layout == PlaneLayout::Rgb {
        let reason = "it is RGB: convert it to YUV first".to_owned();
        return Err(invalid("clip", reason));
    }
    for (argument, value, least, most) in [
        ("hue", settings.hue, -360.0, 360.0),
        ("saturation", settings.saturation, 0.0, 100.0),
        ("brightness", settings.brightness, -255.0, 255.0),
        ("contrast", settings.contrast, 0.0, 100.0),
    ] {
        if !(least..=most).contains(&value) {
            let reason = format!("it is {value}, but must be from {least} to {most}");
            return Err(invalid(argument, reason));
        }
    }
    let levels = Levels::new(&info);
    let mix = |scale, other_scale| {
        Box::new(Mix {
            levels,
            scale,
            other_scale,
            settings: settings.clone(),
        })
    };
    let mut steps = Vec::with_capacity(3);
    if settings.brightness != 0.0 || settings.contrast != 1.0 {
        steps.push(Step {
            rule: mix(settings.contrast, None),
            sources: vec![Source::Plane(0)],
            target: Target::Plane(0),
        });
    }
    if info.plane_count() == 3 && (settings.hue != 0.0 || settings.saturation != 1.0) {
        let (sine, cosine) = settings.hue.to_radians().sin_cos();
        let (along, across) = (cosine * settings.saturation, sine * settings.saturation);
        for (plane, other, across) in [(1, 2, across), (2, 1, -across)] {
            steps.push(Step {
                rule: mix(along, Some(across)),
                sources: vec![Source::Plane(plane), Source::Plane(other)],
                target: Target::Plane(plane),
            });
        }
    }
    if steps.is_empty() {
        return Ok(clip);
    }
    let parts = Parts {
        name: NAME,
        output: info,
        relabel: |_| {},
        refuses_interlaced: false,
        scratch: Vec::new(),
        steps,
    };
    Ok(step_filter::apply(clip, parts))
}
