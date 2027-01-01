//! `Graph`: a workflow as boxes with wires, as interfaces show it.

use std::collections::BTreeMap;
use std::collections::BTreeSet;

use crate::formula;
use crate::problem::Problem;
use crate::setting_info::Input;
use crate::setting_info::SettingInfo;
use crate::steps;
use crate::workflow::Argument;
use crate::workflow::Step;
use crate::workflow::Workflow;

/// How the line begins that holds where the boxes are.
const PLACES: &str = "# places:";

/// The setting of a step with a formula that has the clips in it as wires.
const FORMULA_CLIPS: &str = "clips";

/// How far right or down a box can be, which is more than anybody scrolls.
pub const FARTHEST: i32 = 100_000;

/// The most boxes, so that a page stays usable.
const MOST_NODES: usize = 1000;

/// A workflow as boxes, each of which is a step, and wires, which are clips.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Graph {
    /// The boxes by their numbers.
    pub nodes: BTreeMap<usize, Node>,
    /// The comments after the last step.
    pub ending: Vec<String>,
}

/// A box: a step, and where its clips come from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Node {
    /// What it does, such as `resize`.
    pub step: String,
    /// The settings that are not clips.
    pub settings: BTreeMap<String, String>,
    /// The box whose clip it changes. `None` for `open`, or if nothing is connected yet.
    pub input: Option<usize>,
    /// The settings that are clips, and the boxes that they come from.
    pub clips: BTreeMap<String, Vec<usize>>,
    /// The names of clips in its formula, and the boxes that they come from. These are in `clips`
    /// too.
    pub(crate) in_formula: BTreeMap<String, usize>,
    /// What `as` calls its clip.
    pub name: Option<String>,
    /// The comments and empty lines above it.
    pub comments: Vec<String>,
    /// The comment at the end of its line.
    pub remark: Option<String>,
    /// Where its step is in the file that it came from.
    pub line: usize,
    /// How far right and down it is, if somebody put it there.
    pub place: Option<(i32, i32)>,
}

/// Whether a setting takes a clip, or several.
#[must_use]
pub fn takes_clips(input: &Input) -> bool {
    match input {
        Input::Clip => true,
        Input::List(inner) | Input::OrNone(inner) => takes_clips(inner),
        _ => false,
    }
}

fn settings_of(step: &str) -> Option<Vec<SettingInfo>> {
    steps::steps()
        .find(|known| known.name == step)
        .map(crate::step_info::StepInfo::settings)
}

impl Graph {
    /// Draws a workflow.
    ///
    /// # Errors
    /// If a step or a setting does not exist, or a clip has no such name. Values are not looked at.
    pub fn from_workflow(workflow: &Workflow) -> Result<Self, Problem> {
        let mut graph = Self::default();
        let mut current = None;
        let mut names: BTreeMap<String, usize> = BTreeMap::new();
        let mut comments = Vec::new();
        let mut places = Vec::new();
        for step in &workflow.steps {
            let wrong = |text: String| Problem::new(step.line, text);
            let settings =
                settings_of(&step.name).ok_or_else(|| wrong(steps::no_step(&step.name)))?;
            let given = with_names(step, &settings).map_err(wrong)?;
            for comment in &step.comments {
                match read_places(comment) {
                    Some(found) => places = found,
                    None => comments.push(comment.clone()),
                }
            }
            if ["as", "use"].contains(&step.name.as_str()) {
                // These lines are written anew, so that it goes above the next box.
                comments.extend(step.remark.clone());
            }
            match step.name.as_str() {
                "as" => {
                    let name = given.get("name").cloned().unwrap_or_default();
                    let node = current
                        .and_then(|id| graph.nodes.get_mut(&id))
                        .ok_or_else(|| wrong("there is no clip yet".to_owned()))?;
                    // A clip with two names gets its first one everywhere.
                    node.name.get_or_insert_with(|| name.clone());
                    names.insert(name, current.unwrap_or_default());
                    continue;
                }
                "use" => {
                    let name = given.get("name").cloned().unwrap_or_default();
                    if name == "none" {
                        current = None;
                        continue;
                    }
                    let found = names.get(&name).copied();
                    let missing = || wrong(format!("no clip above is named `{name}`"));
                    current = Some(found.ok_or_else(missing)?);
                    continue;
                }
                _ => {}
            }
            let mut node = Node {
                step: step.name.clone(),
                line: step.line,
                comments: std::mem::take(&mut comments),
                remark: step.remark.clone(),
                input: current.filter(|_| step.name != "open"),
                ..Node::default()
            };
            for (name, value) in given {
                let is_clip = settings
                    .iter()
                    .any(|setting| setting.name == name && takes_clips(&setting.input));
                if !is_clip {
                    node.settings.insert(name, value);
                    continue;
                }
                let mut from = Vec::new();
                for part in value
                    .split(',')
                    .map(str::trim)
                    .filter(|part| *part != "none")
                {
                    let missing = || wrong(format!("no clip above is named `{part}`"));
                    from.push(names.get(part).copied().ok_or_else(missing)?);
                }
                node.clips.insert(name, from);
            }
            node.read_formula(&settings, &names);
            let id = graph.add(node).map_err(wrong)?;
            if step.name != "save" {
                current = Some(id);
            }
        }
        for comment in &workflow.ending {
            match read_places(comment) {
                Some(found) => places = found,
                None => comments.push(comment.clone()),
            }
        }
        graph.take_places(&places);
        graph.ending = comments;
        Ok(graph)
    }

