//! Properties of the codec over random packets.
//!
//! - `decode` never panics, and a packet it refuses comes back whole.
//! - What decodes re-encodes to a packet that decodes to the same message, and
//!   re-encoding that changes nothing.
//! - The bits that re-encoding clears are exactly the bits decode ignores:
//!   flipping any one of them leaves the decoded message as it was.
//!
//! Random words alone seldom reach a deep message (a chord name needs six
//! valid nibbles), so a second generator shapes words into each family's valid
//! range. The shaping only biases the search; no expected value comes from it.

use crate::common;
use tutti_ump::midi2;

use proptest::prelude::*;
use tutti_midi1::system::{self, RealTime};
use tutti_ump::{Message, Ump};

fn any_words() -> impl Strategy<Value = [u32; 4]> {
    any::<[u32; 4]>()
}

/// Words biased into the valid range of one message family.
fn shaped() -> impl Strategy<Value = [u32; 4]> {
    (any::<[u32; 4]>(), any::<u8>()).prop_map(|(w, sel)| common::shape(w, sel))
}

/// The bits M2-104's figures give a meaning, for a packet `w`: written from
/// Appendix F and §7, not from the decoder. A bit outside it is reserved, past
/// the message's size, or (three cases) made meaningless by another field: the
/// attribute data under attribute type 0, the bank bytes under a clear Bank
/// Valid bit, and the chord bass accidental under bass note 0. The bit of a
/// 7-bit data byte drawn `0` counts as defined, since the codec refuses a packet
/// that sets it.
fn defined(w: [u32; 4]) -> [u32; 4] {
    let w0 = w[0];
    let mut m = [0u32; 4];
    let byte = |word: u32, n: u32| (word >> (8 * n)) & 0xFF;
    match w0 >> 28 {
        0x0 => {
            m[0] = 0xF0F0_0000
                | match (w0 >> 20) & 0xF {
                    1..=3 => 0xFFFF,
                    4 => 0xF_FFFF,
                    _ => 0,
                };
        }
        0x1 => {
            m[0] = 0xFFFF_0000
                | match byte(w0, 2) {
                    0xF1 | 0xF3 => 0xFF00,
                    0xF2 => 0xFFFF,
                    _ => 0,
                };
        }
        0x2 => {
            m[0] = 0xFFFF_0000
                | match (w0 >> 20) & 0xF {
                    0x8..=0xB | 0xE => 0x7F7F,
                    _ => 0x7F00,
                };
        }
        0x3 => {
            let n = ((w0 >> 16) & 0xF) as usize;
            m[0] = 0xFFFF_0000 | if n >= 1 { 0xFF00 } else { 0 } | if n >= 2 { 0xFF } else { 0 };
            for i in 0..n.saturating_sub(2).min(4) {
                m[1] |= 0xFF << (24 - 8 * i);
            }
        }
        0x4 => {
            m[0] = 0xFFFF_0000;
            m[1] = 0xFFFF_FFFF;
            match (w0 >> 20) & 0xF {
                0x0 | 0x1 => m[0] |= 0x7FFF,
                0x2..=0x5 => m[0] |= 0x7F7F,
                0x6 | 0xA | 0xB => m[0] |= 0x7F00,
                0x8 | 0x9 => {
                    m[0] |= 0x7FFF;
                    if byte(w0, 0) == 0 {
                        m[1] = 0xFFFF_0000;
                    }
                }
                0xC => {
                    m[0] |= 0x1;
                    m[1] = 0x7F00_0000 | if w0 & 1 == 1 { 0x7F7F } else { 0 };
                }
                0xF => {
                    m[0] |= 0x7F03;
                    m[1] = 0;
                }
                _ => {}
            }
        }
        0x5 => {
            m = [0xFFFF_FFFF; 4];
            let status = (w0 >> 20) & 0xF;
            if status < 4 {
                // `# of bytes` counts the stream id; an abort carries the id alone.
                let n = ((w0 >> 16) & 0xF) as usize;
                let data = if n == 0xF { 0 } else { n.saturating_sub(1) };
                m = [0xFFFF_FF00 | if data >= 1 { 0xFF } else { 0 }, 0, 0, 0];
                for i in 1..data {
                    m[(i - 1) / 4 + 1] |= 0xFF << (24 - 8 * ((i - 1) % 4));
                }
            }
        }
        0xD => {
            let addr = (w0 >> 20) & 0x3;
            m[0] = 0xFFC0_FFFF | 0x0030_0000 | if addr == 0 { 0x000F_0000 } else { 0 };
            match byte(w0, 0) | byte(w0, 1) << 8 {
                0x0000 => m[1] = 0xFFFF_FFFF,
                0x0001 => m[1] = 0xFFFF_FF00,
                0x0002 => {
                    m[1] = 0xFFFF_FFFF;
                    m[2] = 0xFFFF_0000;
                }
                0x0005 => m[1] = 0xFF00_0000,
                0x0006 => {
                    m[1] = 0xFFFF_FFFF;
                    m[2] = 0xFFFF_0000;
                    // With bass note 0 the accidental is not read.
                    m[3] = if (w[3] >> 24) & 0xF == 0 {
                        0x0FFF_FFFF
                    } else {
                        0xFFFF_FFFF
                    };
                }
                _ => m = [m[0], 0xFFFF_FFFF, 0xFFFF_FFFF, 0xFFFF_FFFF],
            }
        }
        0xF => {
            m[0] = 0xFFFF_0000;
            match (w0 >> 16) & 0x3FF {
                0x00 => {
                    m[0] |= 0xFFFF;
                    m[1] = 0x1F;
                }
                0x01 => {
                    m[0] |= 0xFFFF;
                    m[1] = 0xFF00_0303;
                }
                0x02 => m[1..].copy_from_slice(&[0x007F_7F7F, 0x7F7F_7F7F, 0x7F7F_7F7F]),
                0x03 | 0x04 | 0x12 => {
                    m[0] |= 0xFFFF;
                    m[1..].copy_from_slice(&[0xFFFF_FFFF; 3]);
                }
                0x05 | 0x06 => m[0] |= 0xFF03,
                0x10 => m[0] |= 0xFF03,
                0x11 => {
                    m[0] |= 0xFF3F;
                    m[1] = 0xFFFF_FFFF;
                }
                _ => {}
            }
        }
        _ => {}
    }
    m
}

