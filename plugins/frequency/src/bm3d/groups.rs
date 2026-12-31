//! The first filter: it finds groups of blocks and removes their noise.
//!
//! A plane of its output has two pictures below each other for each frame that it looked
//! at: the sums of all blocks that belong there, each multiplied by how much its group
//! counts, and the sums of these factors.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::GpuFilter;
use revontulet_api::GpuFrame;
use revontulet_api::GpuInputs;
use revontulet_api::GpuPicture;
use revontulet_api::GpuWork;
use revontulet_api::Inputs;
use revontulet_api::PlaneLayout;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::SampleFormat;

use super::cosines;
use super::cosines::Waves;
use super::group;
use super::grouping::Grouping;
use super::grouping::Removal;
use super::low_rank;
use super::matching;
use super::matching::Place;
use super::matching::Search;
use super::plane;
use super::plane::Levels;
use super::plane::Plane;
use super::settings::SIZE;
use super::shaders::Filtered;
use super::shaders::Shaders;
use crate::interlaced;

struct Groups {
    name: &'static str,
    output: ClipInfo,
    input: SampleFormat,
    /// 0 for planes that are not filtered.
    sigma: [f32; 3],
    step: usize,
    /// How many frames before and after to look at.
    reach: isize,
    search: Search,
    has_basic: bool,
    weakens_by_basic: bool,
    removal: Removal,
    shares_places: bool,
    waves: Waves,
    shaders: Shaders,
}

pub(crate) fn groups(clip: Clip, grouping: &Grouping) -> Result<Clip> {
    let settings = &grouping.settings;
    let input = clip.info().sample;
    let mut output = clip.info().clone();
    output.sample = SampleFormat::F32;
    output.height *= 2 * (2 * settings.frames + 1);
    output.validate()?;
    let waves = cosines::waves();
    let filter = Groups {
        name: grouping.name,
        output,
        input,
        sigma: std::array::from_fn(|plane| {
            if settings.filters(plane) {
                settings.sigma[plane]
            } else {
                0.0
            }
        }),
        step: settings.step,
        reach: isize::try_from(settings.frames).expect("there are few"),
        search: Search::new(grouping),
        has_basic: settings.basic.is_some(),
        weakens_by_basic: grouping.weakens_by_basic(),
        removal: grouping.removal,
        shares_places: settings.shares_places,
        waves,
        shaders: Shaders::new(grouping, &waves),
    };
    let mut inputs = vec![clip];
    inputs.extend(settings.basic.clone());
    Ok(Clip::from_filter(inputs, filter))
}

/// Whether two frames can help each other.
pub(crate) fn is_usable(nearby: &FrameProperties, current: &FrameProperties) -> bool {
    !interlaced::is_interlaced(nearby) && nearby.colour == current.colour
}

/// What the CPU adds the blocks to: the sums, and the sums of the factors, for each frame.
struct Sums {
    width: usize,
    frames: Vec<[Vec<f32>; 2]>,
}

impl Sums {
    fn add(&mut self, group: &group::Group, places: &[Place], weight: f32) {
        for (block, place) in group.as_chunks::<SIZE>().0.iter().zip(places) {
            let [sums, weights] = &mut self.frames[place.frame];
            for (y, numbers) in block.iter().enumerate() {
                let start = (place.y + y) * self.width + place.x;
                let sums = &mut sums[start..start + SIZE];
                let weights = &mut weights[start..start + SIZE];
                for ((sum, total), number) in sums.iter_mut().zip(weights).zip(numbers) {
                    *sum += number * weight;
                    *total += weight;
                }
            }
        }
    }
}

impl Groups {
    fn frame_count(&self) -> usize {
        self.search_frames().count()
    }

    fn search_frames(&self) -> impl Iterator<Item = isize> {
        -self.reach..=self.reach
    }

    /// The planes to filter together: each on its own, or all with the places of the first.
    fn sets(&self) -> Vec<Vec<usize>> {
        let filtered = (0..self.output.plane_count()).filter(|&plane| self.sigma[plane] > 0.0);
        if self.shares_places {
            vec![filtered.collect()]
        } else {
            filtered.map(|plane| vec![plane]).collect()
        }
    }

