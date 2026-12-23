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

#[cfg(feature = "serde")]
#[test]
fn a_saved_role_reads_back() {
    for role in [Role::Melody, Role::Rhythm] {
        let saved = serde_json::to_string(&role).unwrap();
        assert_eq!(serde_json::from_str::<Role>(&saved).unwrap(), role);
    }
}
