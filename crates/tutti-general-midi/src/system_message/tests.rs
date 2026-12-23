use super::*;

/// General MIDI 2 sections 4.9.1 to 4.9.3: `09 03` is GM2's initial status, `09 01` GM1's and
/// `09 02` the initialized mode.
#[test]
fn each_gm_system_message_names_its_status() {
    for (message, status) in [
        (gm::Mode::SystemOn, Status::Level1),
        (gm::Mode::Level2SystemOn, Status::Level2),
        (gm::Mode::SystemOff, Status::Initialized),
    ] {
        assert_eq!(Status::from_mode(message), status, "{message:?}");
    }
}
