//! Skeleton profiles: JSON files that map the bone names of a skeleton to shared roles.
//! They hold names only, never poses or proportions.

mod matching;
mod role;

pub use matching::{ProfileMatch, detect, recognize};
pub use role::{Finger, Limb, Role, Side};

use crate::{Error, Result};
use regex_lite::Regex;
use serde::Deserialize;
use serde::de::{MapAccess, Visitor};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// The profile file format this build reads.
pub const FORMAT_VERSION: u64 = 1;

#[derive(Debug, Clone)]
pub struct Profile {
    pub id: String,
    pub name: String,
    prefixes: Vec<Regex>,
    bones: BTreeMap<Role, String>,
    required: BTreeSet<Role>,
    follow: BTreeMap<String, Role>,
}

/// Read on its own first, so that a newer file is reported as such and not as a file with
/// unknown fields.
#[derive(Deserialize)]
struct Version {
    format_version: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProfileFile {
    #[serde(rename = "format_version")]
    _format_version: u64,
    id: String,
    name: String,
    #[serde(default)]
    strip_prefix: Vec<String>,
    roles: Entries,
    required: Vec<String>,
    /// Bones that copy the world transform of a role, such as IK targets.
    #[serde(default)]
    follow: Entries,
}

/// JSON object entries in file order. A map would silently drop repeated keys.
#[derive(Default)]
struct Entries(Vec<(String, String)>);

impl<'de> Deserialize<'de> for Entries {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct EntriesVisitor;
        impl<'de> Visitor<'de> for EntriesVisitor {
            type Value = Entries;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an object with string values")
            }

            fn visit_map<A: MapAccess<'de>>(
                self,
                mut map: A,
            ) -> std::result::Result<Entries, A::Error> {
                let mut entries = vec![];
                while let Some(entry) = map.next_entry()? {
                    entries.push(entry);
                }
                Ok(Entries(entries))
            }
        }
        d.deserialize_map(EntriesVisitor)
    }
}

impl Profile {
    pub fn from_json(json: &str) -> Result<Profile> {
        let syntax = |e: serde_json::Error| Error::InvalidProfile(e.to_string());
        let version: Version = serde_json::from_str(json).map_err(syntax)?;
        if version.format_version != FORMAT_VERSION {
            return Err(Error::ProfileVersion {
                found: version.format_version,
                supported: FORMAT_VERSION,
            });
        }
        let file: ProfileFile = serde_json::from_str(json).map_err(syntax)?;
        let invalid = |message: String| Error::InvalidProfile(format!("{}: {message}", file.id));
        let role = |name: &str| {
            Role::parse(name).ok_or_else(|| invalid(format!("unknown role \"{name}\"")))
        };

        let mut bones = BTreeMap::new();
        for (name, bone) in &file.roles.0 {
            if let Some(other) = bones.iter().find(|(_, b)| *b == bone).map(|(r, _)| r) {
                return Err(invalid(format!(
                    "bone \"{bone}\" has two roles, {other} and {name}"
                )));
            }
            if bones.insert(role(name)?, bone.clone()).is_some() {
                return Err(invalid(format!("role \"{name}\" is listed twice")));
            }
        }
        let mut required = BTreeSet::new();
        for name in &file.required {
            let role = role(name)?;
            if !bones.contains_key(&role) {
                return Err(invalid(format!("required role \"{name}\" has no bone")));
            }
            required.insert(role);
        }
        if required.is_empty() {
            return Err(invalid("no role is required".into()));
        }
        let mut follow = BTreeMap::new();
        for (bone, name) in &file.follow.0 {
            let role = role(name)?;
            if !bones.contains_key(&role) {
                return Err(invalid(format!("followed role \"{name}\" has no bone")));
            }
            if bones.values().any(|b| b == bone) {
                return Err(invalid(format!(
                    "bone \"{bone}\" has a role and follows another"
                )));
            }
            if follow.insert(bone.clone(), role).is_some() {
                return Err(invalid(format!(
                    "following bone \"{bone}\" is listed twice"
                )));
            }
        }
        let prefixes = file
            .strip_prefix
            .iter()
            .map(|p| Regex::new(p).map_err(|e| invalid(format!("prefix \"{p}\": {e}"))))
            .collect::<Result<_>>()?;
        Ok(Profile {
            id: file.id,
            name: file.name,
            prefixes,
            bones,
            required,
            follow,
        })
    }

    /// The profiles shipped with the app.
    pub fn builtin() -> Result<Vec<Profile>> {
        [
            include_str!("../../../../profiles/mixamo.json"),
            include_str!("../../../../profiles/ue5.json"),
        ]
        .into_iter()
        .map(Profile::from_json)
        .collect()
    }

    /// Bone name of a role, without prefix.
    pub fn bone(&self, role: Role) -> Option<&str> {
        self.bones.get(&role).map(String::as_str)
    }

    pub fn is_required(&self, role: Role) -> bool {
        self.required.contains(&role)
    }

    /// The bone name without the profile's prefix, if it has one.
    pub fn strip_prefix<'a>(&self, name: &'a str) -> &'a str {
        self.prefixes
            .iter()
            .filter_map(|p| p.find(name))
            .find(|m| m.start() == 0)
            .map_or(name, |m| &name[m.end()..])
    }
}
