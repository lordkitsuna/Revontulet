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

/// What a filter does if there is a GPU.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GpuRole {
    /// It works on the CPU, or is a source.
    None,
    /// It hands on frames wherever they are.
    PassesFramesOn,
    Works,
}

#[derive(Debug)]
struct Node {
    clip: Clip,
    /// Positions of the inputs in the graph's list.
    inputs: Vec<usize>,
    /// The most filters between it and the output.
    depth: usize,
    gpu_role: GpuRole,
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
        let mut graph = Self { nodes };
        graph.find_depths();
        Ok(graph)
    }

    /// Goes from the output to the sources, and to a node only after all that read it.
    fn find_depths(&mut self) {
        let mut readers = vec![0; self.nodes.len()];
        for node in &self.nodes {
            for &input in &node.inputs {
                readers[input] += 1;
            }
        }
        let mut next = vec![Self::OUTPUT];
        while let Some(node) = next.pop() {
            let depth = self.nodes[node].depth + 1;
            for input in self.nodes[node].inputs.clone() {
                self.nodes[input].depth = self.nodes[input].depth.max(depth);
                readers[input] -= 1;
                if readers[input] == 0 {
                    next.push(input);
                }
            }
        }
    }

    /// For each node, the most filters between it and the output.
    pub(crate) fn depths(&self) -> Vec<usize> {
        self.nodes.iter().map(|node| node.depth).collect()
    }

    /// The nodes whose frames come from a source.
    pub(crate) fn sources(&self) -> impl Iterator<Item = usize> {
        self.nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| matches!(internals::maker(&node.clip), Maker::Source(_)))
            .map(|(position, _)| position)
    }

    /// The bytes of the largest frame that is made for each output frame, or again and again. A clip
    /// of a single frame, such as the numbers of a neural network, has it made only once.
    pub(crate) fn largest_frame(&self) -> usize {
        let is_made_again = |node: &&Node| node.clip.info().frame_count > 1;
        let output = self.nodes.iter().take(1);
        let others = self.nodes.iter().filter(is_made_again);
        let bytes = |node: &Node| node.clip.info().shape().byte_count().unwrap_or(usize::MAX);
        output.chain(others).map(bytes).max().unwrap_or(0)
    }

    /// Asks every filter whether it works on the GPU, and remembers it.
    ///
    /// # Errors
    /// [`Error::InFilter`] if a filter panics.
    pub(crate) fn find_gpu_filters(&mut self) -> Result<()> {
        for node in &mut self.nodes {
            node.gpu_role = filter_call::gpu_role(&node.clip)?;
        }
        let works = |&node: &usize| self.nodes[node].gpu_role == GpuRole::Works;
        let mut readers: Vec<usize> = (0..self.nodes.len()).filter(works).collect();
        while let Some(reader) = readers.pop() {
            for input in self.nodes[reader].inputs.clone() {
                let input_node = &mut self.nodes[input];
                let is_new = !std::mem::replace(&mut input_node.is_read_on_gpu, true);
                if is_new && input_node.gpu_role == GpuRole::PassesFramesOn {
                    readers.push(input);
                }
            }
        }
        Ok(())
    }

    /// What the node's filter does if the render has a GPU.
    pub(crate) fn gpu_role(&self, node: usize) -> GpuRole {
        self.nodes[node].gpu_role
    }

    pub(crate) fn has_gpu_filter(&self) -> bool {
        self.nodes
            .iter()
            .any(|node| node.gpu_role == GpuRole::Works)
    }

    /// Whether a filter that works on the GPU reads the node's frames, maybe
    /// through others that pass them on.
    pub(crate) fn is_read_on_gpu(&self, node: usize) -> bool {
        self.nodes[node].is_read_on_gpu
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
            return Err(Error::invalid_argument(
                internals::name(clip).to_owned(),
                "output",
                error.to_string(),
            ));
        }
        Ok(Self {
            clip: clip.clone(),
            inputs: Vec::new(),
            depth: 0,
            gpu_role: GpuRole::None,
            is_read_on_gpu: false,
        })
    }
}

#[cfg(all(test, not(loom)))]
mod tests {
    use revontulet_api::ClipInfo;
    use revontulet_api::Filter;
    use revontulet_api::Frame;
    use revontulet_api::FrameShape;
    use revontulet_api::Inputs;
    use revontulet_api::PlaneLayout;
    use revontulet_api::RenderContext;
    use revontulet_api::Requests;
    use revontulet_api::SampleFormat;

    use super::*;

    struct Empty {
        output: ClipInfo,
    }

    impl Filter for Empty {
        fn name(&self) -> &'static str {
            "test.empty"
        }

        fn output(&self) -> &ClipInfo {
            &self.output
        }

        fn request(&self, _n: usize, _requests: &mut Requests) {}

        fn render(&self, _n: usize, _: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
            Ok(context.new_frame().finish())
        }
    }

    fn reading(inputs: &[&Clip]) -> Clip {
        let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 1, 1);
        let output = ClipInfo::try_new(shape, 1).expect("a valid clip");
        let inputs = inputs.iter().map(|&clip| clip.clone()).collect();
        Clip::from_filter(inputs, Empty { output })
    }

    /// Going down every way would take 2^64 steps.
    #[test]
    fn clips_that_are_read_twice_are_visited_once() {
        let mut clip = reading(&[]);
        for _ in 0..64 {
            clip = reading(&[&clip, &clip]);
        }
        let graph = Graph::try_new(&clip).expect("a valid graph");
        let expected: Vec<usize> = (0..=64).collect();
        assert_eq!(graph.depths(), expected, "each is one further away");
    }

    #[test]
    fn the_longest_way_to_the_output_counts() {
        let first = reading(&[]);
        let second = reading(&[&first]);
        let third = reading(&[&second]);
        let fourth = reading(&[&third]);
        // It reads the second near the output, where the third reads it far away.
        let near = reading(&[&second]);
        for inputs in [[&near, &fourth], [&fourth, &near]] {
            let graph = Graph::try_new(&reading(&inputs)).expect("a valid graph");
            let depths = graph.depths();
            for (clip, expected) in [(&first, 4), (&second, 3), (&third, 2), (&fourth, 1)] {
                let id = internals::node_id(clip);
                let is_it = |node: &Node| internals::node_id(&node.clip) == id;
                let node = graph.nodes.iter().position(is_it).expect("it is read");
                assert_eq!(depths[node], expected, "node {node} of {depths:?}");
            }
        }
    }
}
