//! What users do to boxes and wires, done to the text of the workflow.

use std::collections::BTreeMap;

use revontulet_workflow::Graph;
use revontulet_workflow::Input;
use revontulet_workflow::Node;
use revontulet_workflow::SettingInfo;
use revontulet_workflow::StepInfo;
use revontulet_workflow::Workflow;

/// The fields of a form, as browsers send them.
pub(crate) struct Fields(pub(crate) Vec<(String, String)>);

impl Fields {
    /// A field, or nothing if it is not there.
    pub(crate) fn text(&self, name: &str) -> &str {
        let mut fields = self.0.iter();
        let found = fields.find(|(other, _)| other == name);
        found.map_or("", |(_, value)| value.as_str())
    }

    pub(crate) fn number<T: std::str::FromStr>(&self, name: &str) -> Option<T> {
        self.text(name).parse().ok()
    }
}

/// A workflow to draw.
pub(crate) struct Drawing {
    pub(crate) text: String,
    /// What is wrong with the text, if it cannot be drawn.
    pub(crate) graph: Result<Graph, String>,
    /// The box whose settings show.
    pub(crate) selected: Option<usize>,
    /// The number that each box had before, in the order of the boxes, as actions may be on their
    /// way that name those. Empty if the boxes are not those from before.
    pub(crate) before: Vec<usize>,
    /// Why what the user did was not done.
    pub(crate) refusal: Option<String>,
}

impl Drawing {
    pub(crate) fn of(text: String, selected: Option<usize>) -> Self {
        let graph = text
            .parse::<Workflow>()
            .and_then(|workflow| Graph::from_workflow(&workflow))
            .map_err(|problem| problem.to_string());
        let is_there = |id: &usize| {
            graph
                .as_ref()
                .is_ok_and(|graph| graph.nodes.contains_key(id))
        };
        Self {
            selected: selected.filter(is_there),
            text,
            graph,
            before: Vec::new(),
            refusal: None,
        }
    }

    /// Does what the form says to its text.
    pub(crate) fn edited(fields: &Fields) -> Self {
        let before = Self::of(fields.text("text").to_owned(), fields.number("selected"));
        let Ok(graph) = &before.graph else {
            return before;
        };
        match change(graph.clone(), before.selected, fields) {
            Ok(changed) => Self {
                before: changed.before,
                ..Self::of(changed.text, changed.selected)
            },
            Err(refusal) => Self {
                refusal: Some(refusal),
                ..before
            },
        }
    }
}

/// What an action made of a text.
struct Changed {
    text: String,
    selected: Option<usize>,
    before: Vec<usize>,
}

fn change(mut graph: Graph, selected: Option<usize>, fields: &Fields) -> Result<Changed, String> {
    let id = || {
        let id = fields
            .number("box")
            .filter(|id| graph.nodes.contains_key(id));
        id.ok_or_else(|| "that node is gone".to_owned())
    };
    let selected = match fields.text("action") {
        "" => {
            return Ok(Changed {
                text: fields.text("text").to_owned(),
                selected,
                before: Vec::new(),
            });
        }
        "add" => Some(add(&mut graph, selected, fields)?),
        "remove" => {
            let id = id()?;
            graph.remove(id);
            None
        }
        "move" => {
            let (id, place) = (id()?, place(fields));
            node(&mut graph, id)?.place = place;
            Some(id)
        }
        "wire" => {
            let (to, from) = (id()?, fields.number("from"));
            wire(&mut graph, from, to, fields.text("input"))?;
            Some(to)
        }
        "unwire" => {
            let id = id()?;
            let node = node(&mut graph, id)?;
            match fields.text("input") {
                "" => node.input = None,
                name => {
                    let from = fields.number("from");
                    if name == "clips" && from.is_some_and(|from| node.formula_names(from)) {
                        return Err("the formula names that clip: change the formula".to_owned());
                    }
                    let clips = node.clips.get_mut(name).ok_or("that connection is gone")?;
                    // The same clip may be there twice.
                    if let Some(place) = clips.iter().position(|clip| Some(*clip) == from) {
                        clips.remove(place);
                    }
                }
            }
            Some(id)
        }
        "set" => {
            let id = id()?;
            set(node(&mut graph, id)?, fields)?;
            Some(id)
        }
        "tidy" => {
            for node in graph.nodes.values_mut() {
                node.place = None;
            }
            selected
        }
        other => return Err(format!("there is no action `{other}`")),
    };
    let order = graph.order().map_err(|problem| problem.text)?;
    let workflow = graph.to_workflow().map_err(|problem| problem.text)?;
    // Drawn again, the boxes are numbered in the order of their lines.
    let selected = selected.and_then(|id| order.iter().position(|other| *other == id));
    Ok(Changed {
        text: workflow.to_string(),
        selected: selected.map(|place| place + 1),
        before: order,
    })
}

fn node(graph: &mut Graph, id: usize) -> Result<&mut Node, String> {
    let node = graph.nodes.get_mut(&id);
    node.ok_or_else(|| "that node is gone".to_owned())
}

