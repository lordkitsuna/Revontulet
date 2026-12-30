//! The filter that runs a network.

use std::sync::Arc;

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::FieldOrder;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::GpuFilter;
use revontulet_api::GpuInputs;
use revontulet_api::GpuWork;
use revontulet_api::Inputs;
use revontulet_api::PlaneLayout;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::SampleFormat;
use revontulet_api::TransferFunction;

use crate::Weights;
use crate::network::Network;
use crate::network::Reason;
use crate::shaders::Ends;
use crate::shaders::LayerShaders;
use crate::shaders::PictureNeeds;
use crate::shaders::Pictures;
use crate::store;
use crate::tiles::Tiles;

const MOST_STRENGTH: f32 = 100.0;

/// The bytes of the largest picture between two passes. Larger ones would save a little work,
/// but take much memory. Vulkan only promises 128 MiB. The drivers of all desktop GPUs take 1 GiB
/// or more.
const LARGEST_PICTURE: usize = 512 << 20;

/// The most rows of such a picture. Vulkan only promises to run 65535 groups of 8 rows.
const MOST_ROWS: usize = 65_535 * 8;

/// The inputs' numbers.
const CLIP: usize = 0;
const WEIGHTS: usize = 1;

struct Denoised {
    name: &'static str,
    output: ClipInfo,
    network: Arc<Network>,
    /// For the network, so 1 is white.
    strength: f32,
    tiles: Tiles,
    ends: Ends,
    /// One for each layer.
    layers: Vec<LayerShaders>,
}

/// Makes a network from the weights, for a clip with that many planes.
type Make = fn(&Weights, usize) -> std::result::Result<Network, Reason>;

/// Which network to run, and how.
pub(crate) struct Task<'weights> {
    /// The filter's name.
    pub name: &'static str,
    pub weights: &'weights Weights,
    pub network: Make,
    pub strength: f32,
    /// The strength that is 1 for the network.
    pub steps: f32,
}

pub(crate) fn denoised(clip: Clip, task: &Task<'_>) -> Result<Clip> {
    denoised_with(clip, task, LARGEST_PICTURE)
}

/// Cuts frames so that no picture has more than `largest` bytes.
fn denoised_with(clip: Clip, task: &Task<'_>, largest: usize) -> Result<Clip> {
    let &Task {
        name,
        weights,
        network,
        strength,
        steps,
    } = task;
    let wrong = |argument: &'static str, reason: String| Error::InvalidArgument {
        filter: name,
        argument,
        reason,
    };
    let info = clip.info().clone();
    info.validate()?;
    if info.sample != SampleFormat::F32 {
        return Err(Error::UnsupportedSample {
            filter: name,
            found: info.sample,
        });
    }
    if !matches!(info.layout, PlaneLayout::Rgb | PlaneLayout::Grey) {
        return Err(Error::UnsupportedLayout {
            filter: name,
            found: info.layout,
        });
    }
    if !(0.0..=MOST_STRENGTH).contains(&strength) {
        let reason = format!("it is {strength}, but must be from 0 to {MOST_STRENGTH}");
        return Err(wrong("strength", reason));
    }
    let network = network(weights, info.plane_count()).map_err(|reason| {
        let path = weights.path().display();
        wrong(
            "weights",
            format!("{path} does not fit this clip: {reason}"),
        )
    })?;
    let size = [info.width, info.height];
    let tiles = tiles(&network, size, largest).ok_or_else(|| {
        wrong(
            "clip",
            format!("frames of {}x{} are too large", size[0], size[1]),
        )
    })?;
    let network = Arc::new(network);
    let store = store::clip(&network)?;
    let filter = Denoised {
        name,
        output: info,
        strength: strength / steps,
        ends: Ends::new(&network, &tiles),
        layers: network.layers.iter().map(LayerShaders::new).collect(),
        tiles,
        network,
    };
    Ok(Clip::from_filter(vec![clip, store], filter))
}

fn tiles(network: &Network, size: [usize; 2], largest: usize) -> Option<Tiles> {
    Tiles::new(size, network.step, network.reach, |tile| {
        let needs = needs(network, tile);
        needs.bytes <= largest && needs.rows <= MOST_ROWS
    })
}

