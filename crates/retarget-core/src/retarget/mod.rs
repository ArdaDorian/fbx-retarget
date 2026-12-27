//! Transfers an animation from one skeleton to another through the roles they share.

mod align;
mod body;

pub(crate) use align::{palm_normal, rest_hinge, tip};
pub(crate) use body::{Body, UP};

use crate::model::{Clip, Skeleton, Trs, WorldPose};
use crate::profile::{ProfileMatch, Role};
use crate::{Error, Result};
use glam::{DMat4, DQuat, DVec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const MIN_YAW_DEG: f64 = 1.0;

/// Where the travel of the hips goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RootMotion {
    /// The horizontal part moves to the root bone, the height stays on the hips.
    #[default]
    Horizontal,
    /// Height moves to the root bone as well, for jumping and climbing.
    Full,
    /// The horizontal part is removed, the character stays in place.
    InPlace,
}

/// How a target bone gets its rotation.
#[derive(Debug, Clone, Copy)]
enum Drive {
    /// Keeps its local rest transform.
    Rest,
    /// Takes the motion of a source bone, after an alignment of the rest poses.
    Source { bone: usize, align: DQuat },
    /// Sits between two source bones and takes a share of the motion of both.
    Between {
        lower: usize,
        upper: usize,
        share: f64,
    },
}

/// Prepared transfer from one skeleton to another, usable for any number of clips.
pub struct Retargeter {
    pub(crate) source: Body,
    pub(crate) target: Body,
    pub(crate) scale: f64,
    yaw_deg: f64,
    drives: Vec<Drive>,
    follow: BTreeMap<usize, Role>,
    root: usize,
    hips: usize,
    source_hips: usize,
}

impl Retargeter {
    pub fn new(
        source: (&Skeleton, &ProfileMatch),
        target: (&Skeleton, &ProfileMatch),
    ) -> Result<Self> {
        let mut source = Body::new(source.0, source.1)?;
        let follow = target.1.follow.clone();
        let target = Body::new(target.0, target.1)?;

        // face the same way
        let (from, to) = (source.left()?, target.left()?);
        let yaw = from.cross(to).dot(UP).atan2(from.dot(to));
        // a rig that is not perfectly symmetric is not turned
        let yaw = if yaw.to_degrees().abs() < MIN_YAW_DEG {
            0.0
        } else {
            yaw
        };
        source.turn(yaw);

        let bone = |body: &Body, role: Role, which: &str| {
            let bone = body.bones.get(&role).copied();
            bone.ok_or_else(|| Error::Retarget(format!("the {which} skeleton has no {role} bone")))
        };
        Ok(Self {
            scale: target.leg_length()? / source.leg_length()?,
            yaw_deg: yaw.to_degrees(),
            drives: drives(&source, &target)?,
            root: bone(&target, Role::Root, "target")?,
            hips: bone(&target, Role::Hips, "target")?,
            source_hips: bone(&source, Role::Hips, "source")?,
            follow,
            source,
            target,
        })
    }

    /// Size of the target relative to the source, by leg length.
    pub fn scale(&self) -> f64 {
        self.scale
    }

    /// Turn that was needed to make the source face the way of the target.
    pub fn yaw_deg(&self) -> f64 {
        self.yaw_deg
    }

    pub fn apply(&self, clip: &Clip, root_motion: RootMotion) -> Result<Clip> {
        let Some(first) = clip.frames.first() else {
            return Err(Error::Retarget(format!("take \"{}\" is empty", clip.name)));
        };
        if clip
            .frames
            .iter()
            .any(|f| f.len() != self.source.skeleton.bones.len())
        {
            return Err(Error::Retarget("the clip does not fit the source".into()));
        }
        let start = self.source.poses(first)[self.source_hips].position;
        let frames = clip.frames.iter().map(|frame| {
            let poses = self.source.poses(frame);
            self.solve(&poses, start, root_motion)
        });
        Ok(Clip {
            name: clip.name.clone(),
            frames: frames.collect(),
        })
    }

    /// Travel of the root bone, and position of the hips when the root bone is ignored.
    /// Horizontally the character starts where it stands in the rest pose, no matter where
    /// the source starts, so that the root bone begins at the origin and below the body.
    fn travel(&self, hips: DVec3, start: DVec3, root_motion: RootMotion) -> (DVec3, DVec3) {
        let rest = self.source.rest[self.source_hips].position;
        let flat = (hips - start).reject_from(UP) * self.scale;
        let height = (hips - rest).project_onto(UP) * self.scale;
        let climb = (hips - start).project_onto(UP) * self.scale;
        let base = self.target.rest[self.hips].position;
        match root_motion {
            RootMotion::Horizontal => (flat, base + flat + height),
            RootMotion::Full => (flat + climb, base + flat + height),
            RootMotion::InPlace => (DVec3::ZERO, base + height),
        }
    }

