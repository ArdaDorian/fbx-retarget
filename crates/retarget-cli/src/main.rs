//! Runs retarget-core from the terminal, for testing and debugging.

use retarget_core::batch::{
    Entry, Event, OnExisting, Options, Outcome as FileOutcome, Target, collect, default_workers,
    plan, report, run,
};
use retarget_core::compare::{
    Difference, MAX_ANGLE_DEG, MAX_POSITION, RestBone, compare_rest, compare_roundtrip,
};
use retarget_core::fbx::{FbxFile, write_file};
use retarget_core::metrics::{MIN_BEND_DEG, Metrics, Stat, measure};
use retarget_core::model::{Clip, Skeleton};
use retarget_core::profile::{Profile, ProfileMatch, Role, detect, recognize};
use retarget_core::retarget::{Retargeter, RootMotion, without_idle_parents};
use retarget_core::take::{TakeInfo, TakeReason, choose_take, clean_take_name};
use std::error::Error;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

const USAGE: &str = "usage:
  retarget-cli inspect <file.fbx>
  retarget-cli roundtrip <in.fbx> <out.fbx> [--take <name>] [--force]
  retarget-cli compare-rest <a.fbx> <b.fbx>
  retarget-cli retarget <in.fbx> <out.fbx> --target <mannequin.fbx>
               [--root-motion horizontal|full|in-place] [--take <name>] [--force]
  retarget-cli batch <file or folder>... --out <folder> --target <mannequin.fbx>
               [--root-motion horizontal|full|in-place]
               [--existing skip|keep-both|replace] [--workers <n>]
  retarget-cli rest <in.fbx> <out.fbx> [--force]

  batch    converts every FBX file, by default skipping those with an existing output
  rest     writes the rest pose of a skeleton as a clip of one second
  --take   convert this take instead of choosing one automatically
  --force  replace the output file if it exists (never the input)";

type Outcome<T = ()> = Result<T, Box<dyn Error>>;

#[derive(Debug, PartialEq)]
enum Command {
    Inspect(PathBuf),
    Roundtrip {
        input: PathBuf,
        output: PathBuf,
        take: Option<String>,
        force: bool,
    },
    CompareRest(PathBuf, PathBuf),
    Retarget {
        input: PathBuf,
        output: PathBuf,
        target: PathBuf,
        take: Option<String>,
        root_motion: RootMotion,
        force: bool,
    },
    Rest {
        input: PathBuf,
        output: PathBuf,
        force: bool,
    },
    Batch {
        inputs: Vec<PathBuf>,
        output: PathBuf,
        target: PathBuf,
        options: Options,
        workers: usize,
    },
}

fn main() -> ExitCode {
    let Some(command) = parse(std::env::args_os().skip(1)) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let result = match command {
        Command::Inspect(path) => inspect(&path),
        Command::Roundtrip {
            input,
            output,
            take,
            force,
        } => roundtrip(&input, &output, take.as_deref(), force),
        Command::CompareRest(a, b) => compare(&a, &b),
        Command::Retarget {
            input,
            output,
            target,
            take,
            root_motion,
            force,
        } => retarget(
            &input,
            &output,
            &target,
            take.as_deref(),
            root_motion,
            force,
        ),
        Command::Rest {
            input,
            output,
            force,
        } => rest_clip(&input, &output, force),
        Command::Batch {
            inputs,
            output,
            target,
            options,
            workers,
        } => batch(&inputs, &output, &target, options, workers),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("ERROR: {error}");
            ExitCode::FAILURE
        }
    }
}

