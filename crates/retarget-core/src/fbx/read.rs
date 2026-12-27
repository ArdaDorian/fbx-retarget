use crate::compare::Peak;
use crate::model::{Axis, Bone, Clip, Settings, Skeleton, Trs, angle_deg};
use crate::take::TakeInfo;
use crate::{Error, Result};
use glam::{DMat3, DQuat, DVec3};
use std::collections::HashMap;
use std::path::Path;

/// Guards against corrupt time ranges that would exhaust memory.
const MAX_FRAMES: usize = 200_000;
const DEFAULT_FPS: f64 = 30.0;

/// An opened FBX file with a skeleton.
pub struct FbxFile {
    scene: ufbx::SceneRoot,
    skeleton: Skeleton,
    /// Scene node index of every bone in `skeleton`.
    nodes: Vec<usize>,
}

impl FbxFile {
    pub fn open(path: &Path) -> Result<Self> {
        let data = std::fs::read(path).map_err(|source| Error::ReadFile {
            path: path.into(),
            source,
        })?;
        Self::from_bytes(&data)
    }

    pub fn from_bytes(data: &[u8]) -> Result<Self> {
        let scene = ufbx::load_memory(data, ufbx::LoadOpts::default())
            .map_err(|e| Error::Parse(e.description.to_string()))?;
        let (bones, nodes) = read_bones(&scene);
        if bones.is_empty() {
            return Err(Error::NoSkeleton);
        }
        let skeleton = Skeleton {
            settings: read_settings(&scene.settings),
            bones,
        };
        Ok(Self {
            scene,
            skeleton,
            nodes,
        })
    }

    pub fn skeleton(&self) -> &Skeleton {
        &self.skeleton
    }

    pub fn mesh_count(&self) -> usize {
        self.scene.meshes.len()
    }

    /// Every take in file order. Overlong takes are measured on their first frames only.
    pub fn takes(&self) -> Vec<TakeInfo> {
        self.scene
            .anim_stacks
            .iter()
            .map(|stack| {
                let frames = self.frame_count(stack);
                TakeInfo {
                    name: stack.element.name.to_string(),
                    seconds: stack.time_end - stack.time_begin,
                    frames,
                    moving_bones: self.sample(stack, frames.min(MAX_FRAMES)).moving_bones(),
                }
            })
            .collect()
    }

    /// Samples the take at `index`, in the order returned by [`FbxFile::takes`].
    pub fn read_clip(&self, index: usize) -> Result<Clip> {
        let stack = self.scene.anim_stacks.get(index).ok_or(Error::NoTakes)?;
        let frames = self.frame_count(stack);
        if frames > MAX_FRAMES {
            return Err(Error::TakeTooLong {
                name: stack.element.name.to_string(),
                frames,
                limit: MAX_FRAMES,
            });
        }
        Ok(self.sample(stack, frames))
    }

    /// Largest world space difference between the node rest pose and the skin bind pose,
    /// as (position, angle in degrees). `None` when the file has no skin.
    pub fn rest_vs_bind(&self) -> Option<(Peak, Peak)> {
        let rest = self.skeleton.world_poses(&self.skeleton.rest_locals());
        let bone_of: HashMap<usize, usize> = self
            .nodes
            .iter()
            .enumerate()
            .map(|(bone, &node)| (node, bone))
            .collect();
        let (mut position, mut angle) = (Peak::default(), Peak::default());
        let mut found = false;
        for cluster in self.scene.skin_deformers.iter().flat_map(|s| &s.clusters) {
            let Some(node) = &cluster.bone_node else {
                continue;
            };
            let Some(&bone) = bone_of.get(&(node.element.typed_id as usize)) else {
                continue;
            };
            let m = &cluster.bind_to_world;
            let axes = DMat3::from_cols(
                DVec3::new(m.m00, m.m10, m.m20).normalize(),
                DVec3::new(m.m01, m.m11, m.m21).normalize(),
                DVec3::new(m.m02, m.m12, m.m22).normalize(),
            );
            let name = &self.skeleton.bones[bone].name;
            let bind = DVec3::new(m.m03, m.m13, m.m23);
            position.update(rest[bone].position.distance(bind), name);
            angle.update(
                angle_deg(rest[bone].rotation, DQuat::from_mat3(&axes)),
                name,
            );
            found = true;
        }
        found.then_some((position, angle))
    }

    fn frame_count(&self, stack: &ufbx::AnimStack) -> usize {
        let frames = (stack.time_end - stack.time_begin) * self.skeleton.settings.fps;
        (frames.round() as usize).saturating_add(1)
    }

    fn sample(&self, stack: &ufbx::AnimStack, frames: usize) -> Clip {
        let frames = (0..frames)
            .map(|frame| {
                let time = stack.time_begin + frame as f64 / self.skeleton.settings.fps;
                self.nodes
                    .iter()
                    .map(|&node| {
                        let node = &self.scene.nodes[node];
                        convert(&ufbx::evaluate_transform(&stack.anim, node, time))
                    })
                    .collect()
            })
            .collect();
        Clip {
            name: stack.element.name.to_string(),
            frames,
        }
    }
}

/// Collects bones and all their ancestors, except the implicit scene root.
fn read_bones(scene: &ufbx::Scene) -> (Vec<Bone>, Vec<usize>) {
    let mut keep = vec![false; scene.nodes.len()];
    for node in &scene.nodes {
        if node.bone.is_none() {
            continue;
        }
        let mut current: Option<&ufbx::Node> = Some(node);
        while let Some(n) = current.filter(|n| !n.is_root) {
            keep[n.element.typed_id as usize] = true;
            current = n.parent.as_deref();
        }
    }
    let mut index_of = HashMap::new();
    let (mut bones, mut nodes) = (vec![], vec![]);
    // ufbx sorts nodes by depth, so a parent always comes before its children
    for node in &scene.nodes {
        let id = node.element.typed_id as usize;
        if !keep[id] {
            continue;
        }
        let parent = node
            .parent
            .as_ref()
            .and_then(|p| index_of.get(&(p.element.typed_id as usize)).copied());
        index_of.insert(id, bones.len());
        bones.push(Bone {
            name: node.element.name.to_string(),
            parent,
            is_bone: node.bone.is_some(),
            rest: convert(&node.local_transform),
        });
        nodes.push(id);
    }
    (bones, nodes)
}

fn read_settings(settings: &ufbx::SceneSettings) -> Settings {
    let fps = settings.frames_per_second;
    Settings {
        up: axis(settings.axes.up),
        front: axis(settings.axes.front),
        coord: axis(settings.axes.right),
        unit_cm: settings.unit_meters * 100.0,
        fps: if fps > 0.0 { fps } else { DEFAULT_FPS },
    }
}

fn axis(axis: ufbx::CoordinateAxis) -> Axis {
    match axis as i32 {
        v @ 0..6 => (v / 2, if v % 2 == 0 { 1 } else { -1 }),
        _ => (1, 1), // unknown
    }
}

fn convert(t: &ufbx::Transform) -> Trs {
    let r = &t.rotation;
    Trs {
        t: DVec3::new(t.translation.x, t.translation.y, t.translation.z),
        r: DQuat::from_xyzw(r.x, r.y, r.z, r.w).normalize(),
        s: DVec3::new(t.scale.x, t.scale.y, t.scale.z),
    }
}
