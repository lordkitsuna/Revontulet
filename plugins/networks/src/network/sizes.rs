//! How large the pictures of a network are, and how far it looks.

use super::builder::Reason;
use super::layer::Kind;
use super::operation::Operation;
use super::operation::Padding;
use super::operation::Places;
use super::operation::Program;

/// The largest number that sides of a frame may have to be a multiple of.
const MOST_STEP: usize = 512;

/// Tiles overlap no further than this. In theory most networks look at hundreds of samples, but
/// what is this far away hardly counts.
const MOST_REACH: usize = 64;

/// How a network takes frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Fit {
    /// Sides have to be multiples of this.
    pub step: usize,
    /// The smallest side.
    pub least: usize,
    /// How many samples become of one, each way.
    pub enlarges: usize,
    /// How far it looks. `None` if anywhere, so that frames cannot be cut.
    pub reach: Option<usize>,
}

impl Program {
    /// The size of each picture, for what the network gets in `size`.
    pub(crate) fn sizes(&self, size: [usize; 2]) -> Result<Vec<[usize; 2]>, Reason> {
        let mut sizes = vec![size];
        for operation in &self.operations {
            let made = made(operation, &sizes)
                .filter(|size| size.iter().all(|side| (1..=1 << 20).contains(side)));
            sizes.push(
                made.ok_or_else(|| {
                    format!("it does not take pictures of {}x{}", size[0], size[1])
                })?,
            );
        }
        Ok(sizes)
    }

    /// How many times as large the result is. `None` if pictures of this size do not fit.
    fn enlarges(&self, side: usize) -> Option<usize> {
        let made = self.sizes([side; 2]).ok()?[self.result];
        let enlarges = made[0] / side;
        (enlarges > 0 && made == [side * enlarges; 2]).then_some(enlarges)
    }

    pub(crate) fn fit(&self) -> Result<Fit, Reason> {
        let fits = |step: usize| {
            // Two in a row, as one can fit by chance.
            let count = MOST_STEP.div_ceil(step);
            let first = self.enlarges(count * step)?;
            (self.enlarges((count + 1) * step) == Some(first)).then_some((step, first))
        };
        let (step, enlarges) = (self.multiple..=MOST_STEP)
            .step_by(self.multiple)
            .find_map(fits)
            .ok_or("its result is not as large as the frame, or a whole number of times larger")?;
        let least = (1..)
            .map(|count| count * step)
            .find(|&side| self.enlarges(side) == Some(enlarges))
            .ok_or("it takes no frames")?;
        Ok(Fit {
            step,
            least,
            enlarges,
            reach: self.reach(),
        })
    }

    fn views(&self) -> Vec<Option<[View; 2]>> {
        let mut views = vec![Some([View::WHOLE; 2])];
        for operation in &self.operations {
            let view = view(operation, &views);
            views.push(view);
        }
        views
    }

    /// For each picture, how many samples of the frame one stands for, across and down.
    pub(crate) fn units(&self) -> Vec<Option<[f64; 2]>> {
        let unit = |view: [View; 2]| view.map(|view| view.unit);
        self.views()
            .into_iter()
            .map(|view| view.map(unit))
            .collect()
    }

    /// How far it looks. `None` if anywhere. Means of whole pictures do not count: tiles make them
    /// together.
    fn reach(&self) -> Option<usize> {
        let [across, down] = self.views()[self.result]?;
        let far = [across, down].map(|view| view.last.max(-view.first).max(0.0));
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "it is no less than 0, and too much is too far anyway"
        )]
        let reach = far[0].max(far[1]).ceil() as usize;
        Some(reach.min(MOST_REACH))
    }
}

/// The size of what an operation makes. `None` if the sizes do not fit.
fn made(operation: &Operation, sizes: &[[usize; 2]]) -> Option<[usize; 2]> {
    Some(match operation {
        Operation::Layer(layer) => {
            let size = layer.size(sizes[layer.source])?;
            let fits = |other: Option<usize>, size| other.is_none_or(|other| sizes[other] == size);
            if !fits(layer.added_before, sizes[layer.source]) || !fits(layer.added_after, size) {
                return None;
            }
            size
        }
        Operation::Bend { source, .. } | Operation::Take { source, .. } => sizes[*source],
        Operation::Combine(_) => {
            let mut size = [1; 2];
            for source in operation.sources() {
                let other = sizes[source];
                if size == [1; 2] {
                    size = other;
                } else if other != size && other != [1; 2] {
                    return None;
                }
            }
            size
        }
        Operation::Join(sources) => {
            let size = sizes[*sources.first()?];
            if sources.iter().any(|&source| sizes[source] != size) {
                return None;
            }
            size
        }
        Operation::Cut {
            source,
            before,
            behind,
        } => {
            let side = |axis: usize| {
                let left = sizes[*source][axis].checked_sub(before[axis])?;
                left.checked_sub(behind[axis]).filter(|&left| left > 0)
            };
            [side(0)?, side(1)?]
        }
        Operation::Pad {
            source,
            before,
            behind,
            padding,
        } => {
            let side = |axis: usize| {
                let side = sizes[*source][axis];
                // A mirror shows no more than there is.
                let is_enough =
                    *padding != Padding::Mirror || side > before[axis].max(behind[axis]);
                is_enough.then_some(side + before[axis] + behind[axis])
            };
            [side(0)?, side(1)?]
        }
        Operation::Mean { .. } => [1; 2],
        Operation::Resize { source, resize } => {
            let side = |axis: usize| {
                #[expect(clippy::cast_precision_loss, reason = "sides are much smaller")]
                let side = sizes[*source][axis] as f64 * resize.scale[axis];
                // Scales such as 1.3 are not exact, but the result has to be.
                let whole = side.round();
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "it is a small whole number"
                )]
                let found = whole as usize;
                ((side - whole).abs() < 1e-3).then_some(found)
            };
            [side(0)?, side(1)?]
        }
        Operation::Rearrange { source, rearrange } => {
            let size = sizes[*source];
            let block = rearrange.block;
            if rearrange.is_into_planes {
                if size.iter().any(|side| !side.is_multiple_of(block)) {
                    return None;
                }
                size.map(|side| side / block)
            } else {
                size.map(|side| side * block)
            }
        }
        Operation::Warp { places, .. } => sizes[*places],
        Operation::Attend(attention) => {
            let size = sizes[attention.values.source];
            let others = [attention.queries, attention.keys];
            let fits = others.iter().all(|other| sizes[other.source] == size);
            if !fits || !attention.takes(size) {
                return None;
            }
            size
        }
        Operation::Normalize(normalize) => sizes[normalize.source],
    })
}

