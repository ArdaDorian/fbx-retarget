#[path = "common/humanoid.rs"]
mod humanoid;

use humanoid::{add_character, builtin, humanoid};
use retarget_core::Error;
use retarget_core::model::{Bone, Skeleton, Trs};
use retarget_core::profile::{Limb, Profile, Role, Side, detect, recognize};

fn profiles() -> Vec<Profile> {
    Profile::builtin().unwrap()
}

fn index(skeleton: &Skeleton, name: &str) -> usize {
    skeleton.bones.iter().position(|b| b.name == name).unwrap()
}

fn rename(skeleton: &mut Skeleton, from: &str, to: &str) {
    let i = index(skeleton, from);
    skeleton.bones[i].name = to.into();
}

fn add_bone(skeleton: &mut Skeleton, name: &str, parent: &str) {
    let parent = Some(index(skeleton, parent));
    skeleton.bones.push(Bone {
        name: name.into(),
        parent,
        is_bone: true,
        rest: Trs::IDENTITY,
    });
}

#[test]
fn builtin_profiles_are_recognized() {
    for (id, roles) in [("mixamo", 52), ("ue5", 53)] {
        let found = recognize(&profiles(), &humanoid(id, "")).unwrap();
        assert_eq!((found.profile_id.as_str(), found.bones.len()), (id, roles));
        assert!(found.missing_optional.is_empty() && found.without_role.is_empty());
    }
}

#[test]
fn mixamo_prefixes_are_recognized() {
    for prefix in ["mixamorig:", "mixamorig1:", "mixamorig12:", ""] {
        let found = recognize(&profiles(), &humanoid("mixamo", prefix)).unwrap();
        assert_eq!(found.profile_id, "mixamo", "{prefix}");
    }
    let foreign = humanoid("mixamo", "other:");
    assert!(detect(&profiles(), &foreign).is_none());
    assert_eq!(
        builtin("mixamo").strip_prefix("a_mixamorig:Hips"),
        "a_mixamorig:Hips"
    );
}

#[test]
fn missing_required_bone_is_named() {
    let mut skeleton = humanoid("mixamo", "mixamorig:");
    rename(&mut skeleton, "mixamorig:LeftArm", "mixamorig:Renamed");
    let error = recognize(&profiles(), &skeleton).unwrap_err();
    assert!(matches!(error, Error::MissingBones { .. }));
    let text = error.to_string();
    assert!(
        text.contains("Mixamo") && text.contains("LeftArm (upper_arm.L)"),
        "{text}"
    );
}

#[test]
fn shorter_ue_spine_is_not_taken_for_ue5() {
    let mut skeleton = humanoid("ue5", "");
    rename(&mut skeleton, "spine_03", "spine_02");
    rename(&mut skeleton, "spine_05", "spine_03");
    let text = recognize(&profiles(), &skeleton).unwrap_err().to_string();
    assert!(text.contains("spine_05 (spine_upper)"), "{text}");
}

#[test]
fn missing_fingers_are_listed_but_accepted() {
    let mut skeleton = humanoid("mixamo", "mixamorig:");
    rename(&mut skeleton, "mixamorig:LeftHandPinky3", "a");
    rename(&mut skeleton, "mixamorig:RightHandPinky3", "b");
    let found = recognize(&profiles(), &skeleton).unwrap();
    let missing: Vec<_> = found
        .missing_optional
        .iter()
        .map(|m| m.1.as_str())
        .collect();
    assert_eq!(missing, ["LeftHandPinky3", "RightHandPinky3"]);
}

#[test]
fn bones_without_a_role_are_listed_but_accepted() {
    let mut skeleton = humanoid("ue5", "");
    add_bone(&mut skeleton, "ik_foot_root", "root");
    add_bone(&mut skeleton, "upperarm_twist_01_l", "upperarm_l");
    // a bone without a role between two that have one, like a metacarpal
    add_bone(&mut skeleton, "index_metacarpal_l", "hand_l");
    let (metacarpal, finger) = (skeleton.bones.len() - 1, index(&skeleton, "index_01_l"));
    skeleton.bones[finger].parent = Some(metacarpal);
    let found = recognize(&profiles(), &skeleton).unwrap();
    let names: Vec<_> = found
        .without_role
        .iter()
        .map(|&i| skeleton.bones[i].name.as_str())
        .collect();
    assert_eq!(
        names,
        ["ik_foot_root", "upperarm_twist_01_l", "index_metacarpal_l"]
    );
}

