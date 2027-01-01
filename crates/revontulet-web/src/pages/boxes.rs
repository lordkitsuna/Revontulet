//! The boxes and wires, and the settings of the selected box.

use std::collections::BTreeMap;

use maud::Markup;
use maud::html;
use revontulet_workflow::Graph;
use revontulet_workflow::Node;
use revontulet_workflow::SettingInfo;
use revontulet_workflow::StepInfo;

use crate::edit;
use crate::edit::Drawing;
use crate::pages::settings;
use crate::places;
use crate::places::HEAD;
use crate::places::ROW;
use crate::places::WIDTH;

/// Everything that changes when the user does something.
pub(crate) fn editor(drawing: &Drawing) -> Markup {
    html! {
        @if let Some(refusal) = &drawing.refusal {
            p.refusal role="alert" { (refusal) }
        }
        div #canvas {
            @match &drawing.graph {
                Ok(graph) => (boxes(graph, drawing)),
                Err(problem) => p.refusal role="alert" {
                    (problem) ". Correct it in the text below."
                }
            }
        }
        p #problem role="status" {}
        div #settings {
            @if let Ok(graph) = &drawing.graph
                && let Some(id) = drawing.selected
                && let Some(node) = graph.nodes.get(&id) {
                (settings::settings(graph, id, node))
            } @else {
                p { "Click a node for its settings. Drag from the dot on its right to the dot of \
                     another to connect them." }
            }
        }
        details #text-view {
            summary { "As text" }
            textarea #text spellcheck="false" aria-label="The workflow as text" {
                // HTML drops the first line break, which may be one of the text.
                "\n" (drawing.text)
            }
            button type="button" data-do="apply-text" { "Use this text" }
        }
    }
}

/// The settings of a step that are wires, in the order of their dots.
fn clip_settings(node: &Node) -> Vec<SettingInfo> {
    let settings = edit::known(&node.step).map(StepInfo::settings);
    let settings = settings.unwrap_or_default().into_iter();
    settings
        .filter(|setting| revontulet_workflow::takes_clips(&setting.input))
        .collect()
}

fn boxes(graph: &Graph, drawing: &Drawing) -> Markup {
    const EDGE: i32 = 300;
    let places = places::places(graph);
    let farthest = |far: fn(&(i32, i32)) -> i32| places.values().map(far).max().unwrap_or(0);
    let size = format!(
        "width:{}px;height:{}px",
        farthest(|place| place.0) + WIDTH + EDGE,
        farthest(|place| place.1) + EDGE
    );
    html! {
        @let before: Vec<String> = drawing.before.iter().map(usize::to_string).collect();
        div #sheet style=(size) data-before=(before.join(" ")) {
            svg #wires aria-hidden="true" {
                @for (id, node) in &graph.nodes {
                    (wires(&places, *id, node, drawing.selected))
                }
            }
            @for (id, node) in &graph.nodes {
                (one_box(*id, node, places[id], drawing.selected == Some(*id)))
            }
        }
    }
}

fn wires(
    places: &BTreeMap<usize, (i32, i32)>,
    to: usize,
    node: &Node,
    selected: Option<usize>,
) -> Markup {
    let mut wires: Vec<(usize, String, i32)> = Vec::new();
    wires.extend(node.input.map(|from| (from, String::new(), HEAD / 2)));
    let mut down = HEAD + ROW / 2;
    for setting in clip_settings(node) {
        for from in node.clips.get(setting.name).into_iter().flatten() {
            wires.push((*from, setting.name.to_owned(), down));
        }
        down += ROW;
    }
    let (right, top) = places[&to];
    html! {
        @for (from, input, down) in wires {
            @let start = places[&from];
            path.near[selected == Some(from) || selected == Some(to)] d=(curve((start.0 + WIDTH, start.1 + HEAD / 2), (right, top + down)))
                data-from=(from) data-to=(to) data-input=(input) data-down=(down) {
                title { "Click to take this connection away" }
            }
        }
    }
}

/// The same as `curve` in `editor.js`, which draws them while a box moves.
fn curve(from: (i32, i32), to: (i32, i32)) -> String {
    let bend = ((to.0 - from.0).abs() / 2).max(30);
    format!(
        "M{} {}C{} {} {} {} {} {}",
        from.0,
        from.1,
        from.0 + bend,
        from.1,
        to.0 - bend,
        to.1,
        to.0,
        to.1
    )
}

fn one_box(id: usize, node: &Node, place: (i32, i32), is_selected: bool) -> Markup {
    /// The longest text that fits into a box, in letters.
    const LONGEST: usize = 26;
    let shortened = |text: String| match text.char_indices().nth(LONGEST) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text,
    };
    html! {
        div.box.selected[is_selected] tabindex="0" data-box=(id) data-line=(node.line)
            data-before=[node.input]
            style={ "left:" (place.0) "px;top:" (place.1) "px;width:" (WIDTH) "px" } {
            div.head {
                @if node.step != "open" {
                    span.dot.in data-input="" title="Its clip" {}
                }
                (node.step.replace('_', " "))
                @if node.step != "save" {
                    span.dot.out title="Drag to another node" {}
                }
            }
            @for setting in clip_settings(node) {
                div.row {
                    span.dot.in data-input=(setting.name) title=(setting.about) {}
                    (setting.name.replace('_', " "))
                }
            }
            @for (name, value) in &node.settings {
                // Of a file, its name without the folders says more.
                @let value = value.rsplit(['/', '\\']).next().filter(|_| name == "file").unwrap_or(value);
                div.row.set title={ (name) "=" (value) } {
                    (shortened(format!("{}: {value}", name.replace('_', " "))))
                }
            }
        }
    }
}
