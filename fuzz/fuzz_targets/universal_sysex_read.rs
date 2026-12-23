#![no_main]
//! Any 7-bit payload given to `read` must not panic, and a Universal message it reads
//! writes a payload that reads back as the same message.

use libfuzzer_sys::fuzz_target;
use tutti_ump::sysex7;
use tutti_universal_sysex::read;
use tutti_universal_sysex::Read;

fuzz_target!(|bytes: &[u8]| {
    let payload: Vec<u8> = bytes.iter().map(|byte| byte & 0x7F).collect();
    let payload = sysex7::Payload::try_from(&payload[..]).unwrap();
    if let Read::Universal(addressed) = read(payload) {
        let written: Vec<u8> = addressed.payload().as_slice().iter().map(|byte| byte.get()).collect();
        let again = sysex7::Payload::try_from(&written[..]).unwrap();
        assert_eq!(read(again), Read::Universal(addressed));
    }
});