fn place(fields: &Fields) -> Option<(i32, i32)> {
    let limited = |name| {
        let number: f64 = fields.number(name)?;
        #[expect(
            clippy::cast_possible_truncation,
            reason = "casts of floats stay in range"
        )]
        let number = number.round() as i32;
        Some(number.clamp(0, revontulet_workflow::FARTHEST))
    };
    Some((limited("right")?, limited("down")?))
}

/// Adds a box: where it was dropped, without wires; or else behind the selected one.
fn add(graph: &mut Graph, after: Option<usize>, fields: &Fields) -> Result<usize, String> {
    let step = known(fields.text("step")).ok_or("there is no such step")?;
    let mut new = Node::new(step.name);
    new.place = place(fields);
    let after = after.or_else(|| graph.nodes.keys().next_back().copied());
    // Nothing comes after `save`, but the next step can come before it.
    let after = after.and_then(|id| {
        let node = graph.nodes.get(&id)?;
        if node.step == "save" {
            node.input
        } else {
            Some(id)
        }
    });
    let is_behind = new.place.is_none() && step.name != "open";
    if is_behind {
        new.input = after;
    }
    let id = graph.add(new)?;
    if is_behind && step.name != "save" {
        for (other, node) in &mut graph.nodes {
            if *other != id && node.input.is_some() && node.input == after {
                node.input = Some(id);
            }
        }
    }
    Ok(id)
}

fn wire(graph: &mut Graph, from: Option<usize>, to: usize, input: &str) -> Result<(), String> {
    let source = from.and_then(|from| graph.nodes.get(&from).map(|node| (from, node)));
    let (from, source) = source.ok_or("that node is gone")?;
    if source.step == "save" {
        return Err("`save` gives no clip to go on with".to_owned());
    }
    if graph.depends(from, to) {
        return Err("a clip cannot come from itself".to_owned());
    }
    let node = node(graph, to)?;
    if input.is_empty() {
        if node.step == "open" {
            return Err("`open` takes no clip".to_owned());
        }
        node.input = Some(from);
        return Ok(());
    }
    let settings = known(&node.step)
        .map(StepInfo::settings)
        .unwrap_or_default();
    let setting = settings.into_iter().find(|setting| setting.name == input);
    let setting = setting.filter(|setting| revontulet_workflow::takes_clips(&setting.input));
    let setting = setting.ok_or("that takes no clip")?;
    let clips = node.clips.entry(input.to_owned()).or_default();
    if !takes_several(&setting) {
        clips.clear();
    }
    clips.push(from);
    Ok(())
}

pub(crate) fn takes_several(setting: &SettingInfo) -> bool {
    matches!(setting.input, Input::List(_))
}

/// Takes the settings of a box from its form. What is empty or as usual is left out of the text.
fn set(node: &mut Node, fields: &Fields) -> Result<(), String> {
    let step = known(&node.step).ok_or("there is no such step")?;
    for setting in step.settings() {
        let field = format!("set.{}", setting.name);
        let Some((_, value)) = fields.0.iter().find(|(name, _)| *name == field) else {
            continue;
        };
        let value = value.trim();
        // A part of it can have turned it on, which takes a word to turn off again.
        let has_parts = part_of(&setting, &node.settings);
        let is_usual = setting.default.as_deref() == Some(value) && !has_parts;
        if value.is_empty() || is_usual {
            node.settings.remove(setting.name);
        } else {
            node.settings
                .insert(setting.name.to_owned(), value.to_owned());
        }
    }
    Ok(())
}

/// Whether settings are there that belong to this one, as `noise_rows` does to `noise`.
pub(crate) fn part_of(setting: &SettingInfo, settings: &BTreeMap<String, String>) -> bool {
    let start = format!("{}_", setting.name);
    setting.input == Input::YesNo && settings.keys().any(|name| name.starts_with(&start))
}