    /// The same as lines. Clips that need a name get one.
    ///
    /// # Errors
    /// If the wires go in a circle or to a box that is not there, or a text has a line break. The
    /// problem's line is the number of the box.
    pub fn to_workflow(&self) -> Result<Workflow, Problem> {
        let order = self.order()?;
        let names = self.names(&order);
        let mut writer = Writer::default();
        let mut current = None;
        for &id in &order {
            let node = &self.nodes[&id];
            if node.texts().any(|text| text.contains(char::is_control)) {
                return Err(Problem::new(id, "a text has a line break or the like"));
            }
            let mut comments = node.comments.clone();
            if node.step != "open" && current != node.input {
                let name = node.input.map_or("none", |input| names[&input].as_str());
                let mut back = Step::new(0, "use", vec![Argument::new(None, name)]);
                back.comments = std::mem::take(&mut comments);
                writer.write(back);
            }
            let mut arguments = Vec::new();
            let known = settings_of(&node.step).unwrap_or_default();
            for setting in &known {
                let unsaid = node.unsaid(setting.name);
                let value = match unsaid.as_ref() {
                    Some(from) if from.is_empty() => None,
                    Some(from) => {
                        let from: Vec<&str> = from.iter().map(|id| names[id].as_str()).collect();
                        Some(from.join(","))
                    }
                    None => {
                        let value = node.settings.get(setting.name);
                        value.map(|value| node.renamed(&setting.input, value, &names))
                    }
                };
                if let Some(value) = value {
                    let name = setting.default.is_some().then_some(setting.name);
                    // After one that is missing, a place would mean another setting.
                    let is_clear = arguments.len() == writer.needed_so_far(&known, setting.name);
                    let name = if is_clear { name } else { Some(setting.name) };
                    arguments.push(Argument::new(name, &value));
                }
            }
            let mut step = Step::new(0, &node.step, arguments);
            step.comments = comments;
            step.remark.clone_from(&node.remark);
            writer.write(step);
            current = if node.step == "save" {
                node.input
            } else {
                Some(id)
            };
            if let Some(name) = names.get(&id) {
                writer.write(Step::new(0, "as", vec![Argument::new(None, name)]));
            }
        }
        let mut ending = self.ending.clone();
        if self.nodes.values().any(|node| node.place.is_some()) {
            let places: Vec<String> = order
                .iter()
                .map(|id| {
                    let node = &self.nodes[id];
                    match node.place {
                        Some((right, down)) => format!("{} {right},{down}", node.step),
                        None => node.step.clone(),
                    }
                })
                .collect();
            ending.push(format!("{PLACES} {}", places.join("; ")));
        }
        Ok(Workflow {
            steps: writer.steps,
            ending,
        })
    }

