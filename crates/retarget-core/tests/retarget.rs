//! Retargets between two made up humanoids that differ in everything the code must not
//! depend on: bone axes, proportions, rest pose, scene axes and unit.

#[path = "common/figures.rs"]
mod figures;

use figures::{TURN, builtin, motion, source, target};
use glam::{DQuat, DVec3};
use retarget_core::Error;
use retarget_core::metrics::{MIN_BEND_DEG, Metrics, measure};
use retarget_core::model::{Bone, Clip, Skeleton, Trs, angle_deg};
use retarget_core::profile::{ProfileMatch, Role, recognize};
use retarget_core::retarget::{Retargeter, RootMotion, without_idle_parents};

fn recognized(skeleton: &Skeleton) -> ProfileMatch {
    let profiles = [builtin("mixamo"), builtin("ue5")];
    recognize(&profiles, skeleton).unwrap()
}

fn retargeter(source: &Skeleton, target: &Skeleton) -> Retargeter {
    let (a, b) = (recognized(source), recognized(target));
    Retargeter::new((source, &a), (target, &b)).unwrap()
}

fn run(source: &Skeleton, target: &Skeleton, mode: RootMotion) -> (Clip, Metrics) {
    let retargeter = retargeter(source, target);
    let clip = motion(source, 40);
    let result = retargeter.apply(&clip, mode).unwrap();
    let metrics = measure(&retargeter, &clip, &result, mode, MIN_BEND_DEG).unwrap();
    (result, metrics)
}

fn bone(skeleton: &Skeleton, name: &str) -> usize {
    skeleton.bones.iter().position(|b| b.name == name).unwrap()
}

/// Positions of a bone in every frame, in centimeters. Only for the Z up target.
fn track(skeleton: &Skeleton, clip: &Clip, name: &str) -> Vec<DVec3> {
    let i = bone(skeleton, name);
    let frames = clip.frames.iter();
    frames
        .map(|f| skeleton.world_poses(f)[i].position * skeleton.settings.unit_cm)
        .collect()
}

#[test]
fn limbs_point_the_same_way() {
    let (source, target) = (source(0.0), target());
    let (result, metrics) = run(&source, &target, RootMotion::Horizontal);
    assert!(metrics.limb_direction.max < 1e-3, "{metrics:?}");
    assert!(metrics.finger_direction.max < 1e-3, "{metrics:?}");
    assert!(metrics.palm.max < 1e-3, "{metrics:?}");
    assert!(metrics.elbow_plane.samples > 0 && metrics.elbow_plane.max < 1e-3);
    assert!(metrics.knee_plane.samples > 0 && metrics.knee_plane.max < 1e-3);

    // once more without the code under test
    let up = DQuat::from_rotation_x(TURN);
    let clip = motion(&source, 40);
    for (a, b) in clip.frames.iter().zip(&result.frames) {
        let (a, b) = (source.world_poses(a), target.world_poses(b));
        for (from, to) in [
            (["LeftArm", "LeftForeArm"], ["upperarm_l", "lowerarm_l"]),
            (["RightForeArm", "RightHand"], ["lowerarm_r", "hand_r"]),
            (["LeftUpLeg", "LeftLeg"], ["thigh_l", "calf_l"]),
        ] {
            let [i, j] = from.map(|n| a[bone(&source, n)].position);
            let [k, l] = to.map(|n| b[bone(&target, n)].position);
            assert!((up * (j - i)).angle_between(l - k) < 1e-5);
        }
    }
}

#[test]
fn elbow_hinge_keeps_its_relation_to_the_arm() {
    // the straight source elbow gets its hinge from the body, the bent target one from its pose
    let (_, metrics) = run(&source(0.0), &target(), RootMotion::Horizontal);
    let hinge = &metrics.elbow_hinge;
    assert!(hinge.source.samples > 0);
    assert!((hinge.source.mean() - hinge.target.mean()).abs() < 1e-3);
    assert!((hinge.source.max - hinge.target.max).abs() < 1e-3);
}

#[test]
fn facing_does_not_matter() {
    let target = target();
    let unturned = motion(&source(0.0), 40);
    let (straight, _) = run(&source(0.0), &target, RootMotion::Horizontal);
    for yaw in [0.5, TURN, -3.0] {
        let source = source(yaw);
        let turned = retargeter(&source, &target).yaw_deg().to_radians();
        assert!((turned + yaw).abs() < 1e-6);
        let mut clip = motion(&source, 40);
        // the hips are the only bone whose parent space turns with the character
        for (frame, original) in clip.frames.iter_mut().zip(&unturned.frames) {
            let original = original[0];
            let back = DQuat::from_rotation_y(yaw);
            frame[0].t = back * original.t;
            frame[0].r = back * original.r;
        }
        let result = retargeter(&source, &target)
            .apply(&clip, RootMotion::Horizontal)
            .unwrap();
        for (a, b) in straight.frames.iter().zip(&result.frames) {
            for (x, y) in a.iter().zip(b) {
                assert!(x.t.distance(y.t) < 1e-6 && angle_deg(x.r, y.r) < 1e-4);
            }
        }
    }
}

