use super::*;

/// General MIDI 2 section 2.4: Channel 10 defaults to a Rhythm Channel and every other
/// Channel, 11 included, to a Melody Channel.
#[test]
fn channel_10_starts_as_rhythm_and_the_rest_as_melody() {
    for n in 0..16 {
        let role = default_role(MidiChannel::new(n).unwrap());
        assert_eq!(
            role,
            if n == 9 { Role::Rhythm } else { Role::Melody },
            "channel {}",
            n + 1
        );
    }
}

/// General MIDI 2 sections 2.4 and 3.3.1: Bank Select MSB 78H asks for a Rhythm Channel and
/// 79H for a Melody Channel; 00H, a General MIDI 1 sender's, asks for neither.
#[test]
fn the_two_general_midi_2_banks_name_a_role() {
    assert_eq!(Role::from_bank_msb(PERCUSSION_BANK), Some(Role::Rhythm));
    assert_eq!(Role::from_bank_msb(SOUND_SET_BANK), Some(Role::Melody));
    assert_eq!(Role::from_bank_msb(U7::MIN), None);
    assert_eq!(SECOND_RHYTHM_CHANNEL.get() + 1, 11);
}

#[cfg(feature = "serde")]
#[test]
fn a_saved_role_reads_back() {
    for role in [Role::Melody, Role::Rhythm] {
        let saved = serde_json::to_string(&role).unwrap();
        assert_eq!(serde_json::from_str::<Role>(&saved).unwrap(), role);
    }
}
