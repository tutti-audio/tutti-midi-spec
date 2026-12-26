//! The registered Universal messages added after the General MIDI set: DLS control, File Reference,
//! MIDI Visual Control, Global Parameter Control, Controller Destination, Key-Based Instrument
//! Control, Scalable Polyphony MIP and Mobile Phone Control. Each test is a literal message of
//! its specification, read and written back byte for byte.

use tutti_ump::sysex7;
use tutti_universal_sysex::controller_destination_setting;
use tutti_universal_sysex::controller_destination_setting::{
    ControlSource, ControlledParameter, Destination,
};
use tutti_universal_sysex::device_control;
use tutti_universal_sysex::device_control::global_parameter_control;
use tutti_universal_sysex::device_control::global_parameter_control::{
    ParameterIdWidth, SlotNumber, SlotPath, ValueWidth,
};
use tutti_universal_sysex::dls;
use tutti_universal_sysex::file_reference;
use tutti_universal_sysex::file_reference::{
    BankOffset, InstrumentSelectMap, InstrumentSelection, MapFlags, OpenFile, Selection,
    WavSelection,
};
use tutti_universal_sysex::key_based_instrument_control;
use tutti_universal_sysex::mobile_phone_control;
use tutti_universal_sysex::mobile_phone_control::{
    ALL_INSTANCES, DeviceClass, DeviceClassId, FollowRange, FollowRanges, ReservedClass, Rgb,
};
use tutti_universal_sysex::scalable_polyphony::{ChannelMip, MipError, MipTable, MipValue};
use tutti_universal_sysex::universal;
use tutti_universal_sysex::universal::{MalformedError, NonRealTime, RealTime};
use tutti_universal_sysex::visual_control;
use tutti_universal_sysex::visual_control::EffectControlNumber;
use tutti_universal_sysex::{Addressed, Recipient, Universal, read};

use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::data_types::U28;
use tutti_midi1::{MidiChannel, U7, U14};
use tutti_ump::reserved::MaybeReserved;

fn parse(bytes: &[u8]) -> universal::Read {
    read(sysex7::Message::try_from(bytes).expect("a framed message"))
}

fn written(device_id: Recipient, message: Universal) -> Vec<u8> {
    let payload = Addressed { device_id, message }.payload();
    let mut bytes = vec![0xF0];
    bytes.extend(payload.as_slice().iter().map(|b| b.get()));
    bytes.push(0xF7);
    bytes
}

/// `bytes` read as `message` for `device_id`, and `message` written as `bytes`.
#[track_caller]
fn both_ways(bytes: &[u8], device_id: Recipient, message: Universal) {
    assert_eq!(
        parse(bytes),
        universal::Read::Universal(Addressed { device_id, message })
    );
    assert_eq!(written(device_id, message), bytes);
}

fn all_call() -> Recipient {
    Recipient::AllCall
}

fn u7(raw: u8) -> U7 {
    U7::new(raw).unwrap()
}

fn u14(raw: u16) -> U14 {
    U14::new(raw).unwrap()
}

fn channel(raw: u8) -> MidiChannel {
    MidiChannel::new(raw).unwrap()
}

fn note(raw: u8) -> NoteNumber {
    NoteNumber::new(raw).unwrap()
}

mod dls_tests {
    use super::*;

    /// The four sub-IDs of Non-Real Time `0A` (the MIDI.org table).
    ///
    /// Spec: midi-org-universal/nrt-0a#1
    #[test]
    fn the_four_dls_messages_are_their_table_sub_ids() {
        for (sub, message) in [
            (0x01, dls::Message::On),
            (0x02, dls::Message::Off),
            (0x03, dls::Message::VoiceAllocationOff),
            (0x04, dls::Message::VoiceAllocationOn),
        ] {
            both_ways(
                &[0xF0, 0x7E, 0x7F, 0x0A, sub, 0xF7],
                all_call(),
                Universal::NonRealTime(NonRealTime::Dls(message)),
            );
        }
    }

    /// The table lists sub-IDs 01 to 04 under `0A` and no data for them.
    ///
    /// Spec: midi-org-universal/nrt-0a#2
    #[test]
    fn a_dls_message_with_data_or_an_unknown_sub_id_is_not_read() {
        assert!(matches!(
            parse(&[0xF0, 0x7E, 0x7F, 0x0A, 0x01, 0x00, 0xF7]),
            universal::Read::Malformed {
                error: MalformedError::TrailingBytes,
                ..
            }
        ));
        for unlisted in [0x00, 0x05] {
            assert!(!matches!(
                parse(&[0xF0, 0x7E, 0x7F, 0x0A, unlisted, 0xF7]),
                universal::Read::Universal(_)
            ));
        }
    }
}

mod controller_destination_tests {
    use super::*;

