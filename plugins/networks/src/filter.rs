//! The filter that runs a network.

use std::iter;
use std::path::Path;
use std::sync::Arc;

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::FieldOrder;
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
use revontulet_api::TransferFunction;

use crate::feed::Fed;
use crate::feed::Feed;
use crate::network;
use crate::network::Network;
use crate::network::Part;
use crate::network::Reason;
use crate::network::Taken;
use crate::shaders;
use crate::shaders::Ends;
use crate::shaders::OperationShaders;
use crate::store;
use crate::tiles::Span;
use crate::tiles::Tiles;

/// The bytes of the largest picture between two passes. Larger ones would save a little work,
/// but take much memory. Vulkan only promises 128 MiB. The drivers of all desktop GPUs take 1 GiB
/// or more.
const LARGEST_PICTURE: usize = 512 << 20;

/// How much larger pictures can be if frames cannot be cut small enough, as they would be refused.
const REFUSED_TIMES: usize = 2;

/// The most rows of such a picture. Vulkan only promises to run 65535 groups of 8 rows.
const MOST_ROWS: usize = 65_535 * 8;

/// How many pictures a shader can read.
const MOST_SOURCES: usize = 14;

/// What a frame shows, and what it states.
pub(crate) enum Shown {
    Made(FrameProperties),
    /// One of those that the network would get, as it is.
    Frame(usize, FrameProperties),
}

struct Filtered {
    name: &'static str,
    output: ClipInfo,
    network: Arc<Network>,
    /// The inputs are its clips, and then the weights.
    feed: Feed,
    taken: Vec<Taken>,
    shown: ShownOf,
    tiles: Tiles,
    /// One for each tile.
    parts: Vec<Part>,
    ends: Ends,
    /// One for each operation.
    operations: Vec<OperationShaders>,
}

/// Says what frame `n` shows, from what the frames state that the network would get.
pub(crate) type ShownOf = Box<dyn Fn(usize, &[&FrameProperties]) -> Shown + Send + Sync>;

/// Which network to run, and how.
pub(crate) struct Task<'file> {
    /// The filter's name.
    pub name: &'static str,
    /// The argument that says which file, and that file.
    pub argument: &'static str,
    pub file: &'file Path,
    /// Makes the network for a clip with that many planes.
    pub network: Box<dyn Fn(usize) -> std::result::Result<Network, Reason> + 'file>,
    pub shown: ShownOf,
}

/// For frames that are all made, and state what the first one of each does.
pub(crate) fn all_made() -> ShownOf {
    Box::new(|_, frames| Shown::Made(frames[0].clone()))
}

pub(crate) fn filtered(feed: Feed, task: Task<'_>) -> Result<Clip> {
    filtered_with(feed, task, LARGEST_PICTURE)
}

/// Cuts frames so that no picture has more than `largest` bytes.
fn filtered_with(feed: Feed, task: Task<'_>, largest: usize) -> Result<Clip> {
    let name = task.name;
    let wrong =
        |argument: &'static str, reason: String| Error::invalid_argument(name, argument, reason);
    let info = feed.info.clone();
    info.validate()?;
    for frame in &feed.frames {
        let other = frame.clip.info();
        if other.sample != SampleFormat::F32 {
            return Err(Error::unsupported_sample(name, other.sample));
        }
        let is_fine = match other.layout {
            PlaneLayout::Rgb | PlaneLayout::Grey => true,
            PlaneLayout::Yuv444 => feed.makes_colours,
            _ => false,
        };
        if !is_fine {
            return Err(Error::unsupported_layout(name, other.layout));
        }
        if [other.width, other.height] != [info.width, info.height] {
            let reason = format!(
                "one clip is {}x{} and another {}x{}",
                info.width, info.height, other.width, other.height
            );
            return Err(wrong("inputs", reason));
        }
    }
    let is_read = |plane: &&Fed| matches!(plane, Fed::Plane { .. });
    let read = feed.planes.iter().filter(is_read).count();
    if read > MOST_SOURCES {
        let reason = format!("{read} planes are of frames, and at most {MOST_SOURCES} can be");
        return Err(wrong("inputs", reason));
    }
    let network = (task.network)(info.plane_count()).map_err(|reason| {
        let file = task.file.display();
        let reason = format!("{file} does not fit this clip: {reason}");
        wrong(task.argument, reason)
    })?;
    let taken = feed.taken(network.packing);
    if taken.len() != network.program.forms[0].planes() {
        let taken = taken.len();
        return Err(wrong(
            task.argument,
            format!("it does not take {taken} planes"),
        ));
    }
    let size = [info.width, info.height];
    let too_large = || {
        let reason = format!("frames of {}x{} are too large", size[0], size[1]);
        wrong("clip", reason)
    };
    let tiles = tiles(&network, size, largest).ok_or_else(too_large)?;
    let parts = network.parts(&tiles).ok_or_else(too_large)?;
    let mut output = info;
    for side in [&mut output.width, &mut output.height] {
        *side = side.saturating_mul(network.enlarges());
    }
    output.validate()?;
    // The result is a picture too.
    if output.width * output.height * size_of::<f32>() > LARGEST_PICTURE {
        return Err(too_large());
    }
    let network = Arc::new(network);
    let store = store::clip(&network)?;
    let filter = Filtered {
        name,
        output,
        ends: Ends::new(&network, &feed, &tiles),
        taken,
        shown: task.shown,
        operations: (0..network.program.operations.len())
            .map(|number| OperationShaders::new(&network.program, number))
            .collect(),
        feed,
        tiles,
        parts,
        network,
    };
    let clips = filter.feed.frames.iter().map(|frame| frame.clip.clone());
    let clips = clips.chain([store]).collect();
    Ok(Clip::from_filter(clips, filter))
}

