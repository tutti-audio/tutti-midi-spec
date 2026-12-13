//! `Message::message_type` is the message type nibble of the packet the message is written as.

use tutti_ump::{Message, MessageType, Ump};

/// M2-104 Table 4: each decoded message reports the type of its own packet.
#[test]
fn a_message_has_the_message_type_of_its_packet() {
    let packets = [
        ([0x0000_0000, 0, 0, 0], MessageType::Utility),
        ([0x10F8_0000, 0, 0, 0], MessageType::System),
        ([0x2090_3C64, 0, 0, 0], MessageType::Midi1ChannelVoice),
        ([0x3001_0100, 0, 0, 0], MessageType::SysEx7),
        (
            [0x4090_3C00, 0xC000_0000, 0, 0],
            MessageType::Midi2ChannelVoice,
        ),
        ([0xF020_0000, 0, 0, 0], MessageType::Stream),
    ];
    for (words, expected) in packets {
        let ump = Ump::masked(words);
        let message: Message = ump.decode().unwrap();
        assert_eq!(message.message_type(), expected, "{words:08X?}");
        assert_eq!(message.message_type(), ump.message_type(), "{words:08X?}");
        assert_eq!(Ump::from(message).message_type(), expected, "{words:08X?}");
    }
}