    /// CA-022's example: Channel Pressure on Channel 7 to pitch (`42`), filter cutoff (`60`) and
    /// LFO amplitude depth (`20`).
    ///
    /// Spec: ca-022/example#1
    #[test]
    fn the_channel_pressure_example_reads_and_writes() {
        let message = controller_destination_setting::Message::new(
            ControlSource::ChannelPressure,
            channel(6),
        );
        let message = [(0x00, 0x42), (0x01, 0x60), (0x05, 0x20)].into_iter().fold(
            message,
            |message, (parameter, range)| {
                message
                    .with_destination(Destination {
                        parameter: MaybeReserved::from_raw(parameter),
                        range: u7(range),
                    })
                    .unwrap()
            },
        );
        both_ways(
            &[
                0xF0, 0x7F, 0x7F, 0x09, 0x01, 0x06, 0x00, 0x42, 0x01, 0x60, 0x05, 0x20, 0xF7,
            ],
            all_call(),
            Universal::RealTime(RealTime::ControllerDestinationSetting(message)),
        );
        assert_eq!(
            message.destinations()[1].parameter,
            MaybeReserved::Value(ControlledParameter::FilterCutoff)
        );
    }

    /// Sub-ID#2 `03` carries the Control Change number after the Channel; `02` is key pressure.
    ///
    /// Spec: ca-022/3#1
    #[test]
    fn a_control_change_source_carries_its_controller() {
        let message = controller_destination_setting::Message::new(
            ControlSource::ControlChange(
                controller_destination_setting::ControllerNumber::new(0x01).unwrap(),
            ),
            channel(0),
        );
        both_ways(
            &[0xF0, 0x7F, 0x7F, 0x09, 0x03, 0x00, 0x01, 0xF7],
            all_call(),
            Universal::RealTime(RealTime::ControllerDestinationSetting(message)),
        );
        both_ways(
            &[0xF0, 0x7F, 0x7F, 0x09, 0x02, 0x0F, 0xF7],
            all_call(),
            Universal::RealTime(RealTime::ControllerDestinationSetting(
                controller_destination_setting::Message::new(
                    ControlSource::PolyKeyPressure,
                    channel(15),
                ),
            )),
        );
    }

    /// A parameter the table reserves is kept; a controller outside `01` to `1F` and `40` to `5F`
    /// is not read.
    ///
    /// Spec: ca-022/3#2
    #[test]
    fn a_reserved_parameter_is_kept_and_a_bad_controller_is_refused() {
        let message = controller_destination_setting::Message::new(
            ControlSource::ChannelPressure,
            channel(1),
        )
        .with_destination(Destination {
            parameter: MaybeReserved::from_raw(0x06),
            range: u7(0x10),
        })
        .unwrap();
        both_ways(
            &[0xF0, 0x7F, 0x7F, 0x09, 0x01, 0x01, 0x06, 0x10, 0xF7],
            all_call(),
            Universal::RealTime(RealTime::ControllerDestinationSetting(message)),
        );
        assert!(matches!(
            parse(&[0xF0, 0x7F, 0x7F, 0x09, 0x03, 0x00, 0x20, 0xF7]),
            universal::Read::Malformed { .. }
        ));
    }
}

mod key_based_tests {
    use super::*;

    /// CA-023's form `0A 01 0n kk [nn vv]`: key 36 of Channel 10 with Volume and Pan.
    ///
    /// Spec: ca-023/1#1
    #[test]
    fn a_key_based_message_is_channel_key_and_pairs() {
        let message = key_based_instrument_control::Message::new(channel(9), note(36))
            .with_control(key_based_instrument_control::Control {
                controller: key_based_instrument_control::ControllerNumber::NOTE_VOLUME,
                value: u7(0x40),
            })
            .unwrap()
            .with_control(key_based_instrument_control::Control {
                controller: key_based_instrument_control::ControllerNumber::PAN,
                value: u7(0x20),
            })
            .unwrap();
        both_ways(
            &[
                0xF0, 0x7F, 0x7F, 0x0A, 0x01, 0x09, 0x24, 0x07, 0x40, 0x0A, 0x20, 0xF7,
            ],
            all_call(),
            Universal::RealTime(RealTime::KeyBasedInstrumentControl(message)),
        );
    }

    /// The controllers CA-023 excludes (Bank Select, Data Entry, RPN and NRPN, Mode Change) are
    /// not read.
    ///
    /// Spec: ca-023/1#2
    #[test]
    fn an_excluded_controller_is_refused() {
        for excluded in [0x00, 0x06, 0x20, 0x26, 0x60, 0x65, 0x7A, 0x7F] {
            assert!(
                matches!(
                    parse(&[
                        0xF0, 0x7F, 0x7F, 0x0A, 0x01, 0x00, 0x3C, excluded, 0x40, 0xF7
                    ]),
                    universal::Read::Malformed { .. }
                ),
                "{excluded:02X}"
            );
        }
    }
}

mod scalable_polyphony {
    use super::*;

    const TABLE: [(u8, u8); 16] = [
        (0x00, 0x04),
        (0x09, 0x09),
        (0x01, 0x0A),
        (0x02, 0x0C),
        (0x03, 0x0C),
        (0x0A, 0x10),
        (0x04, 0x11),
        (0x08, 0x14),
        (0x05, 0x1A),
        (0x07, 0x1A),
        (0x06, 0x1A),
        (0x0B, 0x1A),
        (0x0C, 0x1A),
        (0x0D, 0x1A),
        (0x0E, 0x1A),
        (0x0F, 0x1A),
    ];

    fn table(pairs: &[(u8, u8)]) -> Result<MipTable, MipError> {
        pairs.iter().try_fold(MipTable::new(), |table, &(cc, vv)| {
            table.with_pair(ChannelMip {
                channel: channel(cc),
                polyphony: MipValue::new(vv).unwrap(),
            })
        })
    }