#[test]
fn root_and_hips_add_up_to_the_same_path() {
    let (source, target) = (source(0.0), target());
    let paths = [
        RootMotion::Horizontal,
        RootMotion::Full,
        RootMotion::InPlace,
    ]
    .map(|mode| {
        let clip = run(&source, &target, mode).0;
        (
            track(&target, &clip, "root"),
            track(&target, &clip, "pelvis"),
        )
    });
    let [(flat, hips), (full, full_hips), (still, still_hips)] = &paths;
    let scale = retargeter(&source, &target).scale();
    let clip = motion(&source, 40);
    let up = DQuat::from_rotation_x(TURN);
    let hip = |f: usize| up * source.world_poses(&clip.frames[f])[0].position;
    assert!(flat[0].length() < 1e-6 && full[0].length() < 1e-6);
    let rest = target.world_poses(&target.rest_locals())[1].position * 100.0;
    assert!(
        hips[0]
            .reject_from(DVec3::Z)
            .distance(rest.reject_from(DVec3::Z))
            < 1e-6
    );
    for f in 0..clip.frames.len() {
        // the hips take the same path in the world, however it is split
        assert!(hips[f].distance(full_hips[f]) < 1e-6);
        let travel = (hip(f) - hip(0)) * scale;
        assert!((hips[f] - hips[0]).distance(travel) < 1e-6);
        assert!(flat[f].distance(travel.reject_from(DVec3::Z)) < 1e-6);
        assert!(full[f].distance(travel) < 1e-6);
        assert!(still[f].length() < 1e-6);
        assert!((still_hips[f].z - hips[f].z).abs() < 1e-6);
        assert!(still_hips[f].truncate().distance(rest.truncate()) < 1e-6);
    }
}

#[test]
fn ik_bones_follow_hands_and_feet() {
    let target = target();
    for mode in [RootMotion::Horizontal, RootMotion::Full] {
        let (clip, _) = run(&source(0.0), &target, mode);
        for frame in &clip.frames {
            let world = target.world_poses(frame);
            for (ik, leader) in [
                ("ik_foot_l", "foot_l"),
                ("ik_foot_r", "foot_r"),
                ("ik_hand_gun", "hand_r"),
                ("ik_hand_l", "hand_l"),
                ("ik_hand_r", "hand_r"),
                ("ik_foot_root", "root"),
            ] {
                let (a, b) = (world[bone(&target, ik)], world[bone(&target, leader)]);
                assert!(a.position.distance(b.position) < 1e-9, "{ik}");
                assert!(angle_deg(a.rotation, b.rotation) < 1e-6, "{ik}");
            }
        }
    }
}

#[test]
fn bend_is_spread_over_the_bones_in_between() {
    let target = target();
    let (clip, _) = run(&source(0.0), &target, RootMotion::Horizontal);
    let rest = target.world_poses(&target.rest_locals());
    for frame in &clip.frames {
        let world = target.world_poses(frame);
        let turn = |name: &str| {
            let i = bone(&target, name);
            world[i].rotation * rest[i].rotation.inverse()
        };
        for (low, mid, high) in [
            ("spine_01", "spine_02", "spine_03"),
            ("spine_03", "spine_04", "spine_05"),
            ("neck_01", "neck_02", "head"),
        ] {
            let half = turn(low).slerp(turn(high), 0.5);
            assert!(angle_deg(half, turn(mid)) < 1e-5, "{mid}");
        }
    }
}

#[test]
fn other_bones_keep_their_rest_transform() {
    let target = target();
    let (clip, _) = run(&source(0.0), &target, RootMotion::Horizontal);
    for frame in &clip.frames {
        for (local, bone) in frame.iter().zip(&target.bones) {
            if bone.name.contains("twist") {
                assert_eq!(*local, bone.rest);
            }
            if !["root", "pelvis"].contains(&bone.name.as_str()) && !bone.name.starts_with("ik_") {
                assert_eq!(local.t, bone.rest.t, "{}", bone.name);
            }
        }
    }
}

#[test]
fn source_without_fingers_works() {
    let mut source = source(0.0);
    source
        .bones
        .retain(|b| !b.name.contains("Hand") || b.name.ends_with("Hand"));
    // fingers come after the limbs of their side, so parents must be looked up again
    let names: Vec<_> = source.bones.iter().map(|b| b.name.clone()).collect();
    let profile = builtin("mixamo");
    for bone in &mut source.bones {
        let role = Role::all()
            .into_iter()
            .find(|r| profile.bone(*r) == Some(&bone.name));
        let parent = role.unwrap().parent().and_then(|p| profile.bone(p));
        bone.parent = parent.and_then(|p| names.iter().position(|n| n == p));
    }
    let (_, metrics) = run(&source, &target(), RootMotion::Horizontal);
    assert!(metrics.limb_direction.max < 1e-3);
    assert_eq!(metrics.palm.samples, 0);
}

#[test]
fn unusable_input_is_an_error() {
    let (source, target) = (source(0.0), target());
    let (a, b) = (recognized(&source), recognized(&target));
    // Mixamo has no root bone to put root motion on
    let swapped = Retargeter::new((&target, &b), (&source, &a)).err().unwrap();
    assert!(swapped.to_string().contains("no root bone"), "{swapped}");

    let mut mirrored = source.clone();
    mirrored.settings.coord = (0, -1);
    let error = Retargeter::new((&mirrored, &a), (&target, &b)).err();
    assert!(matches!(error, Some(Error::UnsupportedAxes { .. })));

    let ready = retargeter(&source, &target);
    let mut clip = motion(&source, 2);
    clip.frames[1].pop();
    assert!(ready.apply(&clip, RootMotion::Full).is_err());
    clip.frames.clear();
    assert!(ready.apply(&clip, RootMotion::Full).is_err());
}

#[test]
fn only_idle_parent_nodes_are_removed() {
    let mut skeleton = target();
    for bone in &mut skeleton.bones {
        bone.parent = Some(bone.parent.map_or(0, |p| p + 1));
    }
    let node = Bone {
        name: "SKM_Test".into(),
        parent: None,
        is_bone: false,
        rest: Trs::IDENTITY,
    };
    skeleton.bones.insert(0, node);
    assert_eq!(without_idle_parents(&skeleton), target());
    skeleton.bones[0].rest.t.x = 1.0;
    assert_eq!(without_idle_parents(&skeleton), skeleton);
}
