//! The list of files to choose from.

use maud::Markup;
use maud::html;

/// A file or folder in the list.
pub(crate) struct Entry {
    pub(crate) name: String,
    pub(crate) path: String,
}

/// What is in a folder. `above` is the folder that it is in, if that may be seen.
pub(crate) fn files(
    folder: &str,
    above: Option<&str>,
    folders: &[Entry],
    files: &[Entry],
    is_cut: bool,
) -> Markup {
    html! {
        h2 { (if folder.is_empty() { "Folders" } else { folder }) }
        ul data-folder=(folder) {
            @if let Some(above) = above {
                li { button type="button" data-folder=(above) { "Back" } }
            }
            @for entry in folders {
                li { button type="button" data-folder=(entry.path) { (entry.name) "/" } }
            }
            @for entry in files {
                li { button type="button" data-path=(entry.path) { (entry.name) } }
            }
            @if folders.is_empty() && files.is_empty() { li { "Nothing here." } }
            @if is_cut { li { "There is more than this list can show." } }
        }
        form method="dialog" { button { "Close" } }
    }
}
