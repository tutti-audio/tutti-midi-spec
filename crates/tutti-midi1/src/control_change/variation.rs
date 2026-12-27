//! The values of a switch of several positions (MIDI 1.0 p. 15).

use crate::U7;

/// Returns the value that selects level `level`, from 0, of a controller with `levels` of
/// them, such as Sound Variation (CC 70).
///
/// The levels are spread over 0 to 127, the first at 0 and the last at 127: two are 0 and
/// 127, four are 0, 32, 64 and 127 (MIDI 1.0 Detailed Specification p. 15). Returns `None` for
/// fewer than two levels, more than 128, or a level past the last.
///
/// # Examples
///
/// ```
/// use tutti_midi1::control_change::switch_level;
///
/// let values: Vec<u8> = (0..4).filter_map(|n| switch_level(n, 4)).map(|value| value.get()).collect();
/// assert_eq!(values, [0, 32, 64, 127]);
/// ```
#[must_use]
pub fn switch_level(level: u8, levels: u8) -> Option<U7> {
    if !(2..=128).contains(&levels) || level >= levels {
        return None;
    }
    if level == levels - 1 {
        return Some(U7::MAX);
    }
    U7::new((u16::from(level) * 128 / u16::from(levels)) as u8)
}

/// Returns the level, from 0, that `value` selects of a controller with `levels` of them, such
/// as Sound Variation (CC 70).
///
/// The levels share the whole range of values, so with two of them 40H to 7FH is the second
/// (MIDI 1.0 Detailed Specification p. 15). The value [`switch_level`] gives for a level
/// selects that level. Returns `None` for fewer than two levels or more than 128.
///
/// # Examples
///
/// ```
/// use tutti_midi1::U7;
/// use tutti_midi1::control_change::switch_position;
///
/// let position = |value| switch_position(U7::new(value).unwrap(), 2);
/// assert_eq!(position(0x3F), Some(0));
/// assert_eq!(position(0x40), Some(1));
/// ```
#[must_use]
pub fn switch_position(value: U7, levels: u8) -> Option<u8> {
    if !(2..=128).contains(&levels) {
        return None;
    }
    let levels = u16::from(levels);
    Some(((u16::from(value.get()) * levels + levels - 1) / 128) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// MIDI 1.0 p. 15: two variations are 00H and 7FH, four are 00H, 20H, 40H and 7FH.
    ///
    /// Spec: m1/p.15#2
    #[test]
    fn levels_cover_the_whole_range() {
        let values =
            |levels| [0, 1, 2, 3].map(|n| switch_level(n, levels).map(|value| value.get()));
        assert_eq!(values(2), [Some(0), Some(127), None, None]);
        assert_eq!(values(4), [Some(0), Some(32), Some(64), Some(127)]);
        assert_eq!(switch_level(0, 1), None);
        assert_eq!(switch_level(127, 128).map(|value| value.get()), Some(127));
        assert_eq!(switch_level(1, 128).map(|value| value.get()), Some(1));
    }

    /// MIDI 1.0 p. 15: with two variations any value from 40H to 7FH picks the second, and
    /// the values a sender gives a level pick it.
    ///
    /// Spec: m1/p.15#9
    #[test]
    fn a_value_picks_its_share_of_the_range() {
        for value in 0..128 {
            let picked = switch_position(U7::new(value).unwrap(), 2);
            assert_eq!(picked, Some(u8::from(value >= 0x40)), "{value}");
        }
        for levels in 2..=128 {
            for level in 0..levels {
                let sent = switch_level(level, levels).unwrap();
                assert_eq!(
                    switch_position(sent, levels),
                    Some(level),
                    "{level}/{levels}"
                );
            }
        }
        assert_eq!(switch_position(U7::MIN, 1), None);
        assert_eq!(switch_position(U7::MIN, 129), None);
        assert_eq!(switch_position(U7::MAX, 4), Some(3));
    }
}
