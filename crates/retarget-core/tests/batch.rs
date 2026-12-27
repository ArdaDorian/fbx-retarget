//! Batches of made up files in a temporary folder.

#[path = "common/figures.rs"]
mod figures;

use figures::{motion, source, target};
use retarget_core::Error;
use retarget_core::batch::*;
use retarget_core::fbx::{FbxFile, write_file};
use retarget_core::model::{Clip, Skeleton};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

fn folder(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("batch")
        .join(test);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("in/sub")).unwrap();
    let mannequin = target();
    write(&dir.join("manny.fbx"), &mannequin, &[still(&mannequin)]);
    dir
}

fn write(path: &Path, skeleton: &Skeleton, clips: &[Clip]) {
    write_file(path, skeleton, clips, false).unwrap();
}

fn still(skeleton: &Skeleton) -> Clip {
    Clip {
        name: "still".into(),
        frames: vec![skeleton.rest_locals(); 3],
    }
}

fn walk(path: &Path) {
    let skeleton = source(0.0);
    write(path, &skeleton, &[motion(&skeleton, 12)]);
}

fn jobs(dir: &Path) -> Vec<Job> {
    let output = dir.join("out");
    let found = collect(&[dir.join("in")], Some(&output));
    plan(&found.files, &output, &[]).unwrap()
}

fn convert(dir: &Path, jobs: &[Job], existing: OnExisting) -> Vec<Outcome> {
    let target = Target::open(&dir.join("manny.fbx")).unwrap();
    let options = Options {
        existing,
        ..Options::default()
    };
    run(jobs, &target, options, 4, &AtomicBool::new(false), &|_| {})
}

