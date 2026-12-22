//! The Set Profile On messages at the head of a Clip Configuration Header
//! (M2-116 section 6.2) as SysEx7 packets: the framing only, the message is
//! [`SetProfileOn`]'s.

use alloc::vec;
use alloc::vec::Vec;
use tutti_midi_ci::profile_configuration::clip_file;
use tutti_midi_ci::profile_configuration::clip_file::SetProfileOn;
use tutti_ump::sysex7;

use tutti_ump::Ump;
use tutti_ump::assembler::Step;

/// The Set Profile On messages in `packets`, the leading packets of a header
/// (as [`leading_profile_len`](super::leading_profile_len) counts them), each
/// message's parts adjacent: a Complete packet, or a Start, Continues and an
/// End.
pub(crate) fn profiles(
    packets: impl Iterator<Item = Ump>,
) -> impl Iterator<Item = Result<SetProfileOn, clip_file::Error>> {
    let packets: Vec<Ump> = packets.collect();
    // No message is longer than all of them.
    let mut assembler =
        sysex7::Assembler::with_single_message(vec![0; packets.len() * sysex7::Packet::CAPACITY]);
    packets
        .into_iter()
        .filter_map(move |ump| match assembler.push(ump) {
            Step::Complete(payload) => Some(SetProfileOn::try_from(payload)),
            Step::Consumed | Step::Ignored => None,
        })
}
