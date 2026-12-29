//! Putting the steps of Retinex together.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::PlaneSize;

use super::filter::RetinexSettings;
use super::surroundings::Along;
use super::surroundings::Blur;
use super::surroundings::Compared;
use super::surroundings::Halved;
use super::surroundings::Shrunk;
use crate::balance::Balanced;
use crate::extremes;
use crate::extremes::Extreme;
use crate::percentile;
use crate::percentile::Counted;
use crate::percentile::End;
use crate::percentile::Found;
use crate::percentile::Summed;
use crate::step_filter;
use crate::step_filter::Parts;
use crate::step_filter::Rule;
use crate::step_filter::Source;
use crate::step_filter::Step;
use crate::step_filter::Target;

pub(super) struct Builder<'settings> {
    info: ClipInfo,
    settings: &'settings RetinexSettings,
    /// The size of all planes.
    whole: PlaneSize,
    scratch: Vec<PlaneSize>,
    steps: Vec<Step>,
}

impl<'settings> Builder<'settings> {
    pub(super) fn new(info: &ClipInfo, settings: &'settings RetinexSettings) -> Self {
        Self {
            info: info.clone(),
            settings,
            whole: info.plane_size(0).expect("every clip has a first plane"),
            scratch: Vec::new(),
            steps: Vec::new(),
        }
    }

    pub(super) fn add(&mut self, rule: Box<dyn Rule>, sources: Vec<Source>, target: Target) {
        self.steps.push(Step {
            rule,
            sources,
            target,
        });
    }

    /// Adds a step that makes a new picture of this size.
    fn add_made(&mut self, rule: Box<dyn Rule>, sources: Vec<Source>, size: PlaneSize) -> Source {
        let made = self.scratch.len();
        self.scratch.push(size);
        self.add(rule, sources, Target::Scratch(made));
        Source::Scratch(made)
    }

    /// The same for a picture as large as the planes.
    pub(super) fn add_whole(&mut self, rule: Box<dyn Rule>, sources: Vec<Source>) -> Source {
        self.add_made(rule, sources, self.whole)
    }

    /// The lowest and the highest sample of a picture as large as the planes.
    pub(super) fn add_extremes(&mut self, source: Source) -> (Source, Source) {
        let mut add = |extreme: Extreme| {
            let (mut source, mut size) = (source, self.whole);
            loop {
                size = extremes::blocks(size);
                source = self.add_made(Box::new(extreme), vec![source], size);
                if size.width == 1 && size.height == 1 {
                    return source;
                }
            }
        };
        (add(Extreme::Lowest), add(Extreme::Highest))
    }

    /// How much brighter each place is than its surroundings.
    pub(super) fn add_comparison(&mut self, source: Source) -> Source {
        let settings = self.settings;
        // The picture halved again and again.
        let mut halved = vec![(source, self.whole)];
        let mut sources = vec![source];
        let mut halvings = Vec::with_capacity(settings.sizes.len());
        for &size in &settings.sizes {
            let shrunk = Shrunk::new(size);
            while halved.len() <= shrunk.halvings {
                let (last, mut size) = halved[halved.len() - 1];
                size.width = size.width.div_ceil(2);
                size.height = size.height.div_ceil(2);
                halved.push((self.add_made(Box::new(Halved), vec![last], size), size));
            }
            let (mut blurred, size) = halved[shrunk.halvings];
            for along in [Along::Rows, Along::Columns] {
                let blur = Blur::new(along, shrunk.sigma);
                blurred = self.add_made(Box::new(blur), vec![blurred], size);
            }
            sources.push(blurred);
            halvings.push(shrunk.halvings);
        }
        self.add_whole(Box::new(Compared { halvings }), sources)
    }

    /// Stretches a picture from 0 to 1, and cuts off its ends. `instead` is used if
    /// nothing lies between the ends.
    pub(super) fn add_balance(&mut self, source: Source, instead: Source) -> Source {
        let (lowest, highest) = self.add_extremes(source);
        let mut sources = vec![source, lowest, highest];
        let cuts = self.settings.cut_dark > 0.0 || self.settings.cut_bright > 0.0;
        if cuts {
            let first = self.add_counts(0, sources.clone());
            for (end, part) in [
                (End::Dark, self.settings.cut_dark),
                (End::Bright, self.settings.cut_bright),
            ] {
                sources.push(self.add_cut(first, &[source, lowest, highest], end, part));
            }
        }
        sources.push(instead);
        self.add_whole(Box::new(Balanced { cuts }), sources)
    }

    /// Finds the bin at which this part of all samples is cut off.
    fn add_cut(&mut self, first: Source, picture: &[Source], end: End, part: f32) -> Source {
        let samples = self.whole.width as f64 * self.whole.height as f64;
        let most = (samples * f64::from(part)).round() as f32;
        let size = percentile::found_size(self.whole);
        let mut found = self.add_made(
            Box::new(Found {
                round: 0,
                end,
                most,
            }),
            vec![first],
            size,
        );
        for round in 1..percentile::ROUNDS {
            let mut sources = picture.to_vec();
            sources.push(found);
            let counts = self.add_counts(round, sources);
            let rule = Found { round, end, most };
            found = self.add_made(Box::new(rule), vec![counts, found], size);
        }
        found
    }

    /// Counts the samples in each of 16 bins.
    fn add_counts(&mut self, round: u32, sources: Vec<Source>) -> Source {
        let mut size = self.whole;
        size.width = percentile::DIGITS;
        let rows = self.add_made(Box::new(Counted { round }), sources, size);
        size.height = 1;
        self.add_made(Box::new(Summed), vec![rows], size)
    }

    pub(super) fn apply(self, name: &'static str, clip: Clip) -> Clip {
        let parts = Parts {
            name,
            output: self.info,
            relabel: |_| {},
            refuses_interlaced: true,
            scratch: self.scratch,
            steps: self.steps,
        };
        step_filter::apply(clip, parts)
    }
}