fn raw_or_shaped_words() -> impl Strategy<Value = [u32; 4]> {
    prop_oneof![any_words(), shaped(), shaped()]
}

proptest! {
    #![proptest_config(common::config(20_000))]

    #[test]
    fn decode_never_panics_and_an_encode_never_panics(w in raw_or_shaped_words()) {
        if let Ok(m) = Ump::masked(w).decode() {
            let _ = Ump::from(m);
        }
    }

    #[test]
    fn unknown_keeps_the_words(w in raw_or_shaped_words()) {
        if let Err(unknown) = Ump::masked(w).decode() {
            prop_assert_eq!(unknown.ump(), Ump::masked(w));
        }
    }

    /// Every encoded packet has a defined message type and decodes again, so
    /// no message is written reserved.
    /// Spec: m2-104/2.1.4#1
    #[test]
    fn decoded_messages_round_trip(w in raw_or_shaped_words()) {
        if let Ok(m) = Ump::masked(w).decode() {
            let canonical = Ump::from(m);
            prop_assert_eq!(canonical.decode(), Ok(m));
            prop_assert!(matches!(canonical.words()[0] >> 28, 0..=5 | 0xD | 0xF));
            // Re-encoding a canonical packet changes nothing.
            prop_assert_eq!(Ump::from(canonical.decode().unwrap()), canonical);
            // The packet's size is the message type's.
            prop_assert_eq!(canonical.words()[0] >> 28, w[0] >> 28);
            // Nothing past the message's own words.
            for (i, word) in <[u32; 4]>::from(canonical).iter().enumerate().skip(canonical.words().len()) {
                prop_assert_eq!(*word, 0, "word {}", i);
            }
        }
    }

    /// The bits canonical form clears are the ones decode ignores: flipping
    /// any of them leaves the message alone. A packet whose reserved bits are
    /// already zero is its own canonical form.
    #[test]
    fn ignored_bits_are_ignored(w in raw_or_shaped_words()) {
        if let Ok(m) = Ump::masked(w).decode() {
            let canonical = Ump::from(m);
            for i in 0..canonical.words().len() {
                let diff = w[i] ^ canonical.words()[i];
                for bit in (0..32).filter(|b| diff >> b & 1 == 1) {
                    let mut flipped = w;
                    flipped[i] ^= 1 << bit;
                    prop_assert_eq!(Ump::masked(flipped).decode(), Ok(m), "word {} bit {}", i, bit);
                }
            }
        }
    }
}