    /// The MIP message SP-MIDI 1.0b section 2.2.1 builds from its Figure 2 table.
    ///
    /// Spec: spmidi-1.0b/2.2.1#1, spmidi-1.0b/2.1#1
    #[test]
    fn the_section_2_2_1_mip_message_reads_and_writes() {
        let mut bytes = vec![0xF0, 0x7F, 0x7F, 0x0B, 0x01];
        bytes.extend(TABLE.iter().flat_map(|&(cc, vv)| [cc, vv]));
        bytes.push(0xF7);
        both_ways(
            &bytes,
            all_call(),
            Universal::RealTime(RealTime::ScalablePolyphony(table(&TABLE).unwrap())),
        );
    }

    /// Section 3.1.3: a Channel appears once and the values never decrease; 17 pairs do not fit.
    ///
    /// Spec: spmidi-1.0b/3.1.3#1
    #[test]
    fn an_invalid_table_is_refused() {
        assert_eq!(
            table(&[(0, 4), (0, 5)]).unwrap_err(),
            MipError::RepeatedChannel
        );
        assert_eq!(table(&[(0, 5), (1, 4)]).unwrap_err(), MipError::Decreasing);
        assert!(matches!(
            parse(&[0xF0, 0x7F, 0x7F, 0x0B, 0x01, 0x00, 0x05, 0x01, 0x04, 0xF7]),
            universal::Read::Malformed { .. }
        ));
    }

    /// Section 3.3: a MIP value of `0` is reserved.
    ///
    /// Spec: spmidi-1.0b/3.3#1
    #[test]
    fn a_zero_mip_value_is_refused() {
        assert!(MipValue::new(0).is_none());
        assert!(matches!(
            parse(&[0xF0, 0x7F, 0x7F, 0x0B, 0x01, 0x00, 0x00, 0xF7]),
            universal::Read::Malformed { .. }
        ));
    }
}

mod mobile_phone_tests {
    use super::*;
    use tutti_test_support::range_contract::{RangeContract, check_range_contract};

    fn standard(class: DeviceClass) -> DeviceClassId {
        DeviceClassId::Standard(class)
    }

    /// RP-046 section 3.1: Reset every device.
    ///
    /// Spec: rp-046/3.1#1
    #[test]
    fn reset_all_devices_has_the_rp046_bytes() {
        both_ways(
            &[0xF0, 0x7F, 0x7F, 0x0C, 0x00, 0x7F, 0x7F, 0x02, 0xF7],
            all_call(),
            Universal::RealTime(RealTime::MobilePhoneControl(
                mobile_phone_control::Message {
                    class: standard(DeviceClass::All),
                    index: ALL_INSTANCES,
                    command: mobile_phone_control::Command::Reset,
                },
            )),
        );
    }

    /// RP-046 sections 3.2 and 3.3: the ring vibrator on and off.
    ///
    /// Spec: rp-046/3.2#1
    #[test]
    fn the_ring_vibrator_turns_on_and_off() {
        for (command_byte, command) in [
            (0x03, mobile_phone_control::Command::On),
            (0x04, mobile_phone_control::Command::Off),
        ] {
            both_ways(
                &[0xF0, 0x7F, 0x7F, 0x0C, 0x00, 0x02, 0x00, command_byte, 0xF7],
                all_call(),
                Universal::RealTime(RealTime::MobilePhoneControl(
                    mobile_phone_control::Message {
                        class: standard(DeviceClass::Vibrator),
                        index: u7(0),
                        command,
                    },
                )),
            );
        }
    }

    /// RP-046 section 3.4: LED 4 to purple.
    ///
    /// Spec: rp-046/3.4#1
    #[test]
    fn led_4_is_set_to_purple() {
        both_ways(
            &[
                0xF0, 0x7F, 0x7F, 0x0C, 0x00, 0x03, 0x04, 0x06, 0x7F, 0x00, 0x7F, 0xF7,
            ],
            all_call(),
            Universal::RealTime(RealTime::MobilePhoneControl(
                mobile_phone_control::Message {
                    class: standard(DeviceClass::Led),
                    index: u7(4),
                    command: mobile_phone_control::Command::SetColorRgb(Rgb {
                        red: u7(0x7F),
                        green: u7(0),
                        blue: u7(0x7F),
                    }),
                },
            )),
        );
    }

    /// RP-046 section 3.5: LED 4 follows Channel 4 (all notes) and Channel 8 (middle C only).
    ///
    /// Spec: rp-046/3.5#1
    #[test]
    fn led_4_follows_two_channels() {
        let ranges = FollowRanges::new(&[
            FollowRange {
                channel: channel(3),
                low_note: note(0),
                high_note: note(127),
            },
            FollowRange {
                channel: channel(7),
                low_note: note(64),
                high_note: note(64),
            },
        ])
        .unwrap();
        both_ways(
            &[
                0xF0, 0x7F, 0x7F, 0x0C, 0x00, 0x03, 0x04, 0x05, 0x03, 0x00, 0x7F, 0x07, 0x40, 0x40,
                0xF7,
            ],
            all_call(),
            Universal::RealTime(RealTime::MobilePhoneControl(
                mobile_phone_control::Message {
                    class: standard(DeviceClass::Led),
                    index: u7(4),
                    command: mobile_phone_control::Command::FollowMidiChannels(ranges),
                },
            )),
        );
    }

