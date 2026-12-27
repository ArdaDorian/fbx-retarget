//! A small made up skeleton, so tests need no FBX file in the repository.

use glam::{DQuat, DVec3, EulerRot};
use retarget_core::model::{Bone, Clip, Settings, Skeleton, Trs};

pub fn settings(fps: f64) -> Settings {
    Settings {
        up: (1, 1),
        front: (2, 1),
        coord: (0, 1),
        unit_cm: 1.0,
        fps,
    }
}

/// `armature` (not a bone) > `hips` > `spine`, `leg.L` > `end`, `leg.R` > `end`.
/// The two `end` bones share a name on purpose.
pub fn skeleton(fps: f64) -> Skeleton {
    let bone = |name: &str, parent, t: [f64; 3], degrees: [f64; 3]| {
        let [x, y, z] = degrees.map(f64::to_radians);
        Bone {
            name: name.into(),
            parent,
            is_bone: parent.is_some(),
            rest: Trs {
                t: DVec3::from_array(t),
                r: DQuat::from_euler(EulerRot::ZYX, z, y, x),
                s: DVec3::ONE,
            },
        }
    };
    Skeleton {
        settings: settings(fps),
        bones: vec![
            bone("armature", None, [1.0, 2.0, 3.0], [-90.0, 0.0, 0.0]),
            bone("hips", Some(0), [0.0, 0.0, 95.0], [10.0, 20.0, 30.0]),
            bone("spine", Some(1), [0.0, 12.0, 0.5], [5.0, 0.0, -8.0]),
            bone("leg.L", Some(1), [9.0, -5.0, 0.0], [0.0, 0.0, 178.0]),
            bone("leg.R", Some(1), [-9.0, -5.0, 0.0], [0.0, 0.0, -178.0]),
            bone("end", Some(3), [0.0, 40.0, 0.0], [60.0, 0.0, 0.0]),
            bone("end", Some(4), [0.0, 41.0, 0.0], [-60.0, 0.0, 0.0]),
        ],
    }
}

/// Every bone but the armature turns, the hips also travel.
pub fn moving_clip(skeleton: &Skeleton, name: &str, frames: usize) -> Clip {
    let frames = (0..frames)
        .map(|f| {
            let phase = f as f64 * 0.2;
            let mut locals = skeleton.rest_locals();
            for (i, local) in locals.iter_mut().enumerate().skip(1) {
                let axis = DVec3::new(1.0, i as f64, 0.5).normalize();
                local.r *= DQuat::from_axis_angle(axis, phase * i as f64);
            }
            locals[1].t += DVec3::new(phase.sin(), 3.0 * f as f64, phase.cos());
            locals
        })
        .collect();
    Clip {
        name: name.into(),
        frames,
    }
}

pub fn still_clip(skeleton: &Skeleton, name: &str, frames: usize) -> Clip {
    Clip {
        name: name.into(),
        frames: vec![skeleton.rest_locals(); frames],
    }
}
