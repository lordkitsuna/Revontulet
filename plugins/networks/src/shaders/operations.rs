//! Running an operation on the GPU.

use revontulet_api::GpuPass;
use revontulet_api::GpuPicture;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;

use super::attention::AttentionShaders;
use super::layers;
use super::layers::LayerShaders;
use super::layers::PictureNeeds;
use super::layers::Pictures;
use super::mean::Mean;
use super::normalize::NormalizeShaders;
use crate::network::Bend;
use crate::network::Between;
use crate::network::Combine;
use crate::network::Form;
use crate::network::Operand;
use crate::network::Operation;
use crate::network::Padding;
use crate::network::Places;
use crate::network::Program;
use crate::network::Rearrange;
use crate::network::Resize;
use crate::network::Sign;
use crate::network::Warp;

/// The shaders of an operation.
pub(crate) enum OperationShaders {
    Layer(LayerShaders),
    Mean(Mean),
    Attention(AttentionShaders),
    Normalize(NormalizeShaders),
    Simple(Simple),
}

/// A shader with all that it is given.
pub(crate) struct Simple {
    shader: GpuShader,
    /// The numbers of the pictures that it reads.
    sources: Vec<usize>,
    reads_weights: bool,
    numbers: Vec<usize>,
    /// How often it reads for one sample.
    reads: usize,
}

/// Puts a [`Simple`] together.
struct Maker<'program> {
    forms: &'program [Form],
    made: Form,
    text: String,
    sources: Vec<(String, usize)>,
    /// Places among the numbers of the network, by their names.
    numbers: Vec<(&'static str, usize)>,
}

impl<'program> Maker<'program> {
    fn new(forms: &'program [Form], made: Form) -> Self {
        Self {
            forms,
            made,
            text: String::new(),
            sources: Vec::new(),
            numbers: Vec::new(),
        }
    }

    /// Declares a picture, and three functions: `name_group(p, group)` are four samples,
    /// `name_plane(p, plane)` is one, and `name_sides()` are the sides of its planes.
    fn source(&mut self, name: &str, number: usize) {
        self.text += &format!(
            "
fn {name}_group(p: vec2<i32>, group: i32) -> vec4<f32> {{
    return {name}(vec2(p.x, p.y * {fours} + group));
}}
fn {name}_plane(p: vec2<i32>, plane: i32) -> f32 {{
    return {name}_group(p, plane / 4)[plane % 4];
}}
fn {name}_sides() -> vec2<i32> {{ return vec2({name}_size().x, {name}_size().y / {fours}); }}
",
            fours = self.forms[number].fours(),
        );
        self.sources.push((name.to_owned(), number));
    }

    /// `body` makes four samples from `p` and `group`.
    fn groups(mut self, body: &str, reads: usize) -> Simple {
        self.text += &format!(
            "
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let group = at.y % {fours};
    let p = vec2(at.x, at.y / {fours});
{body}}}
",
            fours = self.made.fours(),
        );
        self.finish(reads)
    }

    /// The text has a function `one(p, plane)` that makes one sample.
    fn planes(self, reads: usize) -> Simple {
        let body = format!(
            "    var made = vec4(0.0);
    for (var part = 0; part < 4; part++) {{
        let plane = 4 * group + part;
        if plane < {planes} {{ made[part] = one(p, plane); }}
    }}
    return made;
",
            planes = self.made.planes(),
        );
        self.groups(&body, 4 * reads)
    }

    fn finish(self, reads: usize) -> Simple {
        let reads_weights = !self.numbers.is_empty();
        let text = if reads_weights {
            layers::weight() + &self.text
        } else {
            self.text
        };
        let mut shader = GpuShader::new(text);
        for (name, _) in &self.sources {
            shader = shader.vector_source(name);
        }
        if reads_weights {
            shader = shader.vector_source("weights");
        }
        for (name, _) in &self.numbers {
            shader = shader.number(name);
        }
        Simple {
            shader,
            sources: self.sources.into_iter().map(|(_, number)| number).collect(),
            reads_weights,
            numbers: self.numbers.into_iter().map(|(_, place)| place).collect(),
            reads,
        }
    }
}