/// `None` means the arguments make no sense and the usage should be shown.
fn parse(args: impl Iterator<Item = OsString>) -> Option<Command> {
    let (mut words, mut take, mut force) = (vec![], None, false);
    let (mut target, mut root_motion) = (None, None);
    let (mut out, mut existing, mut workers) = (None, None, None);
    let mut args = args;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--take") => take = Some(args.next()?.into_string().ok()?),
            Some("--force") => force = true,
            Some("--out") => out = Some(PathBuf::from(args.next()?)),
            Some("--workers") => workers = Some(args.next()?.to_str()?.parse().ok()?),
            Some("--existing") => {
                existing = Some(match args.next()?.to_str()? {
                    "skip" => OnExisting::Skip,
                    "keep-both" => OnExisting::KeepBoth,
                    "replace" => OnExisting::Replace,
                    _ => return None,
                });
            }
            Some("--target") => target = Some(PathBuf::from(args.next()?)),
            Some("--root-motion") => {
                root_motion = Some(match args.next()?.to_str()? {
                    "horizontal" => RootMotion::Horizontal,
                    "full" => RootMotion::Full,
                    "in-place" => RootMotion::InPlace,
                    _ => return None,
                });
            }
            Some(flag) if flag.starts_with("--") => return None,
            _ => words.push(arg),
        }
    }
    let retarget_only = target.is_some() || root_motion.is_some();
    let plain = take.is_none() && !force && !retarget_only;
    let mut words = words.into_iter();
    let name = words.next()?;
    let paths: Vec<PathBuf> = words.map(PathBuf::from).collect();
    if name == "batch" {
        let ok = !paths.is_empty() && take.is_none() && !force;
        return ok.then_some(Command::Batch {
            inputs: paths,
            output: out?,
            target: target?,
            options: Options {
                root_motion: root_motion.unwrap_or_default(),
                existing: existing.unwrap_or_default(),
            },
            workers: workers.unwrap_or_else(default_workers),
        });
    }
    if out.is_some() || existing.is_some() || workers.is_some() {
        return None;
    }
    match (name.to_str()?, paths.as_slice()) {
        ("inspect", [path]) if plain => Some(Command::Inspect(path.clone())),
        ("roundtrip", [input, output]) if !retarget_only => Some(Command::Roundtrip {
            input: input.clone(),
            output: output.clone(),
            take,
            force,
        }),
        ("compare-rest", [a, b]) if plain => Some(Command::CompareRest(a.clone(), b.clone())),
        ("retarget", [input, output]) => Some(Command::Retarget {
            input: input.clone(),
            output: output.clone(),
            target: target?,
            take,
            root_motion: root_motion.unwrap_or_default(),
            force,
        }),
        ("rest", [input, output]) if take.is_none() && !retarget_only => Some(Command::Rest {
            input: input.clone(),
            output: output.clone(),
            force,
        }),
        _ => None,
    }
}

fn open(path: &Path) -> Outcome<FbxFile> {
    FbxFile::open(path).map_err(|e| format!("{}: {e}", path.display()).into())
}

fn inspect(path: &Path) -> Outcome {
    let file = open(path)?;
    let skeleton = file.skeleton();
    let s = &skeleton.settings;
    let bones = skeleton.bones.iter().filter(|b| b.is_bone).count();
    println!("{}", path.display());
    println!(
        "  bones: {bones} (+{} parent nodes), meshes: {}",
        skeleton.bones.len() - bones,
        file.mesh_count()
    );
    println!(
        "  axes: up {:?} front {:?} right {:?}, unit: {} cm, {} fps",
        s.up, s.front, s.coord, s.unit_cm, s.fps
    );
    match file.rest_vs_bind() {
        Some((position, angle)) => {
            println!(
                "  rest vs bind pose: position {:.4} ({}), angle {:.4} deg ({})",
                position.value, position.bone, angle.value, angle.bone
            );
            if !(position.value <= MAX_POSITION && angle.value <= MAX_ANGLE_DEG) {
                println!("  WARNING: the rest pose is not the skin bind pose");
            }
        }
        None => println!("  rest vs bind pose: no skin"),
    }
    let takes = file.takes();
    println!("  takes: {}", takes.len());
    print_takes(&takes);
    print_profile(skeleton)?;
    println!("  hierarchy:");
    let mut depth: Vec<usize> = Vec::with_capacity(skeleton.bones.len());
    for bone in &skeleton.bones {
        depth.push(bone.parent.map_or(0, |p| depth[p] + 1));
    }
    // print children below their parent, although bones are stored level by level
    let mut stack: Vec<usize> = roots_or_children(skeleton, None);
    while let Some(i) = stack.pop() {
        let bone = &skeleton.bones[i];
        let note = if bone.is_bone { "" } else { "  (not a bone)" };
        println!("    {}{}{note}", "  ".repeat(depth[i]), bone.name);
        stack.extend(roots_or_children(skeleton, Some(i)));
    }
    Ok(())
}

