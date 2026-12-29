//! A clip: one node of the graph a script builds.

use std::fmt;
use std::sync::Arc;

use crate::ClipInfo;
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

    pub(crate) fn is_same_node(&self, other: &Clip) -> bool {
        Arc::ptr_eq(&self.node, &other.node)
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