proptest! {
    #![proptest_config(common::config(20_000))]

    /// What canonical form clears is exactly what the figures leave undefined:
    /// a packet and its canonical form differ only outside `defined`. Where
    /// `ignored_bits_are_ignored` shows decode ignores the cleared bits, this
    /// shows the bits it keeps are the figures' own, and so that a packet with
    /// every undefined bit zero is its own canonical form.
    #[test]
    fn only_undefined_bits_are_cleared(w in raw_or_shaped_words()) {
        if let Ok(m) = Ump::masked(w).decode() {
            let canonical = <[u32; 4]>::from(Ump::from(m));
            let defined = defined(w);
            for i in 0..4 {
                prop_assert_eq!((w[i] ^ canonical[i]) & defined[i], 0, "word {} of {:08x?} -> {:08x?}", i, w, canonical);
            }
        }
    }

    /// A packet with every undefined bit zero re-encodes to itself, except a
    /// Set Chord Name whose bass note is 0: its canonical accidental is the
    /// field's `-8` (Table 15), not zero.
    #[test]
    fn a_packet_without_undefined_bits_is_canonical(w in raw_or_shaped_words()) {
        let mask = defined(w);
        let clean = [w[0] & mask[0], w[1] & mask[1], w[2] & mask[2], w[3] & mask[3]];
        let chord_with_bass_tonic = clean[0] >> 28 == 0xD
            && clean[0] & 0xFFFF == 0x0006
            && (clean[3] >> 24) & 0xF == 0;
        if let (Ok(m), false) = (Ump::masked(clean).decode(), chord_with_bass_tonic) {
            prop_assert_eq!(Ump::from(m), Ump::masked(clean));
        }
    }
}

proptest! {
    #![proptest_config(common::config(100_000))]

    /// `Ump::is_note_off` and `decode` agree on every packet: a note-off is exactly a MIDI 1.0 Note Off, a MIDI 1.0 Note On at
    /// velocity 0, or a MIDI 2.0 Note Off, and a MIDI 2.0 Note On at velocity 0
    /// is not one (M2-104 §7.4.2). The packets are random, with the message
    /// type forced to the two channel voice types half the time.
    #[test]
    fn is_note_off_agrees_with_decode(mut w in any::<[u32; 4]>(), force in 0u8..4) {
        match force {
            0 => w[0] = 0x2000_0000 | (w[0] & 0x0FFF_FFFF),
            1 => w[0] = 0x4000_0000 | (w[0] & 0x0FFF_FFFF),
            _ => {}
        }
        let by_decode = match Ump::masked(w).decode() {
            Ok(Message::Midi1ChannelVoice(_, tutti_midi1::channel_voice::Message::NoteOff { .. })) => true,
            Ok(Message::Midi1ChannelVoice(_, tutti_midi1::channel_voice::Message::NoteOn { velocity, .. })) => velocity.get() == 0,
            Ok(Message::Midi2ChannelVoice(_, midi2::ChannelVoice::NoteOff { .. })) => true,
            _ => false,
        };
        prop_assert_eq!(Ump::masked(w).is_note_off(), by_decode, "{:08x?}", w);
    }
}

proptest! {
    #![proptest_config(common::config(100_000))]

    /// `Ump::is_system_real_time` and `decode` agree on every packet that
    /// decodes: a System message is Real Time exactly when it is Timing Clock,
    /// Start, Continue, Stop, Active Sensing or Reset (M2-104 §7.6), and no
    /// other message is.
    #[test]
    fn is_system_real_time_agrees_with_decode(mut w in any::<[u32; 4]>(), force in 0u8..3) {
        if force == 0 {
            w[0] = 0x1000_0000 | (w[0] & 0x0FFF_FFFF);
        }
        if let Ok(message) = Ump::masked(w).decode() {
            let by_decode = matches!(
                message,
                Message::System(
                    _,
                    system::Message::RealTime(RealTime::TimingClock)
                        | system::Message::RealTime(RealTime::Start)
                        | system::Message::RealTime(RealTime::Continue)
                        | system::Message::RealTime(RealTime::Stop)
                        | system::Message::RealTime(RealTime::ActiveSensing)
                        | system::Message::RealTime(RealTime::Reset)
                )
            );
            prop_assert_eq!(Ump::masked(w).is_system_real_time(), by_decode, "{:08x?}", w);
        }
    }
}

