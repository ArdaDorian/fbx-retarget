//! Two made up humanoids that differ in bone axes, proportions, rest pose, scene axes and
//! unit, and a clip that moves every bone.

use glam::{DQuat, DVec3, EulerRot};
use retarget_core::model::{Bone, Clip, Settings, Skeleton, Trs, WorldPose};
use retarget_core::profile::{Profile, Role};

pub fn builtin(id: &str) -> Profile {
    let mut profiles = Profile::builtin().unwrap().into_iter();
    profiles.find(|p| p.id == id).unwrap()
}

pub const TURN: f64 = std::f64::consts::FRAC_PI_2;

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
pub fn source(yaw: f64) -> Skeleton {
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
pub fn target() -> Skeleton {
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
pub fn motion(skeleton: &Skeleton, frames: usize) -> Clip {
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
