use tutti_midi_ci_pe::header;
#![no_main]
//! Any bytes given to the Header Data reader (`header::Data::try_from`) must not panic, and
//! Header Data it reads encodes to bytes that read back as the same Header Data.

use libfuzzer_sys::fuzz_target;
use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
use tutti_midi_ci_pe::header::Data;

fuzz_target!(|bytes: &[u8]| {
    if let Ok(data) = Data::try_from(bytes) {
        let largest = ReceivableMaximumSysExMessageSize::new(ReceivableMaximumSysExMessageSize::MAX).unwrap();
        if let Ok(written) = data.encode(largest) {
            assert_eq!(Data::try_from(&written[..]), Ok(data));
        }
    }
});
