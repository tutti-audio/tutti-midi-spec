//! The SP-MIDI Device 5-24 Note Profile for 3GPP (RP-035): Scalable Polyphony MIDI for the
//! phones of the Third Generation Partnership Project (3GPP), 5 to 24 notes.
//!
//! A device of the profile answers as General MIDI 2 does, so it is a
//! `receiver::Receiver` (feature `receiver`). What the profile adds is here, as tables a device
//! asks:
//!
//! - which messages the profile lists ([`is_listed`], [`is_listed_universal`]). A device ignores
//!   the others, so it asks before it reads one;
//! - which sound stands in for one the device lacks. Play the sound itself where you have it.
//!   For a General MIDI 2 sound of Bank Select LSB 01 to 09 that you lack, play the program of
//!   LSB 00. For a General MIDI 1 sound that you lack too, play the one of the minimum set that
//!   [`minimum_set_program`] or [`minimum_set_key`] names. The choice of stand-ins is the
//!   profile's example.
//!
//! A SoundFont or SFZ player whose bank misses a preset can use the same stand-ins.

use tutti_midi1::U7;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::parameter_number::Rpn;
use tutti_ump::midi2::ChannelVoice;
use tutti_universal_sysex::controller_destination_setting::ControlSource;
use tutti_universal_sysex::device_control::Message as DeviceControl;
use tutti_universal_sysex::{Universal, tuning, universal};

use crate::slot_path;

/// The program of the minimum set that stands in for General MIDI 1 program `program`.
///
/// Both count from 0, as a Program Change does. A program of the minimum set is its own
/// stand-in. Returns `None` for the sound effects, programs 120 to 127, which the profile leaves
/// to the maker (section 2.2.2).
///
/// # Examples
///
/// ```
/// use tutti_general_midi::profile_3gpp::minimum_set_program;
/// use tutti_midi1::U7;
///
/// // The Bright Acoustic Piano is played by the Acoustic Grand Piano.
/// assert_eq!(minimum_set_program(U7::new(1).unwrap()), U7::new(0));
/// assert_eq!(minimum_set_program(U7::new(127).unwrap()), None);
/// ```
#[must_use]
pub fn minimum_set_program(program: U7) -> Option<U7> {
    // Program numbers as the profile prints them, from 1.
    let number = match program.get() + 1 {
        1..=8 => 1,
        9..=16 | 46 | 47 | 99 | 109 => 12,
        17..=24 | 110 => 17,
        25..=32 | 105..=108 => 28,
        33..=40 => 34,
        41..=44 | 111 => 41,
        45 | 49..=52 => 49,
        57..=64 => 57,
        65..=72 | 112 => 67,
        73..=80 => 74,
        81..=88 => 82,
        53..=55 | 89..=98 | 100..=104 => 90,
        48 | 56 | 113..=119 => 115,
        _ => return None,
    };
    U7::new(number - 1)
}

/// The percussion key of the minimum set that stands in for `key`.
///
/// A key of the minimum set is its own stand-in. Returns `None` for a key that is no General
/// MIDI 1 percussion sound, below 35 or above 81.
///
/// # Examples
///
/// ```
/// use tutti_general_midi::profile_3gpp::minimum_set_key;
/// use tutti_midi1::channel_voice::NoteNumber;
///
/// // The Acoustic Snare is played by the Electric Snare.
/// assert_eq!(minimum_set_key(NoteNumber::new(38).unwrap()), NoteNumber::new(40));
/// ```
#[must_use]
pub fn minimum_set_key(key: NoteNumber) -> Option<NoteNumber> {
    let number = match key.get() {
        35 | 36 => 36,
        38 | 40 => 40,
        42 | 44 | 71 | 80 => 42,
        41 | 43 | 45 | 47 => 45,
        46 | 55 | 58 | 72 | 74 | 81 => 46,
        49 | 57 => 49,
        48 | 50 => 50,
        51..=53 | 59 => 51,
        39 | 54 => 54,
        60 | 62 | 65 | 78 => 62,
        61 | 63 | 64 | 66 | 79 => 64,
        69 | 70 | 73 => 70,
        37 | 56 | 67 | 68 | 75..=77 => 75,
        _ => return None,
    };
    NoteNumber::new(number)
}