/// What the pictures between two passes need for a tile.
fn needs(network: &Network, tile: [usize; 2]) -> PictureNeeds {
    let sizes = network.sizes(tile);
    let mut needs = PictureNeeds::default();
    for layer in &network.layers {
        needs = needs.max(LayerShaders::needs(layer, sizes[layer.source]));
    }
    needs
}

impl Denoised {
    fn check(&self, properties: &FrameProperties) -> Result<()> {
        let reason = if properties.colour.transfer == TransferFunction::Linear {
            "it is in linear light, for which the network was not trained"
        } else if matches!(
            properties.field_order,
            FieldOrder::TopFirst | FieldOrder::BottomFirst
        ) {
            "it is interlaced, so rows of two moments would be mixed"
        } else {
            return Ok(());
        };
        Err(Error::InvalidArgument {
            filter: self.name,
            argument: "clip",
            reason: reason.to_owned(),
        })
    }
}

/// A tile with its planes one after the other. Beyond the frame its last samples repeat.
fn cut(planes: &[Vec<&[f32]>], [across, down]: [std::ops::Range<usize>; 2]) -> Vec<f32> {
    let mut samples = Vec::with_capacity(planes.len() * across.len() * down.len());
    for rows in planes {
        for y in down.clone() {
            let row = rows[y.min(rows.len() - 1)];
            let held = |x: usize| {
                let sample = row[x.min(row.len() - 1)];
                // Not for what is no number, either.
                if sample > 0.0 { sample.min(1.0) } else { 0.0 }
            };
            samples.extend(across.clone().map(held));
        }
    }
    samples
}

impl Filter for Denoised {
    fn name(&self) -> &'static str {
        self.name
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(CLIP, n);
        requests.frame(WEIGHTS, 0);
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let frame = inputs.get(CLIP, n)?;
        self.check(frame.properties())?;
        let mut planes = Vec::new();
        for plane in 0..self.network.planes {
            planes.push(frame.rows::<f32>(plane)?.collect::<Vec<_>>());
        }
        let mut output = context.new_frame_like(frame);
        for [across, down] in self.tiles.all() {
            let size = [across.size(), down.size()];
            let tile = cut(&planes, [across.start..across.end, down.start..down.end]);
            let made = self.network.run(&tile, size, self.strength);
            for (plane, made) in made.chunks_exact(size[0] * size[1]).enumerate() {
                let made = made.chunks_exact(size[0]).skip(down.first - down.start);
                let rows = output.rows_mut::<f32>(plane)?.skip(down.first);
                let count = down.last - down.first;
                for (row, made) in rows.zip(made).take(count) {
                    let taken = &made[across.first - across.start..across.last - across.start];
                    row[across.first..across.last].copy_from_slice(taken);
                }
            }
        }
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for Denoised {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let frame = inputs.get(CLIP, n)?;
        self.check(frame.properties())?;
        let mut work = GpuWork::new(frame.properties().clone());
        let weights = self.ends.weights(&mut work, &inputs.get(WEIGHTS, 0)?);
        let fours = self.network.fours();
        let mut results = Vec::new();
        for [across, down] in self.tiles.all() {
            let sizes = self.network.sizes([across.size(), down.size()]);
            let mut made = Vec::new();
            for (number, (size, fours)) in sizes.iter().zip(&fours).enumerate() {
                let target = work.vector_scratch(size[0], size[1] * fours);
                if let Some(before) = number.checked_sub(1) {
                    let layer = &self.network.layers[before];
                    let pictures = Pictures {
                        weights: &weights,
                        made: &made,
                        target: &target,
                        size: sizes[layer.source],
                    };
                    self.layers[before].run(&mut work, layer, &pictures);
                } else {
                    let start = [across.start, down.start];
                    let ends = &self.ends;
                    ends.pack(&mut work, &frame, &target, start, self.strength);
                }
                made.push(target);
            }
            results.extend(made.pop());
        }
        self.ends.unpack(&mut work, &results);
        Ok(work)
    }
}

#[cfg(test)]
mod tests {
    use revontulet_api::FrameShape;