fn tiles(network: &Network, size: [usize; 2], largest: usize) -> Option<Tiles> {
    let tiles = |largest: usize| {
        Tiles::new(size, &network.fit, |tile| {
            network.sizes(tile).is_some_and(|sizes| {
                let needs = shaders::needs(&network.program, &sizes);
                needs.bytes <= largest && needs.rows <= MOST_ROWS
            })
        })
    };
    tiles(largest).or_else(|| tiles(REFUSED_TIMES * largest))
}

impl Filtered {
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
        Err(Error::invalid_argument(self.name, "clip", reason))
    }

    /// The input with the weights.
    fn weights(&self) -> usize {
        self.feed.frames.len()
    }

    /// The inputs and numbers of the frames that the network gets for frame `n`.
    fn frames(&self, n: usize) -> impl Iterator<Item = (usize, usize)> {
        let frames = self.feed.frames.iter().enumerate();
        frames.map(move |(input, frame)| (input, (frame.number)(n)))
    }

    /// A part of what the network gets for frame `n`, with the planes one after the other.
    /// Beyond the frame its last samples repeat.
    fn cut(&self, n: usize, frames: &[&Frame], [across, down]: [Span; 2]) -> Result<Vec<f32>> {
        let size = across.size() * down.size();
        let whole = self.tiles.whole();
        let mut samples = Vec::with_capacity(self.feed.planes.len() * size);
        for plane in &self.feed.planes {
            match plane {
                Fed::Plane { frame, plane } => {
                    let rows: Vec<_> = frames[*frame].rows::<f32>(*plane)?.collect();
                    for y in down.start..down.end {
                        let row = rows[y.min(rows.len() - 1)];
                        let across = across.start..across.end;
                        samples.extend(network::cut_row(row, across, self.feed.offset(*plane)));
                    }
                }
                Fed::Number(number) => samples.extend(iter::repeat_n(number(n), size)),
                Fed::Place(place) => {
                    for y in down.start..down.end {
                        let row = across.start..across.end;
                        samples.extend(row.map(|x| place.at([x, y], whole)));
                    }
                }
            }
        }
        Ok(samples)
    }
}