impl OperationShaders {
    /// For operation `number` of a network.
    pub(crate) fn new(program: &Program, number: usize) -> Self {
        let made = program.forms[number + 1];
        let mut maker = Maker::new(&program.forms, made);
        Self::Simple(match &program.operations[number] {
            Operation::Layer(layer) => return Self::Layer(LayerShaders::new(layer)),
            Operation::Mean { .. } => return Self::Mean(Mean::new(made)),
            Operation::Attend(attention) => {
                return Self::Attention(AttentionShaders::new(attention, &program.forms));
            }
            Operation::Normalize(normalize) => {
                return Self::Normalize(NormalizeShaders::new(normalize, made));
            }
            Operation::Bend { source, bend } => {
                maker.source("source", *source);
                if let Bend::Slopes(start) = bend {
                    maker.numbers.push(("slopes", *start));
                }
                let body = format!(
                    "    var made = source_group(p, group);\n{}    return made;\n",
                    layers::bent(*bend)
                );
                maker.groups(&body, 2)
            }
            Operation::Combine(combine) => combined(maker, combine),
            Operation::Join(sources) => joined(maker, sources),
            Operation::Take { source, first } => {
                maker.source("source", *source);
                maker.text += &format!(
                    "fn one(p: vec2<i32>, plane: i32) -> f32 {{
    return source_plane(p, plane + {first});
}}"
                );
                maker.planes(1)
            }
            Operation::Cut { source, before, .. } => {
                maker.source("source", *source);
                let [left, top] = before;
                let body = format!("    return source_group(p + vec2({left}, {top}), group);\n");
                maker.groups(&body, 1)
            }
            Operation::Pad {
                source,
                before,
                padding,
                ..
            } => {
                maker.source("source", *source);
                maker.groups(&padded(*before, *padding), 1)
            }
            Operation::Resize { source, resize } => {
                maker.source("source", *source);
                maker.groups(&resized(resize), 4)
            }
            Operation::Rearrange { source, rearrange } => {
                maker.source("source", *source);
                maker.text += &rearranged(*rearrange, made.channels);
                maker.planes(1)
            }
            Operation::Warp {
                source,
                places,
                warp,
            } => {
                maker.source("source", *source);
                maker.source("places", *places);
                maker.text += &warped(*warp, made.channels);
                maker.planes(6)
            }
        })
    }

    /// Makes picture `number + 1`, which is `target`. `sizes` are those of all pictures. Not for
    /// means, which all tiles make together.
    pub(crate) fn run(
        &self,
        work: &mut GpuWork,
        program: &Program,
        number: usize,
        [weights, target]: [&GpuPicture; 2],
        (made, sizes): (&[GpuPicture], &[[usize; 2]]),
    ) {
        match (self, &program.operations[number]) {
            (Self::Layer(shaders), Operation::Layer(layer)) => {
                let pictures = Pictures {
                    weights,
                    made,
                    target,
                    size: sizes[layer.source],
                    made_size: sizes[number + 1],
                };
                shaders.run(work, layer, &pictures);
            }
            (Self::Attention(shaders), Operation::Attend(attention)) => {
                let pictures = (made, sizes[number + 1]);
                shaders.run(work, attention, [weights, target], pictures);
            }
            (Self::Normalize(shaders), Operation::Normalize(normalize)) => {
                let source = (&made[normalize.source], sizes[number + 1]);
                shaders.run(work, normalize, [weights, target], source);
            }
            (Self::Simple(simple), _) => {
                let sources: Vec<_> = simple.sources.iter().map(|&read| &made[read]).collect();
                work.run(simple.pass(target, weights, &sources));
            }
            _ => unreachable!("the shaders were made for this operation"),
        }
    }
}

impl Simple {
    fn pass(&self, target: &GpuPicture, weights: &GpuPicture, sources: &[&GpuPicture]) -> GpuPass {
        let mut pass = GpuPass::new(&self.shader, target);
        for source in sources {
            pass = pass.read(source);
        }
        if self.reads_weights {
            pass = pass.read(weights);
        }
        for &place in &self.numbers {
            pass = pass.number(place as f32);
        }
        pass.reads_per_sample(self.reads)
    }
}

