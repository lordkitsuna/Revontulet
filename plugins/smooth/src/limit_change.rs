//! Taking back what a filter changed too much. After `LimitFilter` of vszip (MIT).

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::Result;

use crate::near::Near;
use crate::point_filter;
use crate::point_filter::Margin;
use crate::point_filter::Parts;
use crate::point_filter::Rows;
use crate::point_filter::Rule;
use crate::point_filter::SourceFrame;

const NAME: &str = "limit_change";

/// How [`limit_change`](crate::SmoothExt::limit_change) works.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct LimitChangeSettings {
    /// Up to which change samples that got darker stay as filtered, in steps of 8-bit video from
    /// 0 to 255: `dark_thr`. 1 by default.
    pub darker: f32,
    /// The same for samples that got brighter: `bright_thr`. 1 by default.
    pub brighter: f32,
    /// How many times this change is taken back fully, from 1 to 65535: `elast`. Between both the
    /// two clips are mixed. 2 by default. 1 leaves nothing between, which can show as edges.
    pub softness: f32,
    /// What to measure the change against, if that is not the original: `ref`.
    pub measured_against: Option<Clip>,
}

impl Default for LimitChangeSettings {
    fn default() -> Self {
        Self {
            darker: 1.0,
            brighter: 1.0,
            softness: 2.0,
            measured_against: None,
        }
    }
}

struct LimitChange {
    /// In steps of the sample format.
    darker: f32,
    brighter: f32,
    softness: f32,
    /// The clip that the change is measured against.
    reference: usize,
}

pub(crate) fn limit_change(
    clip: Clip,
    original: Clip,
    settings: &LimitChangeSettings,
) -> Result<Clip> {
    for (argument, value, [least, most]) in [
        ("darker", settings.darker, [0.0, 255.0]),
        ("brighter", settings.brighter, [0.0, 255.0]),
        ("softness", settings.softness, [1.0, 65_535.0]),
    ] {
        if !(least..=most).contains(&value) {
            return Err(Error::InvalidArgument {
                filter: NAME,
                argument,
                reason: format!("it is {value}, but must be from {least} to {most}"),
            });
        }
    }
    // As the original has it for limited range: 4 in 10 bits, and not 1023/255.
    let step = match clip.info().sample.max_value() {
        Some(most) => (f32::from(most) + 1.0) / 256.0,
        None => 1.0 / 255.0,
    };
    let planes = clip.info().plane_count();
    let clips: Vec<Clip> = [clip, original]
        .into_iter()
        .chain(settings.measured_against.clone())
        .collect();
    let rule = || -> Box<dyn Rule> {
        Box::new(LimitChange {
            darker: settings.darker * step,
            brighter: settings.brighter * step,
            softness: settings.softness,
            reference: clips.len() - 1,
        })
    };
    let parts = Parts {
        name: NAME,
        others: &["original", "measured_against"],
        sources: (0..clips.len())
            .map(|input| SourceFrame { input, offset: 0 })
            .collect(),
        margin: Margin::default(),
        rows: Rows::Apart,
        rules: (0..planes).map(|_| Some(rule())).collect(),
    };
    point_filter::apply(clips, parts)
}

impl Rule for LimitChange {
    fn made(&self, near: &Near<'_>) -> f32 {
        let filtered = near.current();
        let original = near.at(1, 0, 0);
        let change = filtered - near.at(self.reference, 0, 0);
        let kept = if change > 0.0 {
            self.brighter
        } else {
            self.darker
        };
        let undone = kept * self.softness;
        let change = change.abs();
        if change <= kept {
            filtered
        } else if change >= undone {
            original
        } else {
            original + (filtered - original) * (undone - change) / (undone - kept)
        }
    }

    fn text(&self) -> String {
        format!(
            "
fn made(at: vec2<i32>) -> f32 {{
    let filtered = frame0(at);
    let original = frame1(at);
    let change = filtered - frame{reference}(at);
    let kept = select({darker:?}, {brighter:?}, change > 0.0);
    let undone = kept * {softness:?};
    if abs(change) <= kept {{ return filtered; }}
    if abs(change) >= undone {{ return original; }}
    return original + (filtered - original) * (undone - abs(change)) / (undone - kept);
}}
",
            reference = self.reference,
            darker = self.darker,
            brighter = self.brighter,
            softness = self.softness,
        )
    }
}
