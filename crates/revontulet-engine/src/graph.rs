//! All clips that an output is made from, as a list.

use std::collections::HashMap;

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::Result;
use revontulet_api::internals;
use revontulet_api::internals::Maker;

use crate::filter_call;

/// All clips that an output is made from, each listed once.
#[derive(Debug)]
pub struct Graph {
    nodes: Vec<Node>,
}

#[derive(Debug)]
struct Node {
    clip: Clip,
    /// Positions of the inputs in the graph's list.
    inputs: Vec<usize>,
    /// Whether its filter offers to work on the GPU.
    is_for_gpu: bool,
    /// Whether such a filter reads its frames.
    is_read_on_gpu: bool,
}

impl Graph {
    /// Position of the output clip. No other clip reads from it.
    pub(crate) const OUTPUT: usize = 0;

    /// Lists the clips and checks each one.
    ///
    /// # Errors
    /// [`Error::InvalidArgument`] naming the filter whose output has an
    /// impossible size or length. If a filter panicked in an earlier render,
    /// that panic's error.
    pub fn try_new(output: &Clip) -> Result<Self> {
        let mut nodes = vec![Node::try_new(output)?];
        let mut positions = HashMap::from([(internals::node_id(output), Self::OUTPUT)]);
        let mut current = 0;
        while current < nodes.len() {
            let clip = nodes[current].clip.clone();
            for input in internals::inputs(&clip) {
                let id = internals::node_id(input);
                let position = if let Some(&known) = positions.get(&id) {
                    known
                } else {
                    nodes.push(Node::try_new(input)?);
                    positions.insert(id, nodes.len() - 1);
                    nodes.len() - 1
                };
                nodes[current].inputs.push(position);
            }
            current += 1;
        }
        Ok(Self { nodes })
    }

    /// The nodes whose frames come from a source.
    pub(crate) fn sources(&self) -> impl Iterator<Item = usize> {
        self.nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| matches!(internals::maker(&node.clip), Maker::Source(_)))
            .map(|(position, _)| position)
    }

    /// Asks every filter whether it works on the GPU, and remembers it.
    ///
    /// # Errors
    /// [`Error::InFilter`] if a filter panics.
    pub(crate) fn find_gpu_filters(&mut self) -> Result<()> {
        for node in &mut self.nodes {
            node.is_for_gpu = filter_call::has_gpu(&node.clip)?;
        }
        let readers = self.nodes.iter().filter(|node| node.is_for_gpu);
        let read: Vec<usize> = readers.flat_map(|node| node.inputs.clone()).collect();
        for node in read {
            self.nodes[node].is_read_on_gpu = true;
        }
        Ok(())
    }

    /// Whether the node's filter works on the GPU, if the render has one.
    pub(crate) fn is_for_gpu(&self, node: usize) -> bool {
        self.nodes[node].is_for_gpu
    }

    /// Whether a filter that works on the GPU reads the node's frames.
    pub(crate) fn is_read_on_gpu(&self, node: usize) -> bool {
        self.nodes[node].is_read_on_gpu
    }

    pub(crate) fn has_gpu_filter(&self) -> bool {
        self.nodes.iter().any(|node| node.is_for_gpu)
    }

    pub(crate) fn clip(&self, node: usize) -> &Clip {
        &self.nodes[node].clip
    }

    /// The node that input number `input` of `node` reads from.
    pub(crate) fn input(&self, node: usize, input: usize) -> usize {
        self.nodes[node].inputs[input]
    }

    /// The error of a panic in any of the filters, in this render or another.
    pub(crate) fn recorded_panic(&self) -> Option<&Error> {
        self.nodes
            .iter()
            .find_map(|node| internals::recorded_panic(&node.clip))
    }
}

impl Node {
    fn try_new(clip: &Clip) -> Result<Self> {
        if let Some(error) = internals::recorded_panic(clip) {
            return Err(error.clone());
        }
        if let Err(error) = clip.info().validate() {
            return Err(Error::InvalidArgument {
                filter: internals::name(clip),
                argument: "output",
                reason: error.to_string(),
            });
        }
        Ok(Self {
            clip: clip.clone(),
            inputs: Vec::new(),
            is_for_gpu: false,
            is_read_on_gpu: false,
        })
    }
}