/// Whether the profile lists `message`, as one it requires or one a device may answer.
///
/// # Examples
///
/// ```
/// use tutti_general_midi::profile_3gpp::is_listed;
/// use tutti_ump::midi2::{ChannelVoice, ControlValue};
///
/// assert!(is_listed(&ChannelVoice::ChannelPressure(ControlValue::MAX)));
/// let pressure = ChannelVoice::PolyPressure {
///     note: tutti_midi1::channel_voice::NoteNumber::new(60).unwrap(),
///     value: ControlValue::MAX,
/// };
/// assert!(!is_listed(&pressure));
/// ```
#[must_use]
pub fn is_listed(message: &ChannelVoice) -> bool {
    match *message {
        ChannelVoice::NoteOn { .. }
        | ChannelVoice::NoteOff { .. }
        | ChannelVoice::ProgramChange { .. }
        | ChannelVoice::ChannelPressure(_)
        | ChannelVoice::PitchBend(_) => true,
        ChannelVoice::ControlChange { controller, .. } => is_listed_controller(controller),
        ChannelVoice::RegisteredController { controller, .. } => matches!(
            controller,
            Rpn::PITCH_BEND_SENSITIVITY
                | Rpn::CHANNEL_FINE_TUNING
                | Rpn::CHANNEL_COARSE_TUNING
                | Rpn::MODULATION_DEPTH_RANGE
                | Rpn::NULL
        ),
        _ => false,
    }
}

fn is_listed_controller(controller: ControllerNumber) -> bool {
    matches!(
        controller.get(),
        0 | 1
            | 5..=7
            | 10
            | 11
            | 32
            | 38
            | 64..=67
            | 71..=78
            | 91
            | 93
            | 100
            | 101
            | 120
            | 121
            | 123..=127
    )
}

/// Whether the profile lists the Universal System Exclusive `message`, as one it requires or one
/// a device may answer.
///
/// Of the MIDI Tuning Standard it lists the one byte Scale/Octave Tuning alone, and of the
/// Controller Destination Setting the sources Channel Pressure and Control Change.
///
/// # Examples
///
/// ```
/// use tutti_general_midi::profile_3gpp::is_listed_universal;
/// use tutti_universal_sysex::{Universal, gm, universal};
///
/// let on = universal::NonRealTime::GeneralMidi(gm::Mode::Level2SystemOn);
/// assert!(is_listed_universal(&Universal::NonRealTime(on)));
/// ```
#[must_use]
pub fn is_listed_universal(message: &Universal) -> bool {
    match message {
        Universal::NonRealTime(universal::NonRealTime::GeneralMidi(_)) => true,
        Universal::NonRealTime(universal::NonRealTime::MidiTuningStandard(message)) => {
            matches!(message, tuning::NonRealTime::ScaleOctaveTuning1Byte(_))
        }
        Universal::RealTime(message) => match message {
            universal::RealTime::DeviceControl(message) => match message {
                DeviceControl::MasterVolume(_)
                | DeviceControl::MasterFineTuning(_)
                | DeviceControl::MasterCoarseTuning(_) => true,
                DeviceControl::GlobalParameterControl(message) => {
                    message.slot_path == slot_path::reverb()
                        || message.slot_path == slot_path::chorus()
                }
                _ => false,
            },
            universal::RealTime::ControllerDestinationSetting(message) => {
                message.source != ControlSource::PolyKeyPressure
            }
            universal::RealTime::MidiTuningStandard(message) => {
                matches!(message, tuning::RealTime::ScaleOctaveTuning1Byte(_))
            }
            universal::RealTime::KeyBasedInstrumentControl(_)
            | universal::RealTime::ScalablePolyphony(_) => true,
            _ => false,
        },
        Universal::NonRealTime(_) => false,
    }
}
