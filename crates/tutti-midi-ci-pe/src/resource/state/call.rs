use super::{Entry, SavedState, StateDeviceError, StateSize};
use crate::initiator;
use crate::inquiry;
use crate::resource::resource_list;
use core::num::NonZeroU32;
use tutti_ump::Instant;

use tutti_midi1::device_inquiry::IdentityReply;

use crate::chunk::FlowControl;
use crate::encoding::BodyLimit;

use crate::initiator::InquiryError;
use crate::initiator::InquiryId;
use crate::resource::Defined;

/// Why [`Initiator::get_state`](crate::Initiator::get_state) sent nothing (M2-111 §3).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[non_exhaustive]
pub enum GetStateError {
    /// The StateList says the state is bigger than the limit you gave.
    #[error("the state is {} bytes, past the limit of {}", .size.get(), .limit.get())]
    TooLarge {
        /// The size the list entry gives.
        size: StateSize,
        /// Your limit.
        limit: BodyLimit,
    },
    /// The Get cannot be made.
    #[error(transparent)]
    Inquiry(#[from] InquiryError),
}

/// Why a saved state cannot be restored (M2-111 §3).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[non_exhaustive]
pub enum RestoreError {
    /// The state belongs to another device.
    #[error(transparent)]
    WrongDevice(#[from] StateDeviceError),
    /// The Set cannot be made.
    #[error(transparent)]
    Inquiry(#[from] InquiryError),
}

impl initiator::Initiator {
    fn state_get(&self, target: inquiry::Target) -> inquiry::Get {
        let encoding = self.preferred_encoding(target.resource());
        let get = inquiry::Get::new(target).with_mutual_encoding(encoding);
        let flows = self
            .resource_list()
            .and_then(|l| l.entry(get.target().resource()))
            .is_some_and(resource_list::Entry::fc_on_get);
        if flows {
            get.with_flow_control(FlowControl::On)
        } else {
            get
        }
    }

    /// Asks the device for the list of its states.
    ///
    /// The answer is an [`initiator::Event::Get`] with a
    /// [`property::Data::StateList`](crate::property::Data::StateList). The list is asked for in
    /// pages of `page_size` if the device pages it. See [`get_state`](Self::get_state) for an
    /// example.
    ///
    /// # Errors
    ///
    /// As for [`get_list`](Self::get_list).
    pub fn list_states(
        &mut self,
        page_size: NonZeroU32,
        now: Instant,
        out: &mut impl Extend<crate::initiator::Action>,
    ) -> Result<InquiryId, InquiryError> {
        let target = inquiry::Target::state_list();
        let get = self.state_get(target);
        self.get_list(&get, page_size, now, out)
    }

    /// Asks the device for the state that `entry` of the StateList names.
    ///
    /// The answer is an [`initiator::Event::Get`] with a
    /// [`property::Data::State`](crate::property::Data::State). If the data grows past `limit`
    /// while it arrives, the Responder is told to stop. The answer is then a
    /// [`TransactionError::TooLarge`](crate::transaction::TransactionError::TooLarge) failure
    /// (M2-111 §3.2).
    ///
    /// Flow Control is used when the ResourceList entry of `State` asks for it.
    ///
    /// # Errors
    ///
    /// Returns [`GetStateError::TooLarge`] before sending anything if `entry` gives a size past
    /// `limit`, and [`GetStateError::Inquiry`] as for [`get`](Self::get).
    ///
    /// # Examples
    ///
    /// A keyboard saves a synth's state and puts it back. The hidden code is the same stand-in
    /// cable as in the [crate example](crate#quick-start):
    ///
    /// ```
    /// # use core::num::NonZeroU32;
    /// # use tutti_midi_ci::Muid;
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # use tutti_midi_ci::message::{Decoded, Message};
    /// # use tutti_midi_ci::property_exchange::{Capabilities, SimultaneousRequests};
    /// # use tutti_midi_ci_pe::chunk::{BufferLimit, MessageLimit, ReassemblyLimits};
    /// # use tutti_midi_ci_pe::encoding::BodyLimit;
    /// # use tutti_midi_ci_pe::property::{Data, Text};
    /// # use tutti_midi_ci_pe::resource::state::{Body, Entry, SavedState, StateId};
    /// # use tutti_midi_ci_pe::{Initiator, Responder, Store, initiator, responder, transaction};
    /// # use tutti_midi1::sysex::ManufacturerId;
    /// # use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
    /// # use tutti_midi1::{U7, U14};
    /// # use tutti_ump::Instant;
    /// #
    /// # fn talk(
    /// #     keyboard: &mut Initiator,
    /// #     synth: &mut Responder,
    /// #     store: &mut Store,
    /// #     mut from_keyboard: Vec<initiator::Action>,
    /// # ) -> Vec<initiator::Event> {
    /// #     let now = Instant::from_micros(0);
    /// #     let mut heard = Vec::new();
    /// #     while !from_keyboard.is_empty() {
    /// #         let mut from_synth: Vec<responder::Action> = Vec::new();
    /// #         for action in from_keyboard.drain(..) {
    /// #             match action {
    /// #                 initiator::Action::Send(message) => {
    /// #                     synth.on_message(store, &Decoded::Message(message), now, &mut from_synth)
    /// #                 }
    /// #                 initiator::Action::Event(event) => heard.push(*event),
    /// #                 _ => {}
    /// #             }
    /// #         }
    /// #         for action in from_synth {
    /// #             if let responder::Action::Send(message) = action {
    /// #                 keyboard.on_message(&Decoded::Message(message), now, &mut from_keyboard);
    /// #             }
    /// #         }
    /// #     }
    /// #     heard
    /// # }
    /// #
    /// # let (keyboard_muid, synth_muid) = (Muid::new(1).unwrap(), Muid::new(2).unwrap());
    /// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    /// # let capabilities = Capabilities::new(SimultaneousRequests::new(4).unwrap());
    /// # let reassembly = ReassemblyLimits {
    /// #     streams: MessageLimit::new(8).unwrap(),
    /// #     bytes: BufferLimit::new(1 << 16).unwrap(),
    /// # };
    /// # let body_limit = BodyLimit::new(1 << 16).unwrap();
    /// # let mut synth = Responder::new(
    /// #     synth_muid,
    /// #     responder::Settings { capabilities, reassembly, body_limit, max_subscriptions: 16 },
    /// # );
    /// # synth.add_peer(keyboard_muid, size);
    /// # let now = Instant::from_micros(0);
    /// # let mut out = Vec::new();
    /// # let mut keyboard = Initiator::new(
    /// #     keyboard_muid,
    /// #     synth_muid,
    /// #     transaction::Settings {
    /// #         capabilities,
    /// #         receivable_maximum_sysex_message_size: size,
    /// #         reassembly,
    /// #         body_limit,
    /// #     },
    /// #     now,
    /// #     &mut out,
    /// # );
    /// # let zero = U7::new(0).unwrap();
    /// # let identity = IdentityReply {
    /// #     manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
    /// #     family_code: U14::from_le_bytes([0, 0]).unwrap(),
    /// #     family_member_code: U14::from_le_bytes([48, 0]).unwrap(),
    /// #     software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
    /// # };
    /// // The synth offers one state, three bytes long.
    /// # let device_info = r#"{"manufacturerId":[125,0,0],"familyId":[0,0],"modelId":[0,0],"versionId":[0,0,0,0],"manufacturer":"Acme","family":"Organs","model":"One","version":"1.0"}"#;
    /// # let device_info = tutti_midi_ci_pe::header::Json::try_from(device_info.as_bytes()).unwrap();
    /// # let Ok(tutti_midi_ci_pe::property::Data::DeviceInfo(device_info)) = tutti_midi_ci_pe::property::Data::decode(tutti_midi_ci_pe::resource::Defined::DeviceInfo, &device_info) else { panic!() };
    /// let mut store = Store::new(device_info);
    /// store.declare_states();
    /// let entry = Entry::new(StateId::FULL_STATE, Text::new("Everything").unwrap());
    /// store.put_state(entry, Body::octet_stream(vec![1, 2, 3])).unwrap();
    /// # talk(&mut keyboard, &mut synth, &mut store, out);
    ///
    /// // "Which states do you have?"
    /// let mut out = Vec::new();
    /// keyboard.list_states(NonZeroU32::new(16).unwrap(), now, &mut out).unwrap();
    /// let heard = talk(&mut keyboard, &mut synth, &mut store, out);
    /// let [initiator::Event::Get { result: Ok(Data::StateList(list)), .. }] = &heard[..] else {
    ///     panic!("no list: {heard:?}");
    /// };
    /// let entry = list.entry(&StateId::FULL_STATE).unwrap();
    ///
    /// // A limit below its size sends nothing.
    /// let mut out = Vec::new();
    /// let small = BodyLimit::new(2).unwrap();
    /// assert!(keyboard.get_state(entry, small, now, &mut out).is_err());
    /// assert!(out.is_empty());
    ///
    /// // "Send me that one."
    /// keyboard.get_state(entry, body_limit, now, &mut out).unwrap();
    /// let heard = talk(&mut keyboard, &mut synth, &mut store, out);
    /// let [initiator::Event::Get { result: Ok(Data::State(body)), .. }] = &heard[..] else {
    ///     panic!("no state: {heard:?}");
    /// };
    /// assert_eq!(body.to_wire().1, [1, 2, 3]);
    ///
    /// // Later: "take it back".
    /// let saved = SavedState::new(identity, StateId::FULL_STATE, body.clone());
    /// let mut out = Vec::new();
    /// keyboard.restore_state(&saved, &identity, now, &mut out).unwrap();
    /// let heard = talk(&mut keyboard, &mut synth, &mut store, out);
    /// assert!(matches!(&heard[..], [initiator::Event::Set { result: Ok(_), .. }]));
    /// ```
    pub fn get_state(
        &mut self,
        entry: &Entry,
        limit: BodyLimit,
        now: Instant,
        out: &mut impl Extend<crate::initiator::Action>,
    ) -> Result<InquiryId, GetStateError> {
        if let Some(size) = entry.size
            && size.get() > limit.get() as u64
        {
            return Err(GetStateError::TooLarge { size, limit });
        }
        let target = inquiry::Target::entry(Defined::State, entry.state_id.resource_id())
            .map_err(InquiryError::from)?;
        let get = self.state_get(target).with_body_limit(limit);
        Ok(self.get(&get, now, out)?)
    }

    /// Sends a saved state back to the device.
    ///
    /// `peer` is the identity of the device you are talking to, from Discovery or `DeviceInfo`. See
    /// [`get_state`](Self::get_state) for an example.
    ///
    /// # Errors
    ///
    /// Returns [`RestoreError::WrongDevice`] before sending anything if `peer` is not the device
    /// the state came from, and [`RestoreError::Inquiry`] as for [`set`](Self::set).
    pub fn restore_state(
        &mut self,
        saved: &SavedState,
        peer: &IdentityReply,
        now: Instant,
        out: &mut impl Extend<crate::initiator::Action>,
    ) -> Result<InquiryId, RestoreError> {
        let set = saved
            .restore(peer)?
            .with_mutual_encoding(self.preferred_encoding(&Defined::State));
        Ok(self.set(&set, now, out)?)
    }
}

impl From<inquiry::RefusedError> for RestoreError {
    fn from(refused: inquiry::RefusedError) -> Self {
        Self::Inquiry(refused.into())
    }
}
