//! The HTML that browsers get.

mod boxes;
mod files;
mod job_list;
mod login;
mod settings;
mod shell;
mod words;

pub(crate) use boxes::editor;
pub(crate) use files::Entry;
pub(crate) use files::files;
pub(crate) use job_list::job_list;
pub(crate) use login::login;
pub(crate) use shell::shell;