    /// A code `1` to `7` has its own meaning (section 2.4), so no reserved command holds it.
    #[test]
    fn a_defined_code_is_no_reserved_command() {
        let (valid, invalid): (Vec<u8>, Vec<u8>) =
            (0..=u8::MAX).partition(|&raw| raw == 0 || (8..=127).contains(&raw));
        check_range_contract(&RangeContract {
            new: mobile_phone_control::ReservedCommand::new,
            get: mobile_phone_control::ReservedCommand::get,
            valid: &valid,
            invalid: &invalid,
        });
    }

    /// Code `1` begins a manufacturer's class and the standard classes have their own codes
    /// (section 2.2), so no reserved class holds one.
    #[test]
    fn a_defined_code_is_no_reserved_class() {
        let (valid, invalid): (Vec<u8>, Vec<u8>) =
            (0..=u8::MAX).partition(|&raw| raw == 0 || (6..=126).contains(&raw));
        check_range_contract(&RangeContract {
            new: ReservedClass::new,
            get: ReservedClass::get,
            valid: &valid,
            invalid: &invalid,
        });
    }

    /// Device class IDs 0 and 6 to 126 (section 2.2) and command IDs 0 and 8 to 127 (section 2.4)
    /// are reserved for future definition; a message carrying one is read as reserved.
    ///
    /// Spec: rp-046/2.2#1
    #[test]
    fn a_reserved_class_is_kept() {
        let read = parse(&[0xF0, 0x7F, 0x7F, 0x0C, 0x00, 0x20, 0x00, 0x07, 0x40, 0xF7]);
        let universal::Read::Universal(Addressed {
            message: Universal::RealTime(RealTime::MobilePhoneControl(message)),
            ..
        }) = read
        else {
            panic!("{read:?}");
        };
        assert_eq!(
            message.class,
            DeviceClassId::Reserved(ReservedClass::new(0x20).unwrap())
        );
        assert_eq!(
            message.command,
            mobile_phone_control::Command::SetLevel(u7(0x40))
        );
        for code in [0x00, 0x08, 0x7F] {
            let read = parse(&[0xF0, 0x7F, 0x7F, 0x0C, 0x00, 0x00, 0x00, code, 0xF7]);
            let universal::Read::Universal(Addressed {
                message: Universal::RealTime(RealTime::MobilePhoneControl(message)),
                ..
            }) = read
            else {
                panic!("{read:?}");
            };
            assert_eq!(
                message.class,
                DeviceClassId::Reserved(ReservedClass::new(0).unwrap())
            );
            assert!(matches!(
                message.command,
                mobile_phone_control::Command::Reserved { code: kept, .. } if kept.get() == code
            ));
        }
    }
}

mod global_parameter_tests {
    use super::*;

    /// CA-024's mixer example: slot path `01 47`, `02 03`, a 1-byte id `04` and a 2-byte value
    /// sent least significant byte first.
    ///
    /// Spec: ca-024/example#1
    #[test]
    fn the_insert_effect_example_reads_and_writes() {
        let path = SlotPath::top()
            .with_slot(SlotNumber(U14::from_msb_lsb(u7(0x01), u7(0x47))))
            .unwrap()
            .with_slot(SlotNumber(U14::from_msb_lsb(u7(0x02), u7(0x03))))
            .unwrap();
        let message = global_parameter_control::Message::new(
            path,
            ParameterIdWidth::new(1).unwrap(),
            ValueWidth::new(2).unwrap(),
        )
        .with_parameter(global_parameter_control::Parameter {
            id: U28::new(4).unwrap(),
            value: U28::new(0x12 | (0x34 << 7)).unwrap(),
        })
        .unwrap();
        both_ways(
            &[
                0xF0, 0x7F, 0x7F, 0x04, 0x05, 0x02, 0x01, 0x02, 0x01, 0x47, 0x02, 0x03, 0x04, 0x12,
                0x34, 0xF7,
            ],
            all_call(),
            Universal::RealTime(RealTime::DeviceControl(
                device_control::Message::GlobalParameterControl(message),
            )),
        );
    }

    /// The reverb's slot path, slot `01 01`.
    fn reverb_path() -> SlotPath {
        let one = U7::new(1).unwrap();
        SlotPath::top()
            .with_slot(SlotNumber(U14::from_msb_lsb(one, one)))
            .unwrap()
    }

    /// CA-024's General MIDI Level 2 reverb slot `01 01`, with a two-byte id sent most
    /// significant byte first.
    ///
    /// Spec: ca-024/reverb#1
    #[test]
    fn the_reverb_slot_with_a_two_byte_id_is_most_significant_first() {
        let message = global_parameter_control::Message::new(
            reverb_path(),
            ParameterIdWidth::new(2).unwrap(),
            ValueWidth::new(1).unwrap(),
        )
        .with_parameter(global_parameter_control::Parameter {
            id: U28::new(0x0102).unwrap(),
            value: U28::new(0x40).unwrap(),
        })
        .unwrap();
        both_ways(
            &[
                0xF0, 0x7F, 0x7F, 0x04, 0x05, 0x01, 0x02, 0x01, 0x01, 0x01, 0x02, 0x02, 0x40, 0xF7,
            ],
            all_call(),
            Universal::RealTime(RealTime::DeviceControl(
                device_control::Message::GlobalParameterControl(message),
            )),
        );
    }

