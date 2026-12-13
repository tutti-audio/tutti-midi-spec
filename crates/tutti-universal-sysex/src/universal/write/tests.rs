use super::*;
use crate::device_control;
use crate::file_dump;
use crate::general_information;
use crate::machine_control;
use crate::mtc;
use crate::mtc::cueing;
use crate::mtc::user_bits;
use crate::notation;
use crate::notation::BarNumber;
use crate::sample_dump;
use crate::show_control;
use crate::tuning;
use crate::universal::Read;
use crate::{DeviceId, Recipient, read};
use crate::{NonRealTime, RealTime};
use tutti_midi1::identity::SoftwareRevision;
use tutti_midi1::sysex::ManufacturerId;
use tutti_ump::sysex7;

/// A distinct index for each variant: the match is exhaustive here, so a
/// variant added to `Universal` fails to compile until it has a sample.
const fn index(message: &Universal) -> usize {
    match message {
        Universal::NonRealTime(NonRealTime::GeneralInformation(
            general_information::Message::IdentityRequest,
        )) => 0,
        Universal::NonRealTime(NonRealTime::GeneralInformation(
            general_information::Message::IdentityReply(_),
        )) => 1,
        Universal::NonRealTime(NonRealTime::GeneralMidi(_)) => 2,
        Universal::RealTime(RealTime::DeviceControl(device_control::Message::MasterVolume(_))) => 3,
        Universal::RealTime(RealTime::DeviceControl(device_control::Message::MasterBalance(_))) => {
            4
        }
        Universal::RealTime(RealTime::DeviceControl(
            device_control::Message::MasterFineTuning(_),
        )) => 5,
        Universal::RealTime(RealTime::DeviceControl(
            device_control::Message::MasterCoarseTuning(_),
        )) => 6,
        Universal::NonRealTime(NonRealTime::Tuning(_)) => 7,
        Universal::RealTime(RealTime::Tuning(_)) => 25,
        Universal::RealTime(RealTime::Mtc(mtc::Message::FullMessage(_))) => 8,
        Universal::RealTime(RealTime::MachineControl(_)) => 9,
        Universal::RealTime(RealTime::ShowControl(_)) => 10,
        Universal::NonRealTime(NonRealTime::SampleDump(_)) => 11,
        Universal::RealTime(RealTime::Notation(_)) => 12,
        Universal::NonRealTime(NonRealTime::MtcSetUp(_)) => 13,
        Universal::RealTime(RealTime::MtcCueing(_)) => 14,
        Universal::NonRealTime(NonRealTime::FileDump(_)) => 15,
        Universal::RealTime(RealTime::Mtc(mtc::Message::UserBits(_))) => 16,
        Universal::NonRealTime(NonRealTime::Dls(_)) => 17,
        Universal::NonRealTime(NonRealTime::FileReference(_)) => 18,
        Universal::NonRealTime(NonRealTime::VisualControl(_)) => 19,
        Universal::RealTime(RealTime::DeviceControl(
            device_control::Message::GlobalParameterControl(_),
        )) => 20,
        Universal::RealTime(RealTime::ControllerDestination(_)) => 21,
        Universal::RealTime(RealTime::KeyBasedControl(_)) => 22,
        Universal::RealTime(RealTime::ScalablePolyphony(_)) => 23,
        Universal::RealTime(RealTime::MobilePhone(_)) => 24,
    }
}

