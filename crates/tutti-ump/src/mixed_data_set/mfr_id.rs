//! [`MfrId`]: the 16-bit manufacturer id of a Mixed Data Set chunk header.

use tutti_midi1::U7;
use tutti_midi1::sysex::ManufacturerId;
use tutti_units::Unit;

/// A manufacturer's id in the 16-bit form (MfrID) a Mixed Data Set chunk header carries (M2-104
/// sections 7.9 and 7.10), and the MIDI 1.0 System Exclusive ids it encodes
/// ([`ManufacturerId`]): a 7-bit id (one byte, which includes the Special and Universal ids) or
/// a 21-bit id (`00 xx yy`).
///
/// A one-byte id is `0x00xx`. A three-byte id has the high bit of the word set
/// and its second and third bytes in the high and low bytes: `0x8000 | xx << 8 | yy`.
/// So a word is a valid id when it is `0x0001..=0x007F`, or when its top bit is set
/// and bits 14 to 8 and 6 to 0 hold the two 7-bit bytes, and bit 7 is clear:
/// [`new`](Self::new) refuses any other word and never masks. `0x0000` is Reserved (Table 20)
/// and `0x8000` is `00 00 00`.
///
/// Every `MfrId` is one [`ManufacturerId`] and the other way round: the two convert with
/// [`From`].
///
/// ```
/// use tutti_ump::midi1::U7;
/// use tutti_ump::midi1::sysex::ManufacturerId;
/// use tutti_ump::mixed_data_set::MfrId;
///
/// // The 21-bit id 00 21 09 is the word 0xA109.
/// let id = ManufacturerId::three_byte(U7::new(0x21).unwrap(), U7::new(9).unwrap()).unwrap();
/// assert_eq!(MfrId::from(id).get(), 0xA109);
/// // A 7-bit id, 0x41, is the word 0x0041.
/// let id = ManufacturerId::one_byte(U7::new(0x41).unwrap()).unwrap();
/// assert_eq!(MfrId::from(id).get(), 0x0041);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(
    what = "a 16-bit manufacturer id",
    valid = |raw| if raw & 0x8000 == 0 { raw != 0 && raw <= 0x007F } else { raw != 0x8000 && raw & 0x0080 == 0 }
))]
pub struct MfrId(u16);

impl From<ManufacturerId> for MfrId {
    fn from(id: ManufacturerId) -> Self {
        let [first, second, third] = id.sysex_bytes().map(U7::get);
        if first == 0 {
            Self(0x8000 | u16::from(second) << 8 | u16::from(third))
        } else {
            Self(u16::from(first))
        }
    }
}

impl From<MfrId> for ManufacturerId {
    fn from(id: MfrId) -> Self {
        let [high, low] = id.0.to_be_bytes();
        let id = if id.0 & 0x8000 == 0 {
            U7::new(low).and_then(ManufacturerId::one_byte)
        } else {
            U7::new(high & 0x7F)
                .zip(U7::new(low))
                .and_then(|(high, low)| ManufacturerId::three_byte(high, low))
        };
        // `MfrId`'s range check is exactly the bytes these constructors accept.
        id.unwrap_or(ManufacturerId::NON_COMMERCIAL)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// M2-104 section 7.10: the word and the System Exclusive bytes of an id are one id, for
    /// every word the range accepts.
    #[test]
    fn every_word_and_its_sysex_bytes_are_one_id() {
        let mut ids = 0u32;
        for raw in 0..=u16::MAX {
            let Some(word) = MfrId::new(raw) else {
                continue;
            };
            let id = ManufacturerId::from(word);
            assert_eq!(MfrId::from(id), word, "{raw:#x}");
            assert_eq!(id.is_extended(), raw & 0x8000 != 0, "{raw:#x}");
            ids += 1;
        }
        // 127 one-byte ids and 127 * 128 + 127 - ... three-byte ids with a nonzero pair.
        assert_eq!(ids, 127 + (128 * 128 - 1));
    }

    /// Table 20: `0x8000` is `00 00 00` and `0x0000` is Reserved, so neither is an id.
    #[test]
    fn the_zero_words_are_no_id() {
        assert_eq!(MfrId::new(0), None);
        assert_eq!(MfrId::new(0x8000), None);
    }
}
