use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Side {
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Limb {
    Clavicle,
    UpperArm,
    LowerArm,
    Hand,
    Thigh,
    Calf,
    Foot,
    Toe,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Finger {
    Thumb,
    Index,
    Middle,
    Ring,
    Pinky,
}

/// What a bone does, independent of the skeleton. Two skeletons are mapped onto each other
/// through the roles they share.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Role {
    Root,
    Hips,
    SpineLower,
    SpineMiddle,
    SpineUpper,
    Neck,
    Head,
    Limb(Limb, Side),
    /// Segments are numbered 1 to 3, starting at the hand.
    Finger(Finger, u8, Side),
}

const SIDES: [Side; 2] = [Side::Left, Side::Right];
const LIMBS: [Limb; 8] = [
    Limb::Clavicle,
    Limb::UpperArm,
    Limb::LowerArm,
    Limb::Hand,
    Limb::Thigh,
    Limb::Calf,
    Limb::Foot,
    Limb::Toe,
];
const FINGERS: [Finger; 5] = [
    Finger::Thumb,
    Finger::Index,
    Finger::Middle,
    Finger::Ring,
    Finger::Pinky,
];

impl Role {
    /// Every role; a parent always comes before its children.
    pub fn all() -> Vec<Role> {
        use Role::*;
        let mut roles = vec![Root, Hips, SpineLower, SpineMiddle, SpineUpper, Neck, Head];
        for side in SIDES {
            roles.extend(LIMBS.map(|limb| Limb(limb, side)));
            for finger in FINGERS {
                roles.extend([1, 2, 3].map(|segment| Finger(finger, segment, side)));
            }
        }
        roles
    }

    /// Finds a role by the name used in profile files, such as `upper_arm.L`.
    pub fn parse(name: &str) -> Option<Role> {
        Role::all().into_iter().find(|r| r.to_string() == name)
    }

    /// The role this one hangs below. Bones without a role may sit in between.
    pub fn parent(self) -> Option<Role> {
        use Role::*;
        Some(match self {
            Root => return None,
            Hips => Root,
            SpineLower => Hips,
            SpineMiddle => SpineLower,
            SpineUpper => SpineMiddle,
            Neck => SpineUpper,
            Head => Neck,
            Limb(limb, side) => match limb {
                self::Limb::Clavicle => SpineUpper,
                self::Limb::UpperArm => Limb(self::Limb::Clavicle, side),
                self::Limb::LowerArm => Limb(self::Limb::UpperArm, side),
                self::Limb::Hand => Limb(self::Limb::LowerArm, side),
                self::Limb::Thigh => Hips,
                self::Limb::Calf => Limb(self::Limb::Thigh, side),
                self::Limb::Foot => Limb(self::Limb::Calf, side),
                self::Limb::Toe => Limb(self::Limb::Foot, side),
            },
            Finger(_, 1, side) => Limb(self::Limb::Hand, side),
            Finger(finger, segment, side) => Finger(finger, segment - 1, side),
        })
    }
}

impl fmt::Display for Role {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let suffix = |side: &Side| match side {
            Side::Left => "L",
            Side::Right => "R",
        };
        let name = match self {
            Role::Root => "root",
            Role::Hips => "hips",
            Role::SpineLower => "spine_lower",
            Role::SpineMiddle => "spine_middle",
            Role::SpineUpper => "spine_upper",
            Role::Neck => "neck",
            Role::Head => "head",
            Role::Limb(limb, side) => {
                let name = match limb {
                    Limb::Clavicle => "clavicle",
                    Limb::UpperArm => "upper_arm",
                    Limb::LowerArm => "lower_arm",
                    Limb::Hand => "hand",
                    Limb::Thigh => "thigh",
                    Limb::Calf => "calf",
                    Limb::Foot => "foot",
                    Limb::Toe => "toe",
                };
                return write!(f, "{name}.{}", suffix(side));
            }
            Role::Finger(finger, segment, side) => {
                let name = match finger {
                    Finger::Thumb => "thumb",
                    Finger::Index => "index",
                    Finger::Middle => "middle",
                    Finger::Ring => "ring",
                    Finger::Pinky => "pinky",
                };
                return write!(f, "{name}_{segment}.{}", suffix(side));
            }
        };
        f.write_str(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_unique_and_parse_back() {
        let roles = Role::all();
        assert_eq!(roles.len(), 53);
        for role in &roles {
            assert_eq!(Role::parse(&role.to_string()), Some(*role));
        }
        assert_eq!(Role::parse("upper_arm"), None);
    }

    #[test]
    fn parents_come_first() {
        let roles = Role::all();
        for (i, role) in roles.iter().enumerate() {
            match role.parent() {
                Some(parent) => assert!(roles[..i].contains(&parent), "{role}"),
                None => assert_eq!(*role, Role::Root),
            }
        }
    }
}
