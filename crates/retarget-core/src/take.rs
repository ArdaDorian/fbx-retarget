//! Choosing which take of a file to convert.

use crate::{Error, Result};

#[derive(Debug, Clone, PartialEq)]
pub struct TakeInfo {
    pub name: String,
    pub seconds: f64,
    pub frames: usize,
    pub moving_bones: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TakeReason {
    Requested,
    OnlyMoving,
    LongestMoving,
    /// Nothing moves in any take. Valid for single pose files, but worth a warning.
    LongestStill,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TakeChoice {
    pub index: usize,
    pub reason: TakeReason,
}

/// Picks the requested take, or else the longest one that contains motion. Mixamo files
/// can hold an empty `Take 001` that is longer than the real animation, so length alone
/// is not a safe criterion. The first take wins a tie or a duplicate name.
pub fn choose_take(takes: &[TakeInfo], requested: Option<&str>) -> Result<TakeChoice> {
    if let Some(name) = requested {
        let index = takes.iter().position(|t| t.name == name).ok_or_else(|| {
            let available = takes.iter().map(|t| format!("\"{}\"", t.name)).collect();
            Error::TakeNotFound {
                requested: name.into(),
                available,
            }
        })?;
        return Ok(TakeChoice {
            index,
            reason: TakeReason::Requested,
        });
    }
    let moving = takes.iter().filter(|t| t.moving_bones > 0).count();
    let reason = match moving {
        0 => TakeReason::LongestStill,
        1 => TakeReason::OnlyMoving,
        _ => TakeReason::LongestMoving,
    };
    takes
        .iter()
        .enumerate()
        .rev() // max_by keeps the last maximum, so reversing keeps the first take
        .filter(|(_, t)| moving == 0 || t.moving_bones > 0)
        .max_by(|(_, a), (_, b)| a.seconds.total_cmp(&b.seconds))
        .map(|(index, _)| TakeChoice { index, reason })
        .ok_or(Error::NoTakes)
}

/// Blender cuts action names at 63 bytes.
const MAX_NAME: usize = 60;

/// Turns a file name into a take name that is safe in Unreal and Blender: ASCII letters,
/// digits, `_` and `-`. Common accented letters keep their base letter.
pub fn clean_take_name(name: &str) -> String {
    let mut clean = String::new();
    for c in name.chars() {
        let c = match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '-' => c,
            '\u{300}'..='\u{36f}' => continue, // accents stored on their own
            _ => base_letter(c).unwrap_or('_'),
        };
        if c != '_' || !clean.ends_with('_') {
            clean.push(c);
        }
    }
    clean.truncate(MAX_NAME); // ASCII only, so any cut is a character boundary
    match clean.trim_matches(['_', '-']) {
        "" => "animation".into(),
        clean => clean.into(),
    }
}

fn base_letter(c: char) -> Option<char> {
    const LETTERS: [(char, &str); 9] = [
        ('a', "áàâäãå"),
        ('c', "çćč"),
        ('e', "éèêë"),
        ('g', "ğ"),
        ('i', "ıíìîï"),
        ('n', "ñń"),
        ('o', "öóòôõø"),
        ('s', "şšś"),
        ('u', "üúùû"),
    ];
    if c == 'İ' {
        return Some('I');
    }
    let lower = c.to_lowercase().next()?;
    let (base, _) = LETTERS.iter().find(|(_, all)| all.contains(lower))?;
    Some(match c == lower {
        true => *base,
        false => base.to_ascii_uppercase(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn take(name: &str, seconds: f64, moving_bones: usize) -> TakeInfo {
        TakeInfo {
            name: name.into(),
            seconds,
            frames: 1,
            moving_bones,
        }
    }

    fn pick(takes: &[TakeInfo], requested: Option<&str>) -> (usize, TakeReason) {
        let choice = choose_take(takes, requested).unwrap();
        (choice.index, choice.reason)
    }

    #[test]
    fn take_names_are_safe() {
        for (name, clean) in [
            ("walk", "walk"),
            ("Standing Jump (2)", "Standing_Jump_2"),
            ("a.b|c:d/e'f\"g", "a_b_c_d_e_f_g"),
            ("Yürüyüş_İLERİ ığ", "Yuruyus_ILERI_ig"),
            ("u\u{308}st", "ust"),
            ("run-fast", "run-fast"),
            ("歩く", "animation"),
            ("", "animation"),
        ] {
            assert_eq!(clean_take_name(name), clean, "{name}");
        }
        assert_eq!(clean_take_name(&"x".repeat(200)).len(), MAX_NAME);
    }

    #[test]
    fn skips_a_longer_empty_take() {
        let takes = [take("Take 001", 3.3, 0), take("mixamo.com", 0.97, 52)];
        assert_eq!(pick(&takes, None), (1, TakeReason::OnlyMoving));
    }

    #[test]
    fn prefers_the_longest_moving_take() {
        let takes = [take("a", 1.0, 5), take("b", 2.0, 5), take("c", 9.0, 0)];
        assert_eq!(pick(&takes, None), (1, TakeReason::LongestMoving));
    }

    #[test]
    fn falls_back_to_the_longest_when_nothing_moves() {
        let takes = [take("a", 0.0, 0), take("b", 1.0, 0)];
        assert_eq!(pick(&takes, None), (1, TakeReason::LongestStill));
    }

    #[test]
    fn first_take_wins_a_tie() {
        let takes = [take("a", 1.0, 3), take("b", 1.0, 3)];
        assert_eq!(pick(&takes, None).0, 0);
    }

    #[test]
    fn requested_take_overrides_motion() {
        let takes = [take("empty", 1.0, 0), take("walk", 1.0, 3)];
        assert_eq!(pick(&takes, Some("empty")), (0, TakeReason::Requested));
    }

    #[test]
    fn unknown_take_lists_the_available_ones() {
        let error = choose_take(&[take("walk", 1.0, 3)], Some("run")).unwrap_err();
        assert!(error.to_string().contains("\"walk\""), "{error}");
        assert!(matches!(choose_take(&[], None), Err(Error::NoTakes)));
    }
}