    /// No slot path addresses the top-level parameters; an id wider than its width is not built.
    ///
    /// Spec: ca-024/1#1
    #[test]
    fn an_empty_path_is_top_level_and_a_wide_id_is_refused() {
        let message = global_parameter_control::Message::new(
            SlotPath::top(),
            ParameterIdWidth::new(1).unwrap(),
            ValueWidth::new(1).unwrap(),
        );
        both_ways(
            &[0xF0, 0x7F, 0x7F, 0x04, 0x05, 0x00, 0x01, 0x01, 0xF7],
            all_call(),
            Universal::RealTime(RealTime::DeviceControl(
                device_control::Message::GlobalParameterControl(message),
            )),
        );
        assert!(
            message
                .with_parameter(global_parameter_control::Parameter {
                    id: U28::new(0x80).unwrap(),
                    value: U28::new(0).unwrap(),
                })
                .is_err()
        );
        assert!(matches!(
            parse(&[0xF0, 0x7F, 0x7F, 0x04, 0x05, 0x00, 0x01, 0x01, 0x05, 0xF7]),
            universal::Read::Malformed { .. }
        ));
    }
}

mod visual_control_tests {
    use super::*;
    use tutti_test_support::range_contract::{RangeContract, check_range_contract};

    fn sum(body: &[u8]) -> u8 {
        let total: u32 = body.iter().map(|b| u32::from(*b)).sum();
        u8::try_from((128 - total % 128) % 128).unwrap()
    }

    /// RP-050 section 2.3.4's ON: `{[10 00 00] 01} SUM`.
    ///
    /// Spec: rp-050/2.3.4#1
    #[test]
    fn mvc_on_and_off_carry_their_checksum() {
        for (on, data) in [(true, 0x01), (false, 0x00)] {
            let body = [0x10, 0x00, 0x00, data];
            let mut bytes = vec![0xF0, 0x7E, 0x00, 0x0C, 0x01];
            bytes.extend(body);
            bytes.extend([sum(&body), 0xF7]);
            both_ways(
                &bytes,
                Recipient::Device(tutti_universal_sysex::DeviceId::new(0).unwrap()),
                Universal::NonRealTime(NonRealTime::VisualControl(if on {
                    visual_control::Message::on()
                } else {
                    visual_control::Message::off()
                })),
            );
        }
        // The checksum of `{[10 00 00] 01}` is 6F.
        assert_eq!(sum(&[0x10, 0x00, 0x00, 0x01]), 0x6F);
    }

    /// RP-050 section 2.3.3's example: `{[10 00 01] 0E 0E}`, the clip and effect Channels 15.
    ///
    /// Spec: rp-050/2.3.3#1
    #[test]
    fn two_consecutive_settings_share_one_address() {
        let message = visual_control::Message::new(visual_control::Parameter::ClipControlChannel(
            visual_control::Receive::Channel(channel(14)),
        ))
        .with_setting(visual_control::Parameter::EffectControlChannel(
            visual_control::Receive::Channel(channel(14)),
        ))
        .unwrap();
        both_ways(
            &[
                0xF0, 0x7E, 0x7F, 0x0C, 0x01, 0x10, 0x00, 0x01, 0x0E, 0x0E, 0x53, 0xF7,
            ],
            all_call(),
            Universal::NonRealTime(NonRealTime::VisualControl(message)),
        );
        assert!(
            visual_control::Message::on()
                .with_setting(visual_control::Parameter::KeyboardLower(note(0)))
                .is_none()
        );
    }

    /// RP-050 section 2.3.9's `{[10 30 01] 02}`: a Playback Speed Control Range.
    ///
    /// Spec: rp-050/2.3.9#1
    #[test]
    fn a_playback_speed_range_is_a_code_and_a_reserved_one_is_kept() {
        let body = [0x10, 0x30, 0x01, 0x02];
        let mut bytes = vec![0xF0, 0x7E, 0x7F, 0x0C, 0x01];
        bytes.extend(body);
        bytes.extend([sum(&body), 0xF7]);
        both_ways(
            &bytes,
            all_call(),
            Universal::NonRealTime(NonRealTime::VisualControl(visual_control::Message::new(
                visual_control::Parameter::PlaybackSpeedRange(MaybeReserved::Value(
                    visual_control::SpeedRange::ZeroToFour,
                )),
            ))),
        );
        let reserved = [0x10, 0x30, 0x01, 0x0A];
        let mut bytes = vec![0xF0, 0x7E, 0x7F, 0x0C, 0x01];
        bytes.extend(reserved);
        bytes.extend([sum(&reserved), 0xF7]);
        both_ways(
            &bytes,
            all_call(),
            Universal::NonRealTime(NonRealTime::VisualControl(visual_control::Message::new(
                visual_control::Parameter::PlaybackSpeedRange(MaybeReserved::from_raw(0x0A)),
            ))),
        );
    }