/// A file that fits no profile is worth a warning here, not a failure: inspecting it is how
/// the user finds out why.
fn print_profile(skeleton: &Skeleton) -> Outcome {
    let Some(found) = detect(&Profile::builtin()?, skeleton) else {
        println!("  profile: none");
        println!("  WARNING: no known skeleton profile fits this file");
        return Ok(());
    };
    let ProfileMatch {
        profile_id,
        profile_name,
        ..
    } = &found;
    match found.check(skeleton) {
        Ok(()) => println!("  profile: {profile_name} ({profile_id})"),
        Err(error) => {
            println!("  profile: not recognized, closest is {profile_name} ({profile_id})");
            println!("  WARNING: {error}");
        }
    }
    println!("    matched roles: {}", found.bones.len());
    for (role, &bone) in &found.bones {
        println!(
            "      {:<14} {}",
            role.to_string(),
            skeleton.bones[bone].name
        );
    }
    let expected = |missing: &[(Role, String)]| {
        let names = missing
            .iter()
            .map(|(role, bone)| format!("{bone} ({role})"));
        names.collect::<Vec<_>>()
    };
    print_names("missing required", &expected(&found.missing_required));
    print_names("missing optional", &expected(&found.missing_optional));
    let without_role = found.without_role.iter();
    let without_role: Vec<_> = without_role
        .map(|&i| skeleton.bones[i].name.clone())
        .collect();
    print_names("bones without a role (not an error)", &without_role);
    Ok(())
}

fn print_names(label: &str, names: &[String]) {
    println!("    {label}: {}", names.len());
    for name in names {
        println!("      {name}");
    }
}

/// Reversed, because the caller pops from the end.
fn roots_or_children(skeleton: &Skeleton, parent: Option<usize>) -> Vec<usize> {
    let bones = skeleton.bones.iter().enumerate().rev();
    bones
        .filter(|(_, b)| b.parent == parent)
        .map(|(i, _)| i)
        .collect()
}

fn print_takes(takes: &[TakeInfo]) {
    for take in takes {
        println!(
            "    \"{}\": {:.3} s, {} frames, {} moving bones",
            take.name, take.seconds, take.frames, take.moving_bones
        );
    }
}

fn roundtrip(input: &Path, output: &Path, take: Option<&str>, force: bool) -> Outcome {
    check_output(output, &[input], force)?;
    let source = open(input)?;
    println!("{}", input.display());
    let clip = read_take(&source, take)?;
    write_checked(output, source.skeleton(), &clip, force)
}

/// Never replaces an input, and other files only when asked to.
fn check_output(output: &Path, inputs: &[&Path], force: bool) -> Outcome {
    if inputs.iter().any(|input| is_same_file(input, output)) {
        return Err("the output is an input file, choose another path".into());
    }
    if output.exists() && !force {
        let path = output.display();
        return Err(format!("{path} already exists, use --force to replace it").into());
    }
    Ok(())
}

/// Reads the requested or best take and says why it was chosen.
fn read_take(source: &FbxFile, take: Option<&str>) -> Outcome<Clip> {
    let takes = source.takes();
    let choice = choose_take(&takes, take)?;
    let chosen = &takes[choice.index];
    print_takes(&takes);
    let reason = match choice.reason {
        TakeReason::Requested => "requested with --take",
        TakeReason::OnlyMoving => "the only take with motion",
        TakeReason::LongestMoving => "the longest take with motion",
        TakeReason::LongestStill => "no take has motion, this is the longest",
    };
    println!("  chosen: \"{}\" ({reason})", chosen.name);
    Ok(source.read_clip(choice.index)?)
}

/// Writes the clip, reads it back and compares.
fn write_checked(output: &Path, skeleton: &Skeleton, clip: &Clip, force: bool) -> Outcome {
    write_file(output, skeleton, std::slice::from_ref(clip), force)?;

    let written = open(output)?;
    let back = written.read_clip(0)?;
    let report = compare_roundtrip((skeleton, clip), (written.skeleton(), &back))?;
    println!("  written file, read back:");
    print_difference("rest pose", &report.rest);
    print_difference("animation", &report.animation);
    if !report.within_tolerance() {
        return Err(format!("{} differs from what was written", output.display()).into());
    }
    let moving = back.moving_bones();
    let summary = format!("{} frames, {moving} moving bones", back.frames.len());
    if moving == 0 {
        println!("  WARNING: the output is a still pose, no bone moves in this take");
        println!("  WRITTEN WITHOUT MOTION: {} ({summary})", output.display());
    } else {
        println!("  OK: {} ({summary})", output.display());
    }
    Ok(())
}

