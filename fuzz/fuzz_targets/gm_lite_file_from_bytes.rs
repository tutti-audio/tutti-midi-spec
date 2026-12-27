//! Any bytes given to `gm_lite::File::from_bytes` must not panic, and the file it reads writes
//! bytes that read back as the same file.

#![no_main]

use libfuzzer_sys::fuzz_target;
use tutti_midi_file::Smf;
use tutti_midi_file::smf::gm_lite;

fuzz_target!(|bytes: &[u8]| {
    if let Ok(lite) = gm_lite::File::from_bytes(bytes) {
        let file = lite.as_smf();
        let again =
            Smf::from_bytes(&file.to_bytes()).expect("the bytes of a file it wrote read back");
        assert_eq!(&again, file);
    }
});