/// Every variant of `Universal` has a payload, and `read` gives back the
/// message it was written from, to each kind of recipient. The forms of
/// `tuning::Message` are read back one by one in the `write` module of
/// `tests/wire/universal.rs`; one sample of each nested kind is enough here.
///
/// Spec: m1/p.34#1
#[test]
fn every_universal_message_is_written_and_read_back() {
    let samples = [
        Universal::NonRealTime(NonRealTime::GeneralInformation(
            general_information::Message::IdentityRequest,
        )),
        Universal::NonRealTime(NonRealTime::GeneralInformation(
            general_information::Message::IdentityReply(DeviceIdentity {
                manufacturer: ManufacturerId::new([0x41, 0, 0]).unwrap(),
                family: [U7::new(1).unwrap(), U7::new(2).unwrap()],
                model: [U7::new(3).unwrap(), U7::new(4).unwrap()],
                revision: SoftwareRevision::from([
                    U7::new(5).unwrap(),
                    U7::new(6).unwrap(),
                    U7::new(7).unwrap(),
                    U7::new(8).unwrap(),
                ]),
            }),
        )),
        Universal::NonRealTime(NonRealTime::GeneralMidi(crate::gm::Mode::On)),
        Universal::NonRealTime(NonRealTime::GeneralMidi(crate::gm::Mode::Level2On)),
        Universal::RealTime(RealTime::DeviceControl(
            device_control::Message::MasterVolume(U14::new(0x1234).unwrap()),
        )),
        Universal::RealTime(RealTime::DeviceControl(
            device_control::Message::MasterBalance(U14::new(0x0102).unwrap()),
        )),
        Universal::RealTime(RealTime::DeviceControl(
            device_control::Message::MasterFineTuning(U14::new(0x2000).unwrap()),
        )),
        Universal::RealTime(RealTime::DeviceControl(
            device_control::Message::MasterCoarseTuning(U7::new(0x40).unwrap()),
        )),
        Universal::NonRealTime(NonRealTime::Tuning(tuning::NonRealTime::BulkDumpRequest {
            program: U7::new(3).unwrap(),
        })),
        Universal::RealTime(RealTime::Tuning(tuning::RealTime::NoteChange {
            program: U7::new(3).unwrap(),
            changes: tuning::KeyChanges::new(),
        })),
        Universal::RealTime(RealTime::Mtc(mtc::Message::FullMessage(
            mtc::TimeCode::new(
                mtc::Rate::Fps30,
                mtc::Labels {
                    hours: 1,
                    minutes: 2,
                    seconds: 3,
                    frames: 4,
                },
            )
            .unwrap(),
        ))),
        Universal::RealTime(RealTime::MachineControl(machine_control::Sequence::<
            machine_control::Command,
        >::stop())),
        Universal::RealTime(RealTime::ShowControl(
            show_control::Message::new(
                show_control::CommandFormat::Lighting,
                show_control::Command::Go(Some(show_control::Cue::new("5").unwrap())),
            )
            .unwrap(),
        )),
        Universal::NonRealTime(NonRealTime::SampleDump(sample_dump::Message::Request(
            U14::new(300).unwrap(),
        ))),
        Universal::RealTime(RealTime::Notation(notation::Message::BarNumber(
            BarNumber::Unknown,
        ))),
        Universal::NonRealTime(NonRealTime::MtcSetUp(cueing::SetUp {
            time: cueing::CueTime {
                time_code: mtc::TimeCode::new(
                    mtc::Rate::Fps25,
                    mtc::Labels {
                        hours: 1,
                        minutes: 2,
                        seconds: 3,
                        frames: 4,
                    },
                )
                .unwrap(),
                subframes: machine_control::Subframes::new(50).unwrap(),
            },
            action: cueing::Action::DeleteCuePoint(U14::new(9).unwrap()),
        })),
        Universal::RealTime(RealTime::MtcCueing(cueing::Message::SystemStop)),
        Universal::NonRealTime(NonRealTime::FileDump(file_dump::Message::Request(
            file_dump::Request {
                source: DeviceId::new(2).unwrap(),
                file_type: file_dump::Type::MIDI,
                name: file_dump::Name::new("a.mid").unwrap(),
            },
        ))),
        Universal::RealTime(RealTime::Mtc(mtc::Message::UserBits(
            user_bits::UserBits::from_characters(*b"TAKE"),
        ))),
        Universal::NonRealTime(NonRealTime::Dls(crate::dls::DlsControl::On)),
        Universal::NonRealTime(NonRealTime::FileReference(
            crate::file_reference::Message::Close {
                context: U14::new(5).unwrap(),
            },
        )),
        Universal::NonRealTime(NonRealTime::VisualControl(
            crate::visual_control::VisualControl::on(),
        )),
        Universal::RealTime(RealTime::DeviceControl(
            device_control::Message::GlobalParameterControl(
                crate::device_control::global_parameter::GlobalParameterControl::new(
                    crate::device_control::global_parameter::SlotPath::gm2_reverb(),
                    crate::device_control::global_parameter::ParameterWidth::new(1).unwrap(),
                    crate::device_control::global_parameter::ValueWidth::new(1).unwrap(),
                ),
            ),
        )),
        Universal::RealTime(RealTime::ControllerDestination(
            crate::controller_destination::ControllerDestination::new(
                crate::controller_destination::ControlSource::ChannelPressure,
                tutti_midi1::MidiChannel::new(0).unwrap(),
            ),
        )),
        Universal::RealTime(RealTime::KeyBasedControl(
            crate::key_based::KeyBasedControl::new(
                tutti_midi1::MidiChannel::new(9).unwrap(),
                tutti_midi1::channel_voice::NoteNumber::new(36).unwrap(),
            ),
        )),
        Universal::RealTime(RealTime::ScalablePolyphony(
            crate::scalable_polyphony::MipTable::new(),
        )),
        Universal::RealTime(RealTime::MobilePhone(
            crate::mobile_phone::MobilePhoneControl {
                class: crate::mobile_phone::PhoneClass::Standard(
                    tutti_ump::reserved::MaybeReserved::Value(
                        crate::mobile_phone::DeviceClass::Vibrator,
                    ),
                ),
                index: crate::mobile_phone::ALL_INSTANCES,
                command: crate::mobile_phone::PhoneCommand::On,
            },
        )),
    ];
    let mut seen = [false; 26];
    for message in samples {
        seen[index(&message)] = true;
        for destination in [
            Recipient::AllCall,
            Recipient::Device(DeviceId::new(5).unwrap()),
        ] {
            let payload = Addressed {
                destination,
                message,
            }
            .payload();
            let mut framed = alloc::vec![0xF0];
            framed.extend(payload.as_slice().iter().map(|b| b.get()));
            framed.push(0xF7);
            let read = read(sysex7::Message::try_from(&framed[..]).unwrap());
            assert_eq!(
                read,
                Read::Universal(Addressed {
                    destination,
                    message
                })
            );
        }
    }
    assert!(seen.iter().all(|&s| s), "a variant has no sample");
}
