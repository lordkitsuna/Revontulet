//! A clip of one frame that holds the weights, as that is how a GPU gets and keeps them.

use std::sync::Arc;

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameShape;
use revontulet_api::Inputs;
use revontulet_api::PlaneLayout;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::SampleFormat;

use crate::network::FOUR;
use crate::network::Network;

/// How many fours are in a row.
pub(crate) const FOURS: usize = 4096;

struct Store {
    output: ClipInfo,
    network: Arc<Network>,
}

pub(crate) fn clip(network: &Arc<Network>) -> Result<Clip> {
    let width = FOURS * FOUR;
    let rows = network.program.numbers.len().div_ceil(width);
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, width, rows);
    let store = Store {
        output: ClipInfo::try_new(shape, 1)?,
        network: Arc::clone(network),
    };
    Ok(Clip::from_filter(Vec::new(), store))
}

impl Filter for Store {
    fn name(&self) -> &'static str {
        "weights"
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, _n: usize, _requests: &mut Requests) {}

    fn render(&self, _n: usize, _inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let mut frame = context.new_frame();
        let numbers = self.network.program.numbers.chunks(FOURS * FOUR);
        for (row, numbers) in frame.rows_mut::<f32>(0)?.zip(numbers) {
            row[..numbers.len()].copy_from_slice(numbers);
        }
        Ok(frame.finish())
    }
}
