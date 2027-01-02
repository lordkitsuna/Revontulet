//! What comes before the first layer and after the last one.

use revontulet_api::GpuFrame;
use revontulet_api::GpuPass;
use revontulet_api::GpuPicture;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;

use crate::feed::Fed;
use crate::feed::Feed;
use crate::network::FOUR;
use crate::network::Network;
use crate::network::Packing;
use crate::network::Taken;
use crate::store;
use crate::tiles::Tiles;

pub(crate) struct Ends {
    weights: GpuShader,
    pack: GpuShader,
    /// For planes that the network does not make. They come first.
    copy: GpuShader,
    first_made: usize,
    /// One for each plane that it makes.
    unpack: Vec<GpuShader>,
}

const WEIGHTS: &str = "
fn pixel(at: vec2<i32>) -> vec4<f32> {
    let p = vec2(4 * at.x, at.y);
    return vec4(
        numbers(p),
        numbers(p + vec2(1, 0)),
        numbers(p + vec2(2, 0)),
        numbers(p + vec2(3, 0)),
    );
}
";

/// Makes the picture that the network gets from a tile that begins at `left`, `top`.
/// 0 for what is no number, too.
const HELD: &str = "
fn held(sample: f32) -> f32 { return select(0.0, min(sample, 1.0), sample > 0.0); }
";

fn pack(network: &Network, feed: &Feed, tiles: &Tiles) -> GpuShader {
    let whole = tiles.whole();
    let fours = network.program.forms[0].fours();
    let sample = |taken: Taken| match &feed.planes[taken.plane] {
        Fed::Plane { plane: source, .. } => {
            let Taken { plane, x, y } = taken;
            let offset = feed.offset(*source);
            format!("held(plane_{plane}(p + vec2({x}, {y})) + {offset:?})")
        }
        Fed::Number(_) => format!("number_{}()", taken.plane),
        Fed::Place(place) => place.text(whole),
    };
    let made = feed.taken(network.packing).into_iter().map(sample);
    let mut made: Vec<String> = made.collect();
    made.resize(fours * FOUR, "0.0".to_owned());
    let mut text = format!(
        "{HELD}
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let p = {scale} * vec2(at.x, at.y / {fours}) + vec2(i32(left()), i32(top()));
    let group = at.y % {fours};
",
        scale = network.packing.scale(),
    );
    for (group, made) in made.chunks(FOUR).enumerate() {
        let made = made.join(", ");
        text += &format!("    if group == {group} {{ return vec4({made}); }}\n");
    }
    text += "    return vec4(0.0);\n}\n";
    let mut shader = GpuShader::new(text).number("left").number("top");
    for (number, plane) in feed.planes.iter().enumerate() {
        shader = match plane {
            Fed::Plane { .. } => shader.source(&format!("plane_{number}")),
            Fed::Number(_) => shader.number(&format!("number_{number}")),
            Fed::Place(_) => shader,
        };
    }
    shader
}

fn tile_name(number: usize) -> String {
    format!("tile_{number}")
}

/// Puts a plane of the frame together from what the network made of each tile. `offset` is what was
/// added to such a plane before.
fn unpack(network: &Network, tiles: &Tiles, plane: usize, offset: f32) -> GpuShader {
    let enlarges = network.enlarges();
    let mut text = format!("{HELD}\nfn pixel(at: vec2<i32>) -> f32 {{\n");
    for (number, spans) in tiles.all().enumerate() {
        let [across, down] = spans.map(|span| span.enlarged(enlarges));
        let name = tile_name(number);
        let taken = match network.made_as {
            Packing::Whole => format!("{name}(p)[{plane}]"),
            Packing::Quarters => format!(
                "{name}(vec2(p.x / 2, p.y / 2 * {fours} + {plane}))[p.y % 2 * 2 + p.x % 2]",
                fours = network.planes,
            ),
        };
        let taken = if network.is_held {
            format!("held({taken})")
        } else {
            taken
        };
        // The tiles before it have already taken what is above and to the left.
        text += &format!(
            "    if at.x < {right} && at.y < {bottom} {{
        let p = at - vec2({left}, {top});
        return {taken} - {offset:?};
    }}
",
            right = across.last,
            bottom = down.last,
            left = across.start,
            top = down.start,
        );
    }
    // Only for samples beyond the frame, which are dropped.
    text += "    return 0.0;\n}\n";
    let count = tiles.all().count();
    (0..count).fold(GpuShader::new(text), |shader, number| {
        shader.vector_source(&tile_name(number))
    })
}

impl Ends {
    pub(crate) fn new(network: &Network, feed: &Feed, tiles: &Tiles) -> Self {
        Self {
            weights: GpuShader::new(WEIGHTS).source("numbers"),
            pack: pack(network, feed, tiles),
            copy: GpuShader::new("fn pixel(at: vec2<i32>) -> f32 { return plane(at); }")
                .source("plane"),
            first_made: feed.first_made(),
            unpack: (0..network.planes)
                .map(|plane| {
                    unpack(
                        network,
                        tiles,
                        plane,
                        feed.offset(feed.first_made() + plane),
                    )
                })
                .collect(),
        }
    }

    /// Reads the frame of [`store::clip`].
    pub(crate) fn weights(&self, work: &mut GpuWork, frame: &GpuFrame) -> GpuPicture {
        let weights = work.vector_scratch(store::FOURS, frame.shape().height);
        work.run(GpuPass::new(&self.weights, &weights).read(&frame.plane(0)));
        weights
    }

    /// Makes the picture `target` from a part of the frames that begins at `left`, `top`. `n` is
    /// the number of the frame to make.
    pub(crate) fn pack(
        &self,
        work: &mut GpuWork,
        (feed, n): (&Feed, usize),
        frames: &[GpuFrame],
        target: &GpuPicture,
        [left, top]: [usize; 2],
    ) {
        let mut pass = GpuPass::new(&self.pack, target);
        pass = pass.number(left as f32).number(top as f32);
        for plane in &feed.planes {
            pass = match plane {
                Fed::Plane { frame, plane } => pass.read(&frames[*frame].plane(*plane)),
                Fed::Number(number) => pass.number(number(n)),
                Fed::Place(_) => pass,
            };
        }
        work.run(pass);
    }

    /// Makes the output frame from what the network made of all tiles. `frame` has the planes that
    /// stay.
    pub(crate) fn unpack(&self, work: &mut GpuWork, frame: &GpuFrame, made: &[GpuPicture]) {
        for plane in 0..self.first_made {
            let pass = GpuPass::new(&self.copy, &GpuWork::output(plane));
            work.run(pass.read(&frame.plane(plane)));
        }
        for (plane, shader) in (self.first_made..).zip(&self.unpack) {
            let pass = GpuPass::new(shader, &GpuWork::output(plane));
            work.run(made.iter().fold(pass, GpuPass::read));
        }
    }
}
