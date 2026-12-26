//! The values a switch of several positions is sent as (MIDI 1.0 p. 15).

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
}
