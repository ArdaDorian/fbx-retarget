//! Rotations that bring the rest pose of the target into the rest pose of the source.

use super::body::{Body, UP};
use crate::Result;
use crate::model::WorldPose;
use crate::profile::{Finger, Limb, Role, Side};
use glam::{DMat3, DQuat, DVec3};
use std::collections::BTreeMap;

/// A limb bent less than this in the rest pose says nothing about its hinge.
const STRAIGHT_DEG: f64 = 10.0;
/// Below this angle a side reference is too close to the limb direction to be useful.
const PARALLEL_DEG: f64 = 10.0;

/// The bone that a limb role points at.
pub fn tip(role: Role) -> Option<Role> {
    use crate::profile::Limb::*;
    Some(match role {
        Role::Limb(UpperArm, side) => Role::Limb(LowerArm, side),
        Role::Limb(LowerArm, side) => Role::Limb(Hand, side),
        Role::Limb(Hand, side) => Role::Finger(Finger::Middle, 1, side),
        Role::Limb(Thigh, side) => Role::Limb(Calf, side),
        Role::Limb(Calf, side) => Role::Limb(Foot, side),
        Role::Finger(finger, segment @ 1..=2, side) => Role::Finger(finger, segment + 1, side),
        _ => return None,
    })
}

/// Hinge axis of the elbow or knee in the rest pose: the direction of `upper x lower` when
/// the joint bends the way joints do. A straight limb does not show it, so there it follows
/// from the body: elbows bend forward from a T-pose, knees bend backward.
pub fn rest_hinge(body: &Body, upper: Limb, side: Side) -> Result<Option<DVec3>> {
    let role = Role::Limb(upper, side);
    let Some(lower) = tip(role) else {
        return Ok(None);
    };
    let Some(end) = tip(lower) else {
        return Ok(None);
    };
    let (Some(a), Some(b)) = (
        body.between(&body.rest, role, lower),
        body.between(&body.rest, lower, end),
    ) else {
        return Ok(None);
    };
    if a.angle_between(b).to_degrees() > STRAIGHT_DEG {
        return Ok(a.cross(b).try_normalize());
    }
    let front = body.left()?.cross(UP);
    let toward = if upper == Limb::Thigh { -front } else { front };
    Ok(a.cross(toward).try_normalize())
}

/// Direction across the palm, from the index to the pinky finger.
pub fn palm_side(body: &Body, poses: &[WorldPose], side: Side) -> Option<DVec3> {
    let base = |finger| Role::Finger(finger, 1, side);
    body.between(poses, base(Finger::Index), base(Finger::Pinky))
}

/// Normal of the palm. Its sign differs between left and right, but not between skeletons.
pub fn palm_normal(body: &Body, poses: &[WorldPose], side: Side) -> Option<DVec3> {
    let hand = Role::Limb(Limb::Hand, side);
    let along = body.between(poses, hand, tip(hand)?)?;
    along.cross(palm_side(body, poses, side)?).try_normalize()
}

/// Second direction that fixes the twist around the limb.
fn side_reference(body: &Body, role: Role) -> Result<Option<DVec3>> {
    Ok(match role {
        Role::Limb(Limb::UpperArm | Limb::LowerArm, side) => {
            rest_hinge(body, Limb::UpperArm, side)?
        }
        Role::Limb(Limb::Thigh | Limb::Calf, side) => rest_hinge(body, Limb::Thigh, side)?,
        // the thumb can point across the palm, its normal is the safer reference
        Role::Finger(Finger::Thumb, _, side) => palm_normal(body, &body.rest, side),
        Role::Limb(Limb::Hand, side) | Role::Finger(_, _, side) => {
            palm_side(body, &body.rest, side)
        }
        _ => None,
    })
}

fn frame(direction: DVec3, side: Option<DVec3>) -> Option<DQuat> {
    let x = direction.try_normalize()?;
    let side = side?.try_normalize()?;
    let y = side.reject_from_normalized(x);
    if y.length() < PARALLEL_DEG.to_radians().sin() {
        return None;
    }
    let y = y.normalize();
    Some(DQuat::from_mat3(&DMat3::from_cols(x, y, x.cross(y))))
}

/// Alignment of every role with a bone in both skeletons. Arms, legs and fingers take the
/// source's rest direction. The torso, clavicles and feet keep the shape the target has.
pub fn alignments(source: &Body, target: &Body) -> Result<BTreeMap<Role, DQuat>> {
    let mut result: BTreeMap<Role, DQuat> = BTreeMap::new();
    for role in Role::all() {
        if !(source.bones.contains_key(&role) && target.bones.contains_key(&role)) {
            continue;
        }
        let directions = tip(role).and_then(|tip| {
            let from = target.between(&target.rest, role, tip)?.try_normalize()?;
            let to = source.between(&source.rest, role, tip)?.try_normalize()?;
            Some((from, to))
        });
        let rotation = match directions {
            Some((from, to)) => {
                let from_frame = frame(from, side_reference(target, role)?);
                let to_frame = frame(to, side_reference(source, role)?);
                match (from_frame, to_frame) {
                    (Some(from), Some(to)) => to * from.inverse(),
                    _ => DQuat::from_rotation_arc(from, to),
                }
            }
            // a finger tip, or a hand without fingers, moves with the bone above it
            None if matches!(role, Role::Finger(..) | Role::Limb(Limb::Hand, _)) => role
                .parent()
                .and_then(|p| result.get(&p).copied())
                .unwrap_or(DQuat::IDENTITY),
            None => DQuat::IDENTITY,
        };
        result.insert(role, rotation);
    }
    Ok(result)
}
