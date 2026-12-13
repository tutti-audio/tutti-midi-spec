#![no_main]
//! Any bytes given to `Clip::from_bytes` must not panic, and a file it reads writes bytes
//! that read back as the same file.

use libfuzzer_sys::fuzz_target;
use tutti_midi_file::Clip;

fuzz_target!(|bytes: &[u8]| {
    if let Ok(file) = Clip::from_bytes(bytes) {
        let again =
            Clip::from_bytes(&file.to_bytes()).expect("the bytes of a file it wrote read back");
        assert_eq!(again, file);
    }
});
