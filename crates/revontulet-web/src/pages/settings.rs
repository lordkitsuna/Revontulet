//! The form with the settings of a box.

use maud::Markup;
use maud::html;
use revontulet_workflow::Graph;
use revontulet_workflow::Input;
use revontulet_workflow::Limits;
use revontulet_workflow::Node;
use revontulet_workflow::SettingInfo;
use revontulet_workflow::StepInfo;

use crate::edit;
use crate::pages::words::words;

pub(crate) fn settings(graph: &Graph, id: usize, node: &Node) -> Markup {
    let step = edit::known(&node.step);
    let about = step.map_or("", |step| step.about);
    let settings = step.map(StepInfo::settings).unwrap_or_default();
    html! {
        form data-box=(id) autocomplete="off" {
            h2 { (node.step.replace('_', " ")) }
            @for (place, paragraph) in about.lines().enumerate() {
                // The first says what it does. The rest is for those who want to know more.
                @if place == 0 { p { (words(paragraph)) } }
            }
            @if about.lines().count() > 1 {
                details {
                    summary { "More about it" }
                    @for paragraph in about.lines().skip(1) { p { (words(paragraph)) } }
                }
            }
            @if node.step != "open" {
                (wire(graph, id, "", "clip", "The node whose clip this one changes.", node.input.as_slice(), false))
            }
            @for setting in &settings {
                @if revontulet_workflow::takes_clips(&setting.input) {
                    (wire(graph, id, setting.name, setting.name, setting.about,
                        node.clips.get(setting.name).map_or(&[], Vec::as_slice),
                        edit::takes_several(setting)))
                } @else {
                    label {
                        span { (setting.name.replace('_', " ")) }
                        (control(setting, value_of(setting, node)))
                        small {
                            (words(setting.about))
                            @if needs_words(&setting.input) { " It takes " (words(&setting.takes())) "." }
                        }
                    }
                }
            }
            button type="button" data-do="remove" { "Remove this node" }
        }
    }
}

/// The same as a wire, for those who do not drag.
fn wire(
    graph: &Graph,
    id: usize,
    input: &str,
    name: &str,
    about: &str,
    now: &[usize],
    takes_several: bool,
) -> Markup {
    let named = |id: usize| {
        let node = graph.nodes.get(&id);
        let step = node.map_or("", |node| node.step.as_str()).replace('_', " ");
        match node.and_then(|node| node.name.as_ref()) {
            // Formulas need it.
            Some(name) => format!("{step}, node {id}, named {name}"),
            None => format!("{step}, node {id}"),
        }
    };
    let can_come = |from: usize, node: &Node| node.step != "save" && !graph.depends(from, id);
    html! {
        div.wire {
            label {
                span { (name.replace('_', " ")) }
                select data-wire=(input) {
                    @if takes_several {
                        option value="" { "Add a connection from…" }
                    } @else {
                        option value="" selected[now.is_empty()] { "no connection" }
                    }
                    @for (from, node) in &graph.nodes {
                        @if can_come(*from, node) {
                            option value=(from) selected[!takes_several && now.contains(from)] {
                                (named(*from))
                            }
                        }
                    }
                }
                small { (words(about)) }
            }
            @if takes_several {
                @for from in now {
                    button type="button" data-unwire=(input) data-from=(from) {
                        "Take away " (named(*from))
                    }
                }
            }
        }
    }
}

/// What the setting is now, if the file says so.
fn value_of<'node>(setting: &SettingInfo, node: &'node Node) -> Option<&'node str> {
    let is_on = || edit::part_of(setting, &node.settings).then_some("yes");
    let value = node.settings.get(setting.name).map(String::as_str);
    value.or_else(is_on)
}

/// Whether the field alone does not show what can be written.
fn needs_words(input: &Input) -> bool {
    match input {
        Input::Number | Input::WholeNumber | Input::Range | Input::Phrase(_) => true,
        Input::OrNone(input) | Input::List(input) => needs_words(input),
        _ => false,
    }
}

fn control(setting: &SettingInfo, value: Option<&str>) -> Markup {
    let name = format!("set.{}", setting.name);
    let default = setting.default.as_deref().unwrap_or_default();
    let now = value.unwrap_or(default);
    let (input, can_be_none) = match &setting.input {
        Input::OrNone(input) => (input.as_ref(), true),
        input => (input, false),
    };
    let words: Option<Vec<(&str, &str)>> = match input {
        Input::YesNo => Some(vec![("yes", ""), ("no", "")]),
        Input::Choice(choices) => {
            let choices = choices.iter();
            Some(choices.map(|choice| (choice.name, choice.about)).collect())
        }
        _ => None,
    };
    let is_needed = setting.default.is_none();
    if let Some(words) = words {
        let is_known = words.iter().any(|(word, _)| *word == now);
        return html! {
            select name=(name) {
                @if is_needed && value.is_none() { option value="" selected { "Choose" } }
                @if can_be_none { option selected[now == "none"] { "none" } }
                // Something that only the text can hold, such as a mistake.
                @if !is_known && now != "none" && !now.is_empty() { option selected { (now) } }
                @for (word, about) in words {
                    option value=(word) selected[word == now] {
                        (word) @if !about.is_empty() { ": " (about) }
                    }
                }
            }
        };
    }
    let is_number = !can_be_none && matches!(input, Input::Number | Input::WholeNumber);
    let kind = if is_number { "number" } else { "text" };
    let step = if *input == Input::WholeNumber {
        "1"
    } else {
        "any"
    };
    let (least, most) = match setting.limits {
        Some(Limits::Between(least, most)) if is_number => (Some(least), Some(most)),
        Some(Limits::AtLeast(least)) if is_number => (Some(least), None),
        _ => (None, None),
    };
    html! {
        span.field {
            input name=(name) type=(kind) step=[is_number.then_some(step)] min=[least] max=[most] required[is_needed]
                value=(value.unwrap_or_default()) placeholder=(default);
            @if *input == Input::File {
                button type="button" data-do="browse" { "Browse" }
            }
        }
    }
}
