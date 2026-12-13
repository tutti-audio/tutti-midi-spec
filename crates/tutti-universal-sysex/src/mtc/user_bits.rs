//! The MTC User Bits message (RP-004, section "User Bits Message"): Universal Real Time
//! System Exclusive `7F <device ID> 01 02 u1 u2 u3 u4 u5 u6 u7 u8 u9`, the 32 user bits of a
//! SMPTE time code and its two binary group flag bits.
//!
//! [`read()`](fn@crate::read) turns it into [`UserBits`](crate::mtc::Message::UserBits)
//! of a [`UserBits`], and [`payload`](crate::Addressed::payload) writes the bytes
//! back. The specification addresses it to `7F`, "message intended for entire system"; the
//! header's recipient is the destination as in every Universal message. `u1` to `u8` are the
//! SMPTE/EBU Binary Groups 1 to 8, each `0000xxxx`, and `u9` is `000000ji`: a byte with a
//! bit above those is [`Read::Malformed`](crate::universal::Read::Malformed).

use crate::universal;
use winnow::Parser;
use winnow::token::any;

use tutti_midi1::U7;
use tutti_midi1::data_types::U4;

use crate::bits::Bits;
use crate::read::Res;

/// The SMPTE user bits: the eight Binary Groups and the two Binary Group Flag Bits.
///
/// Specification: RP-004, section "User Bits Message".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct UserBits {
    /// Binary Groups 1 to 8 (`u1` to `u8`), `aaaa` to `hhhh`, in that order.
    pub groups: [U4; 8],
    /// Binary Group Flag 1, `j`: SMPTE time code bit 59 (EBU bit 43).
    pub binary_group_flag_j: bool,
    /// Binary Group Flag 0, `i`: SMPTE time code bit 43 (EBU bit 27).
    pub binary_group_flag_i: bool,
}

impl UserBits {
    /// The user bits that carry the four 8-bit `characters`, with both flags clear. The nibbles
    /// "should be reassembled as four 8-bit characters in the order: hhhhgggg ffffeeee dddd
    /// cccc bbbbaaaa", so the first character's high nibble is Group 8 and the last
    /// character's low nibble Group 1.
    #[must_use]
    pub fn from_characters(characters: [u8; 4]) -> Self {
        let nibble = |group: usize| U4::nibbles_of(characters[3 - group / 2])[group % 2];
        Self {
            groups: core::array::from_fn(nibble),
            binary_group_flag_j: false,
            binary_group_flag_i: false,
        }
    }

    /// The four 8-bit characters the groups carry, in the order of
    /// [`from_characters`](Self::from_characters).
    #[must_use]
    pub fn characters(&self) -> [u8; 4] {
        core::array::from_fn(|place| {
            let (high, low) = (7 - 2 * place, 6 - 2 * place);
            U4::byte_of(self.groups[low], self.groups[high])
        })
    }
}

/// `u1 .. u8 u9`, after the sub-IDs `01 02`.
pub(crate) fn parse(input: &mut &[u8]) -> Res<UserBits> {
    let nibble = || any.verify_map(U4::new);
    (
        (
            nibble(),
            nibble(),
            nibble(),
            nibble(),
            nibble(),
            nibble(),
            nibble(),
            nibble(),
        ),
        any.verify_map(U7::new)
            .verify(|&flags: &U7| flags.get() <= 0b11),
    )
        .map(|((a, b, c, d, e, f, g, h), flags)| UserBits {
            groups: [a, b, c, d, e, f, g, h],
            binary_group_flag_j: Bits::new(flags).flag(1),
            binary_group_flag_i: Bits::new(flags).flag(0),
        })
        .parse_next(input)
}

impl universal::Payload {
    /// `01 02 u1 .. u8 u9`.
    pub(crate) fn put_mtc_user_bits(&mut self, bits: &UserBits) {
        self.put_all([0x01, 0x02]);
        self.put_u7s(bits.groups.map(|group| U7::masked(group.get())));
        self.put_u7(
            Bits::zero()
                .with_flag(1, bits.binary_group_flag_j)
                .with_flag(0, bits.binary_group_flag_i)
                .byte(),
        );
    }
}
