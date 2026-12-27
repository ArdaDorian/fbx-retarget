use super::{Profile, Role};
use crate::model::Skeleton;
use crate::{Error, Result};
use std::collections::{BTreeMap, HashMap};

/// How a skeleton compares to one profile.
#[derive(Debug, Clone)]
pub struct ProfileMatch {
    pub profile_id: String,
    pub profile_name: String,
    /// Bone index of every role that exactly one bone matches.
    pub bones: BTreeMap<Role, usize>,
    /// Roles that several bones match, with their indices.
    pub duplicates: BTreeMap<Role, Vec<usize>>,
    /// Roles without a bone, with the bone name the profile expects.
    pub missing_required: Vec<(Role, String)>,
    pub missing_optional: Vec<(Role, String)>,
    /// Matched bones that hang below the wrong bone, in words.
    pub misplaced: Vec<String>,
    /// Bones the profile gives no role, such as twist and IK bones. Not a problem.
    pub without_role: Vec<usize>,
    /// The bones without a role that copy the world transform of one.
    pub follow: BTreeMap<usize, Role>,
    required_found: f64,
}

impl ProfileMatch {
    pub fn new(profile: &Profile, skeleton: &Skeleton) -> Self {
        let role_of: HashMap<&str, Role> = profile
            .bones
            .iter()
            .map(|(role, bone)| (bone.as_str(), *role))
            .collect();
        let mut found: BTreeMap<Role, Vec<usize>> = BTreeMap::new();
        let mut without_role = vec![];
        for (i, bone) in skeleton.bones.iter().enumerate() {
            if !bone.is_bone {
                continue;
            }
            match role_of.get(profile.strip_prefix(&bone.name)) {
                Some(role) => found.entry(*role).or_default().push(i),
                None => without_role.push(i),
            }
        }
        let follow = without_role
            .iter()
            .filter_map(|&i| {
                let name = profile.strip_prefix(&skeleton.bones[i].name);
                profile.follow.get(name).map(|role| (i, *role))
            })
            .collect();
        let missing = |required: bool| {
            profile
                .bones
                .iter()
                .filter(|(role, _)| !found.contains_key(role))
                .filter(|(role, _)| profile.is_required(**role) == required)
                .map(|(role, bone)| (*role, bone.clone()))
                .collect::<Vec<_>>()
        };
        let (missing_required, missing_optional) = (missing(true), missing(false));
        let required = profile.required.len();
        let required_found = (required - missing_required.len()) as f64 / required as f64;
        let (single, duplicates): (BTreeMap<_, _>, BTreeMap<_, _>) =
            found.into_iter().partition(|(_, bones)| bones.len() == 1);
        let bones = single.into_iter().map(|(r, b)| (r, b[0])).collect();
        // with duplicates there is no single hierarchy to check
        let misplaced = if duplicates.is_empty() {
            misplaced(skeleton, &bones)
        } else {
            vec![]
        };
        Self {
            profile_id: profile.id.clone(),
            profile_name: profile.name.clone(),
            bones,
            duplicates,
            missing_required,
            missing_optional,
            misplaced,
            without_role,
            follow,
            required_found,
        }
    }

    /// Fails when the skeleton cannot be used with this profile. Missing optional roles and
    /// bones without a role are fine.
    pub fn check(&self, skeleton: &Skeleton) -> Result<()> {
        let profile = self.profile_name.clone();
        if let Some((role, bones)) = self.duplicates.first_key_value() {
            let paths = skeleton.paths();
            return Err(Error::DuplicateRole {
                profile,
                role: role.to_string(),
                bones: bones
                    .iter()
                    .map(|&i| format!("\"{}\" (path: {})", skeleton.bones[i].name, paths[i]))
                    .collect(),
                other_roles: self.duplicates.len() - 1,
            });
        }
        if !self.missing_required.is_empty() {
            let bones = self.missing_required.iter();
            return Err(Error::MissingBones {
                profile,
                bones: bones
                    .map(|(role, bone)| format!("{bone} ({role})"))
                    .collect(),
            });
        }
        if !self.misplaced.is_empty() {
            return Err(Error::HierarchyMismatch {
                profile,
                problems: self.misplaced.clone(),
            });
        }
        Ok(())
    }
}

/// The closest role above `role` that is present in `bones`.
fn expected_parent(role: Role, bones: &BTreeMap<Role, usize>) -> Option<Role> {
    std::iter::successors(role.parent(), |r| r.parent()).find(|r| bones.contains_key(r))
}

fn misplaced(skeleton: &Skeleton, bones: &BTreeMap<Role, usize>) -> Vec<String> {
    let role_of: HashMap<usize, Role> = bones.iter().map(|(role, bone)| (*bone, *role)).collect();
    let mut problems = vec![];
    for (&role, &bone) in bones {
        let expected = expected_parent(role, bones);
        // bones without a role in between are allowed
        let actual =
            std::iter::successors(skeleton.bones[bone].parent, |&b| skeleton.bones[b].parent)
                .find_map(|b| role_of.get(&b).copied());
        if expected != actual {
            let name = |role: Option<Role>| match role {
                Some(r) => format!("\"{}\"", skeleton.bones[bones[&r]].name),
                None => "no other matched bone".into(),
            };
            problems.push(format!(
                "\"{}\" should be below {} but is below {}",
                skeleton.bones[bone].name,
                name(expected),
                name(actual)
            ));
        }
    }
    problems
}

/// The profile that fits best, usable or not. `None` when no profile finds a single
/// required bone.
pub fn detect(profiles: &[Profile], skeleton: &Skeleton) -> Option<ProfileMatch> {
    let rank = |m: &ProfileMatch| (m.check(skeleton).is_ok(), m.required_found, m.bones.len());
    let mut best: Option<ProfileMatch> = None;
    for profile in profiles {
        let candidate = ProfileMatch::new(profile, skeleton);
        if candidate.required_found > 0.0
            && best.as_ref().is_none_or(|b| rank(&candidate) > rank(b))
        {
            best = Some(candidate);
        }
    }
    best
}

/// Like [`detect`], but fails unless the skeleton can be used with the profile.
pub fn recognize(profiles: &[Profile], skeleton: &Skeleton) -> Result<ProfileMatch> {
    let best = detect(profiles, skeleton).ok_or(Error::UnknownSkeleton)?;
    best.check(skeleton)?;
    Ok(best)
}
