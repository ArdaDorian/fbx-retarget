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
