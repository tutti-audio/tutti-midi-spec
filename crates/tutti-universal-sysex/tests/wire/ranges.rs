//! The Identity Request is M1's.

use tutti_ump::sysex7;
use tutti_universal_sysex::general_information::IDENTITY_REQUEST;

/// M1 p.40's Identity Request to every device is `F0 7E 7F 06 01 F7`.
///
/// Spec: m1/p.40#4
#[test]
fn the_identity_request_is_m1s() {
    let framed = [0xF0, 0x7E, 0x7F, 0x06, 0x01, 0xF7];
    let request = sysex7::Message::try_from(&framed[..]).unwrap();
    assert_eq!(request.payload().bytes(), IDENTITY_REQUEST);
}
