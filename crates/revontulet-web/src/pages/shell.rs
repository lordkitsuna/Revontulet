//! The page around the boxes.

use maud::DOCTYPE;
use maud::Markup;
use maud::html;

use crate::edit::Drawing;
use crate::pages::boxes;

/// The whole page. `file` is the workflow file, or nothing for a new one, and `seen` tells what was
/// in it.
pub(crate) fn shell(file: &str, seen: &str, drawing: &Drawing, has_password: bool) -> Markup {
    let name = file
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty());
    let name = name.unwrap_or("New workflow");
    html! {
        (DOCTYPE)
        html lang="en" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                title { (name) " - Revontulet" }
                link rel="icon" href="/icon.svg";
                link rel="stylesheet" href="/style.css";
                script src="/editor.js" defer {}
            }
            body data-file=(file) data-seen=(seen) {
                header {
                    h1 { img src="/icon.svg" alt=""; "Revontulet" }
                    span #name { (name) }
                    nav {
                        a.button href="/" { "New" }
                        button type="button" data-do="open" { "Open" }
                        button type="button" data-do="save" { "Save" }
                        button type="button" data-do="save-as" { "Save as" }
                        button type="button" data-do="undo" title="Ctrl+Z" { "Undo" }
                        button type="button" data-do="redo" title="Ctrl+Y" { "Redo" }
                        button type="button" data-do="tidy" title="Lines the nodes up" { "Tidy" }
                        button.main type="button" data-do="run" { "Run" }
                        @if has_password {
                            form method="post" action="/logout" { button { "Log out" } }
                        }
                    }
                }
                noscript { p { "The node graph needs JavaScript. The command line does not." } }
                main {
                    aside #steps aria-label="Steps" { (steps()) }
                    div #work { (boxes::editor(drawing)) }
                    section #preview aria-label="Preview" {
                        div.bar {
                            button type="button" data-do="look" { "Show the picture here" }
                            input #frame type="range" min="0" max="0" value="0" aria-label="Frame";
                            output #frame-number {}
                            button type="button" #before disabled aria-pressed="false" { "Without this step" }
                        }
                        p #preview-text role="status" { "Select a node to see what it does." }
                        img #picture alt="The frame after the selected step" hidden;
                    }
                    section #jobs aria-label="Jobs" { }
                }
                dialog #files aria-label="Files" {}
                p #notice role="alert" hidden {}
                p #logged-out role="alert" hidden {
                    "You are logged out. Your workflow is still here: "
                    a href="/login" target="_blank" { "log in in a new tab" }
                    ", then go on."
                }
            }
        }
    }
}

/// All steps by their groups, to click or to drag.
fn steps() -> Markup {
    let mut groups: Vec<&str> = Vec::new();
    for step in revontulet_workflow::steps() {
        if !groups.contains(&step.group) {
            groups.push(step.group);
        }
    }
    let of_group = |group| revontulet_workflow::steps().filter(move |step| step.group == group);
    html! {
        input #search type="search" placeholder="Find a step" aria-label="Find a step";
        @for group in groups {
            details open[group == "files and names" || group == "basics"] {
                summary { (group) }
                // `as` and `use` are wires here.
                @for step in of_group(group).filter(|step| !["as", "use"].contains(&step.name)) {
                    button type="button" draggable="true" data-step=(step.name) title=(step.about) {
                        (step.name.replace('_', " "))
                    }
                }
            }
        }
    }
}