impl Filter for Filtered {
    fn name(&self) -> &'static str {
        self.name
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        for (input, number) in self.frames(n) {
            requests.frame(input, number);
        }
        requests.frame(self.weights(), 0);
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let frames = self.frames(n);
        let frames = frames.map(|(input, number)| inputs.get(input, number));
        let frames = frames.collect::<Result<Vec<_>>>()?;
        let properties: Vec<_> = frames.iter().map(|frame| frame.properties()).collect();
        properties.iter().try_for_each(|frame| self.check(frame))?;
        let properties = match (self.shown)(n, &properties) {
            Shown::Made(properties) => properties,
            Shown::Frame(frame, properties) => return Ok(frames[frame].with_properties(properties)),
        };
        let mut output = context.new_frame();
        *output.properties_mut() = properties;
        let enlarges = self.network.enlarges();
        let tiles = self.tiles.all().map(|tile| self.cut(n, &frames, tile));
        let tiles = tiles.collect::<Result<Vec<_>>>()?;
        let sizes: Vec<_> = self.tiles.all().map(|tile| tile.map(Span::size)).collect();
        let made = self.network.run(&tiles, &sizes, &self.parts, &self.taken);
        let first = self.feed.first_made();
        for plane in 0..first {
            let rows = frames[0].rows::<f32>(plane)?;
            for (to, from) in output.rows_mut::<f32>(plane)?.zip(rows) {
                to.copy_from_slice(from);
            }
        }
        for ((tile, size), made) in self.tiles.all().zip(sizes).zip(made) {
            let [width, height] = size.map(|side| side * enlarges);
            let [across, down] = tile.map(|span| span.enlarged(enlarges));
            for (plane, made) in (first..).zip(made.chunks_exact(width * height)) {
                let offset = self.feed.offset(plane);
                let made = made.chunks_exact(width).skip(down.first - down.start);
                let rows = output.rows_mut::<f32>(plane)?.skip(down.first);
                let count = down.last - down.first;
                for (row, made) in rows.zip(made).take(count) {
                    let taken = &made[across.first - across.start..across.last - across.start];
                    for (sample, made) in row[across.first..across.last].iter_mut().zip(taken) {
                        *sample = made - offset;
                    }
                }
            }
        }
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for Filtered {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let frames = self.frames(n);
        let frames = frames.map(|(input, number)| inputs.get(input, number));
        let frames = frames.collect::<Result<Vec<_>>>()?;
        let properties: Vec<_> = frames.iter().map(GpuFrame::properties).collect();
        properties.iter().try_for_each(|frame| self.check(frame))?;
        let mut work = match (self.shown)(n, &properties) {
            Shown::Made(properties) => GpuWork::new(properties),
            Shown::Frame(frame, properties) => {
                return Ok(GpuWork::same(&frames[frame], properties));
            }
        };
        let weights = self
            .ends
            .weights(&mut work, &inputs.get(self.weights(), 0)?);
        let program = &self.network.program;
        let mut tiles: Vec<Vec<GpuPicture>> = Vec::new();
        for ([across, down], part) in self.tiles.all().zip(&self.parts) {
            let [width, height] = part.sizes[0];
            let target = work.vector_scratch(width, height * program.forms[0].fours());
            let start = [across.start, down.start];
            let fed = (&self.feed, n);
            self.ends.pack(&mut work, fed, &frames, &target, start);
            tiles.push(vec![target]);
        }
        for stage in program.stages() {
            if let Some(OperationShaders::Mean(mean)) = self.operations.get(stage.start) {
                let shares = tiles.iter().zip(&self.parts);
                let shares = shares.filter_map(|(made, part)| {
                    let source = program.operations[stage.start].sources()[0];
                    let share = part.shares[stage.start].clone()?;
                    Some((made[source].clone(), share))
                });
                let made = mean.run(&mut work, &shares.collect::<Vec<_>>());
                for pictures in &mut tiles {
                    pictures.push(made.clone());
                }
                continue;
            }
            for (made, part) in tiles.iter_mut().zip(&self.parts) {
                for number in stage.clone() {
                    let [width, height] = part.sizes[number + 1];
                    let fours = program.forms[number + 1].fours();
                    let target = work.vector_scratch(width, height * fours);
                    let pictures = [&weights, &target];
                    let operation = &self.operations[number];
                    operation.run(&mut work, program, number, pictures, (made, &part.sizes));
                    made.push(target);
                }
            }
        }
        let results: Vec<_> = tiles
            .into_iter()
            .map(|mut made| made.swap_remove(program.result))
            .collect();
        self.ends.unpack(&mut work, &frames[0], &results);
        Ok(work)
    }
}

#[cfg(test)]
mod tests {
    use revontulet_api::FrameShape;

    use super::*;
    use crate::NetworkModel;
    use crate::NetworkWeights;
    use crate::network::artcnn;
    use crate::network::dpir;
    use crate::network::ffdnet;
    use crate::shaders::PictureNeeds;

    fn needs(network: &Network, tile: [usize; 2]) -> PictureNeeds {
        let sizes = network.sizes(tile).expect("the network takes this size");
        shaders::needs(&network.program, &sizes)
    }

    fn clip(layout: PlaneLayout, width: usize, height: usize) -> Clip {
        let shape = FrameShape::new(SampleFormat::F32, layout, width, height);
        let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
        revontulet_testkit::painted_clip(info, FrameProperties::default(), |at| {
            ((at.x * 7 + at.y * 13 + at.x * at.y + at.plane * 29) % 64) as f32 / 63.0
        })
    }

    type Make = fn(&NetworkWeights, usize) -> std::result::Result<Network, Reason>;

