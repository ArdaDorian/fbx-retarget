//! Which files a batch converts and where the results go.

use super::{Job, OnExisting};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

/// A file to convert and its path inside the folder it was added with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceFile {
    pub path: PathBuf,
    pub relative: PathBuf,
}

/// What a set of files and folders contains.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Found {
    pub files: Vec<SourceFile>,
    /// How many files are not FBX.
    pub ignored: usize,
    /// Files and folders that could not be read, in words.
    pub problems: Vec<String>,
}

/// Finds the FBX files in files and folders. Links to folders are not followed, and the
/// output folder is skipped when it is inside an added folder.
pub fn collect(paths: &[PathBuf], output: Option<&Path>) -> Found {
    let output = output.and_then(|path| path.canonicalize().ok());
    let mut found = Found::default();
    for path in paths {
        match fs::metadata(path) {
            Ok(data) if data.is_dir() => scan(path, Path::new(""), output.as_deref(), &mut found),
            Ok(_) => {
                let name = path.file_name().map(PathBuf::from).unwrap_or_default();
                add(path.clone(), name, &mut found);
            }
            Err(error) => found.problems.push(format!("{}: {error}", path.display())),
        }
    }
    let mut seen = HashSet::new();
    found.files.retain(|file| seen.insert(file.path.clone()));
    found
}

fn add(path: PathBuf, relative: PathBuf, found: &mut Found) {
    let extension = path.extension().unwrap_or_default();
    if extension.eq_ignore_ascii_case("fbx") {
        found.files.push(SourceFile { path, relative });
    } else {
        found.ignored += 1;
    }
}

fn scan(folder: &Path, relative: &Path, output: Option<&Path>, found: &mut Found) {
    let entries = fs::read_dir(folder).and_then(|entries| entries.collect::<io::Result<Vec<_>>>());
    let mut entries = match entries {
        Ok(entries) => entries,
        Err(error) => {
            let problem = format!("{}: {error}", folder.display());
            return found.problems.push(problem);
        }
    };
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let (path, relative) = (entry.path(), relative.join(entry.file_name()));
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => {
                let is_output = output.is_some() && path.canonicalize().ok().as_deref() == output;
                if !is_output {
                    scan(&path, &relative, output, found);
                }
            }
            Ok(_) => add(path, relative, found),
            Err(error) => found.problems.push(format!("{}: {error}", path.display())),
        }
    }
}

/// Gives every file its own output path. Files that would share one get a number. No output
/// is ever an input or one of the `protected` files, and an input's own folder is refused.
pub fn plan(files: &[SourceFile], output: &Path, protected: &[&Path]) -> Result<Vec<Job>> {
    let inputs = files.iter().map(|file| file.path.as_path());
    let protected: HashSet<PathBuf> = inputs
        .chain(protected.iter().copied())
        .filter_map(|path| path.canonicalize().ok())
        .collect();
    let mut taken = HashSet::new();
    let mut jobs = Vec::with_capacity(files.len());
    for file in files {
        let wanted = output.join(&file.relative);
        let folder = wanted.parent().and_then(|path| path.canonicalize().ok());
        let own_folder = file.path.parent().and_then(|path| path.canonicalize().ok());
        if folder.is_some() && folder == own_folder {
            return Err(Error::OutputIsInputFolder(output.into()));
        }
        // Windows paths ignore case
        let free = |path: &Path, taken: &HashSet<String>| {
            let is_protected = path.canonicalize().is_ok_and(|p| protected.contains(&p));
            !is_protected && !taken.contains(&key(path))
        };
        let path = std::iter::once(wanted.clone())
            .chain((2..).map(|n| numbered(&wanted, n)))
            .find(|path| free(path, &taken))
            .unwrap_or(wanted);
        taken.insert(key(&path));
        jobs.push(Job {
            input: file.path.clone(),
            exists: path.exists(),
            output: path,
        });
    }
    Ok(jobs)
}

fn key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

/// `walk.fbx` becomes `walk (2).fbx`.
fn numbered(path: &Path, number: usize) -> PathBuf {
    let mut name = OsString::from(path.file_stem().unwrap_or_default());
    name.push(format!(" ({number})"));
    if let Some(extension) = path.extension() {
        name.push(".");
        name.push(extension);
    }
    path.with_file_name(name)
}

/// Moves a finished file to its place. `None` means a file is there already and stays.
/// The check and the claim are one step, so a file that appears meanwhile is safe too.
pub(super) fn commit(
    temp: &Path,
    wanted: &Path,
    existing: OnExisting,
) -> io::Result<Option<PathBuf>> {
    if existing == OnExisting::Replace {
        fs::rename(temp, wanted)?;
        return Ok(Some(wanted.into()));
    }
    let mut path = wanted.to_path_buf();
    let mut number = 2;
    loop {
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => {
                if let Err(error) = fs::rename(temp, &path) {
                    let _ = fs::remove_file(&path); // the empty file made just above
                    return Err(error);
                }
                return Ok(Some(path));
            }
            Err(error) if error.kind() != ErrorKind::AlreadyExists => return Err(error),
            Err(_) if existing == OnExisting::Skip => return Ok(None),
            Err(_) => {
                path = numbered(wanted, number);
                number += 1;
            }
        }
    }
}