#[test]
fn wrong_hierarchy_is_an_error() {
    let mut skeleton = humanoid("ue5", "");
    let (arm, thigh) = (
        index(&skeleton, "lowerarm_l"),
        index(&skeleton, "clavicle_l"),
    );
    skeleton.bones[arm].parent = Some(thigh);
    let error = recognize(&profiles(), &skeleton).unwrap_err();
    assert!(matches!(error, Error::HierarchyMismatch { .. }));
    let expected = "\"lowerarm_l\" should be below \"upperarm_l\" but is below \"clavicle_l\"";
    assert!(error.to_string().contains(expected), "{error}");
}

#[test]
fn two_characters_are_an_error_that_shows_both_bones() {
    let mut skeleton = humanoid("mixamo", "mixamorig:");
    add_character(&mut skeleton, "mixamo", "mixamorig1:");
    let error = recognize(&profiles(), &skeleton).unwrap_err();
    assert!(
        matches!(
            error,
            Error::DuplicateRole {
                other_roles: 51,
                ..
            }
        ),
        "{error}"
    );
    let text = error.to_string();
    for part in [
        "\"mixamorig:Hips\" (path: mixamorig:Hips)",
        "\"mixamorig1:Hips\" (path: mixamorig1:Hips)",
        "may contain more than one character",
    ] {
        assert!(text.contains(part), "{text}");
    }

    let mut skeleton = humanoid("mixamo", "mixamorig:");
    add_bone(&mut skeleton, "mixamorig2:LeftArm", "mixamorig:Head");
    let text = recognize(&profiles(), &skeleton).unwrap_err().to_string();
    assert!(
        text.contains("upper_arm.L") && text.contains("Neck/mixamorig:Head/mixamorig2:LeftArm"),
        "{text}"
    );
}

#[test]
fn unrelated_skeleton_is_unknown() {
    let mut skeleton = humanoid("ue5", "");
    skeleton
        .bones
        .iter_mut()
        .for_each(|b| b.name.insert_str(0, "x_"));
    let error = recognize(&profiles(), &skeleton).unwrap_err();
    assert!(matches!(error, Error::UnknownSkeleton));
}

const MINIMAL: &str = r#"{
  "format_version": 1, "id": "t", "name": "T", "strip_prefix": ["^t:"],
  "roles": { "hips": "Hips", "hand.L": "HandL" }, "required": ["hips"]
}"#;

#[test]
fn profile_files_are_validated() {
    let profile = Profile::from_json(MINIMAL).unwrap();
    assert_eq!(
        profile.bone(Role::Limb(Limb::Hand, Side::Left)),
        Some("HandL")
    );
    assert!(profile.is_required(Role::Hips));
    for (from, to, expected) in [
        ("\"hand.L\"", "\"paw.L\"", "unknown role \"paw.L\""),
        ("\"hand.L\"", "\"hips\"", "listed twice"),
        ("\"HandL\"", "\"Hips\"", "two roles"),
        ("[\"hips\"]", "[\"head\"]", "\"head\" has no bone"),
        ("[\"hips\"]", "[]", "no role is required"),
        ("^t:", "^(t:", "prefix"),
        // there is no place for pose data in a profile
        ("\"id\"", "\"rest_pose\": [1.0], \"id\"", "rest_pose"),
        ("\"format_version\": 1,", "", "format_version"),
    ] {
        let json = MINIMAL.replacen(from, to, 1);
        let error = Profile::from_json(&json).unwrap_err();
        assert!(matches!(error, Error::InvalidProfile(_)));
        assert!(error.to_string().contains(expected), "{expected}: {error}");
    }
}

#[test]
fn unsupported_format_version_is_reported_before_unknown_fields() {
    let json = MINIMAL.replace("\"format_version\": 1", "\"format_version\": 2, \"new\": 0");
    let error = Profile::from_json(&json).unwrap_err();
    assert!(matches!(
        error,
        Error::ProfileVersion {
            found: 2,
            supported: 1
        }
    ));
    assert!(
        error.to_string().contains("version 2 is not supported"),
        "{error}"
    );
}
