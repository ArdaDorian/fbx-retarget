#[path = "../../retarget-core/tests/common/mod.rs"]
mod common;
#[path = "../../retarget-core/tests/common/humanoid.rs"]
mod humanoid;

use common::{moving_clip, skeleton, still_clip};
use retarget_core::fbx::{FbxFile, write_file};
use std::path::{Path, PathBuf};
use std::process::Command;

/// A fresh directory holding `in.fbx`: a long empty take, then a short moving one.
fn setup(test: &str, with_motion: bool) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let skeleton = skeleton(30.0);
    let mut clips = vec![still_clip(&skeleton, "Take 001", 50)];
    if with_motion {
        clips.push(moving_clip(&skeleton, "mixamo.com", 20));
    }
    write_file(&dir.join("in.fbx"), &skeleton, &clips, false).unwrap();
    dir
}

/// Returns success and everything printed.
fn run(dir: &Path, args: &[&str]) -> (bool, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_retarget-cli"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    let text = [output.stdout, output.stderr].concat();
    (output.status.success(), String::from_utf8(text).unwrap())
}

#[test]
fn roundtrip_chooses_and_explains_the_moving_take() {
    let dir = setup("moving", true);
    let (ok, text) = run(&dir, &["roundtrip", "in.fbx", "out.fbx"]);
    assert!(ok, "{text}");
    assert!(text.contains("chosen: \"mixamo.com\" (the only take with motion)"));
    assert!(
        text.contains("OK: out.fbx (20 frames, 6 moving bones)"),
        "{text}"
    );
    let takes = FbxFile::open(&dir.join("out.fbx")).unwrap().takes();
    assert_eq!((takes.len(), takes[0].moving_bones), (1, 6));
}

#[test]
fn requested_still_take_is_written_with_a_warning() {
    let dir = setup("requested", true);
    let args = ["roundtrip", "in.fbx", "out.fbx", "--take", "Take 001"];
    let (ok, text) = run(&dir, &args);
    assert!(ok, "{text}");
    assert!(text.contains("requested with --take"), "{text}");
    assert!(text.contains("WARNING") && !text.contains("OK"), "{text}");
}

#[test]
fn file_without_motion_is_a_warning_not_an_error() {
    let dir = setup("still", false);
    let (ok, text) = run(&dir, &["roundtrip", "in.fbx", "out.fbx"]);
    assert!(ok, "{text}");
    assert!(text.contains("no take has motion"), "{text}");
    assert!(text.contains("WARNING") && !text.contains("OK"), "{text}");
}

#[test]
fn unknown_take_fails_and_writes_nothing() {
    let dir = setup("unknown", true);
    let args = ["roundtrip", "in.fbx", "out.fbx", "--take", "nope"];
    let (ok, text) = run(&dir, &args);
    assert!(!ok && text.contains("\"mixamo.com\""), "{text}");
    assert!(!dir.join("out.fbx").exists());
}

#[test]
fn existing_files_are_protected() {
    let dir = setup("protected", true);
    let before = std::fs::read(dir.join("in.fbx")).unwrap();
    let (ok, _) = run(&dir, &["roundtrip", "in.fbx", "./in.fbx", "--force"]);
    assert!(!ok);
    assert_eq!(std::fs::read(dir.join("in.fbx")).unwrap(), before);

    std::fs::write(dir.join("out.fbx"), "mine").unwrap();
    assert!(!run(&dir, &["roundtrip", "in.fbx", "out.fbx"]).0);
    assert_eq!(std::fs::read(dir.join("out.fbx")).unwrap(), b"mine");
    assert!(run(&dir, &["roundtrip", "in.fbx", "out.fbx", "--force"]).0);
}

#[test]
fn inspect_lists_every_take() {
    let dir = setup("inspect", true);
    let (ok, text) = run(&dir, &["inspect", "in.fbx"]);
    assert!(ok, "{text}");
    assert!(
        text.contains("\"Take 001\": 1.633 s, 50 frames, 0 moving bones"),
        "{text}"
    );
    assert!(
        text.contains("\"mixamo.com\": 0.633 s, 20 frames, 6 moving bones"),
        "{text}"
    );
}