    use super::*;
    use crate::network::dpir;
    use crate::network::ffdnet;

    fn clip(layout: PlaneLayout, width: usize, height: usize) -> Clip {
        let shape = FrameShape::new(SampleFormat::F32, layout, width, height);
        let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
        revontulet_testkit::painted_clip(info, FrameProperties::default(), |at| {
            ((at.x * 7 + at.y * 13 + at.x * at.y + at.plane * 29) % 64) as f32 / 63.0
        })
    }

    fn task(weights: &Weights, make: Make) -> Task<'_> {
        Task {
            name: "test",
            weights,
            network: make,
            strength: 20.0,
            steps: 255.0,
        }
    }

    /// What is behind the edges of a tile must not show.
    #[test]
    fn tiles_leave_no_seams() -> Result<()> {
        let weights = Weights::open("tests/data/ffdnet_color.pth")?;
        let task = task(&weights, ffdnet::network);
        let clip = clip(PlaneLayout::Rgb, 101, 66);
        let network = ffdnet::network(&weights, 3).expect("the weights fit");
        let whole = denoised_with(clip.clone(), &task, LARGEST_PICTURE)?;
        // Less than half of the frame.
        let largest = needs(&network, [64, 40]).bytes;
        let cut = denoised_with(clip, &task, largest)?;
        let whole = revontulet_testkit::render_frame(&whole, 0)?;
        let made = revontulet_testkit::render_frame(&cut, 0)?;
        assert_eq!(revontulet_testkit::first_difference(&made, &whole), None);
        revontulet_testkit::check_gpu(&cut, 1e-5);
        Ok(())
    }

    /// Networks of real size look further than tiles overlap. This one does not.
    #[test]
    fn dpir_works_in_tiles() -> Result<()> {
        let weights = Weights::open("tests/data/drunet_gray.pth")?;
        let task = task(&weights, dpir::network);
        let clip = clip(PlaneLayout::Grey, 301, 43);
        let network = dpir::network(&weights, 1).expect("the weights fit");
        let largest = needs(&network, [232, 48]).bytes;
        let count = tiles(&network, [301, 43], largest).map(|tiles| tiles.all().count());
        assert_eq!(count, Some(2));
        let whole = denoised_with(clip.clone(), &task, LARGEST_PICTURE)?;
        let cut = denoised_with(clip, &task, largest)?;
        let whole = revontulet_testkit::render_frame(&whole, 0)?;
        let made = revontulet_testkit::render_frame(&cut, 0)?;
        assert_eq!(revontulet_testkit::first_difference(&made, &whole), None);
        revontulet_testkit::check_gpu(&cut, 2e-5);
        Ok(())
    }

    /// The sums of 36 rows for each block make high pictures of high frames.
    #[test]
    fn high_and_narrow_frames_fit() -> Result<()> {
        let weights = Weights::open("tests/data/ffdnet_gray.pth")?;
        let task = task(&weights, ffdnet::network);
        let cut = denoised_with(clip(PlaneLayout::Grey, 2, 60_000), &task, LARGEST_PICTURE)?;
        revontulet_testkit::check_gpu(&cut, 1e-5);
        let network = ffdnet::network(&weights, 1).expect("the weights fit");
        // 8 planes make two fours, and a block is made of 8 rows of the frame.
        let expected = PictureNeeds {
            bytes: 13 * 10 * 36 * 2 * 16,
            rows: 10 * 36 * 2,
        };
        assert_eq!(needs(&network, [100, 80]), expected);
        Ok(())
    }

    #[test]
    fn weights_of_other_networks_are_refused() -> Result<()> {
        let refused = |file: &str, make: Make, planes| {
            let weights = Weights::open(format!("tests/data/{file}.pth"));
            make(&weights.expect("the file is there"), planes).expect_err("it does not fit")
        };
        assert_eq!(
            refused("ffdnet_more", ffdnet::network, 1),
            "it has 5 tables, but the network takes 4"
        );
        assert_eq!(
            refused("drunet_wide", dpir::network, 1),
            "its last layer makes 3 planes"
        );
        Ok(())
    }
}
