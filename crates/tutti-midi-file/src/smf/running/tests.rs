use super::RunningStatus;

/// SMF 1.0 section 3: a byte with its top bit set is a status; one without it
/// is data of the running status, and with none running it is no event.
/// Spec: smf/track-chunks
#[test]
fn a_data_byte_takes_the_running_status() {
    let running = RunningStatus::after_channel(0x93);
    assert_eq!(running.status_of(0x3C), Some(0x93));
    assert_eq!(running.status_of(0x80), Some(0x80));
    assert_eq!(RunningStatus::CANCELLED.status_of(0x3C), None);
}

/// SMF 1.0 section 3: a status equal to the running one is left out, a
/// different one is written and runs from then on.
/// Spec: smf/track-chunks
#[test]
fn a_status_equal_to_the_running_one_is_left_out() {
    let (bytes, running) = RunningStatus::CANCELLED.elide(&[0x90, 0x3C, 0x40]);
    assert_eq!(bytes, [0x90, 0x3C, 0x40]);
    let (bytes, running) = running.elide(&[0x90, 0x3E, 0x40]);
    assert_eq!(bytes, [0x3E, 0x40]);
    let (bytes, _) = running.elide(&[0x80, 0x3E, 0x40]);
    assert_eq!(bytes, [0x80, 0x3E, 0x40]);
}
