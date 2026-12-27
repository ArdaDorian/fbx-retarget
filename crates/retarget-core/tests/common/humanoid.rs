//! Made up skeletons that carry the bone names of a profile.

use retarget_core::model::{Bone, Settings, Skeleton, Trs};
use retarget_core::profile::{Profile, Role};

pub fn builtin(id: &str) -> Profile {
    let mut profiles = Profile::builtin().unwrap().into_iter();
    profiles.find(|p| p.id == id).unwrap()
}

/// One bone per role of the profile, each name starting with `prefix`.
pub fn humanoid(id: &str, prefix: &str) -> Skeleton {
    let mut skeleton = Skeleton {
        settings: Settings {
            up: (1, 1),
            front: (2, 1),
            coord: (0, 1),
            unit_cm: 1.0,
            fps: 30.0,
        },
        bones: vec![],
    };
    add_character(&mut skeleton, id, prefix);
    skeleton
}

pub fn add_character(skeleton: &mut Skeleton, id: &str, prefix: &str) {
    let profile = builtin(id);
    let start = skeleton.bones.len();
    let mut added: Vec<Role> = vec![];
    for role in Role::all() {
        let Some(name) = profile.bone(role) else {
            continue;
        };
        let parent = added.iter().position(|r| Some(*r) == role.parent());
        skeleton.bones.push(Bone {
            name: format!("{prefix}{name}"),
            parent: parent.map(|p| p + start),
            is_bone: true,
            rest: Trs::IDENTITY,
        });
        added.push(role);
    }
}
