#[path = "../../retarget-core/tests/common/mod.rs"]
mod common;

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
fn compare_rest_of_identical_files_is_zero() {
    let dir = setup("rest", true);
    let (ok, text) = run(&dir, &["compare-rest", "in.fbx", "in.fbx"]);
    assert!(ok && text.contains("shared bones: 7"), "{text}");
    assert!(text.contains("0.0000 deg"), "{text}");
}
