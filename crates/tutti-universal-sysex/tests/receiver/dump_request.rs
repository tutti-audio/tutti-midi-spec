//! The Bulk Tuning Dump Request and the dump that answers it (MIDI Tuning Updated
//! Specification pp.2, 4 and 6).

use tutti_ump::sysex7;
use tutti_universal_sysex::tuning::{KeyTable, Name};
use tutti_universal_sysex::{DeviceId, Read, read};

use super::*;
use tutti_universal_sysex::receiver::Receiver;

fn device(id: u8) -> DeviceId {
    DeviceId::new(id).unwrap()
}

fn rig_for_device(id: u8) -> Rig {
    Rig::new(config(poly(16)).with_device(device(id)))
}

/// The Universal message of the bytes between `F0` and `F7`.
fn parse(payload: &[u8]) -> Addressed {
    let mut framed = vec![0xF0];
    framed.extend_from_slice(payload);
    framed.push(0xF7);
    match read(sysex7::Message::try_from(&framed[..]).expect("a framed message")) {
        Read::Universal(addressed) => addressed,
        other => panic!("{other:?}"),
    }
}

/// The bytes of the reply to the request `payload`.
fn reply(rig: &mut Rig, payload: &[u8]) -> Option<Vec<u8>> {
    let response = rig.receiver.receive_universal(parse(payload));
    assert!(rig.receiver.events().is_empty(), "a request moves nothing");
    response.map(|reply| reply.payload().as_slice().iter().map(|b| b.get()).collect())
}

/// Sixteen `A`s.
const NAME: [u8; 16] = [b'A'; 16];

fn name_of(bytes: [u8; 16]) -> Name {
    Name::new(bytes.map(|b| U7::new(b).unwrap()))
}

/// Equal temperament's 384 data bytes: each key its own semitone, no fraction.
fn equal_words() -> Vec<u8> {
    (0..128).flat_map(|k| [k, 0, 0]).collect()
}

/// p.2: `F0 7E <device ID> 08 01 tt <16 characters> [xx yy zz] x128 chksum F7`, sent for the
/// program addressed, with the responding device's ID. Key 60 holds `3D 40 01`, every other
/// key its own semitone.
///
/// The checksum is the XOR of the bytes before it: `7E 05 08 01 03` is `71`, sixteen equal
/// characters and the 128 equal-tempered words (0 to 127) each XOR to 0, and key 60's word
/// changes that by `3C ^ 3D ^ 40 ^ 01 = 40`, so it is `31`.
///
/// Spec: mts/rx/bulk-dump-request
#[test]
fn a_request_is_answered_with_the_programs_dump() {
    let mut rig = rig_for_device(5);
    let mut table = KeyTable::equal_temperament();
    table.set(key(60), frequency_data(0x3D, 0x2001));
    let program = U7::new(3).unwrap();
    rig.receiver.set_table(U7::MIN, program, table).unwrap();
    rig.receiver
        .set_name(U7::MIN, program, name_of(NAME))
        .unwrap();
    let sent = reply(&mut rig, &[0x7E, 0x05, 0x08, 0x00, 0x03]).expect("a reply");
    let mut words = equal_words();
    words[180..183].copy_from_slice(&[0x3D, 0x40, 0x01]);
    let mut expected = vec![0x7E, 0x05, 0x08, 0x01, 0x03];
    expected.extend(NAME);
    expected.extend(words);
    expected.push(0x31);
    assert_eq!(sent, expected);
}

/// p.4: the request with a bank is answered with the dump with a bank, `08 04 bb tt`, from
/// that bank's program.
///
/// Spec: mts/rx/bulk-dump-request
#[test]
fn a_request_with_a_bank_is_answered_with_a_key_based_dump() {
    let mut rig = Rig::new(with_room(2, 4).with_device(device(5)));
    let (bank, program) = (U7::new(1).unwrap(), U7::new(2).unwrap());
    rig.receiver.set_name(bank, program, name_of(NAME)).unwrap();
    let sent = reply(&mut rig, &[0x7E, 0x05, 0x08, 0x03, 0x01, 0x02]).expect("a reply");
    let mut expected = vec![0x7E, 0x05, 0x08, 0x04, 0x01, 0x02];
    expected.extend(NAME);
    expected.extend(equal_words());
    // `7E ^ 05 ^ 08 ^ 04 ^ 01 ^ 02`.
    expected.push(0x74);
    assert_eq!(sent, expected);
    assert_eq!(sent.len(), Receiver::<u8>::MAX_REPLY_LEN);
}

