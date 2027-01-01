//! Where boxes are that nobody put anywhere.

use std::collections::BTreeMap;
use std::collections::BTreeSet;

use revontulet_workflow::Graph;

/// How wide a box is drawn.
pub(crate) const WIDTH: i32 = 190;

/// How high its heading is, in which the wire for the clip ends.
pub(crate) const HEAD: i32 = 30;

/// How high each row below the heading is.
pub(crate) const ROW: i32 = 22;

const COLUMN: i32 = WIDTH + 60;
const LANE: i32 = 150;

/// The place of each box: those that were put somewhere stay there, and the others follow what they
/// come from, to the right.
pub(crate) fn places(graph: &Graph) -> BTreeMap<usize, (i32, i32)> {
    let mut places: BTreeMap<usize, (i32, i32)> = BTreeMap::new();
    let mut taken: BTreeSet<(i32, i32)> = BTreeSet::new();
    for node in graph.nodes.values() {
        taken.extend(node.place.map(cell));
    }
    // Boxes come after those that they need, as the lines of a file do.
    for (id, node) in &graph.nodes {
        if let Some(place) = node.place {
            places.insert(*id, place);
            continue;
        }
        let sources: Vec<(i32, i32)> = node
            .sources()
            .filter_map(|source| places.get(&source).copied())
            .collect();
        let column = sources.iter().map(|place| cell(*place).0 + 1).max();
        let main = node.input.and_then(|input| places.get(&input));
        let mut lane = main.map_or(0, |place| cell(*place).1);
        let column = column.unwrap_or(0);
        while !taken.insert((column, lane)) {
            lane += 1;
        }
        places.insert(*id, (column * COLUMN + 20, lane * LANE + 20));
    }
    places
}

fn cell((right, down): (i32, i32)) -> (i32, i32) {
    (right.div_euclid(COLUMN), down.div_euclid(LANE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_lie_side_by_side() {
        let text = "open a\nas a\ncrop left=2\nuse a\nresize 2 2\nsave b.mkv\n";
        let graph = Graph::from_workflow(&text.parse().expect("it is right"));
        let places = places(&graph.expect("it can be drawn"));
        let all: BTreeSet<_> = places.values().collect();
        assert_eq!(all.len(), 4, "none on top of another: {places:?}");
        assert!(places[&1].0 < places[&2].0, "what follows is to the right");
        assert_eq!(places[&2].0, places[&3].0, "two that need the same");
    }
}
