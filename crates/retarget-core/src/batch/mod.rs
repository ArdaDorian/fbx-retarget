//! Converts many files at once. A file that fails, or even panics, does not stop the others.

mod files;
mod report;

pub use files::{Found, SourceFile, collect, plan};
pub use report::{Entry, report};

use crate::compare::compare_roundtrip;
use crate::fbx::{FbxFile, write_file};
use crate::metrics::{MIN_BEND_DEG, measure};
use crate::model::Skeleton;
use crate::profile::{Profile, ProfileMatch, Role, recognize};
use crate::retarget::{Retargeter, RootMotion, without_idle_parents};
use crate::take::{TakeInfo, TakeReason, choose_take, clean_take_name};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// Feet that sink deeper than this are worth a warning. 4.9 cm was judged acceptable in Unreal.
pub const MAX_FOOT_SINK_CM: f64 = 6.0;
const MAX_WORKERS: usize = 8;

/// What to do when the output file exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OnExisting {
    #[default]
    Skip,
    /// Adds a number to the name of the new file.
    KeepBoth,
    Replace,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    pub input: PathBuf,
    pub output: PathBuf,
    /// The output file existed when the batch was planned.
    pub exists: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Options {
    pub root_motion: RootMotion,
    pub existing: OnExisting,
}

/// How much deeper the feet go below the floor than in the source, and when.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FootSink {
    pub cm: f64,
    pub frame: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum Outcome {
    /// The output is written, also when there are warnings.
    Converted {
        output: PathBuf,
        take: String,
        foot: Option<FootSink>,
        warnings: Vec<String>,
    },
    /// The output file exists and was left alone.
    Skipped,
    Failed {
        reason: String,
    },
    Cancelled,
}

impl Outcome {
    pub fn has_warnings(&self) -> bool {
        matches!(self, Outcome::Converted { warnings, .. } if !warnings.is_empty())
    }
}

/// Progress of the job with this index.
#[derive(Debug, Clone, Copy)]
pub enum Event<'a> {
    Started(usize),
    Finished(usize, &'a Outcome),
}

/// The mannequin that animations are converted to.
pub struct Target {
    skeleton: Skeleton,
    roles: ProfileMatch,
}

impl Target {
    pub fn open(path: &Path) -> Result<Self> {
        let skeleton = without_idle_parents(FbxFile::open(path)?.skeleton());
        let roles = recognize(&Profile::builtin()?, &skeleton)?;
        if !roles.bones.contains_key(&Role::Root) {
            return Err(Error::NotATarget(roles.profile_name));
        }
        Ok(Self { skeleton, roles })
    }

    pub fn profile_name(&self) -> &str {
        &self.roles.profile_name
    }
}

/// Leaves one core free, so the window stays responsive.
pub fn default_workers() -> usize {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    cores.saturating_sub(1).clamp(1, MAX_WORKERS)
}

/// Converts all jobs and returns their outcomes in the same order. Setting `cancel` keeps
/// waiting jobs from starting and stops running ones at their next step.
pub fn run(
    jobs: &[Job],
    target: &Target,
    options: Options,
    workers: usize,
    cancel: &AtomicBool,
    on_event: &(dyn Fn(Event) + Sync),
) -> Vec<Outcome> {
    let profiles = match Profile::builtin() {
        Ok(profiles) => profiles,
        Err(error) => return vec![failed(error); jobs.len()],
    };
    run_with(jobs.len(), workers, cancel, on_event, |index| {
        convert(&jobs[index], &profiles, target, options, cancel).unwrap_or_else(failed)
    })
}

fn failed(error: Error) -> Outcome {
    let reason = error.to_string();
    Outcome::Failed { reason }
}

