//! FBX input (`ufbx`) and output (`fbxcel`).

mod read;
mod write;

pub use read::FbxFile;
pub use write::{to_bytes, write_file};
