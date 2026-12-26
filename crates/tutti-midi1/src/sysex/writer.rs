//! Writing a System Exclusive message, with the id it must carry.

use crate::U7;

use super::ManufacturerId;

/// Returns the bytes of a System Exclusive message from `manufacturer`: `0xF0`, the id,
/// `data`, `0xF7`.
///
/// A message cannot be written without its id, which every receiver reads first to know
/// whether it is for it (MIDI 1.0 Detailed Specification p. 5). It allocates nothing.
///
/// # Examples
///
/// ```
/// use tutti_midi1::U7;
/// use tutti_midi1::sysex::{self, ManufacturerId};
///
/// let data = [U7::new(5).unwrap()];
/// let bytes: Vec<u8> = sysex::framed(ManufacturerId::NON_COMMERCIAL, &data).collect();
/// assert_eq!(bytes, [0xF0, 0x7D, 0x05, 0xF7]);
/// ```
pub fn framed(manufacturer: ManufacturerId, data: &[U7]) -> impl Iterator<Item = u8> + '_ {
    let id = manufacturer.to_bytes();
    let id_length = manufacturer.wire_bytes().len();
    core::iter::once(0xF0)
        .chain(id.into_iter().take(id_length).map(U7::get))
        .chain(data.iter().map(|byte| byte.get()))
        .chain(core::iter::once(0xF7))
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::*;

    /// MIDI 1.0 p. 5: a one-byte id, or three bytes starting with 0.
    ///
    /// Spec: m1/p.5#7
    #[test]
    fn the_id_follows_the_start_byte() {
        let seven = |n| U7::new(n).unwrap();
        let data = [seven(1), seven(2)];
        let one = ManufacturerId::one_byte(seven(0x43)).unwrap();
        let written: Vec<u8> = framed(one, &data).collect();
        assert_eq!(written, [0xF0, 0x43, 1, 2, 0xF7]);
        let three = ManufacturerId::three_byte(seven(0x21), seven(0x09)).unwrap();
        let written: Vec<u8> = framed(three, &[]).collect();
        assert_eq!(written, [0xF0, 0, 0x21, 0x09, 0xF7]);
    }
}
