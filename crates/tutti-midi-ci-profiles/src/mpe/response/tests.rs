use super::*;

/// M2-120 section 3.6.3: the notification's data is one byte, 0x00 or 0x01.
/// Spec: m2-120/3.6.3#1
#[test]
fn a_channel_response_is_one_byte_of_0_or_1() {
    assert_eq!(
        ChannelResponse::from_data(&[0x00]),
        Ok(ChannelResponse::Polyphonic)
    );
    assert_eq!(
        ChannelResponse::from_data(&[0x01]),
        Ok(ChannelResponse::Monophonic)
    );
    assert_eq!(
        ChannelResponse::from_data(&[0x02]),
        Err(DataError::Undefined {
            index: 0,
            value: 0x02
        })
    );
    for (data, got) in [(&[][..], 0), (&[0x00, 0x00][..], 2)] {
        assert_eq!(
            ChannelResponse::from_data(data),
            Err(DataError::Length { expected: 1, got })
        );
    }
    for response in [ChannelResponse::Polyphonic, ChannelResponse::Monophonic] {
        assert_eq!(
            ChannelResponse::from_data(&response.to_data()),
            Ok(response)
        );
    }
}

/// M2-120 §3.6.1 and §3.6.2: with a polyphonic response a new note starts a note of its own, and
/// with a monophonic one it stops the older note on a Channel that has one playing.
/// Spec: m2-120/3.6.2#1, m2-120/1.4.1#2, m2-120/1.4.1#4
#[test]
fn a_monophonic_channel_stops_the_older_note_and_a_polyphonic_one_adds() {
    assert_eq!(
        ChannelResponse::Polyphonic.note_start(false),
        NoteStart::Adds
    );
    assert_eq!(
        ChannelResponse::Polyphonic.note_start(true),
        NoteStart::Adds
    );
    assert_eq!(
        ChannelResponse::Monophonic.note_start(false),
        NoteStart::Adds
    );
    assert_eq!(
        ChannelResponse::Monophonic.note_start(true),
        NoteStart::StopsOlder
    );
}