/// What the pictures between two passes need, which have these sizes. This includes those within
/// operations.
pub(crate) fn needs(program: &Program, sizes: &[[usize; 2]]) -> PictureNeeds {
    let mut needs = PictureNeeds::default();
    for (size, form) in sizes.iter().zip(&program.forms) {
        needs = needs.max(PictureNeeds::new(*size, form.fours()));
    }
    for (number, operation) in program.operations.iter().enumerate() {
        needs = needs.max(match operation {
            Operation::Layer(layer) => LayerShaders::needs(layer, sizes[number + 1]),
            Operation::Attend(attention) => AttentionShaders::needs(attention, sizes[number + 1]),
            _ => PictureNeeds::default(),
        });
    }
    needs
}

/// `left_of(p, group)` and `right_of(p, group)` are what is combined.
fn combined(mut maker: Maker<'_>, combine: &Combine) -> Simple {
    let sides = [("left", combine.left), ("right", combine.right)];
    for (name, operand) in sides {
        let value = match operand {
            Operand::Number(number) => format!("vec4({number:?})"),
            Operand::PerPlane(start) => {
                maker.numbers.push((name, start));
                format!("weight({name}(), group)")
            }
            Operand::Picture(number) => {
                maker.source(name, number);
                // One sample, or one plane, is there for all.
                let place = format!("min(p, {name}_sides() - 1)");
                if maker.forms[number].planes() == 1 {
                    format!("vec4({name}_plane({place}, 0))")
                } else {
                    format!("{name}_group({place}, group)")
                }
            }
        };
        maker.text +=
            &format!("fn {name}_of(p: vec2<i32>, group: i32) -> vec4<f32> {{ return {value}; }}\n");
    }
    let (left, right) = ("left_of(p, group)", "right_of(p, group)");
    let made = match combine.sign {
        Sign::Plus => format!("{left} + {right}"),
        Sign::Minus => format!("{left} - {right}"),
        Sign::Times => format!("{left} * {right}"),
        Sign::Over => format!("{left} / {right}"),
        Sign::Smaller => format!("min({left}, {right})"),
        Sign::Larger => format!("max({left}, {right})"),
    };
    let planes = maker.made.planes();
    // Where there is no plane, 0 over 0 would spoil what reads all four.
    let body = format!(
        "    let is_there = 4 * group + vec4(0, 1, 2, 3) < vec4({planes});
    return select(vec4(0.0), {made}, is_there);
"
    );
    maker.groups(&body, 2)
}

fn joined(mut maker: Maker<'_>, sources: &[usize]) -> Simple {
    let planes: Vec<usize> = sources
        .iter()
        .map(|&source| maker.forms[source].planes())
        .collect();
    let (_, before_last) = planes.split_last().expect("something is joined");
    let is_whole = before_last
        .iter()
        .all(|planes| planes.is_multiple_of(crate::network::FOUR));
    let mut text = String::new();
    let mut first = 0;
    for (number, (&source, planes)) in sources.iter().zip(planes).enumerate() {
        let name = format!("part_{number}");
        maker.source(&name, source);
        let end = first + planes;
        text += &if is_whole {
            let (first, end) = (first / 4, end.div_ceil(4));
            format!("    if group < {end} {{ return {name}_group(p, group - {first}); }}\n")
        } else {
            format!("    if plane < {end} {{ return {name}_plane(p, plane - {first}); }}\n")
        };
        first = end;
    }
    if is_whole {
        maker.groups(&(text + "    return vec4(0.0);\n"), 1)
    } else {
        maker.text +=
            &format!("fn one(p: vec2<i32>, plane: i32) -> f32 {{\n{text}    return 0.0;\n}}\n");
        maker.planes(1)
    }
}

fn padded([left, top]: [usize; 2], padding: Padding) -> String {
    let place = format!(
        "    let q = p - vec2({left}, {top});
    let last = source_sides() - 1;
"
    );
    place
        + &match padding {
            Padding::Repeat => {
                "    return source_group(clamp(q, vec2(0), last), group);\n".to_owned()
            }
            Padding::Mirror => {
                "    return source_group(last - abs(last - abs(q)), group);\n".to_owned()
            }
            Padding::Constant(number) => format!(
                "    if any(q < vec2(0)) || any(q > last) {{ return vec4({number:?}); }}
    return source_group(q, group);
"
            ),
        }
}

