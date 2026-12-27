//! Retargets between two made up humanoids that differ in everything the code must not
//! depend on: bone axes, proportions, rest pose, scene axes and unit.

use glam::{DQuat, DVec3, EulerRot};
use retarget_core::Error;
use retarget_core::metrics::{MIN_BEND_DEG, Metrics, measure};
use retarget_core::model::{Bone, Clip, Settings, Skeleton, Trs, WorldPose, angle_deg};
use retarget_core::profile::{Profile, ProfileMatch, Role, recognize};
use retarget_core::retarget::{Retargeter, RootMotion, without_idle_parents};

fn builtin(id: &str) -> Profile {
    let mut profiles = Profile::builtin().unwrap().into_iter();
    profiles.find(|p| p.id == id).unwrap()
}

const TURN: f64 = std::f64::consts::FRAC_PI_2;

/// Joint positions in a T-pose: Z up, facing -Y, left is +X.
fn t_pose() -> Vec<(String, DVec3)> {
    let center = [
        ("root", 0.0),
        ("hips", 100.0),
        ("spine_lower", 110.0),
        ("spine_middle", 121.0),
        ("spine_upper", 133.0),
        ("neck", 150.0),
        ("head", 160.0),
    ];
    let limbs = [
        ("clavicle", [6.0, 0.0, 145.0]),
        ("upper_arm", [18.0, 0.0, 145.0]),
        ("lower_arm", [45.0, 0.0, 145.0]),
        ("hand", [71.0, 0.0, 145.0]),
        ("thigh", [9.0, 0.0, 96.0]),
        ("calf", [9.0, -1.0, 53.0]),
        ("foot", [9.0, 1.0, 9.0]),
        ("toe", [9.0, -13.0, 2.0]),
    ];
    let mut pose: Vec<_> = center
        .iter()
        .map(|(name, z)| (name.to_string(), DVec3::Z * *z))
        .collect();
    for (side, sign) in [("L", 1.0), ("R", -1.0)] {
        let mirror = |p: DVec3| DVec3::new(p.x * sign, p.y, p.z);
        for (name, p) in limbs {
            pose.push((format!("{name}.{side}"), mirror(DVec3::from_array(p))));
        }
        for k in 1..=3 {
            let far = 4.0 * f64::from(k);
            for (finger, y) in [
                ("index", -3.0),
                ("middle", -1.0),
                ("ring", 1.0),
                ("pinky", 3.0),
            ] {
                let p = DVec3::new(76.0 + far, y, 145.0);
                pose.push((format!("{finger}_{k}.{side}"), mirror(p)));
            }
            let p = DVec3::new(71.0 + 0.8 * far, -2.0 - 0.6 * far, 144.0);
            pose.push((format!("thumb_{k}.{side}"), mirror(p)));
        }
    }
    pose
}

/// Lowers the arms and bends the elbows forward.
fn a_pose() -> Vec<(String, DVec3)> {
    let mut pose = t_pose();
    for (side, sign) in [("L", 1.0), ("R", -1.0)] {
        for (pivot, turn) in [
            ("lower_arm", DQuat::from_rotation_z(-0.6 * sign)),
            ("upper_arm", DQuat::from_rotation_y(0.9 * sign)),
        ] {
            let pivot = format!("{pivot}.{side}");
            let center = pose.iter().find(|p| p.0 == pivot).unwrap().1;
            for (name, p) in &mut pose {
                let arm = ["arm", "hand", "thumb", "index", "middle_", "ring", "pinky"];
                let below = arm.iter().any(|a| name.contains(a)) && name.ends_with(side);
                let above = name.starts_with("upper_arm") && pivot.starts_with("lower");
                if below && !above && !name.starts_with("spine") {
                    *p = center + turn * (*p - center);
                }
            }
        }
    }
    pose
}

/// Gives each bone its own arbitrary axes, so nothing can rely on them.
fn odd_axes(seed: usize) -> DQuat {
    let s = seed as f64;
    DQuat::from_euler(EulerRot::XYZ, s * 1.3, s * 0.7 - 1.0, s * 2.1)
}

struct Builder {
    skeleton: Skeleton,
    world: Vec<WorldPose>,
    to_file: DQuat,
}

impl Builder {
    fn new(settings: Settings, to_file: DQuat) -> Self {
        Self {
            skeleton: Skeleton {
                settings,
                bones: vec![],
            },
            world: vec![],
            to_file,
        }
    }

    fn index(&self, name: &str) -> usize {
        let bones = &mut self.skeleton.bones.iter();
        bones.position(|b| b.name == name).unwrap()
    }

