//! Reads, writes and compares FBX skeletons and their animation.

pub mod compare;
pub mod error;
pub mod fbx;
pub mod model;
pub mod take;

pub use error::{Error, Result};