    fn solve(&self, source: &[WorldPose], start: DVec3, root_motion: RootMotion) -> Vec<Trs> {
        let target = &self.target;
        let delta = |bone: usize| source[bone].rotation * self.source.rest[bone].rotation.inverse();
        let (root, hips) = self.travel(source[self.source_hips].position, start, root_motion);

        let mut locals = target.skeleton.rest_locals();
        let mut world: Vec<(DMat4, DQuat)> = Vec::with_capacity(locals.len());
        for (i, bone) in target.skeleton.bones.iter().enumerate() {
            let (matrix, rotation) = parent_of(&world, bone.parent);
            let turn = match self.drives[i] {
                Drive::Rest => None,
                Drive::Source { bone, align } => Some(delta(bone) * align),
                Drive::Between {
                    lower,
                    upper,
                    share,
                } => Some(delta(lower).slerp(delta(upper), share)),
            };
            if let Some(turn) = turn {
                let goal = target.rotation_to_file(turn * target.rest[i].rotation);
                locals[i].r = (rotation.inverse() * goal).normalize();
            }
            let goal = match i {
                i if i == self.root => Some(target.rest[i].position + root),
                i if i == self.hips => Some(hips),
                _ => None,
            };
            if let Some(goal) = goal {
                let inverse = matrix.inverse();
                locals[i].t = inverse.transform_point3(target.position_to_file(goal));
            }
            world.push((matrix * locals[i].matrix(), rotation * locals[i].r));
        }
        self.apply_follow(&mut locals, &world);
        locals
    }

    /// Moves the IK bones onto the bones they follow, keeping the offset of the rest pose.
    fn apply_follow(&self, locals: &mut [Trs], posed: &[(DMat4, DQuat)]) {
        if self.follow.is_empty() {
            return;
        }
        let bones = &self.target.skeleton.bones;
        let rest = self
            .target
            .skeleton
            .world_matrices(&self.target.skeleton.rest_locals());
        let mut world: Vec<(DMat4, DQuat)> = Vec::with_capacity(locals.len());
        for (i, bone) in bones.iter().enumerate() {
            let (matrix, rotation) = parent_of(&world, bone.parent);
            if let Some(&leader) = self.follow.get(&i).and_then(|r| self.target.bones.get(r)) {
                let goal = posed[leader].0 * rest[leader].inverse() * rest[i];
                let turn = posed[leader].1
                    * self
                        .target
                        .rotation_to_file(self.target.rest[leader].rotation)
                        .inverse()
                    * self.target.rotation_to_file(self.target.rest[i].rotation);
                locals[i].t = matrix.inverse().transform_point3(goal.w_axis.truncate());
                locals[i].r = (rotation.inverse() * turn).normalize();
            }
            world.push((matrix * locals[i].matrix(), rotation * locals[i].r));
        }
    }
}

fn parent_of(world: &[(DMat4, DQuat)], parent: Option<usize>) -> (DMat4, DQuat) {
    parent.map_or((DMat4::IDENTITY, DQuat::IDENTITY), |p| world[p])
}

fn drives(source: &Body, target: &Body) -> Result<Vec<Drive>> {
    let mut drives = vec![Drive::Rest; target.skeleton.bones.len()];
    for (role, align) in align::alignments(source, target)? {
        // the root bone only takes the travel of the hips
        if role != Role::Root {
            let bone = source.bones[&role];
            drives[target.bones[&role]] = Drive::Source { bone, align };
        }
    }
    // spread the bend of the spine and neck over the bones in between
    for role in [
        Role::SpineLower,
        Role::SpineMiddle,
        Role::SpineUpper,
        Role::Neck,
        Role::Head,
    ] {
        let Some(below) = role.parent() else { continue };
        let pair = |body: &Body| Some((*body.bones.get(&below)?, *body.bones.get(&role)?));
        let (Some((lower, upper)), Some((start, end))) = (pair(source), pair(target)) else {
            continue;
        };
        let bones = &target.skeleton.bones;
        let mut between: Vec<usize> =
            std::iter::successors(bones[end].parent, |&b| bones[b].parent)
                .take_while(|&b| b != start)
                .collect();
        between.reverse();
        let count = between.len() as f64 + 1.0;
        for (k, bone) in between.into_iter().enumerate() {
            drives[bone] = Drive::Between {
                lower,
                upper,
                share: (k as f64 + 1.0) / count,
            };
        }
    }
    Ok(drives)
}

/// Removes nodes above the skeleton that are not bones and do nothing, such as the mesh
/// node Unreal exports. Unreal could take them for an extra root bone.
pub fn without_idle_parents(skeleton: &Skeleton) -> Skeleton {
    let mut index: Vec<Option<usize>> = vec![];
    let mut bones = vec![];
    for bone in &skeleton.bones {
        let parent = bone.parent.and_then(|p| index[p]);
        let idle = parent.is_none()
            && !bone.is_bone
            && bone.rest.matrix().abs_diff_eq(DMat4::IDENTITY, 1e-6);
        if idle {
            index.push(None);
        } else {
            index.push(Some(bones.len()));
            let mut bone = bone.clone();
            bone.parent = parent;
            bones.push(bone);
        }
    }
    Skeleton {
        settings: skeleton.settings,
        bones,
    }
}