fn resized(resize: &Resize) -> String {
    let [across, down] = resize.scale;
    let scale = format!("vec2<f32>({across:?}, {down:?})");
    let place = match resize.places {
        Places::Corners => format!("(vec2<f32>(p) + 0.5) / {scale} - 0.5"),
        Places::Starts => format!("vec2<f32>(p) / {scale}"),
        Places::Ends => format!(
            "vec2<f32>(p) * vec2<f32>(last)
        / max(round(vec2<f32>(last + 1) * {scale}) - 1.0, vec2(1.0))"
        ),
    };
    let taken = match resize.between {
        // Places such as 2.9999 stand for 3.
        Between::Before => {
            "    let q = vec2<i32>(floor(place + 0.001));
    return source_group(clamp(q, vec2(0), last), group);
"
        }
        Between::Nearest => {
            "    let q = vec2<i32>(ceil(place - 0.501));
    return source_group(clamp(q, vec2(0), last), group);
"
        }
        Between::Line => {
            "    let first = floor(place);
    let share = place - first;
    let a = clamp(vec2<i32>(first), vec2(0), last);
    let b = clamp(vec2<i32>(first) + 1, vec2(0), last);
    let above = mix(source_group(a, group), source_group(vec2(b.x, a.y), group), share.x);
    let below = mix(source_group(vec2(a.x, b.y), group), source_group(b, group), share.x);
    return mix(above, below, share.y);
"
        }
    };
    format!("    let last = source_sides() - 1;\n    let place = {place};\n{taken}")
}

/// `channels` is how many planes are made.
fn rearranged(rearrange: Rearrange, channels: usize) -> String {
    let block = rearrange.block;
    let body = if rearrange.is_into_planes {
        let channels = channels / (block * block);
        format!(
            "    let inside = plane / {channels};
    let q = p * {block} + vec2(inside % {block}, inside / {block});
    return source_plane(q, plane % {channels});
"
        )
    } else {
        let from = if rearrange.is_block_first {
            format!("plane * {} + inside", block * block)
        } else {
            format!("inside * {channels} + plane")
        };
        format!(
            "    let inside = p.y % {block} * {block} + p.x % {block};
    return source_plane(p / {block}, {from});
"
        )
    };
    format!("fn one(p: vec2<i32>, plane: i32) -> f32 {{\n{body}}}\n")
}

/// `channels` is how many planes a batch has.
fn warped(warp: Warp, channels: usize) -> String {
    let place = if warp.is_to_middles {
        "(given + 1.0) / 2.0 * (sides - 1.0)"
    } else {
        "((given + 1.0) * sides - 1.0) / 2.0"
    };
    let (least, most, fetched) = if warp.has_zeros {
        (
            "vec2(-2.0)",
            "sides + 1.0",
            "select(0.0, source_plane(q, plane), all(q >= vec2(0)) && all(q < source_sides()))",
        )
    } else {
        (
            "vec2(0.0)",
            "sides - 1.0",
            "source_plane(min(q, source_sides() - 1), plane)",
        )
    };
    format!(
        "
fn fetched(q: vec2<i32>, plane: i32) -> f32 {{ return {fetched}; }}

fn one(p: vec2<i32>, plane: i32) -> f32 {{
    let batch = plane / {channels};
    let given = vec2(places_plane(p, 2 * batch), places_plane(p, 2 * batch + 1));
    let sides = vec2<f32>(source_sides());
    let place = clamp({place}, {least}, {most});
    let first = floor(place);
    let share = place - first;
    let q = vec2<i32>(first);
    let above = mix(fetched(q, plane), fetched(q + vec2(1, 0), plane), share.x);
    let below = mix(fetched(q + vec2(0, 1), plane), fetched(q + vec2(1, 1), plane), share.x);
    return mix(above, below, share.y);
}}
"
    )
}
