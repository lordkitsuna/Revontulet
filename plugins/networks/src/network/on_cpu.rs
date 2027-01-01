//! Running a network from a file on the CPU. It is slow, but shows what the GPU has to give.

use super::layer::FOUR;
use super::operation::Between;
use super::operation::Combine;
use super::operation::Operand;
use super::operation::Operation;
use super::operation::Padding;
use super::operation::Places;
use super::operation::Program;
use super::operation::Rearrange;
use super::operation::Resize;
use super::operation::Sign;
use super::operation::Warp;
use super::parts::Part;
use super::planes::Planes;

impl Sign {
    fn of(self, left: f32, right: f32) -> f32 {
        match self {
            Self::Plus => left + right,
            Self::Minus => left - right,
            Self::Times => left * right,
            Self::Over => left / right,
            Self::Smaller => left.min(right),
            Self::Larger => left.max(right),
        }
    }
}

impl Resize {
    /// Where sample `at` of `made` is among `source` samples, along one side.
    #[expect(clippy::cast_precision_loss, reason = "sides are small enough")]
    fn place(&self, axis: usize, at: usize, source: usize, made: usize) -> f64 {
        let at = at as f64;
        match self.places {
            Places::Corners => (at + 0.5) / self.scale[axis] - 0.5,
            Places::Starts => at / self.scale[axis],
            Places::Ends if made == 1 => 0.0,
            Places::Ends => at * (source - 1) as f64 / (made - 1) as f64,
        }
    }
}

/// The sample that a place beyond the edges stands for.
fn held(place: f64, side: usize) -> usize {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "it is a whole number, and what is less than 0 becomes 0"
    )]
    let place = place as usize;
    place.min(side - 1)
}

impl Program {
    /// What the network makes of each tile of a frame.
    pub(crate) fn run(&self, inputs: Vec<Planes>, parts: &[Part]) -> Vec<Planes> {
        let mut last_uses = vec![0; self.operations.len() + 1];
        for (number, operation) in self.operations.iter().enumerate() {
            for source in operation.sources() {
                last_uses[source] = number;
            }
        }
        last_uses[self.result] = self.operations.len();
        let mut tiles: Vec<Vec<Option<Planes>>> = Vec::new();
        tiles.extend(inputs.into_iter().map(|input| vec![Some(input)]));
        for stage in self.stages() {
            let mut mean: Option<Planes> = None;
            for (pictures, part) in tiles.iter_mut().zip(parts) {
                for number in stage.clone() {
                    let made = self.made(number, pictures, part);
                    if part.shares[number].is_some() {
                        match &mut mean {
                            Some(mean) => mean.add(&made),
                            None => mean = Some(made.clone()),
                        }
                    }
                    pictures.push(Some(made));
                    for (picture, last_use) in pictures.iter_mut().zip(&last_uses) {
                        if *last_use == number {
                            *picture = None;
                        }
                    }
                }
            }
            if let Some(mean) = mean {
                for pictures in &mut tiles {
                    *pictures.last_mut().expect("it was just added") = Some(mean.clone());
                }
            }
        }
        let result = |mut pictures: Vec<Option<Planes>>| {
            let result = pictures.swap_remove(self.result);
            result.expect("the result is kept to the end")
        };
        tiles.into_iter().map(result).collect()
    }

