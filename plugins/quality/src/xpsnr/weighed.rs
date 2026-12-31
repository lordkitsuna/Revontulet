//! The result from the sums over the blocks. There are only some hundred of them, and in small
//! pictures each weight depends on the ones before. So this is left to the CPU.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::Inputs;
use revontulet_api::PlaneLayout;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;

use super::NAME;
use super::layout;
use super::layout::Layout;
use super::layout::Measured;

/// In pictures with at most this many samples, a block weighs no more than its neighbours.
const SMALL: usize = 640 * 480;
/// Blocks of large pictures need more columns than this, or their details do not count.
const LEAST_COLUMNS: usize = 12;

struct Weighed {
    layout: Layout,
    output: ClipInfo,
    /// The square of the largest sample.
    peak: f64,
    bits: i32,
}

pub(super) fn weighed(blocks: Clip, layout: Layout) -> Clip {
    let mut output = blocks.info().clone();
    (output.width, output.height) = (1, 1);
    output.layout = if layout.planes.len() == 1 {
        PlaneLayout::Grey
    } else {
        PlaneLayout::Yuv444
    };
    let most = layout.info.sample.max_value();
    let most = most.expect("the clip is in whole numbers");
    let filter = Weighed {
        output,
        peak: f64::from(most).powi(2),
        bits: (u32::from(most) + 1).ilog2().cast_signed(),
        layout,
    };
    Clip::from_filter(vec![blocks], filter)
}

impl Weighed {
    /// The weights of all blocks. `details` and `motion` are their sums.
    fn weights(&self, details: &[f64], motion: &[f64]) -> Vec<f64> {
        let Layout { columns, rows, .. } = self.layout;
        let mut weights = Vec::with_capacity(columns * rows);
        for row in 0..rows {
            for column in 0..columns {
                let place = row * columns + column;
                weights.push(self.weight(column, row, details[place], motion[place]));
                if self.layout.info.width * self.layout.info.height <= SMALL {
                    hold_to_neighbours(&mut weights, column, columns, rows);
                }
            }
        }
        weights
    }

    fn weight(&self, column: usize, row: usize, details: f64, motion: f64) -> f64 {
        let (info, block) = (&self.layout.info, self.layout.blocks[0]);
        let margin = self.layout.margin();
        // How many samples the block has along a side, and how many of them have neighbours.
        let along = |number: usize, side: usize, length: usize| {
            let first = number * side;
            let end = (first + side).min(length);
            let inner = end.min(length.saturating_sub(margin));
            (end - first, inner.saturating_sub(first.max(margin)), inner)
        };
        let (width, inner_width, inner_end) = along(column, block.width, info.width);
        let (height, inner_height, _) = along(row, block.height, info.height);
        if inner_width == 0 || inner_height == 0 {
            return 1.0;
        }
        let details = if self.layout.is_large && inner_end - column * block.width <= LEAST_COLUMNS {
            0.0
        } else {
            details / (inner_width * inner_height) as f64
        };
        let activity = details + 2.0 * motion / (width * height) as f64;
        1.0 / activity.max(f64::from(self.bits - 6).exp2())
    }

    /// The result of a plane in dB. `sum` is that of its weighed squared errors. Without any, it is
    /// infinite.
    fn result(&self, plane: usize, sum: f64) -> f32 {
        let size = self.layout.planes[plane];
        let sum = if self.layout.is_weighed {
            let share = layout::share_of_4k(&self.layout.info).max(0.000_01);
            let mean = (16.0 * f64::from(2 * self.bits - 9).exp2() / share.sqrt()).sqrt();
            (sum * mean + 0.5).floor()
        } else {
            sum
        };
        let most = (size.width * size.height) as f64 * self.peak;
        (10.0 * (most / sum).log10()) as f32
    }
}

/// Lowers the last weight but one to the highest of its neighbours: the ones to the left, to the
/// right and above. In the last block of the picture, it does so to the last one too. This follows
/// FFmpeg in what counts as a neighbour at the ends of rows.
fn hold_to_neighbours(weights: &mut [f64], column: usize, columns: usize, rows: usize) {
    let last = weights.len() - 1;
    let mut most = if column == 0 {
        if last > 1 { weights[last - 2] } else { 0.0 }
    } else if column > 1 {
        weights[last - 2].max(weights[last])
    } else {
        weights[last]
    };
    if last > columns {
        most = most.max(weights[last - 1 - columns]);
    }
    if last > 0 {
        weights[last - 1] = weights[last - 1].min(most);
    }
    if last + 1 == columns * rows && last > columns {
        weights[last] = weights[last].min(weights[last - 1].max(weights[last - columns]));
    }
}

impl Filter for Weighed {
    fn name(&self) -> &'static str {
        NAME
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(0, n);
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let blocks = inputs.get(0, n)?;
        let mut numbers = Vec::with_capacity(self.layout.columns * self.layout.rows);
        for row in blocks.rows::<f32>(0)? {
            numbers.extend(row.iter().map(|&number| f64::from(number)));
        }
        let mut sums = numbers.chunks_exact(self.layout.columns * self.layout.rows);
        let mut next = || {
            sums.next()
                .expect("there are sums for all that is measured")
        };
        let mut errors = Vec::new();
        let (mut details, mut motion) = (&[][..], &[][..]);
        for measured in self.layout.measured() {
            match measured {
                Measured::Errors(_) => errors.push(next()),
                Measured::Details => details = next(),
                Measured::Motion => motion = next(),
            }
        }
        let weights = if self.layout.is_weighed {
            self.weights(details, motion)
        } else {
            vec![1.0; details.len()]
        };
        let mut output = context.new_frame_like(blocks);
        for (plane, errors) in errors.into_iter().enumerate() {
            let weighed = errors.iter().zip(&weights);
            let sum: f64 = weighed.map(|(error, weight)| error * weight).sum();
            for row in output.rows_mut::<f32>(plane)? {
                row.fill(self.result(plane, sum));
            }
        }
        Ok(output.finish())
    }
}
