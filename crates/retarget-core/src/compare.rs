//! Measures how far two skeletons or two animations are apart.

use crate::model::{Clip, Skeleton, Trs, angle_deg};
use crate::{Error, Result};
use std::collections::HashMap;

pub const MAX_POSITION: f64 = 0.01;
pub const MAX_ANGLE_DEG: f64 = 0.05;
pub const MAX_SCALE: f64 = 1e-4;

/// The largest value seen and the bone it belongs to.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Peak {
    pub value: f64,
    pub bone: String,
}

impl Peak {
    /// NaN sticks once seen, so a broken transform can never pass a tolerance check.
    pub fn update(&mut self, value: f64, bone: &str) {
        if !self.value.is_nan() && (value.is_nan() || value > self.value) {
            self.value = value;
            self.bone = bone.into();
        }
    }
}

/// Largest differences; position and angle in world space, scale in local space.
#[derive(Debug, Clone, Default)]
pub struct Difference {
    pub position: Peak,
    pub angle: Peak,
    pub scale: Peak,
}

impl Difference {
    pub fn within_tolerance(&self) -> bool {
        self.position.value <= MAX_POSITION
            && self.angle.value <= MAX_ANGLE_DEG
            && self.scale.value <= MAX_SCALE
    }
}

#[derive(Debug, Clone, Default)]
pub struct RoundtripReport {
    pub rest: Difference,
    pub animation: Difference,
}

impl RoundtripReport {
    pub fn within_tolerance(&self) -> bool {
        self.rest.within_tolerance() && self.animation.within_tolerance()
    }
}

/// Compares a written file, read back, with what was meant to be written.
pub fn compare_roundtrip(a: (&Skeleton, &Clip), b: (&Skeleton, &Clip)) -> Result<RoundtripReport> {
    let ((skeleton_a, clip_a), (skeleton_b, clip_b)) = (a, b);
    let (sa, sb) = (&skeleton_a.settings, &skeleton_b.settings);
    if (sa.up, sa.front, sa.coord) != (sb.up, sb.front, sb.coord)
        || (sa.unit_cm - sb.unit_cm).abs() > 1e-6
        || (sa.fps - sb.fps).abs() > 1e-3
    {
        return Err(Error::SettingsMismatch(format!("{sa:?} and {sb:?}")));
    }
    let (pairs, only_a, only_b) = match_bones(skeleton_a, skeleton_b);
    if let Some(bone) = only_a.first().or(only_b.first()) {
        return Err(Error::SkeletonMismatch(format!("{bone} is in one only")));
    }
    if clip_a.frames.len() != clip_b.frames.len() {
        return Err(Error::FrameCountMismatch(
            clip_a.frames.len(),
            clip_b.frames.len(),
        ));
    }
    let mut report = RoundtripReport::default();
    let measure = |out: &mut Difference, la: &[Trs], lb: &[Trs]| {
        let (wa, wb) = (skeleton_a.world_poses(la), skeleton_b.world_poses(lb));
        for &(i, j) in &pairs {
            let name = &skeleton_a.bones[i].name;
            let distance = wa[i].position.distance(wb[j].position);
            out.position.update(distance, name);
            out.angle
                .update(angle_deg(wa[i].rotation, wb[j].rotation), name);
            out.scale.update(la[i].s.distance(lb[j].s), name);
        }
    };
    measure(
        &mut report.rest,
        &skeleton_a.rest_locals(),
        &skeleton_b.rest_locals(),
    );
    for (fa, fb) in clip_a.frames.iter().zip(&clip_b.frames) {
        measure(&mut report.animation, fa, fb);
    }
    Ok(report)
}

#[derive(Debug, Clone)]
pub struct RestBone {
    pub name: String,
    pub position: f64,
    pub angle_deg: f64,
}

#[derive(Debug, Clone)]
pub struct RestReport {
    pub bones: Vec<RestBone>,
    pub only_a: Vec<String>,
    pub only_b: Vec<String>,
}

/// World space rest pose difference of every bone the two skeletons share.
pub fn compare_rest(a: &Skeleton, b: &Skeleton) -> RestReport {
    let (pairs, only_a, only_b) = match_bones(a, b);
    let (wa, wb) = (
        a.world_poses(&a.rest_locals()),
        b.world_poses(&b.rest_locals()),
    );
    let bones = pairs
        .iter()
        .map(|&(i, j)| RestBone {
            name: a.bones[i].name.clone(),
            position: wa[i].position.distance(wb[j].position),
            angle_deg: angle_deg(wa[i].rotation, wb[j].rotation),
        })
        .collect();
    RestReport {
        bones,
        only_a,
        only_b,
    }
}

type Matches = (Vec<(usize, usize)>, Vec<String>, Vec<String>);

/// Pairs bones by hierarchy path and lists the paths found on one side only.
fn match_bones(a: &Skeleton, b: &Skeleton) -> Matches {
    let paths_b = b.paths();
    let mut index_b: HashMap<&str, usize> = paths_b
        .iter()
        .enumerate()
        .map(|(i, p)| (p.as_str(), i))
        .collect();
    let (mut pairs, mut only_a) = (vec![], vec![]);
    for (i, path) in a.paths().into_iter().enumerate() {
        match index_b.remove(path.as_str()) {
            Some(j) => pairs.push((i, j)),
            None => only_a.push(path),
        }
    }
    let mut rest: Vec<usize> = index_b.into_values().collect();
    rest.sort_unstable();
    let only_b = rest.into_iter().map(|j| paths_b[j].clone()).collect();
    (pairs, only_a, only_b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nan_never_passes() {
        let mut difference = Difference::default();
        assert!(difference.within_tolerance());
        difference.position.update(f64::NAN, "a");
        difference.position.update(0.0, "b");
        assert!(!difference.within_tolerance());
        assert_eq!(difference.position.bone, "a");
    }
}
