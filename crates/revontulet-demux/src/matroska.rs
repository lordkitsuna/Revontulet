//! Matroska and WebM files.

mod block_header;
mod ebml_reader;
mod element;
mod ids;
mod matroska_file;
mod matroska_track;
mod packet_walk;
mod segment_layout;

pub(crate) use matroska_file::MatroskaFile;