fn run_with(
    count: usize,
    workers: usize,
    cancel: &AtomicBool,
    on_event: &(dyn Fn(Event) + Sync),
    work: impl Fn(usize) -> Outcome + Sync,
) -> Vec<Outcome> {
    let next = AtomicUsize::new(0);
    let worker = || {
        let mut finished = vec![];
        loop {
            let index = next.fetch_add(1, Ordering::Relaxed);
            if index >= count {
                return finished;
            }
            let outcome = if cancel.load(Ordering::Relaxed) {
                Outcome::Cancelled
            } else {
                on_event(Event::Started(index));
                catch_unwind(AssertUnwindSafe(|| work(index))).unwrap_or_else(|panic| {
                    let reason = format!("internal error: {}", panic_text(&*panic));
                    Outcome::Failed { reason }
                })
            };
            on_event(Event::Finished(index, &outcome));
            finished.push((index, outcome));
        }
    };
    let lost = Outcome::Failed {
        reason: "internal error: the worker stopped".into(),
    };
    let mut outcomes = vec![lost; count];
    std::thread::scope(|scope| {
        let workers = workers.clamp(1, count.max(1));
        let threads: Vec<_> = (0..workers).map(|_| scope.spawn(worker)).collect();
        for (index, outcome) in threads
            .into_iter()
            .flat_map(|t| t.join().unwrap_or_default())
        {
            outcomes[index] = outcome;
        }
    });
    outcomes
}

fn panic_text(panic: &(dyn Any + Send)) -> &str {
    let text = panic.downcast_ref::<String>().map(String::as_str);
    text.or_else(|| panic.downcast_ref::<&str>().copied())
        .unwrap_or("unknown")
}

/// A temporary file that is gone when this is dropped, however the conversion ends.
struct Temp(PathBuf);

impl Temp {
    fn new(folder: &Path) -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let number = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!(".fbx-retarget-{}-{number}.tmp", std::process::id());
        Self(folder.join(name))
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0); // already moved after a success
    }
}

fn convert(
    job: &Job,
    profiles: &[Profile],
    target: &Target,
    options: Options,
    cancel: &AtomicBool,
) -> Result<Outcome> {
    let cancelled = || cancel.load(Ordering::Relaxed);
    if options.existing == OnExisting::Skip && job.output.exists() {
        return Ok(Outcome::Skipped);
    }
    let source = FbxFile::open(&job.input)?;
    let roles = recognize(profiles, source.skeleton())?;
    if roles.profile_id == target.roles.profile_id {
        return Err(Error::AlreadyTarget(roles.profile_name));
    }
    if cancelled() {
        return Ok(Outcome::Cancelled);
    }
    let takes = source.takes();
    let choice = choose_take(&takes, None)?;
    let clip = source.read_clip(choice.index)?;
    if cancelled() {
        return Ok(Outcome::Cancelled);
    }
    let retargeter = Retargeter::new(
        (source.skeleton(), &roles),
        (&target.skeleton, &target.roles),
    )?;
    let mut result = retargeter.apply(&clip, options.root_motion)?;
    let stem = job.input.file_stem().unwrap_or_default();
    result.name = clean_take_name(&stem.to_string_lossy());
    let metrics = measure(
        &retargeter,
        &clip,
        &result,
        options.root_motion,
        MIN_BEND_DEG,
    )?;
    let foot = metrics.foot_sink.max_at.map(|(_, frame)| FootSink {
        cm: metrics.foot_sink.max,
        frame,
    });
    if cancelled() {
        return Ok(Outcome::Cancelled);
    }
    let mut skeleton = target.skeleton.clone();
    skeleton.settings.fps = source.skeleton().settings.fps;

    let cannot_write = |source| Error::WriteFile {
        path: job.output.clone(),
        source,
    };
    let folder = job.output.parent().unwrap_or(Path::new(""));
    std::fs::create_dir_all(folder).map_err(cannot_write)?;
    let temp = Temp::new(folder);
    write_file(&temp.0, &skeleton, std::slice::from_ref(&result), true).map_err(|e| match e {
        Error::WriteFile { source, .. } => cannot_write(source),
        other => other,
    })?;
    let written = FbxFile::open(&temp.0)?;
    let back = written.read_clip(0)?;
    let check = compare_roundtrip((&skeleton, &result), (written.skeleton(), &back))?;
    if !check.within_tolerance() {
        return Err(Error::DamagedOutput);
    }
    drop(written);
    if cancelled() {
        return Ok(Outcome::Cancelled);
    }
    let output = files::commit(&temp.0, &job.output, options.existing).map_err(cannot_write)?;
    Ok(match output {
        None => Outcome::Skipped,
        Some(output) => Outcome::Converted {
            output,
            take: result.name,
            foot,
            warnings: warnings(&takes, choice.index, choice.reason, foot),
        },
    })
}

