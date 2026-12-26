use tutti_midi1::control_change::ControllerNumber;

use super::*;

#[test]
fn a_mode_message_is_the_control_change_of_120_to_127_but_122() {
    let numbers = Message::ALL.map(|m| m.controller().get());
    assert_eq!(numbers, [120, 121, 123, 124, 125, 126, 127]);
    for m in Message::ALL {
        assert_eq!(Message::from_controller(m.controller()), Some(m));
    }
    assert_eq!(
        Message::from_controller(ControllerNumber::LOCAL_CONTROL),
        None
    );
    assert_eq!(
        Message::from_controller(ControllerNumber::CHANNEL_VOLUME),
        None
    );
}