pub(crate) fn known(step: &str) -> Option<&'static StepInfo> {
    revontulet_workflow::steps().find(|known| known.name == step)
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: &str = "open a.mkv\ncrop left=2\nsave b.mkv\n";

    fn after(text: &str, selected: &str, action: &[(&str, &str)]) -> Drawing {
        let mut fields = vec![("text", text), ("selected", selected)];
        fields.extend(action);
        let owned = |(name, value): (&str, &str)| (name.to_owned(), value.to_owned());
        Drawing::edited(&Fields(fields.into_iter().map(owned).collect()))
    }

    #[test]
    fn steps_go_behind_the_selected_one() {
        for (selected, step, expected, now) in [
            (
                "1",
                "deband",
                "open a.mkv\ndeband\ncrop left=2\nsave b.mkv\n",
                2,
            ),
            (
                "3",
                "deband",
                "open a.mkv\ncrop left=2\ndeband\nsave b.mkv\n",
                3,
            ),
            (
                "",
                "deband",
                "open a.mkv\ncrop left=2\ndeband\nsave b.mkv\n",
                3,
            ),
            (
                "2",
                "open",
                "open a.mkv\ncrop left=2\nsave b.mkv\nopen\n",
                4,
            ),
            (
                "2",
                "save",
                "open a.mkv\ncrop left=2\nsave b.mkv\nsave\n",
                4,
            ),
        ] {
            let drawing = after(START, selected, &[("action", "add"), ("step", step)]);
            assert_eq!(drawing.text, expected, "{step} after {selected}");
            assert_eq!(drawing.selected, Some(now), "{step} after {selected}");
        }
    }

    #[test]
    fn settings_are_written_if_they_are_not_usual() {
        let fields = [
            ("action", "set"),
            ("box", "2"),
            ("set.left", "0"),
            ("set.top", " 8 "),
        ];
        let drawing = after(START, "2", &fields);
        assert_eq!(
            drawing.text, "open a.mkv\ncrop top=8\nsave b.mkv\n",
            "only the top"
        );
    }

    #[test]
    fn wires_can_be_moved_but_not_into_a_circle() {
        let text = "open a.mkv\nopen b.mkv\noverlay\nsave c.mkv\n";
        let wire = [
            ("action", "wire"),
            ("box", "3"),
            ("from", "1"),
            ("input", "over"),
        ];
        let drawing = after(text, "", &wire);
        assert_eq!(
            drawing.text, "open a.mkv\nas clip1\nopen b.mkv\noverlay clip1\nsave c.mkv\n",
            "a on b"
        );
        for (from, to, input) in [
            ("2", "2", ""),
            ("3", "2", ""),
            ("1", "2", "left"),
            ("9", "2", ""),
        ] {
            let wire = [
                ("action", "wire"),
                ("box", to),
                ("from", from),
                ("input", input),
            ];
            let drawing = after(START, "", &wire);
            assert!(drawing.refusal.is_some(), "{from} to {to} {input}");
            assert_eq!(drawing.text, START, "nothing changed");
        }
    }

    #[test]
    fn boxes_stay_where_they_are_put() {
        let fields = [
            ("action", "move"),
            ("box", "2"),
            ("right", "300.4"),
            ("down", "-9"),
        ];
        let drawing = after(START, "", &fields);
        assert!(
            drawing.text.ends_with("# places: open; crop 300,0; save\n"),
            "{}",
            drawing.text
        );
        let tidy = after(&drawing.text, "", &[("action", "tidy")]);
        assert_eq!(tidy.text, START, "as before");
    }

    #[test]
    fn a_setting_with_parts_can_be_turned_off() {
        let text = "open a\nqtgmc top_first noise_is_steady=no\nsave b.mkv\n";
        let off = after(
            text,
            "2",
            &[("action", "set"), ("box", "2"), ("set.noise", "no")],
        );
        assert!(off.text.contains("noise=no"), "{}", off.text);
        let text = "open a\nqtgmc top_first noise=yes\nsave b.mkv\n";
        let off = after(
            text,
            "2",
            &[("action", "set"), ("box", "2"), ("set.noise", "no")],
        );
        assert!(!off.text.contains("noise"), "not needed: {}", off.text);
    }

    #[test]
    fn wires_and_boxes_go_one_at_a_time() {
        let text = "open a\nas a\nopen b\nas b\nopen c\njoin a,b\nsave d.mkv\n";
        let wire = [
            ("action", "unwire"),
            ("box", "4"),
            ("input", "next"),
            ("from", "1"),
        ];
        let drawing = after(text, "", &wire);
        assert!(
            drawing.text.contains("join b\n"),
            "only a went: {}",
            drawing.text
        );
        let drawing = after(START, "2", &[("action", "remove"), ("box", "2")]);
        assert_eq!(drawing.text, "open a.mkv\nsave b.mkv\n", "closed again");
        assert_eq!(
            (drawing.selected, drawing.before),
            (None, vec![1, 3]),
            "what was what"
        );
    }

    #[test]
    fn a_wire_of_a_formula_goes_with_its_name() {
        let text = "open a\nas a\nopen b\nformula \"a + clip\"\nsave c.mkv\n";
        let unwire = [
            ("action", "unwire"),
            ("box", "3"),
            ("input", "clips"),
            ("from", "1"),
        ];
        let drawing = after(text, "", &unwire);
        assert!(drawing.refusal.is_some(), "it would come back");
        let set = [("action", "set"), ("box", "3"), ("set.formula", "clip * 2")];
        let drawing = after(text, "", &set);
        let graph = drawing.graph.expect("it can be drawn");
        assert!(
            graph.nodes[&3].clips["clips"].is_empty(),
            "{}",
            drawing.text
        );
    }

    #[test]
    fn a_wrong_text_stays() {
        let drawing = after("opne a.mkv", "", &[("action", "tidy")]);
        assert_eq!(drawing.text, "opne a.mkv", "to be corrected");
        assert!(drawing.graph.is_err(), "it says why");
    }
}