/// Which samples of the frame one of a picture depends on, along one side: for sample `n`
/// those from `unit * n + first` to `unit * n + last`.
#[derive(Clone, Copy, Debug)]
struct View {
    unit: f64,
    first: f64,
    last: f64,
}

impl View {
    const WHOLE: Self = Self {
        unit: 1.0,
        first: 0.0,
        last: 0.0,
    };

    /// For a picture whose sample `n` is made from samples `unit * n + first` to
    /// `unit * n + last` of this one.
    fn through(self, unit: f64, first: f64, last: f64) -> Self {
        Self {
            unit: self.unit * unit,
            first: self.first + self.unit * first,
            last: self.last + self.unit * last,
        }
    }

    /// For one that is made from samples of both.
    fn with(self, other: Self) -> Option<Self> {
        ((self.unit - other.unit).abs() < 1e-6 * self.unit).then_some(Self {
            unit: self.unit,
            first: self.first.min(other.first),
            last: self.last.max(other.last),
        })
    }
}

/// `None` stands for anywhere.
#[expect(
    clippy::cast_precision_loss,
    reason = "sides of windows and margins are small"
)]
fn view(operation: &Operation, views: &[Option<[View; 2]>]) -> Option<[View; 2]> {
    let each = |source: usize, view: &dyn Fn(View, usize) -> View| -> Option<[View; 2]> {
        let [across, down] = views[source]?;
        Some([view(across, 0), view(down, 1)])
    };
    match operation {
        Operation::Layer(layer) => {
            let made = each(layer.source, &|view, axis| {
                let window = layer.kind.window();
                let side = window.sides[axis] as f64;
                let stride = window.stride[axis] as f64;
                let before = window.before[axis] as f64;
                match layer.kind {
                    Kind::Gather(_) => view.through(stride, -before, side - 1.0 - before),
                    Kind::Spread(_) => view.through(
                        1.0 / stride,
                        (before - side + 1.0) / stride,
                        before / stride,
                    ),
                }
            })?;
            match layer.added_after {
                Some(other) => together(made, views[other]?),
                None => Some(made),
            }
        }
        Operation::Bend { source, .. } | Operation::Take { source, .. } => views[*source],
        Operation::Cut { source, before, .. } => each(*source, &|view, axis| {
            view.through(1.0, before[axis] as f64, before[axis] as f64)
        }),
        Operation::Pad { source, before, .. } => each(*source, &|view, axis| {
            view.through(1.0, -(before[axis] as f64), -(before[axis] as f64))
        }),
        // One sample for all, so where it comes from says nothing about the others.
        Operation::Mean { .. } => Some(
            [View {
                unit: 0.0,
                first: 0.0,
                last: 0.0,
            }; 2],
        ),
        Operation::Resize { source, resize } => each(*source, &|view, axis| {
            let unit = 1.0 / resize.scale[axis];
            let start = match resize.places {
                Places::Corners => unit / 2.0 - 0.5,
                Places::Starts => 0.0,
                // It is off by less than a sample.
                Places::Ends => unit / 2.0 - 0.5,
            };
            view.through(unit, start - 1.0, start + 1.0)
        }),
        Operation::Rearrange { source, rearrange } => each(*source, &|view, _| {
            let block = rearrange.block as f64;
            if rearrange.is_into_planes {
                view.through(block, 0.0, block - 1.0)
            } else {
                view.through(1.0 / block, (1.0 - block) / block, 0.0)
            }
        }),
        Operation::Combine(_) | Operation::Join(_) => {
            let mut made: Option<[View; 2]> = None;
            for source in operation.sources() {
                let view = views[source]?;
                made = match made {
                    _ if view[0].unit == 0.0 => made.or(Some(view)),
                    Some(before) if before[0].unit != 0.0 => Some(together(before, view)?),
                    _ => Some(view),
                };
            }
            made
        }
        // Any of its window, wherever in it the sample is.
        Operation::Attend(attention) => {
            let mut made = views[attention.values.source]?;
            for part in [attention.queries, attention.keys] {
                made = together(made, views[part.source]?)?;
            }
            let [across, down] = [0, 1].map(|axis| {
                let far = attention.window[axis] as f64 - 1.0;
                made[axis].through(1.0, -far, far)
            });
            Some([across, down])
        }
        Operation::Normalize(normalize) => views[normalize.source],
        Operation::Warp { .. } => None,
    }
}

fn together(one: [View; 2], other: [View; 2]) -> Option<[View; 2]> {
    Some([one[0].with(other[0])?, one[1].with(other[1])?])
}