    /// An assignment is its 8-bit value as two nibbles, most significant first: `D0` is Channel
    /// Pressure and a Control Change number is itself.
    ///
    /// Spec: rp-050/2.3.2#1
    #[test]
    fn an_assignment_is_two_nibbles() {
        let body = [0x10, 0x10, 0x00, 0x0D, 0x00];
        let mut bytes = vec![0xF0, 0x7E, 0x7F, 0x0C, 0x01];
        bytes.extend(body);
        bytes.extend([sum(&body), 0xF7]);
        both_ways(
            &bytes,
            all_call(),
            Universal::NonRealTime(NonRealTime::VisualControl(visual_control::Message::new(
                visual_control::Parameter::PlaybackSpeedControlAssign(
                    visual_control::Assignment::Aftertouch,
                ),
            ))),
        );
        let body = [0x10, 0x20, 0x00, 0x04, 0x07];
        let mut bytes = vec![0xF0, 0x7E, 0x7F, 0x0C, 0x01];
        bytes.extend(body);
        bytes.extend([sum(&body), 0xF7]);
        both_ways(
            &bytes,
            all_call(),
            Universal::NonRealTime(NonRealTime::VisualControl(visual_control::Message::new(
                visual_control::Parameter::EffectControlAssign(
                    EffectControlNumber::new(1).unwrap(),
                    visual_control::Assignment::ControlChange(
                        visual_control::ControllerNumber::new(0x47).unwrap(),
                    ),
                ),
            ))),
        );
    }

    /// A value the table gives a meaning (section 2.3.2) is no reserved assignment, and every
    /// other one is.
    #[test]
    fn a_defined_value_is_no_reserved_assignment() {
        let (valid, invalid): (Vec<u8>, Vec<u8>) = (0..=u8::MAX)
            .partition(|&raw| !matches!(raw, 0x01..=0x1F | 0x40..=0x5F | 0xD0 | 0xE0 | 0xFF));
        check_range_contract(&RangeContract {
            new: visual_control::ReservedAssignment::new,
            get: visual_control::ReservedAssignment::get,
            valid: &valid,
            invalid: &invalid,
        });
    }

    /// A wrong checksum is read as the message with its error, not as a message.
    ///
    /// Spec: rp-050/2.3.2#2
    #[test]
    fn a_wrong_checksum_is_not_a_message() {
        let read = parse(&[
            0xF0, 0x7E, 0x7F, 0x0C, 0x01, 0x10, 0x00, 0x00, 0x01, 0x00, 0xF7,
        ]);
        assert!(
            matches!(read, universal::Read::BadChecksum { .. }),
            "{read:?}"
        );
    }
}

mod file_reference_tests {
    use super::*;

    fn open_file(format: file_reference::Format, url: &str) -> OpenFile {
        OpenFile {
            file_type: file_reference::FileType {
                format,
                lowercase: false,
            },
            url: file_reference::Url::new(url).unwrap(),
        }
    }

    /// CA-018 OPEN FILE: `<ctx>` and `<len>` least significant byte first, `<len>` the type and the
    /// NUL-terminated URL.
    ///
    /// Spec: ca-018/open#1
    #[test]
    fn open_file_is_context_length_type_and_url() {
        // `<len>` is 10: the type (4), the URL `a.dls` (5) and its NUL.
        let mut bytes = vec![0xF0, 0x7E, 0x7F, 0x0B, 0x01, 0x05, 0x00, 0x0A, 0x00];
        bytes.extend(*b"DLS a.dls");
        bytes.extend([0x00, 0xF7]);
        both_ways(
            &bytes,
            all_call(),
            Universal::NonRealTime(NonRealTime::FileReference(file_reference::Message::Open {
                context: u14(5),
                file: open_file(file_reference::Format::Dls, "a.dls"),
            })),
        );
    }

    /// CA-018 CLOSE FILE: `<ctx> 00 00`.
    ///
    /// Spec: ca-018/close#1
    #[test]
    fn close_file_is_a_context_and_a_zero_length() {
        both_ways(
            &[0xF0, 0x7E, 0x7F, 0x0B, 0x04, 0x01, 0x01, 0x00, 0x00, 0xF7],
            all_call(),
            Universal::NonRealTime(NonRealTime::FileReference(file_reference::Message::Close {
                context: u14(0x81),
            })),
        );
    }

    /// The selection of a DLS file: a count and 8-byte maps (CA-018 Select Contents).
    ///
    /// Spec: ca-018/open#2
    #[test]
    fn open_and_select_carries_instrument_maps() {
        let map = InstrumentSelectMap {
            destination_bank: u14(0x0081),
            destination_program: u7(0x02),
            source_bank: u14(0),
            source_program: u7(0x03),
            flags: MapFlags {
                source_drum: true,
                destination_drum: false,
            },
            volume: u7(0x7F),
        };
        let selection = InstrumentSelection::using_file_mapping()
            .with_map(map)
            .unwrap();
        // `<len>` is 19: the type (4), `b.sf2` and its NUL (6), the count (1) and the map (8).
        let mut bytes = vec![0xF0, 0x7E, 0x7F, 0x0B, 0x03, 0x00, 0x00, 0x13, 0x00];
        bytes.extend(*b"SF2 b.sf2");
        bytes.extend([0x00, 0x01]);
        bytes.extend([0x01, 0x01, 0x02, 0x00, 0x00, 0x03, 0x01, 0x7F, 0xF7]);
        both_ways(
            &bytes,
            all_call(),
            Universal::NonRealTime(NonRealTime::FileReference(
                file_reference::Message::OpenAndSelect {
                    context: u14(0),
                    file: open_file(file_reference::Format::Sf2, "b.sf2"),
                    selection: Selection::Instruments(selection),
                },
            )),
        );
    }