    /// Adds a bone at a position given in centimeters, Z up.
    fn add(&mut self, name: &str, parent: Option<usize>, position: DVec3, axes: DQuat) {
        let rotation = self.to_file * axes;
        let position = self.to_file * position / self.skeleton.settings.unit_cm;
        let rest = match parent.map(|p| self.world[p]) {
            Some(p) => Trs {
                t: p.rotation.inverse() * (position - p.position),
                r: p.rotation.inverse() * rotation,
                s: DVec3::ONE,
            },
            None => Trs {
                t: position,
                r: rotation,
                s: DVec3::ONE,
            },
        };
        self.skeleton.bones.push(Bone {
            name: name.into(),
            parent,
            is_bone: true,
            rest,
        });
        self.world.push(WorldPose { position, rotation });
    }
}

/// T-pose, Y up, Mixamo names, turned by `yaw` around the up axis.
fn source(yaw: f64) -> Skeleton {
    let settings = Settings {
        up: (1, 1),
        front: (2, 1),
        coord: (0, 1),
        unit_cm: 1.0,
        fps: 30.0,
    };
    let to_file = DQuat::from_rotation_x(-TURN) * DQuat::from_rotation_z(yaw);
    let mut b = Builder::new(settings, to_file);
    let (profile, pose) = (builtin("mixamo"), t_pose());
    for role in Role::all() {
        let Some(name) = profile.bone(role) else {
            continue;
        };
        let position = pose.iter().find(|p| p.0 == role.to_string()).unwrap().1;
        let parent = role.parent().and_then(|p| profile.bone(p));
        let parent = parent.map(|p| b.index(p));
        b.add(name, parent, position, odd_axes(b.world.len() + 1));
    }
    b.skeleton
}

/// A-pose, Z up, meters, UE5 names, other proportions, with extra bones like the real one.
fn target() -> Skeleton {
    let settings = Settings {
        up: (2, 1),
        front: (1, -1),
        coord: (0, 1),
        unit_cm: 100.0,
        fps: 60.0,
    };
    let mut b = Builder::new(settings, DQuat::IDENTITY);
    let (profile, pose) = (builtin("ue5"), a_pose());
    let shrink = DVec3::new(0.95, 0.95, 0.9);
    let at = |role: Role| pose.iter().find(|p| p.0 == role.to_string()).unwrap().1 * shrink;
    b.add("root", None, DVec3::ZERO, DQuat::IDENTITY);
    for role in Role::all().into_iter().skip(1) {
        let above = role.parent().unwrap();
        let mut parent = b.index(profile.bone(above).unwrap());
        let extra = match role {
            Role::SpineMiddle => Some("spine_02"),
            Role::SpineUpper => Some("spine_04"),
            Role::Head => Some("neck_02"),
            _ => None,
        };
        if let Some(name) = extra {
            let middle = (at(above) + at(role)) / 2.0;
            b.add(name, Some(parent), middle, odd_axes(b.world.len()));
            parent = b.world.len() - 1;
        }
        let axes = odd_axes(b.world.len());
        b.add(profile.bone(role).unwrap(), Some(parent), at(role), axes);
    }
    let copy = |b: &mut Builder, name: &str, parent: &str, of: &str| {
        let (parent, of) = (b.index(parent), b.index(of));
        b.skeleton.bones.push(Bone {
            name: name.into(),
            parent: Some(parent),
            is_bone: true,
            rest: Trs::IDENTITY,
        });
        let (p, w) = (b.world[parent], b.world[of]);
        let rest = &mut b.skeleton.bones.last_mut().unwrap().rest;
        rest.t = p.rotation.inverse() * (w.position - p.position);
        rest.r = p.rotation.inverse() * w.rotation;
        b.world.push(w);
    };
    copy(&mut b, "upperarm_twist_01_l", "upperarm_l", "upperarm_l");
    copy(&mut b, "ik_foot_root", "root", "root");
    copy(&mut b, "ik_foot_l", "ik_foot_root", "foot_l");
    copy(&mut b, "ik_foot_r", "ik_foot_root", "foot_r");
    copy(&mut b, "ik_hand_root", "root", "root");
    copy(&mut b, "ik_hand_gun", "ik_hand_root", "hand_r");
    copy(&mut b, "ik_hand_l", "ik_hand_gun", "hand_l");
    copy(&mut b, "ik_hand_r", "ik_hand_gun", "hand_r");
    b.skeleton
}

/// All bones turn, the hips start away from the origin, travel, climb and sway.
fn motion(skeleton: &Skeleton, frames: usize) -> Clip {
    let frames = (0..frames).map(|f| {
        let phase = f as f64 * 0.15;
        let mut locals = skeleton.rest_locals();
        for (i, local) in locals.iter_mut().enumerate() {
            let axis = DVec3::new((i as f64).sin(), 1.0, (i as f64).cos()).normalize();
            let angle = 0.5 * (phase + i as f64).sin();
            local.r = (local.r * DQuat::from_axis_angle(axis, angle)).normalize();
        }
        let travel = DVec3::new(phase.sin() * 5.0, phase.sin() * 20.0, 4.0 * f as f64);
        locals[0].t += DVec3::new(300.0, 0.0, -70.0) + travel;
        locals
    });
    Clip {
        name: "move".into(),
        frames: frames.collect(),
    }
}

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
