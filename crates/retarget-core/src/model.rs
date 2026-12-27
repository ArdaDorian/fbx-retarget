//! Format independent skeleton and animation data.

use glam::{DMat4, DQuat, DVec3};
use std::collections::HashMap;

/// Local or world transform: translation, rotation, scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Trs {
    pub t: DVec3,
    pub r: DQuat,
    pub s: DVec3,
}

impl Trs {
    pub const IDENTITY: Trs = Trs {
        t: DVec3::ZERO,
        r: DQuat::IDENTITY,
        s: DVec3::ONE,
    };

    pub fn matrix(&self) -> DMat4 {
        DMat4::from_scale_rotation_translation(self.s, self.r, self.t)
    }
}

/// A skeleton node. Nodes above the bones that are not bones themselves are kept too,
/// because their transforms affect the bones.
#[derive(Debug, Clone, PartialEq)]
pub struct Bone {
    pub name: String,
    /// Index of the parent, always smaller than the bone's own index.
    pub parent: Option<usize>,
    pub is_bone: bool,
    /// Local rest transform.
    pub rest: Trs,
}

/// Axis index (0 = X, 1 = Y, 2 = Z) and sign, as stored in FBX global settings.
pub type Axis = (i32, i32);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    pub up: Axis,
    pub front: Axis,
    pub coord: Axis,
    pub unit_cm: f64,
    pub fps: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Skeleton {
    pub settings: Settings,
    pub bones: Vec<Bone>,
}

/// Local transforms, indexed `frames[frame][bone]`, sampled at `Settings::fps`.
#[derive(Debug, Clone, PartialEq)]
pub struct Clip {
    pub name: String,
    pub frames: Vec<Vec<Trs>>,
}

/// World space position and rotation.
#[derive(Debug, Clone, Copy)]
pub struct WorldPose {
    pub position: DVec3,
    pub rotation: DQuat,
}

impl Skeleton {
    pub fn rest_locals(&self) -> Vec<Trs> {
        self.bones.iter().map(|b| b.rest).collect()
    }

    pub fn world_matrices(&self, locals: &[Trs]) -> Vec<DMat4> {
        let mut world: Vec<DMat4> = Vec::with_capacity(locals.len());
        for (bone, local) in self.bones.iter().zip(locals) {
            let parent = bone.parent.map_or(DMat4::IDENTITY, |p| world[p]);
            world.push(parent * local.matrix());
        }
        world
    }

    pub fn world_poses(&self, locals: &[Trs]) -> Vec<WorldPose> {
        let mut poses: Vec<WorldPose> = Vec::with_capacity(locals.len());
        let matrices = self.world_matrices(locals);
        for ((bone, local), matrix) in self.bones.iter().zip(locals).zip(&matrices) {
            let parent = bone.parent.map_or(DQuat::IDENTITY, |p| poses[p].rotation);
            poses.push(WorldPose {
                position: matrix.w_axis.truncate(),
                rotation: parent * local.r,
            });
        }
        poses
    }

    /// A unique key per bone: its hierarchy path. Bones can share a name, so the name
    /// alone is not enough; siblings that share one are numbered.
    pub fn paths(&self) -> Vec<String> {
        let mut paths: Vec<String> = Vec::with_capacity(self.bones.len());
        let mut seen: HashMap<String, usize> = HashMap::new();
        for bone in &self.bones {
            let base = match bone.parent {
                Some(p) => format!("{}/{}", paths[p], bone.name),
                None => bone.name.clone(),
            };
            let count = seen.entry(base.clone()).or_insert(0);
            *count += 1;
            paths.push(if *count == 1 {
                base
            } else {
                format!("{base}#{count}")
            });
        }
        paths
    }
}

impl Clip {
    /// Number of nodes whose local transform changes during the clip.
    pub fn moving_bones(&self) -> usize {
        const POSITION: f64 = 1e-3;
        const ANGLE_DEG: f64 = 1e-2;
        const SCALE: f64 = 1e-4;
        let Some(first) = self.frames.first() else {
            return 0;
        };
        (0..first.len())
            .filter(|&bone| {
                self.frames.iter().any(|frame| {
                    let (a, b) = (&first[bone], &frame[bone]);
                    a.t.distance(b.t) > POSITION
                        || angle_deg(a.r, b.r) > ANGLE_DEG
                        || a.s.distance(b.s) > SCALE
                })
            })
            .count()
    }
}

/// Angle between two rotations. Stays accurate for tiny angles, unlike the `acos` form.
pub fn angle_deg(a: DQuat, b: DQuat) -> f64 {
    let d = a.inverse() * b;
    2.0 * d.xyz().length().atan2(d.w.abs()).to_degrees()
}