    /// CA-028: a selection of count `0` followed by `00 01 03 00 <bank> <flags>` maps the whole file at
    /// a bank offset.
    ///
    /// Spec: ca-028/1#1
    #[test]
    fn a_zero_count_selection_with_the_bank_offset_extension() {
        let selection = InstrumentSelection::from_bank_offset(BankOffset {
            bank: u14(0x0002),
            drum: true,
        });
        let message = file_reference::Message::OpenAndSelect {
            context: u14(1),
            file: open_file(file_reference::Format::Dls, "x"),
            selection: Selection::Instruments(selection),
        };
        let bytes = written(
            all_call(),
            Universal::NonRealTime(NonRealTime::FileReference(message)),
        );
        let tail = &bytes[bytes.len() - 9..];
        assert_eq!(tail, [0x00, 0x00, 0x01, 0x03, 0x00, 0x00, 0x02, 0x01, 0xF7]);
        assert_eq!(
            parse(&bytes),
            universal::Read::Universal(Addressed {
                device_id: all_call(),
                message: Universal::NonRealTime(NonRealTime::FileReference(message))
            })
        );
    }

    /// A message whose `<len>` is not what follows is malformed.
    ///
    /// Spec: ca-018/1#2
    #[test]
    fn a_length_that_is_not_the_remaining_bytes_is_malformed() {
        assert!(matches!(
            parse(&[0xF0, 0x7E, 0x7F, 0x0B, 0x04, 0x01, 0x00, 0x01, 0x00, 0xF7]),
            universal::Read::Malformed { .. }
        ));
    }

    /// CA-018's WAV select: bank, program, base, low, high and the fine tuning, LSB first.
    ///
    /// Spec: ca-018/wav#1
    #[test]
    fn a_wav_selection_is_read_for_the_wav_format() {
        let selection = WavSelection {
            destination_bank: u14(0),
            destination_program: u7(1),
            base_note: note(60),
            low_key: note(0),
            high_key: note(127),
            fine_tuning: u14(0x2000),
            volume: u7(0x7F),
        };
        let message = file_reference::Message::OpenAndSelect {
            context: u14(2),
            file: open_file(file_reference::Format::Wav, "w"),
            selection: Selection::Wav(selection),
        };
        let bytes = written(
            all_call(),
            Universal::NonRealTime(NonRealTime::FileReference(message)),
        );
        assert_eq!(
            bytes[bytes.len() - 10..],
            [0x00, 0x00, 0x01, 0x3C, 0x00, 0x7F, 0x00, 0x40, 0x7F, 0xF7]
        );
        assert_eq!(
            parse(&bytes),
            universal::Read::Universal(Addressed {
                device_id: all_call(),
                message: Universal::NonRealTime(NonRealTime::FileReference(message))
            })
        );
    }
}

/// A list the specification leaves unbounded is bounded by what the longest payload holds: the
/// message with every slot filled is written and read back, and a pair past it is refused.
mod longest_payload {
    use super::*;
    use tutti_universal_sysex::controller_destination_setting::MAX_DESTINATIONS;
    use tutti_universal_sysex::device_control::global_parameter_control::MAX_SLOT_PATH;
    use tutti_universal_sysex::file_reference::{MAX_INSTRUMENT_MAPS, MAX_URL_BYTES};
    use tutti_universal_sysex::key_based_instrument_control::MAX_CONTROLS;
    use tutti_universal_sysex::mobile_phone_control::{MAX_DATA_BYTES, MAX_FOLLOW_RANGES};
    use tutti_universal_sysex::universal::MAX_PAYLOAD;

    #[track_caller]
    fn round_trips(message: Universal) {
        let bytes = written(all_call(), message);
        assert!(bytes.len() <= MAX_PAYLOAD + 2);
        assert_eq!(
            parse(&bytes),
            universal::Read::Universal(Addressed {
                device_id: all_call(),
                message
            })
        );
    }

    /// Spec: ca-023/1#4
    #[test]
    fn key_based_pairs_fill_the_payload() {
        let control = key_based_instrument_control::Control {
            controller: key_based_instrument_control::ControllerNumber::NOTE_VOLUME,
            value: u7(0x40),
        };
        let mut message = key_based_instrument_control::Message::new(channel(0), note(0));
        for _ in 0..MAX_CONTROLS {
            message = message.with_control(control).unwrap();
        }
        round_trips(Universal::RealTime(RealTime::KeyBasedInstrumentControl(
            message,
        )));
        assert!(message.with_control(control).is_none());
    }

    /// Spec: ca-022/3#3
    #[test]
    fn controller_destination_pairs_fill_the_payload() {
        let device_id = Destination {
            parameter: MaybeReserved::Value(ControlledParameter::Pitch),
            range: u7(0x40),
        };
        let mut message = controller_destination_setting::Message::new(
            ControlSource::ControlChange(
                controller_destination_setting::ControllerNumber::new(0x10).unwrap(),
            ),
            channel(0),
        );
        for _ in 0..MAX_DESTINATIONS {
            message = message.with_destination(device_id).unwrap();
        }
        round_trips(Universal::RealTime(RealTime::ControllerDestinationSetting(
            message,
        )));
        assert!(message.with_destination(device_id).is_none());
    }