fn names(dir: &Path) -> Vec<String> {
    let entries = fs::read_dir(dir).unwrap();
    let mut names: Vec<_> = entries
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn reason(outcome: &Outcome) -> &str {
    match outcome {
        Outcome::Failed { reason } => reason,
        other => panic!("{other:?}"),
    }
}

#[test]
fn bad_files_do_not_stop_the_others() {
    let dir = folder("mixed");
    let input = dir.join("in");
    walk(&input.join("a walk.fbx"));
    let good = fs::read(input.join("a walk.fbx")).unwrap();
    fs::write(input.join("b_empty.fbx"), "").unwrap();
    fs::write(input.join("c_cut.fbx"), &good[..good.len() / 2]).unwrap();
    let mut other = source(0.0);
    for (i, bone) in other.bones.iter_mut().enumerate() {
        bone.name = format!("bone{i}");
    }
    write(&input.join("d_other.fbx"), &other, &[motion(&other, 5)]);
    fs::copy(dir.join("manny.fbx"), input.join("e_manny.fbx")).unwrap();
    write(
        &input.join("f_still.fbx"),
        &source(0.0),
        &[still(&source(0.0))],
    );
    walk(&input.join("sub/z.fbx"));

    let jobs = jobs(&dir);
    let before: Vec<_> = jobs.iter().map(|j| fs::read(&j.input).unwrap()).collect();
    let outcomes = convert(&dir, &jobs, OnExisting::Skip);
    let Outcome::Converted { output, take, .. } = &outcomes[0] else {
        panic!("{outcomes:?}");
    };
    assert_eq!(take, "a_walk");
    let written = FbxFile::open(output).unwrap().takes();
    assert_eq!((written.len(), written[0].name.as_str()), (1, "a_walk"));
    assert!(!reason(&outcomes[1]).is_empty());
    assert!(!reason(&outcomes[2]).is_empty());
    assert!(reason(&outcomes[3]).contains("no known skeleton"));
    assert!(reason(&outcomes[4]).contains("already uses"));
    assert!(outcomes[5].has_warnings(), "{:?}", outcomes[5]);
    assert!(matches!(outcomes[6], Outcome::Converted { .. }));

    // only finished files, no temporary ones, inputs as they were
    assert_eq!(
        names(&dir.join("out")),
        ["a walk.fbx", "f_still.fbx", "sub"]
    );
    assert_eq!(names(&dir.join("out/sub")), ["z.fbx"]);
    let after: Vec<_> = jobs.iter().map(|j| fs::read(&j.input).unwrap()).collect();
    assert!(before == after);

    let entries = jobs.iter().zip(&outcomes).map(|(job, outcome)| Entry {
        name: job.input.file_name().unwrap().to_string_lossy().into(),
        outcome: outcome.clone(),
    });
    let text = report(&entries.collect::<Vec<_>>());
    assert!(
        text.contains("7 files: 3 converted (1 with warnings), 4 failed"),
        "{text}"
    );
    assert!(text.contains("with warnings, output written:\n  f_still.fbx"));
    assert!(text.contains("feet below floor: "), "{text}");
    assert!(text.contains("  e_manny.fbx: the file already uses"));
}

#[test]
fn existing_files_are_skipped_kept_or_replaced() {
    let dir = folder("existing");
    walk(&dir.join("in/walk.fbx"));
    let out = dir.join("out");
    fs::create_dir(&out).unwrap();
    fs::write(out.join("walk.fbx"), "mine").unwrap();
    let mine = || fs::read(out.join("walk.fbx")).unwrap() == b"mine";
    let jobs = jobs(&dir);
    assert!(jobs[0].exists);

    assert_eq!(convert(&dir, &jobs, OnExisting::Skip), [Outcome::Skipped]);
    assert!(mine() && names(&out) == ["walk.fbx"]);

    for expected in ["walk (2).fbx", "walk (3).fbx"] {
        let outcomes = convert(&dir, &jobs, OnExisting::KeepBoth);
        let Outcome::Converted { output, .. } = &outcomes[0] else {
            panic!("{outcomes:?}");
        };
        assert!(output.ends_with(expected) && mine());
    }

    // a file that cannot be converted does not take the old output with it
    let good = fs::read(dir.join("in/walk.fbx")).unwrap();
    fs::write(dir.join("in/walk.fbx"), "broken").unwrap();
    reason(&convert(&dir, &jobs, OnExisting::Replace)[0]);
    assert!(mine());
    fs::write(dir.join("in/walk.fbx"), good).unwrap();
    convert(&dir, &jobs, OnExisting::Replace);
    assert!(!mine() && FbxFile::open(&out.join("walk.fbx")).is_ok());
}

#[test]
fn same_names_get_their_own_output() {
    let dir = folder("same_names");
    let file = |path: &str| SourceFile {
        path: dir.join(path),
        relative: Path::new(path).file_name().unwrap().into(),
    };
    let jobs = plan(
        &[file("in/walk.fbx"), file("in/sub/WALK.fbx")],
        &dir.join("out"),
        &[],
    )
    .unwrap();
    assert!(jobs[0].output.ends_with("walk.fbx"));
    assert!(jobs[1].output.ends_with("WALK (2).fbx"));
}

#[test]
fn an_output_is_never_an_input() {
    let dir = folder("protected");
    for path in ["in/walk.fbx", "in/sub/walk.fbx"] {
        walk(&dir.join(path));
    }
    let files = [
        SourceFile {
            path: dir.join("in/sub/walk.fbx"),
            relative: "walk.fbx".into(),
        },
        SourceFile {
            path: dir.join("in/walk.fbx"),
            relative: "elsewhere/walk.fbx".into(),
        },
    ];
    // the first output would be the second input
    let jobs = plan(&files, &dir.join("in"), &[]).unwrap();
    assert!(jobs[0].output.ends_with("walk (2).fbx"));
    // and never the mannequin
    let manny = SourceFile {
        path: dir.join("in/walk.fbx"),
        relative: "manny.fbx".into(),
    };
    let jobs = plan(&[manny], &dir, &[&dir.join("manny.fbx")]).unwrap();
    assert!(jobs[0].output.ends_with("manny (2).fbx"));

    let found = collect(&[dir.join("in")], None);
    let error = plan(&found.files, &dir.join("in"), &[]).unwrap_err();
    assert!(matches!(error, Error::OutputIsInputFolder(_)));
}

#[test]
fn collects_only_fbx_and_leaves_out_the_output_folder() {
    let dir = folder("collect");
    for path in ["in/b.FBX", "in/a.fbx", "in/sub/c.fbx", "in/note.txt"] {
        fs::write(dir.join(path), "").unwrap();
    }
    fs::create_dir(dir.join("in/out")).unwrap();
    fs::write(dir.join("in/out/a.fbx"), "").unwrap();
    let paths = [dir.join("in"), dir.join("in/a.fbx"), dir.join("missing")];
    let found = collect(&paths, Some(&dir.join("in/out")));
    let relative: Vec<_> = found.files.iter().map(|f| f.relative.clone()).collect();
    let expected = ["a.fbx", "b.FBX", "sub/c.fbx"].map(PathBuf::from);
    assert_eq!(relative, expected);
    assert_eq!((found.ignored, found.problems.len()), (1, 1));
}

#[test]
fn cancelling_leaves_no_files_behind() {
    let dir = folder("cancel");
    for i in 0..6 {
        walk(&dir.join(format!("in/{i}.fbx")));
    }
    let target = Target::open(&dir.join("manny.fbx")).unwrap();
    let cancel = AtomicBool::new(false);
    let on_event = |event: Event| {
        if let Event::Started(2) = event {
            cancel.store(true, Ordering::Relaxed);
        }
    };
    let options = Options::default();
    let outcomes = run(&jobs(&dir), &target, options, 1, &cancel, &on_event);
    assert!(matches!(outcomes[1], Outcome::Converted { .. }));
    assert!(outcomes[2..].iter().all(|o| *o == Outcome::Cancelled));
    assert_eq!(names(&dir.join("out")), ["0.fbx", "1.fbx"]);
}

#[test]
fn a_mixamo_file_is_not_a_target() {
    let dir = folder("target");
    walk(&dir.join("in/walk.fbx"));
    let error = Target::open(&dir.join("in/walk.fbx")).err().unwrap();
    assert!(matches!(error, Error::NotATarget(_)), "{error}");
}
