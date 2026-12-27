//! Measures how well a retargeted clip keeps the motion of its source.
//! Lengths are centimeters in the size of the target, angles are degrees.

use crate::model::{Clip, WorldPose, angle_deg};
use crate::profile::{Limb, Role, Side};
use crate::retarget::{Body, Retargeter, RootMotion, UP, palm_normal, rest_hinge, tip};
use crate::{Error, Result};
use glam::DVec3;

/// Below this bend the plane of an elbow or knee is mostly noise and is not measured.
pub const MIN_BEND_DEG: f64 = 20.0;
/// A toe this close to its rest height and this slow counts as standing on the ground.
const CONTACT_HEIGHT: f64 = 2.0;
const CONTACT_SPEED: f64 = 20.0;

/// Mean and largest value of a measurement, and where the largest one is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Stat {
    pub samples: usize,
    pub max: f64,
    pub max_at: Option<(Role, usize)>,
    sum: f64,
}

impl Stat {
    fn add(&mut self, value: f64, role: Role, frame: usize) {
        self.samples += 1;
        self.sum += value;
        if self.max_at.is_none() || value.is_nan() || value > self.max {
            self.max = value;
            self.max_at = Some((role, frame));
        }
    }

    pub fn mean(&self) -> f64 {
        match self.samples {
            0 => 0.0,
            n => self.sum / n as f64,
        }
    }
}

/// The same measurement on the source and on the target.
#[derive(Debug, Clone, Default)]
pub struct Pair {
    pub source: Stat,
    pub target: Stat,
}

#[derive(Debug, Clone, Default)]
pub struct Metrics {
    /// Direction of upper arm, forearm, thigh and calf against the source.
    pub limb_direction: Stat,
    /// Direction of hands and fingers against the source.
    pub finger_direction: Stat,
    /// Plane in which elbow and knee bend, from joint positions, against the source.
    pub elbow_plane: Stat,
    pub knee_plane: Stat,
    /// Angle between the hinge that is fixed to the bone and the plane the joint really
    /// bends in. This shows twist in the upper limb, which directions cannot show.
    pub elbow_hinge: Pair,
    pub knee_hinge: Pair,
    /// Palm normal against the source.
    pub palm: Stat,
    /// Twist of the hand around the forearm, relative to the rest pose.
    pub wrist_twist: Pair,
    /// Horizontal speed of a standing foot in cm/s. Empty for an in place clip.
    pub foot_slide: Pair,
    /// How far foot and toe joints go below their rest height.
    pub penetration: Pair,
    /// How much deeper than the source they go, in the same frame.
    pub foot_sink: Stat,
    /// Height of foot and toe joints over their rest height, against the source.
    pub foot_height: Stat,
    /// Angular acceleration of the bones in degrees per second squared.
    pub jitter: Pair,
}

const SIDES: [Side; 2] = [Side::Left, Side::Right];

/// Measures `target`, which [`Retargeter::apply`] made from `source`.
pub fn measure(
    retargeter: &Retargeter,
    source: &Clip,
    target: &Clip,
    root_motion: RootMotion,
    min_bend_deg: f64,
) -> Result<Metrics> {
    if source.frames.len() != target.frames.len() {
        return Err(Error::FrameCountMismatch(
            source.frames.len(),
            target.frames.len(),
        ));
    }
    let (a, b) = (&retargeter.source, &retargeter.target);
    let frames_a: Vec<_> = source.frames.iter().map(|f| a.poses(f)).collect();
    let frames_b: Vec<_> = target.frames.iter().map(|f| b.poses(f)).collect();
    let mut metrics = Metrics::default();
    for (frame, (pa, pb)) in frames_a.iter().zip(&frames_b).enumerate() {
        directions(&mut metrics, (a, pa), (b, pb), frame);
        joints(&mut metrics, (a, pa), (b, pb), frame, min_bend_deg)?;
        for side in SIDES {
            let hand = Role::Limb(Limb::Hand, side);
            if let (Some(na), Some(nb)) = (palm_normal(a, pa, side), palm_normal(b, pb, side)) {
                metrics.palm.add(degrees(na, nb), hand, frame);
            }
            for (body, poses, stat) in [
                (a, pa, &mut metrics.wrist_twist.source),
                (b, pb, &mut metrics.wrist_twist.target),
            ] {
                if let Some(twist) = wrist_twist(body, poses, side) {
                    stat.add(twist.abs(), hand, frame);
                }
            }
        }
    }
    feet(&mut metrics, retargeter, &frames_a, &frames_b, root_motion);
    let fps = a.skeleton.settings.fps;
    jitter(&mut metrics.jitter.source, a, &frames_a, fps);
    jitter(&mut metrics.jitter.target, b, &frames_b, fps);
    Ok(metrics)
}

fn degrees(a: DVec3, b: DVec3) -> f64 {
    a.angle_between(b).to_degrees()
}

type Posed<'a> = (&'a Body, &'a [WorldPose]);

fn directions(metrics: &mut Metrics, a: Posed, b: Posed, frame: usize) {
    for role in Role::all() {
        let Some(tip) = tip(role) else { continue };
        let (Some(from), Some(to)) = (a.0.between(a.1, role, tip), b.0.between(b.1, role, tip))
        else {
            continue;
        };
        let stat = match role {
            Role::Finger(..) | Role::Limb(Limb::Hand, _) => &mut metrics.finger_direction,
            _ => &mut metrics.limb_direction,
        };
        stat.add(degrees(from, to), role, frame);
    }
}