    /// `sw` is a seven-bit count, so a path has up to 127 entries; the pairs after it fill what
    /// the payload has left.
    ///
    /// Spec: ca-024/1#3
    #[test]
    fn a_global_parameter_path_and_pairs_fill_the_payload() {
        let mut path = SlotPath::top();
        for _ in 0..MAX_SLOT_PATH {
            path = path.with_slot(SlotNumber(u14(1))).unwrap();
        }
        assert!(path.with_slot(SlotNumber(u14(1))).is_none());
        let pair = global_parameter_control::Parameter {
            id: U28::new(1).unwrap(),
            value: U28::new(2).unwrap(),
        };
        let mut message = global_parameter_control::Message::new(
            path,
            ParameterIdWidth::new(1).unwrap(),
            ValueWidth::new(1).unwrap(),
        );
        // 7F, the device ID, 5 header bytes and 2 per path entry leave 256 bytes of 2-byte pairs.
        for _ in 0..(MAX_PAYLOAD - 2 - 5 - 2 * MAX_SLOT_PATH) / 2 {
            message = message.with_parameter(pair).unwrap();
        }
        round_trips(Universal::RealTime(RealTime::DeviceControl(
            device_control::Message::GlobalParameterControl(message),
        )));
        assert_eq!(
            message.with_parameter(pair),
            Err(global_parameter_control::Error::Full)
        );
    }

    /// Follow MIDI Channels takes a list of channel, low note, high note triples, or an empty
    /// list (RP-046 section 2.4).
    ///
    /// Spec: rp-046/3.4#2
    #[test]
    fn mobile_phone_lists_fill_the_payload() {
        let range = FollowRange {
            channel: channel(1),
            low_note: note(0),
            high_note: note(127),
        };
        let ranges = FollowRanges::new(&[range; MAX_FOLLOW_RANGES]).unwrap();
        assert!(FollowRanges::new(&[range; MAX_FOLLOW_RANGES + 1]).is_none());
        let follow = |ranges: &[FollowRange]| {
            written(
                all_call(),
                Universal::RealTime(RealTime::MobilePhoneControl(
                    mobile_phone_control::Message {
                        class: DeviceClassId::Standard(DeviceClass::Led),
                        index: u7(4),
                        command: mobile_phone_control::Command::FollowMidiChannels(
                            FollowRanges::new(ranges).unwrap(),
                        ),
                    },
                )),
            )
        };
        let head = [0xF0, 0x7F, 0x7F, 0x0C, 0x00, 0x03, 0x04, 0x05];
        assert_eq!(follow(&[]), [&head[..], &[0xF7]].concat());
        assert_eq!(
            follow(&[range, range]),
            [&head[..], &[1, 0, 127, 1, 0, 127, 0xF7]].concat()
        );
        round_trips(Universal::RealTime(RealTime::MobilePhoneControl(
            mobile_phone_control::Message {
                class: DeviceClassId::Manufacturer {
                    manufacturer: tutti_midi1::sysex::ManufacturerId::try_from([
                        u7(0),
                        u7(1),
                        u7(2),
                    ])
                    .unwrap(),
                    class: u7(3),
                },
                index: ALL_INSTANCES,
                command: mobile_phone_control::Command::FollowMidiChannels(ranges),
            },
        )));
        let data = mobile_phone_control::DataBytes::new(&[u7(5); MAX_DATA_BYTES]).unwrap();
        assert!(mobile_phone_control::DataBytes::new(&[u7(5); MAX_DATA_BYTES + 1]).is_none());
        round_trips(Universal::RealTime(RealTime::MobilePhoneControl(
            mobile_phone_control::Message {
                class: DeviceClassId::Manufacturer {
                    manufacturer: tutti_midi1::sysex::ManufacturerId::try_from([
                        u7(0),
                        u7(1),
                        u7(2),
                    ])
                    .unwrap(),
                    class: u7(3),
                },
                index: ALL_INSTANCES,
                command: mobile_phone_control::Command::Manufacturer {
                    manufacturer: tutti_midi1::sysex::ManufacturerId::try_from([
                        u7(0),
                        u7(1),
                        u7(2),
                    ])
                    .unwrap(),
                    data,
                },
            },
        )));
    }

    /// An Open File and Select Contents message with the longest URL and every map.
    ///
    /// Spec: ca-018/open#2
    #[test]
    fn a_selection_with_the_longest_url_fills_the_payload() {
        let map = InstrumentSelectMap {
            destination_bank: u14(1),
            destination_program: u7(2),
            source_bank: u14(3),
            source_program: u7(4),
            flags: MapFlags::default(),
            volume: u7(0x7F),
        };
        let mut selection = InstrumentSelection::using_file_mapping();
        for _ in 0..MAX_INSTRUMENT_MAPS {
            selection = selection.with_map(map).unwrap();
        }
        assert!(selection.with_map(map).is_none());
        round_trips(Universal::NonRealTime(NonRealTime::FileReference(
            file_reference::Message::OpenAndSelect {
                context: u14(1),
                file: OpenFile {
                    file_type: file_reference::FileType {
                        format: file_reference::Format::Dls,
                        lowercase: false,
                    },
                    url: file_reference::Url::new(&"a".repeat(MAX_URL_BYTES)).unwrap(),
                },
                selection: Selection::Instruments(selection),
            },
        )));
    }
}
