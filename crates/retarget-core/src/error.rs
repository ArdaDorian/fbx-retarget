use std::path::PathBuf;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("cannot read {path}: {source}")]
    ReadFile {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("cannot write {path}: {source}")]
    WriteFile {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("not a readable FBX file: {0}")]
    Parse(String),
    #[error("the file has no skeleton")]
    NoSkeleton,
    #[error("the file has no animation take")]
    NoTakes,
    #[error("take \"{requested}\" not found, available: {}", available.join(", "))]
    TakeNotFound {
        requested: String,
        available: Vec<String>,
    },
    #[error("take \"{name}\" has {frames} frames, the limit is {limit}")]
    TakeTooLong {
        name: String,
        frames: usize,
        limit: usize,
    },
    #[error("cannot build the FBX document: {0}")]
    InvalidDocument(String),
    #[error("cannot encode the FBX document: {0}")]
    Encode(String),
    #[error("skeletons differ: {0}")]
    SkeletonMismatch(String),
    #[error("frame count differs: {0} and {1}")]
    FrameCountMismatch(usize, usize),
    #[error("scene settings differ: {0}")]
    SettingsMismatch(String),
}