    /// Adds a box, and gives its number.
    ///
    /// # Errors
    /// If there are too many.
    pub fn add(&mut self, node: Node) -> Result<usize, String> {
        if self.nodes.len() >= MOST_NODES {
            return Err(format!("there can be {MOST_NODES} boxes at most"));
        }
        let id = self.nodes.keys().next_back().map_or(1, |last| last + 1);
        self.nodes.insert(id, node);
        Ok(id)
    }

    /// Takes a box away. What came after it is connected to what came before it.
    pub fn remove(&mut self, id: usize) {
        let Some(removed) = self.nodes.remove(&id) else {
            return;
        };
        for node in self.nodes.values_mut() {
            if node.input == Some(id) {
                node.input = removed.input;
            }
            for from in node.clips.values_mut() {
                from.retain(|from| *from != id);
            }
            node.in_formula.retain(|_, from| *from != id);
        }
    }

    /// Whether the clip of `from` already depends on `to`, so that a wire from one to the other
    /// would close a circle.
    #[must_use]
    pub fn depends(&self, from: usize, to: usize) -> bool {
        let mut waiting = vec![from];
        let mut seen = BTreeSet::new();
        while let Some(id) = waiting.pop() {
            if id == to {
                return true;
            }
            if seen.insert(id)
                && let Some(node) = self.nodes.get(&id)
            {
                waiting.extend(node.sources());
            }
        }
        false
    }

    /// The boxes in the order of their lines: each after those that it needs, and else by their
    /// numbers; but a chain stays together. When the lines are drawn again, the first box gets
    /// number 1, the second 2, and so on.
    ///
    /// # Errors
    /// If the wires go in a circle or to a box that is not there.
    pub fn order(&self) -> Result<Vec<usize>, Problem> {
        let mut order = Vec::new();
        let mut left: BTreeSet<usize> = self.nodes.keys().copied().collect();
        while !left.is_empty() {
            let is_ready = |id: &&usize| {
                let mut sources = self.nodes[*id].sources();
                sources.all(|source| !left.contains(&source) && self.nodes.contains_key(&source))
            };
            let last = order.last().copied();
            let follows = |id: &&usize| last.is_some() && self.nodes[*id].input == last;
            let next = left
                .iter()
                .filter(is_ready)
                .find(follows)
                .or_else(|| left.iter().find(is_ready))
                .copied();
            let Some(next) = next else {
                let first = left.first().copied().unwrap_or_default();
                return Err(Problem::new(
                    first,
                    "its wires go in a circle or to nothing",
                ));
            };
            left.remove(&next);
            order.push(next);
        }
        Ok(order)
    }

    /// Names for the clips that lines have to refer to, and those that have one.
    fn names(&self, order: &[usize]) -> BTreeMap<usize, String> {
        let mut needed = BTreeSet::new();
        let mut current = None;
        for id in order {
            let node = &self.nodes[id];
            needed.extend(node.clips.values().flatten().copied());
            if node.input != current {
                needed.extend(node.input);
            }
            current = if node.step == "save" {
                node.input
            } else {
                Some(*id)
            };
        }
        let mut names = BTreeMap::new();
        let mut taken = BTreeSet::new();
        for (id, node) in &self.nodes {
            if let Some(name) = &node.name
                && taken.insert(name.clone())
            {
                names.insert(*id, name.clone());
            }
        }
        for id in needed {
            if names.contains_key(&id) {
                continue;
            }
            let free = (1..).map(|number| format!("clip{number}"));
            let name = free.into_iter().find(|name| !taken.contains(name));
            let name = name.expect("there are fewer clips than numbers");
            taken.insert(name.clone());
            names.insert(id, name);
        }
        names
    }

