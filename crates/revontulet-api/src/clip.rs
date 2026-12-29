//! A clip: one node of the graph a script builds.

use std::fmt;
use std::sync::Arc;
use std::sync::OnceLock;

use crate::ClipInfo;
use crate::Error;
use crate::Filter;

/// A video that can be rendered frame by frame. Cloning is cheap: the copies
/// share the same filter.
#[derive(Clone)]
pub struct Clip {
    // Shared because one clip may feed several filters.
    node: Arc<Node>,
}

struct Node {
    name: &'static str,
    info: ClipInfo,
    inputs: Vec<Clip>,
    filter: Box<dyn Filter>,
    /// The first panic of the filter. Its state may be damaged since.
    panic: OnceLock<Error>,
}

impl Clip {
    /// The clip that `filter` makes from `inputs`. A filter refers to them by
    /// their position in this list.
    #[must_use]
    pub fn from_filter(inputs: Vec<Clip>, filter: impl Filter) -> Self {
        Self {
            node: Arc::new(Node {
                name: filter.name(),
                info: filter.output().clone(),
                inputs,
                filter: Box::new(filter),
                panic: OnceLock::new(),
            }),
        }
    }

    /// The format, size and length of this clip.
    #[must_use]
    pub fn info(&self) -> &ClipInfo {
        &self.node.info
    }

    pub(crate) fn name(&self) -> &'static str {
        self.node.name
    }

    pub(crate) fn inputs(&self) -> &[Clip] {
        &self.node.inputs
    }

    pub(crate) fn filter(&self) -> &dyn Filter {
        self.node.filter.as_ref()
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
