//! The allocation count the docs promise: `message::Message::encode_into` into a reserved buffer allocates nothing. A counting allocator counts what the thread under
//! test allocates, so the tests of this binary do not disturb one another.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use tutti_midi_ci::profile_configuration;

use tutti_midi_ci::{Muid, header::Header, message};

thread_local! {
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

struct Counting;

// SAFETY: every call forwards to `System` unchanged; the count is a thread-local `Cell` that
// needs no allocation to touch.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = ALLOCATIONS.try_with(|n| n.set(n.get() + 1));
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let _ = ALLOCATIONS.try_with(|n| n.set(n.get() + 1));
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// How many allocations `work` makes on this thread.
fn allocations_in<T>(work: impl FnOnce() -> T) -> (T, usize) {
    let before = ALLOCATIONS.with(Cell::get);
    let out = work();
    (out, ALLOCATIONS.with(Cell::get) - before)
}

/// The documented promise of `message::Message::encode_into`: into a collection with the room, it
/// allocates nothing.
#[test]
fn a_message_encoded_into_a_reserved_buffer_allocates_nothing() {
    let message = message::Message::ProfileConfiguration(profile_configuration::Message::Inquiry(
        profile_configuration::Inquiry {
            header: Header::new(Muid::new(0x0100_0002).unwrap()),
            destination: Muid::new(0x0100_0001).unwrap(),
        },
    ));
    let mut out = Vec::with_capacity(64);
    let ((), allocations) = allocations_in(|| message.encode_into(&mut out));
    assert_eq!(allocations, 0);
    // M2-101 §5.2.1: the preamble is 13 bytes and the inquiry adds none.
    assert_eq!(out.len(), 13);
    assert!(out.iter().all(|&b| b < 0x80));
}

/// The documented promise of `ReportResponder`: a report, from the accepted inquiry to the End,
/// allocates nothing, aborted or not.
#[cfg(feature = "receiver")]
#[test]
fn a_message_report_allocates_nothing() {
    use core::num::NonZeroUsize;
    use tutti_midi_ci::device::Device;
    use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    use tutti_midi_ci::header::DeviceId;
    use tutti_midi_ci::process_inquiry::{
        Abort, MessageDataControl, ReportResponder, ReportScope, ReportSources,
    };
    use tutti_midi_ci::tutti_midi_receiver::{
        ChannelSettings, Config, Receiver, ReportState, midi1::receiver as midi1_receiver,
    };
    use tutti_midi1::channel_voice::NoteNumber;
    use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
    use tutti_midi1::sysex::ManufacturerId;
    use tutti_midi1::{MidiChannel, U7, U14};
    use tutti_ump::midi2::{ChannelVoice, Velocity};
    use tutti_ump::stream::Protocol;
    use tutti_ump::{Group, Instant};

    let zero = U7::MIN;
    let identity = IdentityReply {
        manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
        family_code: U14::MIN,
        family_member_code: U14::MIN,
        software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
    };
    let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    let mut muid = 100;
    let device = Device::builder(identity, size, 8).start(
        move || {
            muid += 1;
            muid
        },
        Instant::from_micros(0),
        &mut Vec::new(),
    );
    let config = Config::new(
        midi1_receiver::Config::new(NonZeroUsize::new(8).unwrap()),
        ChannelSettings::DEFAULT,
    );
    let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    let key = NoteNumber::new(60).unwrap();
    let on = ChannelVoice::note_on(key, Velocity::new(0x8000));
    receiver.receive(MidiChannel::MIN, on, 1, |_| None);
    let mut state = ReportState::new(config);
    receiver.report_state_into(&mut state).unwrap();
    let sources = ReportSources::new(&ChannelSettings::DEFAULT).with_group(
        Group::MIN,
        &state,
        [MidiChannel::MIN].into_iter().collect(),
    );
    let scope = ReportScope::from_wire(DeviceId::FunctionBlock, 0x07, 0x3F, 0x1F).unwrap();
    let peer = Muid::new(0x42).unwrap();
    let mut responder = ReportResponder::new(Protocol::Midi1);

    let (items, allocations) = allocations_in(|| {
        let mut items = 0;
        for abort_after in [usize::MAX, 4] {
            responder
                .begin(
                    &device,
                    peer,
                    MessageDataControl::Full,
                    scope,
                    Group::MIN,
                    &sources,
                )
                .unwrap();
            let mut sent = 0;
            while responder.next_item(&sources).is_some() {
                sent += 1;
                if sent == abort_after {
                    responder.abort(Abort::Retry);
                }
            }
            items += sent;
        }
        items
    });
    assert_eq!(allocations, 0);
    // A full report has a Note Off for each of the 127 keys that are not active.
    assert!(items > 127, "{items}");
}