    /// Gives the boxes their places. If lines were added or taken away by hand since, the others
    /// keep theirs: it finds the longest row of steps that are in both.
    fn take_places(&mut self, places: &[Placed]) {
        let (rows, columns) = (self.nodes.len(), places.len().min(MOST_NODES));
        let places = &places[..columns];
        let steps: Vec<&str> = self.nodes.values().map(|node| node.step.as_str()).collect();
        // How long that row is from each pair on to the end.
        let mut lengths = vec![vec![0_usize; columns + 1]; rows + 1];
        for row in (0..rows).rev() {
            for column in (0..columns).rev() {
                lengths[row][column] = if steps[row] == places[column].step {
                    lengths[row + 1][column + 1] + 1
                } else {
                    lengths[row + 1][column].max(lengths[row][column + 1])
                };
            }
        }
        let mut column = 0;
        for (row, node) in self.nodes.values_mut().enumerate() {
            while column < columns && lengths[row][column] == lengths[row][column + 1] {
                column += 1;
            }
            if column < columns && node.step == places[column].step {
                node.place = places[column].place;
                column += 1;
            }
        }
    }
}

/// Where the box of a step was when the file was written.
struct Placed {
    step: String,
    place: Option<(i32, i32)>,
}

/// Reads the line with the places. `None` if it is a comment of somebody else.
fn read_places(line: &str) -> Option<Vec<Placed>> {
    let mut places = Vec::new();
    for entry in line.strip_prefix(PLACES)?.split(';') {
        let mut words = entry.split_whitespace();
        let step = words.next()?.to_owned();
        let place = match words.next() {
            Some(numbers) => {
                let (right, down) = numbers.split_once(',')?;
                let (right, down): (i32, i32) = (right.parse().ok()?, down.parse().ok()?);
                Some((right.clamp(0, FARTHEST), down.clamp(0, FARTHEST)))
            }
            None => None,
        };
        if words.next().is_some() {
            return None;
        }
        settings_of(&step)?;
        places.push(Placed { step, place });
    }
    Some(places)
}

impl Node {
    /// A box for a step, with nothing set and no wires.
    #[must_use]
    pub fn new(step: &str) -> Self {
        Self {
            step: step.to_owned(),
            ..Self::default()
        }
    }

    /// Whether its formula names the clip of this box.
    #[must_use]
    pub fn formula_names(&self, id: usize) -> bool {
        self.in_formula.values().any(|from| *from == id)
    }

    /// Connects what its formula names. Names that no clip has are left for `check` to tell.
    fn read_formula(&mut self, settings: &[SettingInfo], names: &BTreeMap<String, usize>) {
        for setting in settings {
            let Some(text) = self.settings.get(setting.name) else {
                continue;
            };
            if setting.input != Input::Formula {
                continue;
            }
            let wires = self.clips.entry(FORMULA_CLIPS.to_owned()).or_default();
            for word in formula::words(text) {
                let Some(id) = names.get(word.name) else {
                    continue;
                };
                self.in_formula.insert(word.name.to_owned(), *id);
                if !wires.contains(id) {
                    wires.push(*id);
                }
            }
        }
    }

    /// The boxes of a setting, without those that the formula names anyway.
    fn unsaid(&self, setting: &str) -> Option<Vec<usize>> {
        let mut from = self.clips.get(setting)?.clone();
        if setting == FORMULA_CLIPS {
            from.retain(|id| !self.formula_names(*id));
        }
        Some(from)
    }

    /// A formula with the names that its clips have now.
    fn renamed(&self, input: &Input, value: &str, names: &BTreeMap<usize, String>) -> String {
        let mut text = value.to_owned();
        if *input == Input::Formula {
            // From the last on, so that the places of the others stay right.
            for word in formula::words(value).into_iter().rev() {
                let id = self.in_formula.get(word.name);
                if let Some(name) = id.and_then(|id| names.get(id)) {
                    text.replace_range(word.place, name);
                }
            }
        }
        text
    }

    fn texts(&self) -> impl Iterator<Item = &String> {
        let name = self.name.iter().chain(&self.remark);
        name.chain(self.settings.values()).chain(&self.comments)
    }

    /// All boxes that it needs.
    pub fn sources(&self) -> impl Iterator<Item = usize> + '_ {
        self.input
            .into_iter()
            .chain(self.clips.values().flatten().copied())
    }
}

