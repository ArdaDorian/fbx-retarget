//! Runs retarget-core from the terminal, for testing and debugging.

use retarget_core::compare::{
    Difference, MAX_ANGLE_DEG, MAX_POSITION, RestBone, compare_rest, compare_roundtrip,
};
use retarget_core::fbx::{FbxFile, write_file};
use retarget_core::take::{TakeInfo, TakeReason, choose_take};
use std::error::Error;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "usage:
  retarget-cli inspect <file.fbx>
  retarget-cli roundtrip <in.fbx> <out.fbx> [--take <name>] [--force]
  retarget-cli compare-rest <a.fbx> <b.fbx>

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
        Command::CompareRest(a, b) => rest(&a, &b),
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
    let mut args = args;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--take") => take = Some(args.next()?.into_string().ok()?),
            Some("--force") => force = true,
            Some(flag) if flag.starts_with("--") => return None,
            _ => words.push(arg),
        }
    }
    let plain = take.is_none() && !force;
    let mut words = words.into_iter();
    let name = words.next()?;
    let paths: Vec<PathBuf> = words.map(PathBuf::from).collect();
    match (name.to_str()?, paths.as_slice()) {
        ("inspect", [path]) if plain => Some(Command::Inspect(path.clone())),
        ("roundtrip", [input, output]) => Some(Command::Roundtrip {
            input: input.clone(),
            output: output.clone(),
            take,
            force,
        }),
        ("compare-rest", [a, b]) if plain => Some(Command::CompareRest(a.clone(), b.clone())),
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

/// Reversed, because the caller pops from the end.
fn roots_or_children(
    skeleton: &retarget_core::model::Skeleton,
    parent: Option<usize>,
) -> Vec<usize> {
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
    if is_same_file(input, output) {
        return Err("the output is the input file, choose another path".into());
    }
    if output.exists() && !force {
        let path = output.display();
        return Err(format!("{path} already exists, use --force to replace it").into());
    }
    let source = open(input)?;
    let takes = source.takes();
    let choice = choose_take(&takes, take)?;
    let chosen = &takes[choice.index];
    println!("{}", input.display());
    print_takes(&takes);
    let reason = match choice.reason {
        TakeReason::Requested => "requested with --take",
        TakeReason::OnlyMoving => "the only take with motion",
        TakeReason::LongestMoving => "the longest take with motion",
        TakeReason::LongestStill => "no take has motion, this is the longest",
    };
    println!("  chosen: \"{}\" ({reason})", chosen.name);

    let clip = source.read_clip(choice.index)?;
    write_file(
        output,
        source.skeleton(),
        std::slice::from_ref(&clip),
        force,
    )?;

    let written = open(output)?;
    let back = written.read_clip(0)?;
    let report = compare_roundtrip((source.skeleton(), &clip), (written.skeleton(), &back))?;
    print_difference("rest pose", &report.rest);
    print_difference("animation", &report.animation);
    if !report.within_tolerance() {
        return Err(format!("{} differs from the source", output.display()).into());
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

fn print_difference(label: &str, d: &Difference) {
    println!(
        "  {label} difference: position {:.6}, angle {:.6} deg, scale {:.6}",
        d.position.value, d.angle.value, d.scale.value
    );
}

fn is_same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

fn rest(a: &Path, b: &Path) -> Outcome {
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
        ] {
            assert_eq!(parse_words(words), None, "{words:?}");
        }
    }
}