#[test]
fn inspect_reports_the_profile() {
    let dir = setup("profile", false);
    let write = |name: &str, skeleton: &retarget_core::model::Skeleton| {
        let clip = still_clip(skeleton, "pose", 1);
        write_file(&dir.join(name), skeleton, &[clip], false).unwrap();
    };
    let mut skeleton = humanoid::humanoid("mixamo", "mixamorig1:");
    write("good.fbx", &skeleton);
    let (ok, text) = run(&dir, &["inspect", "good.fbx"]);
    assert!(ok && text.contains("profile: Mixamo (mixamo)"), "{text}");
    assert!(text.contains("matched roles: 52"), "{text}");
    assert!(!text.contains("WARNING"), "{text}");

    let head = skeleton.bones.iter_mut();
    head.filter(|b| b.name == "mixamorig1:Head")
        .for_each(|b| b.name = "mixamorig1:Skull".into());
    write("no_head.fbx", &skeleton);
    let (ok, text) = run(&dir, &["inspect", "no_head.fbx"]);
    assert!(ok && text.contains("closest is Mixamo"), "{text}");
    assert!(
        text.contains("missing required: 1\n      Head (head)"),
        "{text}"
    );
    assert!(text.contains("without a role (not an error): 1\n      mixamorig1:Skull"));

    humanoid::add_character(&mut skeleton, "mixamo", "mixamorig2:");
    write("two.fbx", &skeleton);
    let (ok, text) = run(&dir, &["inspect", "two.fbx"]);
    assert!(ok && text.contains("more than one character"), "{text}");

    let (ok, text) = run(&dir, &["inspect", "in.fbx"]);
    assert!(ok && text.contains("no known skeleton profile"), "{text}");
}

#[test]
fn rest_writes_one_still_second() {
    let dir = setup("rest_clip", true);
    let (ok, text) = run(&dir, &["rest", "in.fbx", "out.fbx"]);
    assert!(ok && text.contains("31 frames, 0 moving bones"), "{text}");
}

#[test]
fn retarget_explains_what_does_not_fit() {
    let dir = setup("retarget", true);
    let skeleton = humanoid::humanoid("mixamo", "mixamorig:");
    let clip = still_clip(&skeleton, "pose", 1);
    write_file(&dir.join("mixamo.fbx"), &skeleton, &[clip], false).unwrap();
    let args = ["retarget", "in.fbx", "out.fbx", "--target", "mixamo.fbx"];
    let (ok, text) = run(&dir, &args);
    assert!(
        !ok && text.contains("in.fbx: no known skeleton profile"),
        "{text}"
    );
    assert!(!dir.join("out.fbx").exists());

    // the mannequin file is an input too
    let args = [
        "retarget",
        "in.fbx",
        "mixamo.fbx",
        "--target",
        "mixamo.fbx",
        "--force",
    ];
    let (ok, text) = run(&dir, &args);
    assert!(!ok && text.contains("output is an input file"), "{text}");
}

#[test]
fn batch_reports_every_file_and_fails_when_one_does() {
    let dir = setup("batch", true);
    let mannequin = humanoid::humanoid("ue5", "");
    let clip = still_clip(&mannequin, "pose", 1);
    write_file(&dir.join("manny.fbx"), &mannequin, &[clip], false).unwrap();
    let args = ["batch", "in.fbx", "--out", "out", "--target", "manny.fbx"];
    let (ok, text) = run(&dir, &args);
    assert!(!ok && text.contains("1 files: 0 converted"), "{text}");
    assert!(text.contains("in.fbx: no known skeleton"), "{text}");
}

#[test]
fn compare_rest_of_identical_files_is_zero() {
    let dir = setup("rest", true);
    let (ok, text) = run(&dir, &["compare-rest", "in.fbx", "in.fbx"]);
    assert!(ok && text.contains("shared bones: 7"), "{text}");
    assert!(text.contains("0.0000 deg"), "{text}");
}
