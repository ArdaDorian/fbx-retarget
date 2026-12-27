mod common;

use common::{moving_clip, skeleton, still_clip};
use glam::{DQuat, DVec3};
use retarget_core::Error;
use retarget_core::compare::{compare_rest, compare_roundtrip};
use retarget_core::fbx::{FbxFile, to_bytes};
use retarget_core::model::{Clip, Skeleton};
use retarget_core::take::{TakeReason, choose_take};

fn reread(skeleton: &Skeleton, clips: &[Clip]) -> FbxFile {
    FbxFile::from_bytes(&to_bytes(skeleton, clips).unwrap()).unwrap()
}

fn assert_roundtrip(skeleton: &Skeleton, clip: &Clip) {
    let file = reread(skeleton, std::slice::from_ref(clip));
    let back = file.read_clip(0).unwrap();
    assert_eq!(back.name, clip.name);
    let report = compare_roundtrip((skeleton, clip), (file.skeleton(), &back)).unwrap();
    assert!(report.within_tolerance(), "{report:?}");
}

#[test]
fn skeleton_and_motion_survive() {
    let skeleton = skeleton(30.0);
    assert_roundtrip(&skeleton, &moving_clip(&skeleton, "walk", 60));
    let file = reread(&skeleton, &[moving_clip(&skeleton, "walk", 60)]);
    for (bone, expected) in file.skeleton().bones.iter().zip(&skeleton.bones) {
        assert_eq!(bone.is_bone, expected.is_bone, "{}", bone.name);
    }
}

#[test]
fn scale_and_non_ascii_names_survive() {
    let mut skeleton = skeleton(30.0);
    skeleton.bones[2].name = "omurga_ğüş".into();
    skeleton.bones[2].rest.s = DVec3::splat(1.5);
    assert_roundtrip(&skeleton, &moving_clip(&skeleton, "yürüyüş", 5));
}

#[test]
fn frame_rates_survive() {
    for fps in [
        24.0,
        25.0,
        30.0,
        60.0,
        120.0,
        29.97,
        24_000.0 / 1001.0,
        48.0,
    ] {
        let skeleton = skeleton(fps);
        assert_roundtrip(&skeleton, &moving_clip(&skeleton, "walk", 90));
    }
}

#[test]
fn single_pose_survives() {
    let skeleton = skeleton(30.0);
    assert_roundtrip(&skeleton, &still_clip(&skeleton, "pose", 1));
}

#[test]
fn longer_empty_take_is_not_chosen() {
    let skeleton = skeleton(30.0);
    let clips = [
        still_clip(&skeleton, "Take 001", 101),
        moving_clip(&skeleton, "mixamo.com", 30),
    ];
    let file = reread(&skeleton, &clips);
    let takes = file.takes();
    let summary: Vec<_> = takes
        .iter()
        .map(|t| (t.name.as_str(), t.frames, t.moving_bones))
        .collect();
    assert_eq!(summary, [("Take 001", 101, 0), ("mixamo.com", 30, 6)]);
    let choice = choose_take(&takes, None).unwrap();
    assert_eq!((choice.index, choice.reason), (1, TakeReason::OnlyMoving));
    let report = compare_roundtrip(
        (&skeleton, &clips[1]),
        (file.skeleton(), &file.read_clip(1).unwrap()),
    );
    assert!(report.unwrap().within_tolerance());
}

#[test]
fn differences_are_detected() {
    let skeleton = skeleton(30.0);
    let clip = moving_clip(&skeleton, "walk", 10);

    let mut bent = clip.clone();
    bent.frames[7][3].r *= DQuat::from_rotation_x(0.1_f64.to_radians());
    let report = compare_roundtrip((&skeleton, &clip), (&skeleton, &bent)).unwrap();
    assert!(!report.within_tolerance());
    assert!(report.rest.within_tolerance());

    // the rest pose counts too, even when the animation is identical
    let mut moved = skeleton.clone();
    moved.bones[2].rest.t.x += 0.1;
    let report = compare_roundtrip((&skeleton, &clip), (&moved, &clip)).unwrap();
    assert!(!report.within_tolerance());
    assert_eq!(report.rest.position.bone, "spine");

    let shorter = moving_clip(&skeleton, "walk", 9);
    let error = compare_roundtrip((&skeleton, &clip), (&skeleton, &shorter)).unwrap_err();
    assert!(matches!(error, Error::FrameCountMismatch(10, 9)));
}

#[test]
fn bones_with_the_same_name_are_told_apart() {
    let a = skeleton(30.0);
    let mut b = a.clone();
    b.bones[6].rest.t.y += 2.0; // the `end` under leg.R
    let report = compare_rest(&a, &b);
    assert!(report.only_a.is_empty() && report.only_b.is_empty());
    let moved: Vec<bool> = report.bones.iter().map(|b| b.position > 1.0).collect();
    assert_eq!(moved, [false, false, false, false, false, false, true]);

    b.bones[6].name = "tip".into();
    let report = compare_rest(&a, &b);
    assert_eq!(report.only_a, ["armature/hips/leg.R/end"]);
    assert_eq!(report.only_b, ["armature/hips/leg.R/tip"]);
}

#[test]
fn broken_files_are_errors_not_panics() {
    let skeleton = skeleton(30.0);
    let bytes = to_bytes(&skeleton, &[moving_clip(&skeleton, "walk", 10)]).unwrap();
    for data in [&b""[..], b"not an fbx", &bytes[..bytes.len() / 2]] {
        assert!(matches!(FbxFile::from_bytes(data), Err(Error::Parse(_))));
    }
    let mut no_bones = skeleton.clone();
    no_bones.bones.iter_mut().for_each(|b| b.is_bone = false);
    let bytes = to_bytes(&no_bones, &[still_clip(&no_bones, "x", 1)]).unwrap();
    let error = FbxFile::from_bytes(&bytes).err();
    assert!(matches!(error, Some(Error::NoSkeleton)));
}

#[test]
fn inconsistent_documents_are_rejected() {
    let skeleton = skeleton(30.0);
    let mut clip = moving_clip(&skeleton, "walk", 3);
    clip.frames[1].pop();
    for clips in [vec![], vec![clip], vec![still_clip(&skeleton, "x", 0)]] {
        let result = to_bytes(&skeleton, &clips);
        assert!(matches!(result, Err(Error::InvalidDocument(_))));
    }
}
