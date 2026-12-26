//! Sending ordinary 8-bit data inside System Exclusive, whose data bytes carry only 7 bits.
//!
//! The method is the one a File Dump data packet uses (MIDI 1.0, File Dump), and MIDI-CI Property
//! Exchange's Mcoded7 after it (M2-103 section 6.1.7).
//!
//! Each group of up to seven bytes is preceded by one byte holding their top bits, the first byte's
//! at bit 6. Then come the low seven bits of each. A last group of fewer than seven is written the
//! same way, its unused top bits zero.
//!
//! # Examples
//!
//! There and back:
//!
//! ```
//! use tutti_midi1::U7;
//! use tutti_midi1::sysex::eight_bit;
//!
//! assert!(eight_bit::encode(&[0x80, 0x01, 0xFF]).map(U7::get).eq([0x50, 0x00, 0x01, 0x7F]));
//! assert!(eight_bit::decode(&[0x50, 0x00, 0x01, 0x7F]).unwrap().eq([0x80, 0x01, 0xFF]));
//! ```

use crate::U7;
use crate::data_format::first_non_seven_bit;

/// The data bytes in a full group.
const GROUP: usize = 7;

/// Returns how many data bytes `len` bytes take.
///
/// # Examples
///
/// Seven bytes need one more:
///
/// ```
/// use tutti_midi1::sysex::eight_bit;
///
/// assert_eq!(eight_bit::encoded_len(7), 8);
/// assert_eq!(eight_bit::encoded_len(8), 10);
/// ```
#[must_use]
pub const fn encoded_len(len: usize) -> usize {
    len + len.div_ceil(GROUP)
}

/// Returns how many bytes `encoded_len` data bytes hold, or `None` if no data encodes to that many.
///
/// That is when the last group would be its top-bits byte alone.
///
/// # Examples
///
/// ```
/// use tutti_midi1::sysex::eight_bit;
///
/// assert_eq!(eight_bit::decoded_len(4), Some(3));
/// assert_eq!(eight_bit::decoded_len(1), None);
/// ```
#[must_use]
pub const fn decoded_len(encoded_len: usize) -> Option<usize> {
    if encoded_len % (GROUP + 1) == 1 {
        None
    } else {
        Some(decoded_so_far(encoded_len))
    }
}

/// Returns how many bytes the first `encoded_len` data bytes of a longer sequence hold.
///
/// Every byte counts except the first of each group. See [`whole_groups`] for an example.
#[must_use]
pub const fn decoded_so_far(encoded_len: usize) -> usize {
    encoded_len - encoded_len.div_ceil(GROUP + 1)
}

/// Returns the start of `data` that can be decoded by itself: its whole groups.
///
/// Use it when a longer message arrives in pieces.
///
/// # Examples
///
/// ```
/// use tutti_midi1::sysex::eight_bit;
///
/// assert_eq!(eight_bit::whole_groups(&[0; 17]).len(), 16);
/// assert_eq!(eight_bit::decoded_so_far(17), 14);
/// ```
#[must_use]
pub fn whole_groups(data: &[u8]) -> &[u8] {
    data.split_at(data.len() - data.len() % (GROUP + 1)).0
}

/// Returns the data bytes that carry `bytes`, [`encoded_len`] of them.
///
/// See the [module page](self) for an example.
pub fn encode(bytes: &[u8]) -> impl Iterator<Item = U7> + '_ {
    bytes.chunks(GROUP).flat_map(|group| {
        let tops = group.iter().enumerate().fold(0, |tops, (place, byte)| {
            tops | (byte >> 7) << (GROUP - 1 - place)
        });
        core::iter::once(tops)
            .chain(group.iter().copied())
            .map(U7::masked)
    })
}

/// Returns the bytes that `data` carries, [`decoded_len`] of them.
///
/// Returns `None` if a byte of `data` has its top bit set, or [`decoded_len`] is `None`. The unused
/// top bits of a short last group are ignored. See the [module page](self) for an example.
#[must_use]
pub fn decode(data: &[u8]) -> Option<impl Iterator<Item = u8> + '_> {
    if first_non_seven_bit(data).is_some() {
        return None;
    }
    decoded_len(data.len())?;
    Some(data.chunks(GROUP + 1).flat_map(|group| {
        let (tops, lows) = group.split_at(1);
        lows.iter()
            .enumerate()
            .map(move |(place, low)| low | (tops[0] >> (GROUP - 1 - place) & 1) << 7)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// M1, File Dump: a byte of sign bits, the first byte's at bit 6, then the low seven bits of
    /// each.
    #[test]
    fn each_byte_s_top_bit_has_its_own_place_first_at_bit_six() {
        for place in 0..7 {
            let mut group = [0u8; 7];
            group[place] = 0x80;
            let mut wire = [0u8; 8];
            wire[0] = 1 << (6 - place);
            assert!(encode(&group).map(U7::get).eq(wire), "place {place}");
            assert!(decode(&wire).unwrap().eq(group), "place {place}");
        }
    }

    #[test]
    fn every_length_reads_back_and_has_the_stated_length() {
        let bytes: [u8; 40] = core::array::from_fn(|i| (i as u8).wrapping_mul(0x5B) ^ 0x80);
        for len in 0..=bytes.len() {
            let wire: Vec<u8> = encode(&bytes[..len]).map(U7::get).collect();
            assert_eq!(wire.len(), encoded_len(len));
            assert_eq!(decoded_len(wire.len()), Some(len));
            assert!(decode(&wire).unwrap().eq(bytes[..len].iter().copied()));
        }
    }

    #[test]
    fn a_lone_byte_of_top_bits_and_a_status_byte_are_refused() {
        assert!(decode(&[0]).is_none());
        assert!(decode(&[0; 9]).is_none());
        assert!(decode(&[0, 0x80]).is_none());
        assert!(decode(&[0x80, 0]).is_none());
    }
}
