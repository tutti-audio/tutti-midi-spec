//! The Identity Request and the Identity Reply that answers it (M1 p.40).

use tutti_midi1::device_inquiry::IdentityReply;
use tutti_universal_sysex::DeviceId;
use tutti_universal_sysex::general_information::Message as Information;

use super::*;

fn ask(rig: &mut Rig, to: Recipient) -> Option<Addressed> {
    let request = Information::IdentityRequest;
    rig.receiver.receive_universal(Addressed {
        device_id: to,
        message: Universal::NonRealTime(universal::NonRealTime::GeneralInformation(request)),
    })
}

/// Spec: m1/rx/identity-request
#[test]
fn a_device_with_an_identity_answers_a_request_for_it() {
    let own = DeviceId::new(5).unwrap();
    let identity = IdentityReply::MIDI2_NON_COMMERCIAL;
    let mut rig = Rig::new(config(poly(16)).with_device(own).with_identity(identity));
    let reply = Addressed {
        device_id: Recipient::Device(own),
        message: Universal::NonRealTime(universal::NonRealTime::GeneralInformation(
            Information::IdentityReply(identity),
        )),
    };
    assert_eq!(ask(&mut rig, Recipient::Device(own)), Some(reply));
    assert_eq!(ask(&mut rig, Recipient::AllCall), Some(reply));
    let other = Recipient::Device(DeviceId::new(6).unwrap());
    assert_eq!(ask(&mut rig, other), None);
    let mut silent = Rig::new(config(poly(16)).with_device(own));
    assert_eq!(ask(&mut silent, Recipient::AllCall), None);
}