fn retarget(
    input: &Path,
    output: &Path,
    target: &Path,
    take: Option<&str>,
    root_motion: RootMotion,
    force: bool,
) -> Outcome {
    check_output(output, &[input, target], force)?;
    let (source, mannequin) = (open(input)?, open(target)?);
    println!("{}", input.display());
    let clip = read_take(&source, take)?;
    let profiles = Profile::builtin()?;
    let mut skeleton = without_idle_parents(mannequin.skeleton());
    let in_file = |path: &Path, e| format!("{}: {e}", path.display());
    let from = recognize(&profiles, source.skeleton()).map_err(|e| in_file(input, e))?;
    let to = recognize(&profiles, &skeleton).map_err(|e| in_file(target, e))?;
    println!("  {} -> {}", from.profile_name, to.profile_name);
    let retargeter = Retargeter::new((source.skeleton(), &from), (&skeleton, &to))?;
    println!(
        "  scale {:.4}, turned {:.2} deg, root motion {root_motion:?}",
        retargeter.scale(),
        retargeter.yaw_deg()
    );
    let mut result = retargeter.apply(&clip, root_motion)?;
    let stem = input.file_stem().unwrap_or_default();
    result.name = clean_take_name(&stem.to_string_lossy());
    let metrics = measure(&retargeter, &clip, &result, root_motion, MIN_BEND_DEG)?;
    print_metrics(&metrics);
    skeleton.settings.fps = source.skeleton().settings.fps;
    write_checked(output, &skeleton, &result, force)
}

fn batch(
    inputs: &[PathBuf],
    output: &Path,
    target_path: &Path,
    options: Options,
    workers: usize,
) -> Outcome {
    let target =
        Target::open(target_path).map_err(|e| format!("{}: {e}", target_path.display()))?;
    let found = collect(inputs, Some(output));
    for problem in &found.problems {
        println!("WARNING: {problem}");
    }
    let jobs = plan(&found.files, output, &[target_path])?;
    let start = Instant::now();
    let on_event = |event: Event| {
        if let Event::Finished(index, outcome) = event {
            let word = match outcome {
                FileOutcome::Converted { .. } if outcome.has_warnings() => "converted, warning",
                FileOutcome::Converted { .. } => "converted",
                FileOutcome::Skipped => "skipped",
                FileOutcome::Failed { .. } => "FAILED",
                FileOutcome::Cancelled => "cancelled",
            };
            println!("  {word}: {}", jobs[index].input.display());
        }
    };
    let cancel = AtomicBool::new(false);
    let outcomes = run(&jobs, &target, options, workers, &cancel, &on_event);
    let seconds = start.elapsed().as_secs_f64();
    let failed = outcomes.iter();
    let failed = failed.filter(|o| matches!(o, FileOutcome::Failed { .. }));
    let failed = failed.count();
    let entries = found.files.iter().zip(outcomes);
    let entries: Vec<_> = entries
        .map(|(file, outcome)| Entry {
            name: file.relative.display().to_string(),
            outcome,
        })
        .collect();
    println!("\n{}", report(&entries));
    println!("{seconds:.2} s with up to {workers} files at once");
    match failed {
        0 => Ok(()),
        n => Err(format!("{n} files failed").into()),
    }
}

fn print_metrics(m: &Metrics) {
    let line = |label: &str, unit: &str, stat: &Stat| {
        let Some((role, frame)) = stat.max_at else {
            println!("    {label:<34} not measured");
            return;
        };
        println!(
            "    {label:<34} mean {:>8.2}  max {:>8.2} {unit}  ({role}, frame {frame})",
            stat.mean(),
            stat.max
        );
    };
    println!("  difference from the source:");
    line("arm and leg direction", "deg", &m.limb_direction);
    line("hand and finger direction", "deg", &m.finger_direction);
    line("elbow bend plane", "deg", &m.elbow_plane);
    line("knee bend plane", "deg", &m.knee_plane);
    line("palm normal", "deg", &m.palm);
    line("foot and toe height", "cm", &m.foot_height);
    println!("  source and target on their own:");
    for (label, unit, pair) in [
        ("elbow hinge off bend plane", "deg", &m.elbow_hinge),
        ("knee hinge off bend plane", "deg", &m.knee_hinge),
        ("hand twist on forearm", "deg", &m.wrist_twist),
        ("standing foot slide", "cm/s", &m.foot_slide),
        ("foot below rest height", "cm", &m.penetration),
        ("jitter", "deg/s2", &m.jitter),
    ] {
        line(&format!("{label}, source"), unit, &pair.source);
        line(&format!("{label}, target"), unit, &pair.target);
    }
}