    fn task(weights: &NetworkWeights, make: Make) -> Task<'_> {
        Task {
            name: "test",
            argument: "weights",
            file: weights.path(),
            network: Box::new(move |planes| make(weights, planes)),
            shown: all_made(),
        }
    }

    fn unfed(clip: Clip) -> Feed {
        Feed::of_clip(clip, None)
    }

    /// With the strength.
    fn fed(clip: Clip) -> Feed {
        Feed::of_clip(clip, Some(20.0 / 255.0))
    }

    /// What is behind the edges of a tile must not show.
    #[test]
    fn tiles_leave_no_seams() -> Result<()> {
        let weights = NetworkWeights::open("tests/data/ffdnet_color.pth")?;
        let task = || task(&weights, ffdnet::network);
        let clip = clip(PlaneLayout::Rgb, 101, 66);
        let network = ffdnet::network(&weights, 3).expect("the weights fit");
        let whole = filtered_with(fed(clip.clone()), task(), LARGEST_PICTURE)?;
        // Less than half of the frame.
        let largest = needs(&network, [64, 40]).bytes;
        let cut = filtered_with(fed(clip), task(), largest)?;
        let whole = revontulet_testkit::render_frame(&whole, 0)?;
        let made = revontulet_testkit::render_frame(&cut, 0)?;
        assert_eq!(revontulet_testkit::first_difference(&made, &whole), None);
        revontulet_testkit::check_gpu(&cut, 1e-5);
        Ok(())
    }

    #[test]
    fn enlarged_frames_can_be_too_large() -> Result<()> {
        let weights = NetworkWeights::open("tests/data/artcnn_small.onnx")?;
        let task = || task(&weights, artcnn::network);
        // 8K becomes 16K.
        assert!(filtered(unfed(clip(PlaneLayout::Grey, 7680, 4320)), task()).is_ok());
        let error = |width, height| {
            let made = filtered(unfed(clip(PlaneLayout::Grey, width, height)), task());
            made.expect_err("it is too large").to_string()
        };
        let found = error(8192, 6144);
        assert!(found.contains("8192x6144 are too large"), "{found}");
        let found = error(40_000, 1);
        assert!(found.contains("the size is 80000x2"), "{found}");
        Ok(())
    }

    /// Such weights make infinite samples, and what is no number.
    #[test]
    fn results_are_held_whatever_the_weights() -> Result<()> {
        let weights = NetworkWeights::open("tests/data/artcnn_large.onnx")?;
        let task = || {
            task(&weights, |weights, planes| {
                let mut network = artcnn::network(weights, planes)?;
                let numbers = network.program.numbers.iter();
                network.program.numbers = numbers.map(|number| number * 1e10).collect();
                Ok(network)
            })
        };
        let made = filtered(unfed(clip(PlaneLayout::Grey, 21, 13)), task())?;
        let frame = revontulet_testkit::render_frame(&made, 0)?;
        for sample in frame.rows::<f32>(0)?.flatten() {
            assert!((0.0..=1.0).contains(sample), "{sample}");
        }
        // Which samples become what depends on the order of the sums. But all are numbers.
        revontulet_testkit::check_gpu(&made, 1.0);
        Ok(())
    }

    #[test]
    fn enlarged_tiles_leave_no_seams() -> Result<()> {
        let weights = NetworkWeights::open("tests/data/artcnn_large.onnx")?;
        let task = || task(&weights, artcnn::network);
        let clip = clip(PlaneLayout::Grey, 61, 47);
        let network = artcnn::network(&weights, 1).expect("the weights fit");
        let whole = filtered_with(unfed(clip.clone()), task(), LARGEST_PICTURE)?;
        let largest = needs(&network, [40, 36]).bytes;
        let count = tiles(&network, [61, 47], largest).map(|tiles| tiles.all().count());
        assert!(count.is_some_and(|count| count >= 4), "{count:?}");
        let cut = filtered_with(unfed(clip), task(), largest)?;
        let whole = revontulet_testkit::render_frame(&whole, 0)?;
        let made = revontulet_testkit::render_frame(&cut, 0)?;
        assert_eq!(revontulet_testkit::first_difference(&made, &whole), None);
        revontulet_testkit::check_gpu(&cut, 1e-5);
        Ok(())
    }

    /// The steps of networks from files leave none either. One of these uses means of whole
    /// pictures, which the tiles have to make together.
    #[test]
    fn tiles_of_models_leave_no_seams() -> Result<()> {
        for (name, layout, [width, height], tile) in [
            ("compact", PlaneLayout::Grey, [101, 67], [64, 40]),
            ("unet", PlaneLayout::Rgb, [101, 67], [64, 40]),
            ("windows", PlaneLayout::Rgb, [101, 67], [64, 40]),
            // It looks further than the others.
            ("blocks", PlaneLayout::Grey, [201, 201], [136, 136]),
            ("colours", PlaneLayout::Yuv444, [101, 67], [56, 36]),
        ] {
            let model = NetworkModel::open(format!("tests/data/steps_{name}.onnx"))?;
            let planes = layout.plane_count();
            let makes_colours = model.makes_colours();
            let fed = |clip: Clip| {
                let mut feed = unfed(clip);
                feed.makes_colours = makes_colours;
                feed
            };
            let network = || {
                if makes_colours {
                    model.for_result(2)
                } else {
                    model.network(planes, false)
                }
            };
            let task = || Task {
                name: "test",
                argument: "model",
                file: model.path(),
                network: Box::new(|_| network()),
                shown: all_made(),
            };
            let clip = clip(layout, width, height);
            let network = network().expect("the network fits");
            let whole = filtered_with(fed(clip.clone()), task(), LARGEST_PICTURE)?;
            let largest = needs(&network, tile).bytes;
            let count = tiles(&network, [width, height], largest).map(|tiles| tiles.all().count());
            assert!(count.is_some_and(|count| count >= 4), "{name}: {count:?}");
            let cut = filtered_with(fed(clip), task(), largest)?;
            let whole = revontulet_testkit::render_frame(&whole, 0)?;
            let made = revontulet_testkit::render_frame(&cut, 0)?;
            for plane in 0..planes {
                let samples = made.rows::<f32>(plane)?.flatten();
                let expected = whole.rows::<f32>(plane)?.flatten();
                for (at, (made, expected)) in samples.zip(expected).enumerate() {
                    // The sums of a mean are made in another order.
                    let is_same = (made - expected).abs() < 1e-5;
                    assert!(
                        is_same,
                        "{name}, plane {plane}, {at}: {made}, not {expected}"
                    );
                }
            }
            revontulet_testkit::check_gpu(&cut, 1e-5);
        }
        Ok(())
    }

    /// RIFE needs 4K frames as a whole.
    #[test]
    fn frames_that_cannot_be_cut_may_be_larger() -> Result<()> {
        let model = NetworkModel::open("tests/data/steps_compact.onnx")?;
        let mut network = model.network(1, false).expect("the network fits");
        network.fit.reach = None;
        let size = [64, 40];
        let bytes = needs(&network, size).bytes;
        let whole = tiles(&network, size, bytes.div_ceil(2));
        let count = whole.map(|tiles| tiles.all().count());
        assert_eq!(count, Some(1), "twice as large as others");
        assert!(tiles(&network, size, bytes / 2 - 1).is_none(), "the end");
        Ok(())
    }

    /// Networks of real size look further than tiles overlap. This one does not.
    #[test]
    fn dpir_works_in_tiles() -> Result<()> {
        let weights = NetworkWeights::open("tests/data/drunet_gray.pth")?;
        let task = || task(&weights, dpir::network);
        let clip = clip(PlaneLayout::Grey, 301, 43);
        let network = dpir::network(&weights, 1).expect("the weights fit");
        let largest = needs(&network, [232, 48]).bytes;
        let count = tiles(&network, [301, 43], largest).map(|tiles| tiles.all().count());
        assert_eq!(count, Some(2));
        let whole = filtered_with(fed(clip.clone()), task(), LARGEST_PICTURE)?;
        let cut = filtered_with(fed(clip), task(), largest)?;
        let whole = revontulet_testkit::render_frame(&whole, 0)?;
        let made = revontulet_testkit::render_frame(&cut, 0)?;
        assert_eq!(revontulet_testkit::first_difference(&made, &whole), None);
        revontulet_testkit::check_gpu(&cut, 2e-5);
        Ok(())
    }

    /// The sums of 36 rows for each block make high pictures of high frames.
    #[test]
    fn high_and_narrow_frames_fit() -> Result<()> {
        let weights = NetworkWeights::open("tests/data/ffdnet_gray.pth")?;
        let task = || task(&weights, ffdnet::network);
        let cut = filtered_with(
            fed(clip(PlaneLayout::Grey, 2, 60_000)),
            task(),
            LARGEST_PICTURE,
        )?;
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
            let weights = NetworkWeights::open(format!("tests/data/{file}.pth"));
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
