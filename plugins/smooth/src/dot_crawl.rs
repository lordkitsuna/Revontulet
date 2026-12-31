//! Removing dot crawl. After Checkmate by prunedtree and Victor Efimov (MIT), in the version of
//! vszip (MIT, Julek).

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

const NAME: &str = "remove_dot_crawl";

/// The frames in the order of the sources, after the current one.
const BEFORE: usize = 1;
const AFTER: usize = 2;
const TWO_BEFORE: usize = 3;
const TWO_AFTER: usize = 4;

/// How `remove_dot_crawl` works. Numbers are in steps of 8-bit video.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct DotCrawlSettings {
    /// Up to which difference another frame counts fully, from 0 to 255. What is compared is four
    /// times the mean of three samples above each other, in which the dots cancel out: 12, the
    /// default, allows 3 steps. Too high a value leaves trails.
    pub threshold: f32,
    /// How far beyond `threshold` other frames count less and less, from 1 to 255. 12 by default.
    /// What they count less, smoothing in the frame itself counts more.
    pub fade: f32,
    /// Mixes frames also where noise is above `threshold`. It takes that the frames before and after
    /// differ by less than this from each other, and those two away from the current one. From 0
    /// to 255. 0, the default, turns it off. 10 is a good start.
    pub still_threshold: f32,
    /// Whether to filter U and V too, which removes some of the rainbows that come along with dot
    /// crawl. True by default.
    pub filters_chroma: bool,
}

impl Default for DotCrawlSettings {
    fn default() -> Self {
        Self {
            threshold: 12.0,
            fade: 12.0,
            still_threshold: 0.0,
            filters_chroma: true,
        }
    }
}

struct RemoveDotCrawl {
    /// All in steps of the format.
    threshold: f32,
    fade: f32,
    still_threshold: f32,
}

pub(crate) fn remove_dot_crawl(clip: Clip, settings: &DotCrawlSettings) -> Result<Clip> {
    let limits = [
        ("threshold", settings.threshold, 0.0),
        ("fade", settings.fade, 1.0),
        ("still_threshold", settings.still_threshold, 0.0),
    ];
    for (argument, value, least) in limits {
        if !(least..=255.0).contains(&value) {
            return Err(Error::InvalidArgument {
                filter: NAME,
                argument,
                reason: format!("it is {value}, but must be from {least} to 255"),
            });
        }
    }
    let step = point_filter::step(clip.info().sample);
    let mut rules: Vec<Option<Box<dyn Rule>>> = Vec::new();
    for plane in 0..clip.info().plane_count() {
        if !settings.filters_chroma && point_filter::is_chroma(clip.info(), plane) {
            rules.push(None);
            continue;
        }
        rules.push(Some(Box::new(RemoveDotCrawl {
            threshold: settings.threshold * step,
            fade: settings.fade * step,
            still_threshold: settings.still_threshold * step,
        })));
    }
    let mut sources = vec![
        SourceFrame::CURRENT,
        SourceFrame::later(-1),
        SourceFrame::later(1),
    ];
    if settings.still_threshold > 0.0 {
        sources.extend([SourceFrame::later(-2), SourceFrame::later(2)]);
    }
    let parts = Parts {
        name: NAME,
        others: &[],
        sources,
        margin: Margin {
            columns: 0,
            rows: 2,
        },
        // The rows it reads are two away, so they are of the same field.
        rows: Rows::Apart,
        rules,
    };
    point_filter::apply(vec![clip], parts)
}

impl RemoveDotCrawl {
    /// How much another frame counts, up to a half.
    fn weight(&self, difference: f32) -> f32 {
        ((self.threshold + self.fade - difference.abs()) / self.fade).clamp(0.0, 1.0) * 0.5
    }
}

impl Rule for RemoveDotCrawl {
    fn made(&self, near: &Near<'_>) -> f32 {
        let value = near.current();
        let (before, after) = (near.at(BEFORE, 0, 0), near.at(AFTER, 0, 0));
        if self.still_threshold > 0.0 {
            let is_alike = |a: f32, b: f32| (a - b).abs() < self.still_threshold;
            if is_alike(before, after)
                && is_alike(near.at(TWO_BEFORE, 0, 0), value)
                && is_alike(near.at(TWO_AFTER, 0, 0), value)
            {
                return (before + value * 2.0 + after) / 4.0;
            }
        }
        // In NTSC, dots change from bright to dark every two rows, so they are not in this.
        let column = |source, right| {
            near.at(source, right, -2) + near.at(source, right, 0) * 2.0 + near.at(source, right, 2)
        };
        let middle = column(0, 0);
        let side = |right| near.at(0, right, 0) * 4.0 - column(0, right);
        let within = (middle * 2.0 + value * 12.0 + side(-2) + side(2)) / 20.0;
        let weight_before = self.weight(column(BEFORE, 0) - middle);
        let weight_after = self.weight(column(AFTER, 0) - middle);
        within * (1.0 - weight_before - weight_after)
            + (value + before) * 0.5 * weight_before
            + (value + after) * 0.5 * weight_after
    }

    fn text(&self) -> String {
        let column = |source: usize| {
            format!(
                "
fn column{source}(at: vec2<i32>) -> f32 {{
    return frame{source}(at + vec2(0, -2)) + frame{source}(at) * 2.0
        + frame{source}(at + vec2(0, 2));
}}
"
            )
        };
        let still = if self.still_threshold > 0.0 {
            format!(
                "
    let is_still = abs(before - after) < {limit:?}
        && abs(frame{TWO_BEFORE}(at) - value) < {limit:?}
        && abs(frame{TWO_AFTER}(at) - value) < {limit:?};
    if is_still {{ return (before + value * 2.0 + after) / 4.0; }}
",
                limit = self.still_threshold
            )
        } else {
            String::new()
        };
        format!(
            "
{}{}{}
fn weight(difference: f32) -> f32 {{
    return clamp(({:?} + {fade:?} - abs(difference)) / {fade:?}, 0.0, 1.0) * 0.5;
}}

fn side(at: vec2<i32>) -> f32 {{
    return frame0(at) * 4.0 - column0(at);
}}

fn made(at: vec2<i32>) -> f32 {{
    let value = frame0(at);
    let before = frame{BEFORE}(at);
    let after = frame{AFTER}(at);
{still}
    let middle = column0(at);
    let sides = side(at + vec2(-2, 0)) + side(at + vec2(2, 0));
    let within = (middle * 2.0 + value * 12.0 + sides) / 20.0;
    let weight_before = weight(column{BEFORE}(at) - middle);
    let weight_after = weight(column{AFTER}(at) - middle);
    return within * (1.0 - weight_before - weight_after)
        + (value + before) * 0.5 * weight_before
        + (value + after) * 0.5 * weight_after;
}}
",
            column(0),
            column(BEFORE),
            column(AFTER),
            self.threshold,
            fade = self.fade,
        )
    }
}