/// One second of the rest pose, to check writing and axes without any retargeting.
fn rest_clip(input: &Path, output: &Path, force: bool) -> Outcome {
    check_output(output, &[input], force)?;
    let source = open(input)?;
    println!("{}", input.display());
    let skeleton = without_idle_parents(source.skeleton());
    let frames = skeleton.settings.fps.round() as usize + 1;
    let clip = Clip {
        name: "rest".into(),
        frames: vec![skeleton.rest_locals(); frames],
    };
    write_checked(output, &skeleton, &clip, force)
}

fn print_difference(label: &str, d: &Difference) {
    println!(
        "    {label} difference: position {:.6}, angle {:.6} deg, scale {:.6}",
        d.position.value, d.angle.value, d.scale.value
    );
}

fn is_same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

fn compare(a: &Path, b: &Path) -> Outcome {
    let (file_a, file_b) = (open(a)?, open(b)?);
    let (sa, sb) = (&file_a.skeleton().settings, &file_b.skeleton().settings);
    if (sa.up, sa.front, sa.coord, sa.unit_cm) != (sb.up, sb.front, sb.coord, sb.unit_cm) {
        println!("WARNING: axes or units differ, the numbers below include that difference");
    }
    let report = compare_rest(file_a.skeleton(), file_b.skeleton());
    println!("A: {}\nB: {}", a.display(), b.display());
    println!("  shared bones: {}", report.bones.len());
    for (side, only) in [("A", &report.only_a), ("B", &report.only_b)] {
        if !only.is_empty() {
            println!("  only in {side} ({}): {}", only.len(), only.join(", "));
        }
    }
    print_largest("angle", "deg", &report.bones, |b| b.angle_deg);
    print_largest("position", "units", &report.bones, |b| b.position);
    Ok(())
}

fn print_largest(label: &str, unit: &str, bones: &[RestBone], value: fn(&RestBone) -> f64) {
    let mut sorted: Vec<&RestBone> = bones.iter().collect();
    sorted.sort_by(|a, b| value(b).total_cmp(&value(a)));
    println!("  largest {label} differences:");
    for bone in sorted.iter().take(8) {
        println!("    {:>9.4} {unit}  {}", value(bone), bone.name);
    }
    if let Some(smallest) = sorted.last() {
        println!("    smallest: {:.4} {unit}", value(smallest));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_words(words: &[&str]) -> Option<Command> {
        parse(words.iter().map(OsString::from))
    }

    #[test]
    fn parses_flags_in_any_position() {
        let expected = Some(Command::Roundtrip {
            input: "a.fbx".into(),
            output: "b.fbx".into(),
            take: Some("Take 001".into()),
            force: true,
        });
        let last = [
            "roundtrip",
            "a.fbx",
            "b.fbx",
            "--take",
            "Take 001",
            "--force",
        ];
        let first = [
            "--force",
            "--take",
            "Take 001",
            "roundtrip",
            "a.fbx",
            "b.fbx",
        ];
        assert_eq!(parse_words(&last), expected);
        assert_eq!(parse_words(&first), expected);
    }

    #[test]
    fn rejects_bad_arguments() {
        for words in [
            &[][..],
            &["inspect"],
            &["inspect", "a", "--force"],
            &["roundtrip", "a", "b", "--take"],
            &["roundtrip", "a", "b", "--tkae", "x"],
            &["unknown", "a"],
            &["retarget", "a", "b"],
            &["retarget", "a", "b", "--target", "t", "--root-motion", "up"],
            &["roundtrip", "a", "b", "--target", "t"],
            &["rest", "a", "b", "--take", "x"],
            &["batch", "a", "--target", "t"],
            &["batch", "--out", "o", "--target", "t"],
            &["batch", "a", "--out", "o", "--target", "t", "--force"],
            &["rest", "a", "b", "--out", "o"],
        ] {
            assert_eq!(parse_words(words), None, "{words:?}");
        }
    }
}