    /// What an operation makes of a tile. Of a mean, it is the part that this tile adds.
    fn made(&self, operation: usize, pictures: &[Option<Planes>], part: &Part) -> Planes {
        let (number, sizes) = (operation + 1, &part.sizes);
        let picture = |number: usize| -> &Planes {
            let picture = pictures[number].as_ref();
            picture.expect("it is kept until its last use")
        };
        let form = self.forms[number];
        let mut made = Planes::new(sizes[number], form.fours());
        // Each sample by itself, for all that is not a layer.
        let mut fill = |sample: &dyn Fn(usize, usize, usize) -> f32| {
            for plane in 0..form.planes() {
                for y in 0..sizes[number][1] {
                    for (x, made) in made.row_mut(plane, y).iter_mut().enumerate() {
                        *made = sample(plane, x, y);
                    }
                }
            }
        };
        match &self.operations[operation] {
            Operation::Layer(layer) => return layer.run(&self.numbers, picture),
            Operation::Bend { source, bend } => {
                let mut made = picture(*source).clone();
                made.bend(*bend, &self.numbers);
                return made;
            }
            Operation::Combine(Combine { sign, left, right }) => {
                let sample = |operand: &Operand, plane: usize, x: usize, y: usize| match *operand {
                    Operand::Number(number) => number,
                    Operand::PerPlane(start) => self.numbers[start * FOUR + plane],
                    Operand::Picture(number) => {
                        let source = picture(number);
                        let plane = plane.min(self.forms[number].planes() - 1);
                        let [width, height] = source.size;
                        source.row(plane, y.min(height - 1))[x.min(width - 1)]
                    }
                };
                fill(&|plane, x, y| sign.of(sample(left, plane, x, y), sample(right, plane, x, y)));
            }
            Operation::Join(sources) => {
                let planes: Vec<(usize, usize)> = sources
                    .iter()
                    .flat_map(|&source| {
                        (0..self.forms[source].planes()).map(move |plane| (source, plane))
                    })
                    .collect();
                fill(&|plane, x, y| picture(planes[plane].0).row(planes[plane].1, y)[x]);
            }
            Operation::Take { source, first } => {
                fill(&|plane, x, y| picture(*source).row(first + plane, y)[x]);
            }
            Operation::Cut { source, before, .. } => {
                fill(&|plane, x, y| picture(*source).row(plane, y + before[1])[x + before[0]]);
            }
            Operation::Pad {
                source,
                before,
                padding,
                ..
            } => {
                let source = picture(*source);
                let place = |at: usize, axis: usize| {
                    let side = source.size[axis];
                    match (at.checked_sub(before[axis]), padding) {
                        (Some(at), _) if at < side => Some(at),
                        (_, Padding::Constant(_)) => None,
                        (None, Padding::Repeat) => Some(0),
                        (Some(_), Padding::Repeat) => Some(side - 1),
                        (None, Padding::Mirror) => Some(before[axis] - at),
                        (Some(at), Padding::Mirror) => Some(2 * (side - 1) - at),
                    }
                };
                let beyond = match padding {
                    Padding::Constant(number) => *number,
                    Padding::Mirror | Padding::Repeat => 0.0,
                };
                fill(&|plane, x, y| {
                    let place = place(x, 0).zip(place(y, 1));
                    place.map_or(beyond, |(x, y)| source.row(plane, y)[x])
                });
            }
            Operation::Mean { source } => {
                let source = picture(*source);
                let share = part.shares[operation].as_ref();
                let share = share.expect("each mean has one");
                // In the order in which the GPU does it.
                fill(&|plane, _, _| {
                    let rows = share.down.clone().map(|y| {
                        let row = &source.row(plane, y)[share.across.clone()];
                        row.iter().sum::<f32>()
                    });
                    rows.sum::<f32>() / share.total
                });
            }
            Operation::Resize { source, resize } => {
                let source = picture(*source);
                let size = sizes[number];
                fill(&|plane, x, y| resized(source, resize, plane, [x, y], size));
            }
            Operation::Rearrange { source, rearrange } => {
                let source = picture(*source);
                let channels = form.channels;
                fill(&|plane, x, y| rearranged(source, *rearrange, channels, [plane, x, y]));
            }
            Operation::Attend(attention) => return attention.run(&self.numbers, picture),
            Operation::Normalize(normalize) => {
                return normalize.run(&self.numbers, picture(normalize.source), form.planes());
            }
            Operation::Warp {
                source,
                places,
                warp,
            } => {
                let (source, places) = (picture(*source), picture(*places));
                fill(&|plane, x, y| {
                    let batch = plane / form.channels;
                    let place = [0, 1].map(|axis| places.row(2 * batch + axis, y)[x]);
                    warped(source, *warp, plane, place)
                });
            }
        }
        made
    }
}

fn resized(
    source: &Planes,
    resize: &Resize,
    plane: usize,
    at: [usize; 2],
    made: [usize; 2],
) -> f32 {
    let place = [0, 1].map(|axis| resize.place(axis, at[axis], source.size[axis], made[axis]));
    let sample =
        |x: f64, y: f64| source.row(plane, held(y, source.size[1]))[held(x, source.size[0])];
    // Places such as 2.9999 stand for 3.
    let [x, y] = match resize.between {
        Between::Before => place.map(|place| (place + 1e-3).floor()),
        Between::Nearest => place.map(|place| (place - 0.501).ceil()),
        Between::Line => place.map(f64::floor),
    };
    if resize.between != Between::Line {
        return sample(x, y);
    }
    #[expect(clippy::cast_possible_truncation, reason = "it is a share from 0 to 1")]
    let [right, below] = [(place[0] - x) as f32, (place[1] - y) as f32];
    let row = |y: f64| sample(x, y) * (1.0 - right) + sample(x + 1.0, y) * right;
    row(y) * (1.0 - below) + row(y + 1.0) * below
}

/// `channels` is how many planes are made.
fn rearranged(
    source: &Planes,
    rearrange: Rearrange,
    channels: usize,
    [plane, x, y]: [usize; 3],
) -> f32 {
    let block = rearrange.block;
    if rearrange.is_into_planes {
        let channels = channels / (block * block);
        let (inside, plane) = (plane / channels, plane % channels);
        let (x, y) = (x * block + inside % block, y * block + inside / block);
        return source.row(plane, y)[x];
    }
    let inside = y % block * block + x % block;
    let plane = if rearrange.is_block_first {
        plane * block * block + inside
    } else {
        inside * channels + plane
    };
    source.row(plane, y / block)[x / block]
}

#[expect(clippy::cast_precision_loss, reason = "sides are small enough")]
fn warped(source: &Planes, warp: Warp, plane: usize, place: [f32; 2]) -> f32 {
    let place = [0, 1].map(|axis| {
        let side = source.size[axis] as f32;
        let place = if warp.is_to_middles {
            (place[axis] + 1.0) / 2.0 * (side - 1.0)
        } else {
            ((place[axis] + 1.0) * side - 1.0) / 2.0
        };
        if warp.has_zeros {
            place.clamp(-2.0, side + 1.0)
        } else {
            place.clamp(0.0, side - 1.0)
        }
    });
    let sample = |x: f32, y: f32| {
        let is_inside = |at: f32, axis: usize| at >= 0.0 && at < source.size[axis] as f32;
        if warp.has_zeros && !(is_inside(x, 0) && is_inside(y, 1)) {
            return 0.0;
        }
        source.row(plane, held(y.into(), source.size[1]))[held(x.into(), source.size[0])]
    };
    let [x, y] = place.map(f32::floor);
    let [right, below] = [place[0] - x, place[1] - y];
    let row = |y: f32| sample(x, y) * (1.0 - right) + sample(x + 1.0, y) * right;
    row(y) * (1.0 - below) + row(y + 1.0) * below
}