    /// Of one input: the frames to look at. The current one takes the place of those that
    /// are not `usable`.
    fn frames<'inputs>(
        &self,
        input: usize,
        n: usize,
        inputs: &'inputs Inputs,
    ) -> Result<Vec<&'inputs Frame>> {
        let clip_frame = inputs.get(0, n)?;
        let mut frames = Vec::with_capacity(self.frame_count());
        for offset in self.search_frames() {
            let nearby = inputs.get_clamped(0, n, offset)?;
            let is_usable = is_usable(nearby.properties(), clip_frame.properties());
            frames.push(inputs.get_clamped(input, n, if is_usable { offset } else { 0 })?);
        }
        Ok(frames)
    }

    /// What a sample without any signal is, in steps of 8-bit video.
    fn middle(&self, plane: usize) -> f32 {
        let is_colour = plane > 0 && self.output.layout != PlaneLayout::Rgb;
        if is_colour && self.input != SampleFormat::F32 {
            128.0
        } else {
            0.0
        }
    }

    fn planes(&self, frames: &[&Frame], plane: usize) -> Result<Vec<Plane>> {
        let planes = frames.iter();
        planes
            .map(|frame| Plane::read(frame, plane, self.input))
            .collect()
    }

    /// Filters these planes with the places of the first plane that `matched` has. Returns
    /// their sums.
    fn filter(
        &self,
        matched: &[Levels],
        set: &[usize],
        noisy: &[Vec<Plane>],
        basic: &[Vec<Plane>],
    ) -> Vec<Sums> {
        let (width, area) = (matched[0].width, matched[0].samples.len());
        let height = area / width;
        let mut sums = Vec::with_capacity(set.len());
        sums.resize_with(set.len(), || Sums {
            width,
            frames: vec![[vec![0.0; area], vec![0.0; area]]; matched.len()],
        });
        for row in 0..plane::block_count(height, self.step) {
            for column in 0..plane::block_count(width, self.step) {
                let own = Place {
                    x: plane::block_start(column, width, self.step),
                    y: plane::block_start(row, height, self.step),
                    frame: matched.len() / 2,
                };
                let places = matching::alike(matched, own, self.search);
                for (at, sums) in sums.iter_mut().enumerate() {
                    let sigma = self.sigma[set[at]];
                    let mut blocks = group::read(&noisy[at], &places);
                    let weight = if let Removal::LowRank(low_rank) = self.removal {
                        let limit = low_rank::limit(sigma);
                        low_rank::remove(&mut blocks, self.middle(set[at]), limit, low_rank)
                    } else if self.weakens_by_basic {
                        let mut basic = group::read(&basic[at], &places);
                        let noise = group::noise_power(sigma);
                        group::weaken(&self.waves, &mut blocks, &mut basic, noise)
                    } else {
                        group::remove_weak(&self.waves, &mut blocks, group::limit(sigma))
                    };
                    sums.add(&blocks, &places, weight);
                }
            }
        }
        sums
    }
}

impl Filter for Groups {
    fn name(&self) -> &'static str {
        self.name
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        for input in 0..=usize::from(self.has_basic) {
            for offset in self.search_frames() {
                requests.frame_clamped(input, n, offset);
            }
        }
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let current = inputs.get(0, n)?;
        let mut output = context.new_frame_like(current);
        if interlaced::is_interlaced(current.properties()) {
            // The next filter refuses it. The frames around it only leave it out.
            return Ok(output.finish());
        }
        let clip = self.frames(0, n, inputs)?;
        let basic = if self.has_basic {
            self.frames(1, n, inputs)?
        } else {
            Vec::new()
        };
        for set in self.sets() {
            let Some(&first) = set.first() else {
                continue;
            };
            let read = |frames: &[&Frame]| -> Result<Vec<Vec<Plane>>> {
                let planes = set.iter();
                planes.map(|&plane| self.planes(frames, plane)).collect()
            };
            let noisy = read(&clip)?;
            let basic_planes = if self.weakens_by_basic {
                read(&basic)?
            } else {
                Vec::new()
            };
            // The first plane finds the places, even if it is not filtered itself.
            let matched_frames = if self.has_basic { &basic } else { &clip };
            let matched = if self.shares_places { 0 } else { first };
            let matched = self.planes(matched_frames, matched)?;
            let matched: Vec<Levels> = matched.iter().map(Levels::new).collect();
            let sums = self.filter(&matched, &set, &noisy, &basic_planes);
            for (sums, &plane) in sums.iter().zip(&set) {
                let pictures = sums.frames.iter().flatten();
                let from = pictures.flat_map(|picture| picture.chunks_exact(sums.width));
                for (to, from) in output.rows_mut::<f32>(plane)?.zip(from) {
                    to.copy_from_slice(from);
                }
            }
        }
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for Groups {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let current = inputs.get(0, n)?;
        let mut work = GpuWork::new(current.properties().clone());
        let is_interlaced = interlaced::is_interlaced(current.properties());
        for plane in 0..self.output.plane_count() {
            if is_interlaced || self.sigma[plane] <= 0.0 {
                self.shaders.clear(&mut work, &GpuWork::output(plane));
            }
        }
        if is_interlaced {
            return Ok(work);
        }
        let mut clip = Vec::with_capacity(self.frame_count());
        let mut basic = Vec::with_capacity(self.frame_count());
        for offset in self.search_frames() {
            let nearby = inputs.get_clamped(0, n, offset)?;
            let is_usable = is_usable(nearby.properties(), current.properties());
            let offset = if is_usable { offset } else { 0 };
            clip.push(inputs.get_clamped(0, n, offset)?);
            if self.has_basic {
                basic.push(inputs.get_clamped(1, n, offset)?);
            }
        }
        let planes = |frames: &[GpuFrame], plane: usize| -> Vec<GpuPicture> {
            frames.iter().map(|frame| frame.plane(plane)).collect()
        };
        let mut scratch = None;
        for set in self.sets() {
            let Some(&first) = set.first() else {
                continue;
            };
            let mut size = self.output.plane_size(first).expect("the plane exists");
            size.height /= 2 * self.frame_count();
            let matched = if self.shares_places { 0 } else { first };
            let matched = planes(if self.has_basic { &basic } else { &clip }, matched);
            let mut filtered = Vec::with_capacity(set.len());
            for &plane in &set {
                filtered.push(Filtered {
                    noisy: planes(&clip, plane),
                    basic: self.weakens_by_basic.then(|| planes(&basic, plane)),
                    sigma: self.sigma[plane],
                    middle: self.middle(plane),
                    output: GpuWork::output(plane),
                });
            }
            let scale = plane::scale(self.input);
            self.shaders
                .filter(&mut work, &matched, &filtered, size, scale, &mut scratch);
        }
        Ok(work)
    }
}
