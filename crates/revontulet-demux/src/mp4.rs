//! MP4 and MOV files.

mod boxes;
mod edit_list;
mod mp4_file;
mod sample_entry;
mod sample_table;

pub(crate) use mp4_file::Mp4File;
