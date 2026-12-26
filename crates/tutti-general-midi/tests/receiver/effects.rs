//! The Reverb's and Chorus's parameters, set by Global Parameter Control.

use tutti_general_midi::{chorus, reverb, slot_path};
use tutti_midi1::data_types::U28;
use tutti_universal_sysex::device_control::global_parameter_control::{
    Message as GlobalParameters, Parameter, ParameterIdWidth, SlotPath, ValueWidth,
};

use super::*;

/// A Global Parameter Control of `pairs` of `(pp, vv)` to `slot_path`, one byte each.
pub(super) fn global_parameters(slot_path: SlotPath, pairs: &[(u8, u8)]) -> Universal {
    let width = (
        ParameterIdWidth::new(1).unwrap(),
        ValueWidth::new(1).unwrap(),
    );
    let message = pairs.iter().fold(
        GlobalParameters::new(slot_path, width.0, width.1),
        |message, &(id, value)| {
            let parameter = Parameter {
                id: U28::new(id.into()).unwrap(),
                value: U28::new(value.into()).unwrap(),
            };
            message.with_parameter(parameter).unwrap()
        },
    );
    device_message(device_control::Message::GlobalParameterControl(message))
}

/// GM2 sections 4.4 and 4.5: Large Hall and Chorus 3 at first; a type select sets the type's
/// own parameters, the one selected too, and a parameter then moves alone. A pair no table
/// defines is ignored (CA-024), as is another slot. System On returns the initial status.
///
/// Spec: gm2/rx/effect-parameters, ca-024/rx/global-parameter-control
#[test]
fn global_parameter_control_sets_the_reverb_and_the_chorus() {
    let mut rig = Rig::new(config());
    let reverbed = |rig: &Rig| {
        let reverb = rig.receiver.reverb();
        (reverb.reverb_type, reverb.time.get())
    };
    let chorused = |rig: &Rig| rig.receiver.chorus();
    assert_eq!(reverbed(&rig), (reverb::Type::LargeHall, 64));
    assert_eq!(chorused(&rig).chorus_type, chorus::Type::Chorus3);

    let reverb = slot_path::reverb();
    rig.universal(ALL, global_parameters(reverb, &[(1, 100)]));
    assert_eq!(reverbed(&rig), (reverb::Type::LargeHall, 100));
    rig.universal(ALL, global_parameters(reverb, &[(0, 8)]));
    assert_eq!(reverbed(&rig), (reverb::Type::Plate, 50));
    rig.universal(ALL, global_parameters(reverb, &[(0, 0), (1, 3)]));
    assert_eq!(reverbed(&rig), (reverb::Type::SmallRoom, 3));
    rig.universal(OWN, global_parameters(reverb, &[(0, 0)]));
    assert_eq!(reverbed(&rig), (reverb::Type::SmallRoom, 44), "reselected");
    rig.universal(ALL, global_parameters(reverb, &[(0, 5), (2, 9), (1, 20)]));
    assert_eq!(reverbed(&rig), (reverb::Type::SmallRoom, 20));

    let path = slot_path::chorus();
    let moved = [(0, 5), (1, 10), (2, 11), (3, 12), (4, 13)];
    rig.universal(ALL, global_parameters(path, &moved));
    let now = chorused(&rig);
    assert_eq!(now.chorus_type, chorus::Type::Flanger);
    assert_eq!(
        [
            now.mod_rate,
            now.mod_depth,
            now.feedback,
            now.send_to_reverb
        ]
        .map(U7::get),
        [10, 11, 12, 13]
    );
    rig.universal(ALL, global_parameters(SlotPath::top(), &[(0, 0)]));
    assert_eq!(chorused(&rig), now, "another slot");
    assert_eq!(reverbed(&rig), (reverb::Type::SmallRoom, 20));

    rig.universal(ALL, general_midi(gm::Mode::Level2SystemOn));
    assert_eq!(rig.receiver.reverb(), reverb::Parameters::default());
    assert_eq!(rig.receiver.chorus(), chorus::Parameters::default());
}
