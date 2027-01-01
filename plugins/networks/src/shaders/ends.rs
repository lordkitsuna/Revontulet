//! What comes before the first layer and after the last one.

use revontulet_api::GpuFrame;
use revontulet_api::GpuPass;
use revontulet_api::GpuPicture;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;

use crate::network::FOUR;
use crate::network::Network;
use crate::network::Packing;
use crate::store;
use crate::tiles::Tiles;

/// The names of the planes in shaders.
const PLANES: [&str; 3] = ["first", "second", "third"];

pub(crate) struct Ends {
    weights: GpuShader,
    pack: GpuShader,
    /// One for each plane of the clip.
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

fn pack(network: &Network) -> GpuShader {
    let planes = &PLANES[..network.planes];
    let fours = network.packing.fours(network.planes);
    let sample = |plane: &str, x: usize, y: usize| format!("held({plane}(p + vec2({x}, {y})))");
    let mut made: Vec<String> = match network.packing {
        Packing::Whole => planes.iter().map(|plane| sample(plane, 0, 0)).collect(),
        Packing::Quarters => planes
            .iter()
            .flat_map(|plane| (0..4).map(|part| sample(plane, part % 2, part / 2)))
            .collect(),
    };
    made.push("strength()".to_owned());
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
    let sources = planes
        .iter()
        .fold(GpuShader::new(text), |shader, plane| shader.source(plane));
    sources.number("strength").number("left").number("top")
}

fn tile_name(number: usize) -> String {
    format!("tile_{number}")
}

/// Puts a plane of the frame together from what the network made of each tile.
fn unpack(network: &Network, tiles: &Tiles, plane: usize) -> GpuShader {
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
        return {taken};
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
    pub(crate) fn new(network: &Network, tiles: &Tiles) -> Self {
        Self {
            weights: GpuShader::new(WEIGHTS).source("numbers"),
            pack: pack(network),
            unpack: (0..network.planes)
                .map(|plane| unpack(network, tiles, plane))
                .collect(),
        }
    }

    /// Reads the frame of [`store::clip`].
    pub(crate) fn weights(&self, work: &mut GpuWork, frame: &GpuFrame) -> GpuPicture {
        let weights = work.vector_scratch(store::FOURS, frame.shape().height);
        work.run(GpuPass::new(&self.weights, &weights).read(&frame.plane(0)));
        weights
    }

    /// Makes the picture `target` from a part of the frame that begins at `left`, `top`.
    pub(crate) fn pack(
        &self,
        work: &mut GpuWork,
        frame: &GpuFrame,
        target: &GpuPicture,
        [left, top]: [usize; 2],
        strength: f32,
    ) {
        let mut pass = GpuPass::new(&self.pack, target);
        for plane in 0..self.unpack.len() {
            pass = pass.read(&frame.plane(plane));
        }
        let pass = pass.number(strength).number(left as f32);
        work.run(pass.number(top as f32));
    }

    /// Makes the output frame from what the network made of all tiles.
    pub(crate) fn unpack(&self, work: &mut GpuWork, made: &[GpuPicture]) {
        for (plane, shader) in self.unpack.iter().enumerate() {
            let pass = GpuPass::new(shader, &GpuWork::output(plane));
            work.run(made.iter().fold(pass, GpuPass::read));
        }
    }
}
