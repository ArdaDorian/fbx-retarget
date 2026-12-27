use crate::model::Axis;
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
    #[error("invalid skeleton profile: {0}")]
    InvalidProfile(String),
    #[error(
        "skeleton profile format version {found} is not supported, this build reads version {supported}"
    )]
    ProfileVersion { found: u64, supported: u64 },
    #[error(
        "the scene axes are not a right handed system: up {up:?}, front {front:?}, right {right:?}"
    )]
    UnsupportedAxes { up: Axis, front: Axis, right: Axis },
    #[error("cannot retarget: {0}")]
    Retarget(String),
    #[error("the file already uses the {0} skeleton")]
    AlreadyTarget(String),
    #[error("{0} is not a target skeleton, choose the mannequin FBX exported from Unreal")]
    NotATarget(String),
    #[error("{0} holds files to convert, choose another output folder")]
    OutputIsInputFolder(PathBuf),
    #[error("the written file differs from the result")]
    DamagedOutput,
    #[error("no known skeleton profile fits this file")]
    UnknownSkeleton,
    #[error("the closest skeleton profile is {profile}, but required bones are missing: {}", bones.join(", "))]
    MissingBones { profile: String, bones: Vec<String> },
    #[error(
        "{} bones match the same role \"{role}\" of the {profile} profile: {}{}. \
         The file may contain more than one character",
        bones.len(),
        bones.join(" and "),
        more_roles(*other_roles)
    )]
    DuplicateRole {
        profile: String,
        role: String,
        /// Name and hierarchy path of every bone that matches the role.
        bones: Vec<String>,
        /// How many more roles have the same problem.
        other_roles: usize,
    },
    #[error("the bones match the {profile} profile by name but not by hierarchy: {}", problems.join("; "))]
    HierarchyMismatch {
        profile: String,
        problems: Vec<String>,
    },
}

fn more_roles(count: usize) -> String {
    match count {
        0 => String::new(),
        _ => format!(" (and {count} more roles)"),
    }
}
