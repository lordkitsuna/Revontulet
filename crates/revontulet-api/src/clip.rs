//! A clip: one node of the graph a script builds.

use std::fmt;
use std::sync::Arc;
use std::sync::OnceLock;

use crate::ClipInfo;
use crate::Error;
use crate::Filter;
use crate::Source;

/// A video that can be rendered frame by frame. Cloning is cheap: the copies
/// share the same filter.
#[derive(Clone)]
pub struct Clip {
    // Shared because one clip may feed several filters.
    node: Arc<Node>,
}

struct Node {
    name: String,
    info: ClipInfo,
    inputs: Vec<Clip>,
    maker: Maker,
    /// The first panic of the filter. Its state may be damaged since.
    panic: OnceLock<Error>,
}

/// What makes the frames of a clip.
pub(crate) enum Maker {
    Filter(Box<dyn Filter>),
    Source(Box<dyn Source>),
}

impl Clip {
    /// The clip that `filter` makes from `inputs`. A filter refers to them by
    /// their position in this list.
    #[must_use]
    pub fn from_filter(inputs: Vec<Clip>, filter: impl Filter) -> Self {
        Self {
            node: Arc::new(Node {
                name: filter.name().to_owned(),
                info: filter.output().clone(),
                inputs,
                maker: Maker::Filter(Box::new(filter)),
                panic: OnceLock::new(),
            }),
        }
    }

    /// The clip that `source` reads.
    #[must_use]
    pub fn from_source(source: impl Source) -> Self {
        Self {
            node: Arc::new(Node {
                name: source.name().to_owned(),
                info: source.output().clone(),
                inputs: Vec::new(),
                maker: Maker::Source(Box::new(source)),
                panic: OnceLock::new(),
            }),
        }
    }

    /// The format, size and length of this clip.
    #[must_use]
    pub fn info(&self) -> &ClipInfo {
        &self.node.info
    }

    pub(crate) fn name(&self) -> &str {
        &self.node.name
    }

    pub(crate) fn inputs(&self) -> &[Clip] {
        &self.node.inputs
    }

    pub(crate) fn maker(&self) -> &Maker {
        &self.node.maker
    }

    pub(crate) fn node_id(&self) -> usize {
        Arc::as_ptr(&self.node).addr()
    }

    pub(crate) fn record_panic(&self, error: Error) {
        self.node.panic.get_or_init(|| error);
    }

    pub(crate) fn recorded_panic(&self) -> Option<&Error> {
        self.node.panic.get()
    }
}

impl fmt::Debug for Clip {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Clip")
            .field("filter", &self.node.name)
            .field("info", &self.node.info)
            .finish_non_exhaustive()
    }
}