fn warnings(
    takes: &[TakeInfo],
    chosen: usize,
    reason: TakeReason,
    foot: Option<FootSink>,
) -> Vec<String> {
    let mut warnings = vec![];
    if let Some(FootSink { cm, frame }) = foot.filter(|foot| foot.cm > MAX_FOOT_SINK_CM) {
        warnings.push(format!(
            "feet go {cm:.1} cm below the floor (frame {frame})"
        ));
    }
    match reason {
        TakeReason::LongestStill => warnings.push("no bone moves in this file".into()),
        TakeReason::LongestMoving => {
            let others = takes.iter().enumerate();
            let others = others.filter(|(i, take)| *i != chosen && take.moving_bones > 0);
            let names: Vec<_> = others.map(|(_, t)| format!("\"{}\"", t.name)).collect();
            warnings.push(format!(
                "only the longest take \"{}\" is converted, not {}",
                takes[chosen].name,
                names.join(", ")
            ));
        }
        TakeReason::OnlyMoving | TakeReason::Requested => {}
    }
    warnings
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn a_panic_only_fails_its_own_file() {
        let events = Mutex::new((0, 0));
        let count = |event: Event| {
            let mut events = events.lock().unwrap();
            match event {
                Event::Started(_) => events.0 += 1,
                Event::Finished(..) => events.1 += 1,
            }
        };
        let work = |index: usize| match index {
            3 => panic!("broken file {index}"),
            5 => std::panic::panic_any(7),
            _ => Outcome::Skipped,
        };
        let outcomes = run_with(20, 4, &AtomicBool::new(false), &count, work);
        for (index, outcome) in outcomes.iter().enumerate() {
            let expected = match index {
                3 => "internal error: broken file 3",
                5 => "internal error: unknown",
                _ => {
                    assert_eq!(*outcome, Outcome::Skipped);
                    continue;
                }
            };
            let reason = expected.into();
            assert_eq!(*outcome, Outcome::Failed { reason });
        }
        assert_eq!(*events.lock().unwrap(), (20, 20));
    }

    #[test]
    fn cancelling_keeps_finished_files_and_starts_no_more() {
        let cancel = AtomicBool::new(false);
        let work = |index: usize| {
            cancel.store(index == 4, Ordering::Relaxed);
            Outcome::Skipped
        };
        let outcomes = run_with(10, 1, &cancel, &|_| {}, work);
        assert!(outcomes[..5].iter().all(|o| *o == Outcome::Skipped));
        assert!(outcomes[5..].iter().all(|o| *o == Outcome::Cancelled));
    }

    #[test]
    fn an_empty_batch_is_fine() {
        let none = run_with(0, 8, &AtomicBool::new(false), &|_| {}, |_| Outcome::Skipped);
        assert!(none.is_empty());
    }

    #[test]
    fn only_deep_feet_get_a_warning() {
        let take = |name: &str| TakeInfo {
            name: name.into(),
            seconds: 1.0,
            frames: 31,
            moving_bones: 5,
        };
        let text = |cm| {
            let foot = Some(FootSink { cm, frame: 9 });
            warnings(&[take("a")], 0, TakeReason::OnlyMoving, foot)
        };
        assert!(text(4.9).is_empty() && text(6.0).is_empty());
        assert_eq!(text(6.1), ["feet go 6.1 cm below the floor (frame 9)"]);
        let takes = [take("a"), take("b")];
        let other = warnings(&takes, 0, TakeReason::LongestMoving, None);
        assert!(other[0].contains("not \"b\""), "{other:?}");
    }
}
