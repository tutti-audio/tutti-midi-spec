use super::*;

/// M2-120 section 3.6.3: the notification's data is one byte, 0x00 or 0x01.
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
