//! The MTC User Bits message: 32 bits of the user's own data that travel with time code, such as
//! a reel number or a date (RP-004, section "User Bits Message").
//!
//! The message is `F0 7F <device ID> 01 02 u1 u2 u3 u4 u5 u6 u7 u8 u9 F7`. `u1` to `u8` are the
//! SMPTE/EBU Binary Groups 1 to 8, each `0000xxxx` (four bits), and `u9` is `000000ji`, the two
//! *flag* bits. A byte with a bit above those is
//! [`Read::Malformed`](crate::universal::Read::Malformed). The specification addresses it to `7F`,
//! "message intended for entire system", but any device ID is read.

use crate::universal::{self, MalformedError};

use tutti_midi1::U7;
use tutti_midi1::data_types::U4;

use crate::bits::Bits;
use crate::read::{ReadResult, array, field, u7};

/// The eight groups of four user bits, and the two flag bits.
///
/// # Examples
///
/// Four characters packed in and out:
///
/// ```
/// use tutti_universal_sysex::mtc::user_bits::UserBits;
///
/// let bits = UserBits::from_characters(*b"TAKE");
/// assert_eq!(bits.characters(), *b"TAKE");
/// ```
///
/// Specification: RP-004, section "User Bits Message".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct UserBits {
    /// Binary Groups 1 to 8 (`u1` to `u8`, the spec's `aaaa` to `hhhh`), in that order.
    pub groups: [U4; 8],
    /// Flag 1 (`j`): SMPTE time code bit 59 (EBU bit 43).
    pub binary_group_flag_j: bool,
    /// Flag 0 (`i`): SMPTE time code bit 43 (EBU bit 27).
    pub binary_group_flag_i: bool,
}

impl UserBits {
    /// Returns the user bits carrying four 8-bit `characters`, with both flags clear.
    ///
    /// The groups "should be reassembled as four 8-bit characters in the order: hhhhgggg ffffeeee dddd
    /// cccc bbbbaaaa", so the first character's upper half is Group 8 and the last one's lower half
    /// Group 1.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub fn from_characters(characters: [u8; 4]) -> Self {
        let nibble = |group: usize| U4::split_byte(characters[3 - group / 2])[group % 2];
        Self {
            groups: core::array::from_fn(nibble),
            binary_group_flag_j: false,
            binary_group_flag_i: false,
        }
    }

    /// Returns the four characters the groups carry, the reverse of
    /// [`from_characters`](Self::from_characters).
    #[must_use]
    pub fn characters(&self) -> [u8; 4] {
        core::array::from_fn(|place| {
            let (high, low) = (7 - 2 * place, 6 - 2 * place);
            U4::join_byte(self.groups[low], self.groups[high])
        })
    }
}

/// `u1 .. u8 u9`, after the sub-IDs `01 02`.
pub(crate) fn parse(input: &mut &[u8]) -> ReadResult<UserBits> {
    let groups = array(input, |input| field(input, U4::new))?;
    let flags = u7(input)?;
    if flags.get() > 0b11 {
        return Err(MalformedError::Field);
    }
    Ok(UserBits {
        groups,
        binary_group_flag_j: Bits::new(flags).is_set(1),
        binary_group_flag_i: Bits::new(flags).is_set(0),
    })
}

impl universal::Payload {
    /// `01 02 u1 .. u8 u9`.
    pub(crate) fn put_mtc_user_bits(&mut self, bits: &UserBits) {
        self.put_all([0x01, 0x02]);
        self.put_u7s(bits.groups.map(U7::from));
        self.put_u7(
            Bits::zero()
                .with_flag(1, bits.binary_group_flag_j)
                .with_flag(0, bits.binary_group_flag_i)
                .byte(),
        );
    }
}