fn joints(
    metrics: &mut Metrics,
    a: Posed,
    b: Posed,
    frame: usize,
    min_bend_deg: f64,
) -> Result<()> {
    for upper in [Limb::UpperArm, Limb::Thigh] {
        let (plane, hinge) = match upper {
            Limb::UpperArm => (&mut metrics.elbow_plane, &mut metrics.elbow_hinge),
            _ => (&mut metrics.knee_plane, &mut metrics.knee_hinge),
        };
        for side in SIDES {
            let role = Role::Limb(upper, side);
            let (Some(na), Some(nb)) = (
                bend_normal(a, role, min_bend_deg),
                bend_normal(b, role, min_bend_deg),
            ) else {
                continue;
            };
            plane.add(degrees(na, nb), role, frame);
            for (posed, normal, stat) in [(a, na, &mut hinge.source), (b, nb, &mut hinge.target)] {
                let bone = posed.0.bones[&role];
                if let Some(rest) = rest_hinge(posed.0, upper, side)? {
                    let turn = posed.1[bone].rotation * posed.0.rest[bone].rotation.inverse();
                    stat.add(degrees(turn * rest, normal), role, frame);
                }
            }
        }
    }
    Ok(())
}

/// Normal of the plane an elbow or knee bends in, `None` when it is almost straight.
fn bend_normal((body, poses): Posed, upper: Role, min_bend_deg: f64) -> Option<DVec3> {
    let lower = tip(upper)?;
    let first = body.between(poses, upper, lower)?;
    let second = body.between(poses, lower, tip(lower)?)?;
    if degrees(first, second) < min_bend_deg {
        return None;
    }
    first.cross(second).try_normalize()
}

/// Signed twist of the hand around the forearm since the rest pose, -180 to 180 degrees.
fn wrist_twist(body: &Body, poses: &[WorldPose], side: Side) -> Option<f64> {
    let (arm, hand) = (
        Role::Limb(Limb::LowerArm, side),
        Role::Limb(Limb::Hand, side),
    );
    let along = body.between(&body.rest, arm, hand)?.try_normalize()?;
    let (arm, hand) = (body.bones[&arm], body.bones[&hand]);
    let local = |p: &[WorldPose]| p[arm].rotation.inverse() * p[hand].rotation;
    let change = local(poses) * local(&body.rest).inverse();
    let axis = body.rest[arm].rotation.inverse() * along;
    let twist = 2.0 * change.xyz().dot(axis).atan2(change.w).to_degrees();
    Some(twist - (twist / 360.0).round() * 360.0)
}

fn feet(
    metrics: &mut Metrics,
    retargeter: &Retargeter,
    frames_a: &[Vec<WorldPose>],
    frames_b: &[Vec<WorldPose>],
    root_motion: RootMotion,
) {
    let (a, b) = (&retargeter.source, &retargeter.target);
    let fps = a.skeleton.settings.fps;
    for limb in [Limb::Foot, Limb::Toe] {
        for side in SIDES {
            let role = Role::Limb(limb, side);
            let (Some(&i), Some(&j)) = (a.bones.get(&role), b.bones.get(&role)) else {
                continue;
            };
            let rise = |body: &Body, bone: usize, pose: &[WorldPose]| {
                (pose[bone].position - body.rest[bone].position).dot(UP)
            };
            for (frame, (pa, pb)) in frames_a.iter().zip(frames_b).enumerate() {
                let (ha, hb) = (rise(a, i, pa) * retargeter.scale, rise(b, j, pb));
                metrics.penetration.source.add((-ha).max(0.0), role, frame);
                metrics.penetration.target.add((-hb).max(0.0), role, frame);
                let extra = (-hb).max(0.0) - (-ha).max(0.0);
                metrics.foot_sink.add(extra.max(0.0), role, frame);
                metrics.foot_height.add((hb - ha).abs(), role, frame);
            }
            if limb != Limb::Toe || root_motion == RootMotion::InPlace {
                continue;
            }
            let speed = |frames: &[Vec<WorldPose>], bone: usize, frame: usize| {
                let step = frames[frame][bone].position - frames[frame - 1][bone].position;
                step.reject_from(UP).length() * fps
            };
            for frame in 1..frames_a.len() {
                let low = |f: usize| rise(a, i, &frames_a[f]) * retargeter.scale < CONTACT_HEIGHT;
                let slide = speed(frames_a, i, frame) * retargeter.scale;
                if low(frame) && low(frame - 1) && slide < CONTACT_SPEED {
                    metrics.foot_slide.source.add(slide, role, frame);
                    let slide = speed(frames_b, j, frame);
                    metrics.foot_slide.target.add(slide, role, frame);
                }
            }
        }
    }
}

fn jitter(stat: &mut Stat, body: &Body, frames: &[Vec<WorldPose>], fps: f64) {
    for (&role, &bone) in body.bones.iter().filter(|(r, _)| **r != Role::Root) {
        for (frame, window) in frames.windows(3).enumerate() {
            let step = |k: usize| window[k + 1][bone].rotation * window[k][bone].rotation.inverse();
            let change = angle_deg(step(0), step(1)) * fps * fps;
            stat.add(change, role, frame + 1);
        }
    }
}
