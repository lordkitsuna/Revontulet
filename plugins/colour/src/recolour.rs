//! Between samples and the brightness that Retinex works on.

use revontulet_api::FrameProperties;
use revontulet_api::Result;

use crate::levels::Levels;
use crate::near::Near;
use crate::step_filter::Rule;

/// What a brightness is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Light {
    /// Source 0. Sources 1 and 2 are its lowest and highest sample: limited range is
    /// stretched between them.
    Luma,
    /// The mean of so many colours of full range.
    Colours(usize),
}

/// Brightness from 0 to 1.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Brightness {
    pub filter: &'static str,
    pub levels: Levels,
    pub light: Light,
}

impl Rule for Brightness {
    fn made(&self, near: &Near<'_>) -> f32 {
        let (mut black, mut reach) = (near.numbers[1], near.numbers[2]);
        let mut sum = near.at(0, 0, 0);
        match self.light {
            Light::Colours(count) => {
                for source in 1..count {
                    sum += near.at(source, 0, 0);
                }
                reach *= count as f32;
            }
            Light::Luma => {
                let (lowest, highest) = (near.sample(1, 0, 0), near.sample(2, 0, 0));
                if near.numbers[0] > 0.0 && highest > lowest {
                    (black, reach) = (lowest, highest - lowest);
                }
            }
        }
        ((sum - black) / reach).max(0.0)
    }

    fn number_count(&self) -> usize {
        3
    }

    fn numbers(&self, properties: &FrameProperties) -> Result<Vec<f32>> {
        let levels = self.levels.of(self.filter, properties)?;
        let is_limited = if levels.is_limited { 1.0 } else { 0.0 };
        Ok(vec![is_limited, levels.black, levels.white - levels.black])
    }

    fn text(&self) -> String {
        if let Light::Colours(count) = self.light {
            let sources: Vec<String> = (0..count).map(|n| format!("source{n}(at)")).collect();
            return format!(
                "
fn pixel(at: vec2<i32>) -> f32 {{
    return max(({} - number1()) / (number2() * {count}.0), 0.0);
}}
",
                sources.join(" + ")
            );
        }
        "
fn pixel(at: vec2<i32>) -> f32 {
    var black = number1();
    var reach = number2();
    let lowest = source1(vec2(0, 0));
    let highest = source2(vec2(0, 0));
    if number0() > 0.0 && highest > lowest {
        black = lowest;
        reach = highest - lowest;
    }
    return max((source0(at) - black) / reach, 0.0);
}
"
        .to_owned()
    }
}

/// Luma or a colour made of a brightness from 0 to 1.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Written {
    pub filter: &'static str,
    pub levels: Levels,
}

impl Rule for Written {
    fn made(&self, near: &Near<'_>) -> f32 {
        near.numbers[0] + near.at(0, 0, 0) * near.numbers[1]
    }

    fn number_count(&self) -> usize {
        2
    }

    fn numbers(&self, properties: &FrameProperties) -> Result<Vec<f32>> {
        let levels = self.levels.of(self.filter, properties)?;
        Ok(vec![levels.black, levels.white - levels.black])
    }

    fn text(&self) -> String {
        "
fn pixel(at: vec2<i32>) -> f32 {
    return number0() + source0(at) * number1();
}
"
        .to_owned()
    }
}

/// Darker places than this keep their colours. One step of 16-bit video is more.
const DARKEST: f32 = 1e-6;

/// Changes a colour as much as the brightness has changed. Sources are the brightness
/// before and after, the plane itself, and then all planes of colour.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Followed {
    pub filter: &'static str,
    pub levels: Levels,
    /// 3 for RGB, 2 for U and V.
    pub planes: usize,
    /// Above 1, colours follow less.
    pub chroma_protect: f32,
}

impl Followed {
    /// What to multiply the logarithm with, if colours follow less.
    fn protection(self) -> Option<f32> {
        (self.planes == 2 && self.chroma_protect > 1.0).then(|| 1.0 / self.chroma_protect.ln())
    }
}

impl Rule for Followed {
    fn made(&self, near: &Near<'_>) -> f32 {
        let (neutral, reach) = (near.numbers[0], near.numbers[1]);
        let (before, after) = (near.at(0, 0, 0), near.at(1, 0, 0));
        let mut gain = 1.0;
        if before > DARKEST {
            gain = after / before;
            if let Some(scale) = self.protection() {
                gain = (gain * (self.chroma_protect - 1.0) + 1.0).ln() * scale;
            }
        }
        let mut farthest: f32 = 0.0;
        for plane in 0..self.planes {
            farthest = farthest.max((near.at(3 + plane, 0, 0) - neutral).abs());
        }
        // The strongest colour ends at its limit, so that the hue stays.
        if farthest * gain > reach {
            gain = reach / farthest;
        }
        neutral + (near.at(2, 0, 0) - neutral) * gain
    }

    fn number_count(&self) -> usize {
        2
    }

    fn numbers(&self, properties: &FrameProperties) -> Result<Vec<f32>> {
        let levels = self.levels.of(self.filter, properties)?;
        Ok(if self.planes == 3 {
            vec![0.0, levels.white]
        } else {
            vec![self.levels.neutral(), levels.chroma_reach]
        })
    }

    fn text(&self) -> String {
        use std::fmt::Write;
        let gain = match self.protection() {
            Some(scale) => format!(
                "log(after / before * {:?} + 1.0) * {scale:?}",
                self.chroma_protect - 1.0
            ),
            None => "after / before".to_owned(),
        };
        let mut farthest = String::new();
        for plane in 0..self.planes {
            writeln!(
                farthest,
                "    farthest = max(farthest, abs(source{}(at) - neutral));",
                3 + plane
            )
            .expect("a string takes any text");
        }
        format!(
            "
fn pixel(at: vec2<i32>) -> f32 {{
    let neutral = number0();
    let reach = number1();
    let before = source0(at);
    let after = source1(at);
    var gain = 1.0;
    if before > {DARKEST:?} {{ gain = {gain}; }}
    var farthest = 0.0;
{farthest}
    if farthest * gain > reach {{ gain = reach / farthest; }}
    return neutral + (source2(at) - neutral) * gain;
}}
"
        )
    }
}

/// Brings back colour: source 0 counts more where its plane, source 1, is strong
/// among all three, which follow.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Restored(pub f32);

impl Rule for Restored {
    fn made(&self, near: &Near<'_>) -> f32 {
        let light = |source| near.at(source, 0, 0).max(0.0);
        let sum = light(2) + light(3) + light(4);
        if sum <= 0.0 {
            return 0.0;
        }
        near.at(0, 0, 0) * (light(1) * self.0 / sum + 1.0).ln()
    }

    fn text(&self) -> String {
        format!(
            "
fn pixel(at: vec2<i32>) -> f32 {{
    let sum = max(source2(at), 0.0) + max(source3(at), 0.0) + max(source4(at), 0.0);
    if sum <= 0.0 {{ return 0.0; }}
    return source0(at) * log(max(source1(at), 0.0) * {:?} / sum + 1.0);
}}
",
            self.0
        )
    }
}
