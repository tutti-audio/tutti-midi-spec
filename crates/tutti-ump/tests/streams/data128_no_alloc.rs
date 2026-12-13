//! `tutti_ump::sysex8::Assembler`, `Assembler` and their packet writers allocate
//! nothing once built.

use assert_no_alloc::assert_no_alloc;
use tutti_ump::mixed_data_set::{Assembler, ChunkUmps, Identity, MfrId, MixedDataSet};
use tutti_ump::sysex8;

use tutti_midi1::data_types::U4;
use tutti_midi1::sysex::ManufacturerId;
use tutti_ump::MidiGroup;
use tutti_ump::assembler::Step;

#[test]
fn sysex8_split_and_assemble_allocate_nothing() {
    let data = [0xAB; 100];
    let mut assembler = sysex8::Assembler::new(vec![0; 128], 128, 1).unwrap();
    let mut done = 0;
    assert_no_alloc(|| {
        for ump in sysex8::Packets::new(MidiGroup::MIN, sysex8::StreamId::new(0), &data) {
            if let Step::Complete(m) = assembler.push(ump) {
                done += m.payload.len();
            }
        }
    });
    assert_eq!(done, 100);
}

#[test]
fn mixed_data_split_and_assemble_allocate_nothing() {
    let data = [0xAB; 100];
    let mut assembler = Assembler::new(vec![0; 128], 128, 1).unwrap();
    let mut done = 0;
    assert_no_alloc(|| {
        let set = MixedDataSet {
            group: MidiGroup::new(0).unwrap(),
            mds_id: U4::new(1).unwrap(),
            identity: Identity {
                manufacturer: MfrId::from(ManufacturerId::NON_COMMERCIAL),
                device: 0,
                sub_id_1: 0,
                sub_id_2: 0,
            },
            data: &data,
        };
        for ump in set.packets(ChunkUmps::new(2).unwrap()).unwrap() {
            if let Step::Complete(s) = assembler.push(ump) {
                done += s.data.len();
            }
        }
    });
    assert_eq!(done, 100);
}