/// The settings of a line with their names, also those that count by their place.
fn with_names(step: &Step, settings: &[SettingInfo]) -> Result<BTreeMap<String, String>, String> {
    let mut given = BTreeMap::new();
    for argument in &step.arguments {
        if let Some(name) = &argument.name {
            if !settings.iter().any(|setting| setting.name == name) {
                return Err(format!("`{}` has no setting `{name}`", step.name));
            }
            if given.insert(name.clone(), argument.value.clone()).is_some() {
                return Err(format!("`{name}` is there twice"));
            }
        }
    }
    let unnamed = step.arguments.iter().filter(|one| one.name.is_none());
    for argument in unnamed {
        let free = settings
            .iter()
            .find(|setting| setting.default.is_none() && !given.contains_key(setting.name))
            .ok_or_else(|| format!("`{}` is too much", argument.value))?;
        given.insert(free.name.to_owned(), argument.value.clone());
    }
    Ok(given)
}

/// Collects lines.
#[derive(Default)]
struct Writer {
    steps: Vec<Step>,
}

impl Writer {
    fn write(&mut self, step: Step) {
        let line = self.steps.len() + 1;
        self.steps.push(Step { line, ..step });
    }

    /// How many settings come before this one that have to be there.
    fn needed_so_far(&self, settings: &[SettingInfo], name: &str) -> usize {
        settings
            .iter()
            .take_while(|setting| setting.name != name)
            .filter(|setting| setting.default.is_none())
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawn(text: &str) -> Graph {
        let workflow: Workflow = text.parse().expect("it is right");
        Graph::from_workflow(&workflow).expect("it can be drawn")
    }

    fn written(graph: &Graph) -> String {
        graph.to_workflow().expect("it can be written").to_string()
    }

    #[test]
    fn what_was_drawn_is_written_again() {
        for text in [
            "open a.mkv\nnl_means strength=2\nsave b.mkv\n",
            "# A film\nopen \"a b.mkv\" # mine\n\n# Smaller\nresize 64 48\nsave b.mkv\n# End\n",
            "open logo.png\nas logo\nopen a.mkv\noverlay logo column=40\nsave b.mkv\n",
            "open a.mkv\nas film\nresize 64 48\nsave b.mkv\nuse film\nsave c.mkv\n",
            "open a.mkv\nsave b.mkv\nsave c.mkv\n",
            "crop left=2\n",
            "open a.mkv\nuse none\ncrop left=2\n",
            "resize height=48\n",
            "open a.mkv\nas one\nopen b.mkv\nas two\nopen c.mkv\njoin one,two\nsave d.mkv\n\
             # places: open 10,20; open; open 0,0; join 300,40; save 500,40\n",
        ] {
            assert_eq!(written(&drawn(text)), text, "the same again");
        }
    }

    #[test]
    fn wires_get_names() {
        let mut graph = drawn("open a.mkv\ncrop left=2\nopen b.mkv\nsave c.mkv\n");
        let over = graph.add(Node::new("overlay")).expect("there is room");
        let overlay = graph.nodes.get_mut(&over).expect("it is there");
        overlay.input = Some(3);
        overlay.clips.insert("over".to_owned(), vec![2]);
        graph.nodes.get_mut(&4).expect("it is there").input = Some(over);
        assert_eq!(
            written(&graph),
            "open a.mkv\ncrop left=2\nas clip1\nopen b.mkv\noverlay clip1\nsave c.mkv\n",
            "the crop is laid on b"
        );
    }

    #[test]
    fn clips_in_formulas_are_wires() {
        let text = "open a.mkv\nas film\nblur gaussian:1 gaussian:1\nas soft\nuse film\n\
                    formula \"film * 2 - max(soft, soft)\"\nsave b.mkv\n";
        let mut graph = drawn(text);
        assert_eq!(graph.nodes[&3].clips["clips"], [1, 2], "each once");
        assert_eq!(written(&graph), text, "the names say it");
        let other = graph.add(Node::new("open")).expect("there is room");
        let node = graph.nodes.get_mut(&3).expect("it is there");
        node.clips
            .get_mut("clips")
            .expect("it has some")
            .push(other);
        let text = written(&graph);
        assert!(text.contains("soft)\" clips=clip1\n"), "a new one: {text}");
        let clashing = "open a\nas one\nopen b\nas one\nopen c\nformula clip-one\nsave d.mkv\n";
        let text = written(&drawn(clashing));
        assert!(
            text.contains("open b\nas clip1\nopen c\nformula clip-clip1\n"),
            "{text}"
        );
        let text = written(&drawn(
            "open a\nas one\nas two\nformula clip-two\nsave d.mkv\n",
        ));
        assert!(text.contains("as one\nformula clip-one\n"), "{text}");
        let unknown = "open a.mkv\nformula clip+flim\nsave b.mkv\n";
        assert_eq!(written(&drawn(unknown)), unknown, "a mistake can be drawn");
    }

    #[test]
    fn a_clip_is_not_taken_for_another_of_its_name() {
        let text = "open a\nas one\nresize 64 48\nas soft\nopen b\nas one\nopen c\n\
                    merge soft mask=one\nformula one/2\nsave d.mkv\n";
        let graph = drawn(text);
        let again = drawn(&written(&graph));
        assert_eq!(graph.nodes[&5].clips, again.nodes[&5].clips, "the same");
    }

    #[test]
    fn boxes_can_go_and_wires_cannot_circle() {
        let mut graph = drawn("open a.mkv\ncrop left=2\nresize 64 48\nsave b.mkv\n");
        assert!(graph.depends(3, 2), "the third needs the second");
        assert!(!graph.depends(2, 3), "not the other way");
        graph.nodes.get_mut(&2).expect("it is there").input = Some(3);
        assert!(graph.to_workflow().is_err(), "a circle");
        graph.nodes.get_mut(&2).expect("it is there").input = Some(1);
        graph.remove(2);
        assert_eq!(
            written(&graph),
            "open a.mkv\nresize 64 48\nsave b.mkv\n",
            "closed again"
        );
    }

    #[test]
    fn places_stay_with_their_steps() {
        let places = "# places: open 1,1; crop 2,2; deband 3,3; save 4,4\n";
        for (steps, expected) in [
            (
                "open a\ncrop\ndeband\nsave b.mkv\n",
                vec![Some(1), Some(2), Some(3), Some(4)],
            ),
            (
                "open a\nmedian 1\ncrop\ndeband\nsave b.mkv\n",
                vec![Some(1), None, Some(2), Some(3), Some(4)],
            ),
            (
                "open a\ndeband\nsave b.mkv\n",
                vec![Some(1), Some(3), Some(4)],
            ),
            ("median 1\nsave b.mkv\n", vec![None, Some(4)]),
        ] {
            let graph = drawn(&format!("{steps}{places}"));
            let found: Vec<_> = graph
                .nodes
                .values()
                .map(|node| node.place.map(|at| at.0))
                .collect();
            assert_eq!(found, expected, "{steps}");
        }
    }

    #[test]
    fn comments_of_people_stay() {
        for places in ["where I filmed this, and more", "Berlin", ""] {
            let text = format!("open a.mkv\nsave b.mkv\n# places: {places}\n");
            let text = text.replace(": \n", ":\n");
            assert_eq!(written(&drawn(&text)), text, "not taken for places");
        }
        let graph = drawn("open a\nsave b.mkv\n# places: open 1,1; save 2,2\nsave c.mkv\n");
        let text = written(&graph);
        assert!(
            text.ends_with("# places: open 1,1; save 2,2; save\n"),
            "{text}"
        );
        assert_eq!(text.matches("places").count(), 1, "{text}");
        let graph = drawn("open a\nas film # uncut\nuse film # again\nsave b.mkv\n");
        let text = written(&graph);
        assert!(
            text.contains("# uncut") && text.contains("# again"),
            "{text}"
        );
        let far = drawn("open a\n# places: open 2147483647,-5\n");
        assert_eq!(far.nodes[&1].place, Some((FARTHEST, 0)), "within limits");
    }

    #[test]
    fn texts_cannot_add_lines() {
        let mut graph = drawn("open a.mkv\nsave b.mkv\n");
        let first = graph.nodes.get_mut(&1).expect("it is there");
        first
            .settings
            .insert("file".to_owned(), "a\nsave c.mkv".to_owned());
        assert_eq!(
            graph.to_workflow().expect_err("it is refused").line,
            1,
            "the box"
        );
    }
}
