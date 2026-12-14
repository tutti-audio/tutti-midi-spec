//! The Set Profile On messages at the head of a Clip Configuration Header
//! (M2-116 section 6.2) as SysEx7 packets: the framing only, the message is
//! [`SetProfileOn`]'s.

use tutti_midi_ci::profile_configuration::clip_file;
use tutti_midi_ci::profile_configuration::clip_file::SetProfileOn;
use tutti_ump::sysex7;

use tutti_ump::Form;
use tutti_ump::{Message, Ump};

/// The Set Profile On messages in `packets`, the leading packets of a header
/// (as [`leading_profile_len`](super::leading_profile_len) counts them), each
/// message's parts adjacent: a Complete packet, or a Start, Continues and an
/// End.
pub(crate) fn profiles(
    packets: impl Iterator<Item = Ump>,
) -> impl Iterator<Item = Result<SetProfileOn, clip_file::Error>> {
    packets
        .scan(Vec::new(), |payload: &mut Vec<u8>, ump| {
            let Ok(Message::SysEx7(_, packet)) = ump.decode() else {
                return Some(None);
            };
            if matches!(packet.form(), Form::Complete | Form::Start) {
                payload.clear();
            }
            payload.extend_from_slice(packet.bytes());
            let done = matches!(packet.form(), Form::Complete | Form::End);
            Some(done.then(|| {
                SetProfileOn::try_from(
                    sysex7::Payload::try_from(payload.as_slice())
                        .expect("a SysEx7 packet holds 7-bit bytes"),
                )
            }))
        })
        .flatten()
}
