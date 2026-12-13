//! The MTC Cueing writer: an [`SetUp`] or an [`Message`] as the bytes after the Universal
//! header, the inverse of the reader field for field.

use crate::universal;
use tutti_midi1::U7;

use super::{AdditionalInformation, Event, Message, SetUp, SetUpTime, SetUpType, Special};

/// The set-up type (sub-ID#2) of an event.
const fn event_type(event: &Event) -> u8 {
    match event {
        Event::PunchIn(_) => 0x01,
        Event::PunchOut(_) => 0x02,
        Event::EventStart(_) => 0x05,
        Event::EventStop(_) => 0x06,
        Event::EventStartWithAdditionalInformation(..) => 0x07,
        Event::EventStopWithAdditionalInformation(..) => 0x08,
        Event::CuePoint(_) => 0x0B,
        Event::CuePointWithAdditionalInformation(..) => 0x0C,
        Event::EventName(..) => 0x0E,
    }
}

impl universal::Payload {
    /// `04 st hr mn sc fr ff sl sm info?`.
    pub(crate) fn put_mtc_set_up(&mut self, message: &SetUp) {
        self.put_all([0x04]);
        match &message.action {
            SetUpType::Special(special) => {
                self.put_all([0x00]);
                self.put_cue_time(&message.time);
                self.put_special(*special);
            }
            SetUpType::Event(event) => {
                self.put_all([event_type(event)]);
                self.put_cue_time(&message.time);
                self.put_event_data(event);
            }
            SetUpType::DeletePunchIn(number) => self.put_delete(0x03, &message.time, *number),
            SetUpType::DeletePunchOut(number) => self.put_delete(0x04, &message.time, *number),
            SetUpType::DeleteEventStart(number) => {
                self.put_delete(0x09, &message.time, *number);
            }
            SetUpType::DeleteEventStop(number) => {
                self.put_delete(0x0A, &message.time, *number);
            }
            SetUpType::DeleteCuePoint(number) => self.put_delete(0x0D, &message.time, *number),
        }
    }

    /// `05 st sl sm info?`.
    pub(crate) fn put_mtc_cueing(&mut self, message: &Message) {
        self.put_all([0x05]);
        match message {
            Message::SystemStop => {
                self.put_all([0x00]);
                self.put_special(Special::SystemStop);
            }
            Message::Event(event) => {
                self.put_all([event_type(event)]);
                self.put_event_data(event);
            }
        }
    }

    fn put_cue_time(&mut self, time: &SetUpTime) {
        let timecode = time.time_code.timecode();
        self.put_u7s([
            time.time_code.hours_byte(),
            U7::masked(timecode.minutes()),
            U7::masked(timecode.seconds()),
            U7::masked(timecode.frames()),
            U7::masked(time.fractional_frames.get()),
        ]);
    }

    fn put_delete(&mut self, st: u8, time: &SetUpTime, number: tutti_midi1::U14) {
        self.put_all([st]);
        self.put_cue_time(time);
        self.put_u14_lsb_first(number);
    }

    /// `sl sm` of a Special: the code and zero.
    fn put_special(&mut self, special: Special) {
        self.put_u7s([U7::masked(special.get()), U7::MIN]);
    }

    /// The event number and, for the types that have it, the additional information.
    fn put_event_data(&mut self, event: &Event) {
        let (number, info): (_, Option<&AdditionalInformation>) = match event {
            Event::PunchIn(number)
            | Event::PunchOut(number)
            | Event::EventStart(number)
            | Event::EventStop(number)
            | Event::CuePoint(number) => (*number, None),
            Event::EventStartWithAdditionalInformation(number, info)
            | Event::EventStopWithAdditionalInformation(number, info)
            | Event::CuePointWithAdditionalInformation(number, info)
            | Event::EventName(number, info) => (*number, Some(info)),
        };
        self.put_u14_lsb_first(number);
        if let Some(info) = info {
            self.put_u7s(info.nibbles().iter().map(|nibble| U7::masked(nibble.get())));
        }
    }
}
