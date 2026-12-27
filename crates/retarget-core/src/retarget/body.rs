use crate::model::{Axis, Settings, Skeleton, Trs, WorldPose};
use crate::profile::{Limb, ProfileMatch, Role, Side};
use crate::{Error, Result};
use glam::{DMat3, DQuat, DVec3};
use std::collections::BTreeMap;

/// Up in the common space.
pub const UP: DVec3 = DVec3::Z;

/// A skeleton with known roles, seen in a space that source and target share:
/// centimeters, Z up, right handed.
pub struct Body {
    pub skeleton: Skeleton,
    pub bones: BTreeMap<Role, usize>,
    pub rest: Vec<WorldPose>,
    to_common: DQuat,
    unit_cm: f64,
}

impl Body {
    pub fn new(skeleton: &Skeleton, roles: &ProfileMatch) -> Result<Self> {
        roles.check(skeleton)?;
        let mut body = Self {
            skeleton: skeleton.clone(),
            bones: roles.bones.clone(),
            rest: vec![],
            to_common: to_common(&skeleton.settings)?,
            unit_cm: skeleton.settings.unit_cm,
        };
        body.rest = body.poses(&skeleton.rest_locals());
        Ok(body)
    }

    /// Turns the common space around the up axis.
    pub fn turn(&mut self, yaw: f64) {
        self.to_common = DQuat::from_axis_angle(UP, yaw) * self.to_common;
        self.rest = self.poses(&self.skeleton.rest_locals());
    }

    /// World poses of all bones in the common space.
    pub fn poses(&self, locals: &[Trs]) -> Vec<WorldPose> {
        let mut poses = self.skeleton.world_poses(locals);
        for pose in &mut poses {
            pose.position = self.to_common * pose.position * self.unit_cm;
            pose.rotation = self.to_common * pose.rotation;
        }
        poses
    }

    pub fn position_to_file(&self, position: DVec3) -> DVec3 {
        self.to_common.inverse() * position / self.unit_cm
    }

    pub fn rotation_to_file(&self, rotation: DQuat) -> DQuat {
        self.to_common.inverse() * rotation
    }

    /// Vector between two roles in a pose, `None` when one of them has no bone.
    pub fn between(&self, poses: &[WorldPose], from: Role, to: Role) -> Option<DVec3> {
        let (from, to) = (self.bones.get(&from)?, self.bones.get(&to)?);
        Some(poses[*to].position - poses[*from].position)
    }

    /// Horizontal direction from the right to the left thigh in the rest pose.
    pub fn left(&self) -> Result<DVec3> {
        let thigh = |side| Role::Limb(Limb::Thigh, side);
        self.between(&self.rest, thigh(Side::Right), thigh(Side::Left))
            .and_then(|v| v.reject_from(UP).try_normalize())
            .ok_or_else(|| Error::Retarget("the thighs give no left direction".into()))
    }

    /// Thigh plus calf, averaged over both legs.
    pub fn leg_length(&self) -> Result<f64> {
        let mut length = 0.0;
        for side in [Side::Left, Side::Right] {
            for (from, to) in [(Limb::Thigh, Limb::Calf), (Limb::Calf, Limb::Foot)] {
                let bone = self.between(&self.rest, Role::Limb(from, side), Role::Limb(to, side));
                length += bone.map_or(0.0, DVec3::length) / 2.0;
            }
        }
        if length > 1e-3 {
            Ok(length)
        } else {
            Err(Error::Retarget("the legs have no length".into()))
        }
    }
}

/// Rotation from the axes of a file to X right, Z up, -Y front.
fn to_common(settings: &Settings) -> Result<DQuat> {
    let vector = |(axis, sign): Axis| match axis {
        0 => DVec3::X * f64::from(sign),
        1 => DVec3::Y * f64::from(sign),
        _ => DVec3::Z * f64::from(sign),
    };
    let file = DMat3::from_cols(
        vector(settings.coord),
        vector(settings.up),
        vector(settings.front),
    );
    if (file.determinant() - 1.0).abs() > 1e-9 {
        return Err(Error::UnsupportedAxes {
            up: settings.up,
            front: settings.front,
            right: settings.coord,
        });
    }
    let common = DMat3::from_cols(DVec3::X, DVec3::Z, DVec3::NEG_Y);
    Ok(DQuat::from_mat3(&(common * file.transpose())))
}