proptest! {
    #![proptest_config(common::config(100_000))]

    /// The packet readers `words`, `group`, `address` and `channel` agree with M2-104
    /// Table 4 (the size, and the Group and Channel nibbles of the types that carry them) on every
    /// packet, and with `decode` on every packet that decodes.
    /// Spec: m2-104/7.6.1#1
    #[test]
    fn the_packet_readers_agree_with_the_table_and_with_decode(
        w in raw_or_shaped_words(),
        force in 0u8..16,
        forced in any::<bool>(),
    ) {
        let mut w = w;
        if forced {
            w[0] = u32::from(force) << 28 | (w[0] & 0x0FFF_FFFF);
        }
        let ump = Ump::masked(w);
        let kind = (w[0] >> 28) as usize;
        // Table 4: the words of each message type.
        const WORDS: [usize; 16] = [1, 1, 1, 2, 2, 4, 1, 1, 2, 2, 2, 3, 3, 4, 4, 4];
        prop_assert_eq!(ump.words(), &w[..WORDS[kind]], "{:08x?}", w);
        // Groups ride the types 0x1 to 0x5 and 0xD; a channel the types 0x2 and 0x4.
        let group = matches!(kind, 0x1..=0x5 | 0xD).then(|| ((w[0] >> 24) & 0xF) as u8);
        let channel = matches!(kind, 0x2 | 0x4).then(|| ((w[0] >> 16) & 0xF) as u8);
        prop_assert_eq!(ump.group().map(|g| g.get()), group, "{:08x?}", w);
        prop_assert_eq!(ump.channel().map(|c| c.get()), channel, "{:08x?}", w);
        prop_assert_eq!(
            ump.address().map(|a| (a.group.get(), a.channel.get())),
            group.zip(channel),
            "{:08x?}",
            w
        );
        if let Ok(message) = ump.decode() {
            let (group, address) = match message {
                Message::Utility(_) => (None, None),
                Message::System(g, _) | Message::SysEx7(g, _) | Message::SysEx8(g, _) | Message::MixedDataSet(g, _) | Message::FlexData(g, _) => {
                    (Some(g), None)
                }
                Message::Midi1ChannelVoice(a, _) | Message::Midi2ChannelVoice(a, _) => (Some(a.group), Some(a)),
                Message::Stream(_) => (None, None),
            };
            prop_assert_eq!(ump.group(), group, "{:08x?}", w);
            prop_assert_eq!(ump.address(), address, "{:08x?}", w);
            prop_assert_eq!(ump.channel(), address.map(|a| a.channel), "{:08x?}", w);
        }
    }
}

/// The shaped generator reaches every message family often enough to mean
/// something: a property over it that nearly always saw `Unknown` would pass
/// for nothing.
#[test]
fn the_shaped_generator_reaches_the_messages() {
    use proptest::strategy::ValueTree;
    use proptest::test_runner::TestRunner;
    let mut runner = TestRunner::deterministic();
    let strategy = shaped();
    let mut by_type = [0u32; 16];
    let mut ok = 0;
    for _ in 0..20_000 {
        let w = strategy.new_tree(&mut runner).unwrap().current();
        if Ump::masked(w).decode().is_ok() {
            ok += 1;
            by_type[(w[0] >> 28) as usize] += 1;
        }
    }
    assert!(ok > 12_000, "only {ok} of 20000 shaped packets decode");
    for mt in [0, 1, 2, 3, 4, 5, 0xD, 0xF] {
        assert!(
            by_type[mt] > 300,
            "message type {mt:#x}: {} decoded",
            by_type[mt]
        );
    }
}

/// The round-trip properties only see a status the generator reaches: all 18
/// Flex text kinds must turn up.
#[test]
fn the_shaped_generator_reaches_every_flex_text_kind() {
    use proptest::strategy::ValueTree;
    use proptest::test_runner::TestRunner;
    use std::collections::HashSet;
    let mut runner = TestRunner::deterministic();
    let strategy = shaped();
    let mut kinds = HashSet::new();
    for _ in 0..20_000 {
        let w = strategy.new_tree(&mut runner).unwrap().current();
        if let Ok(Message::FlexData(_, data)) = Ump::masked(w).decode()
            && let Some(packet) = data.text()
        {
            kinds.insert(format!("{:?}", packet.status));
        }
    }
    assert_eq!(kinds.len(), 18, "{kinds:?}");
}