/// The name and the words of a received dump are what a request gets back. The dump here has
/// a wrong checksum, which a receiver may ignore in the original bulk dump (p.6), and a word
/// with its lowest bit set, which is kept.
///
/// Spec: mts/rx/bulk-dump-request, mts/rx/bulk-dump-checksum, m1/tuning/full-resolution,
/// m1/tuning/stores-every-key
#[test]
fn a_stored_dumps_name_and_words_come_back() {
    let mut rig = rig_for_device(0);
    let mut dump = vec![0x7E, 0x7F, 0x08, 0x01, 0x07];
    dump.extend(*b"Werckmeister III");
    let mut words = equal_words();
    words[2] = 0x01;
    dump.extend(words);
    dump.push(0x00);
    assert_eq!(reply(&mut rig, &dump), None, "a dump asks for nothing");
    let sent = reply(&mut rig, &[0x7E, 0x00, 0x08, 0x00, 0x07]).expect("a reply");
    assert_eq!(&sent[5..21], b"Werckmeister III");
    assert_eq!(&sent[21..405], &dump[21..405]);
    let checked = sent[..405].iter().fold(0, |x, &b| x ^ b);
    assert_eq!(sent[405], checked);
    assert_eq!(sent.len(), 406);
}

/// p.2: the request is for a target device. This one answers its own ID and the all-call,
/// with its own ID in the reply, and no other's.
///
/// Spec: mts/rx/bulk-dump-request
#[test]
fn a_request_for_another_device_is_not_answered() {
    let mut rig = rig_for_device(5);
    for to in [0x05, 0x7F] {
        let sent = reply(&mut rig, &[0x7E, to, 0x08, 0x00, 0x00]).expect("a reply");
        assert_eq!(sent[1], 0x05, "to {to:#x}");
    }
    assert_eq!(reply(&mut rig, &[0x7E, 0x06, 0x08, 0x00, 0x00]), None);
    assert_eq!(reply(&mut rig, &[0x7E, 0x06, 0x08, 0x03, 0x00, 0x00]), None);
    assert_eq!(rig.receiver.losses(), tutti_units::Losses::ZERO);
}

/// A program nothing was stored in is answered with what it holds: equal temperament (RP-020,
/// p.8) and a blank name. A host's "no change" word is sent as the pitch its key plays (p.2).
///
/// Spec: mts/rx/bulk-dump-request
#[test]
fn a_program_nothing_was_stored_in_is_equal_temperament() {
    let mut rig = rig_for_device(0);
    let sent = reply(&mut rig, &[0x7E, 0x00, 0x08, 0x00, 0x09]).expect("a reply");
    assert_eq!(&sent[5..21], &[b' '; 16]);
    assert_eq!(&sent[21..405], equal_words());
    let program = U7::new(9).unwrap();
    let table = KeyTable::new([FrequencyData::NO_CHANGE; 128]);
    rig.receiver.set_table(U7::MIN, program, table).unwrap();
    let sent = reply(&mut rig, &[0x7E, 0x00, 0x08, 0x00, 0x09]).expect("a reply");
    assert_eq!(&sent[21..405], equal_words());
}

/// p.3: a program or bank there is no room for is ignored, and counted.
///
/// Spec: mts/rx/program-count, mts/rx/bulk-dump-request
#[test]
fn a_request_for_a_program_there_is_no_room_for_is_ignored() {
    let mut rig = Rig::new(with_room(1, 2));
    assert_eq!(reply(&mut rig, &[0x7E, 0x00, 0x08, 0x00, 0x02]), None);
    assert_eq!(reply(&mut rig, &[0x7E, 0x00, 0x08, 0x03, 0x01, 0x00]), None);
    assert_eq!(rig.receiver.losses(), tutti_units::Losses::refused(2));
}

/// M1 p.49: a dump gives the pitch a key plays by its tuning program. The Master and channel
/// tunings are no part of the program, and a dump loaded back with them in would tune twice.
///
/// Spec: m1/tuning/dump-gives-played-pitch
#[test]
fn a_dump_gives_the_programs_pitches_with_the_device_tuned_elsewhere() {
    let mut rig = rig_for_device(5);
    let request = [0x7E, 0x05, 0x08, 0x00, 0x00];
    let change = key_change(60, frequency_data(61, 0x1000));
    rig.universal(note_change(Timing::RealTime, None, 0, &[change]));
    let played = rig.strike_tuning(0, 60);
    assert_eq!(played, 1.25);
    let dump = reply(&mut rig, &request).expect("a reply");
    // Key 60's three bytes, after the header of five and the name of sixteen.
    assert_eq!(dump[201..204], [61, 0x20, 0x00]);

    rig.universal(coarse_tuning(0x4C));
    rig.select(0, Rpn::CHANNEL_COARSE_TUNING, 0x44);
    let elsewhere = rig
        .receiver
        .channel_voice_receiver()
        .channel_pitch(channel(0));
    assert_eq!(elsewhere.get(), 16.0);
    assert_eq!(reply(&mut rig, &request), Some(dump));
}
