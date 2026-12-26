use super::*;
use crate::inquiry;
use alloc::vec::Vec;

impl Initiator {
    /// Starts `inquiry` as `operation`: the operation is kept before the actions that send it are
    /// mapped.
    pub(super) fn start(
        &mut self,
        inquiry: transaction::Inquiry,
        operation: Operation,
        now: Instant,
        out: &mut impl Extend<Action>,
    ) -> Result<(), transaction::Error> {
        let mut queue = core::mem::take(&mut self.queue);
        let started = self.transactions.send(inquiry, now, &mut queue);
        if let Ok(id) = started {
            self.operations.push((id, operation));
        }
        self.map(&mut queue, now, out);
        self.queue = queue;
        started.map(drop)
    }

    /// Reads a Resource. Returns the number that the matching [`Event::Get`] repeats.
    ///
    /// # Caching
    ///
    /// A reply may say it stays good for some time (`cacheTime`, M2-103 §7.4.3). Until then, the
    /// same request (Resource, entry and page) sends nothing and reports the saved data at once.
    ///
    /// A Subscription update of the Resource drops what is saved for it, every page. A successful
    /// change made from here does too, which the spec does not ask for: the saved data is the old
    /// data.
    ///
    /// # Errors
    ///
    /// - [`InquiryError::Refused`] if the device's entry does not allow it, or with
    ///   [`inquiry::RefusedError::NotPaginable`] for a page of a Resource that is no list.
    /// - [`InquiryError::Exchange`] if the request cannot be started.
    ///
    /// # Examples
    ///
    /// A change to a Resource the device does not list is refused before anything is sent:
    ///
    /// ```
    /// # use tutti_midi_ci::Muid;
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # use tutti_midi_ci::message::{Decoded, Message};
    /// # use tutti_midi_ci::property_exchange::{Capabilities, SimultaneousRequests};
    /// # use tutti_midi_ci_pe::chunk::{BufferLimit, MessageLimit, ReassemblyLimits};
    /// # use tutti_midi_ci_pe::encoding::BodyLimit;
    /// # use tutti_midi_ci_pe::property::Data;
    /// # use tutti_midi_ci_pe::resource::{Defined, resource_list};
    /// # use tutti_midi_ci_pe::{Responder, Store, responder, transaction};
    /// # use tutti_ump::Instant;
    /// # let (keyboard_muid, synth_muid) = (Muid::new(1).unwrap(), Muid::new(2).unwrap());
    /// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    /// # let capabilities = Capabilities::new(SimultaneousRequests::new(4).unwrap());
    /// # let reassembly = ReassemblyLimits {
    /// #     streams: MessageLimit::new(8).unwrap(),
    /// #     bytes: BufferLimit::new(1 << 16).unwrap(),
    /// # };
    /// # let body_limit = BodyLimit::new(1 << 16).unwrap();
    /// # let settings = transaction::Settings {
    /// #     capabilities,
    /// #     receivable_maximum_sysex_message_size: size,
    /// #     reassembly,
    /// #     body_limit,
    /// # };
    /// # let now = Instant::from_micros(0);
    /// # let device_info = r#"{"manufacturerId":[125,0,0],"familyId":[0,0],"modelId":[0,0],"versionId":[0,0,0,0],"manufacturer":"Acme","family":"Organs","model":"One","version":"1.0"}"#;
    /// # let device_info = tutti_midi_ci_pe::header::Json::try_from(device_info.as_bytes()).unwrap();
    /// # let Ok(tutti_midi_ci_pe::property::Data::DeviceInfo(device_info)) = tutti_midi_ci_pe::property::Data::decode(tutti_midi_ci_pe::resource::Defined::DeviceInfo, &device_info) else { panic!() };
    /// # let mut store = Store::new(device_info);
    /// # let entry = resource_list::Entry::standard(Defined::LocalOn).can_subscribe(true);
    /// # store.declare(entry.build().unwrap()).unwrap();
    /// # store.put(None, Data::LocalOn(true)).unwrap();
    /// # let mut synth = Responder::new(
    /// #     synth_muid,
    /// #     responder::Settings { capabilities, reassembly, body_limit, max_subscriptions: 1 },
    /// # );
    /// # synth.add_peer(keyboard_muid, size);
    /// # use tutti_midi_ci_pe::{Initiator, initiator, inquiry};
    /// # fn talk(
    /// #     keyboard: &mut Initiator,
    /// #     synth: &mut Responder,
    /// #     store: &mut Store,
    /// #     mut asks: Vec<initiator::Action>,
    /// #     mut tells: Vec<responder::Action>,
    /// # ) -> (Vec<initiator::Event>, Vec<responder::Event>) {
    /// #     let now = Instant::from_micros(0);
    /// #     let (mut heard, mut done) = (Vec::new(), Vec::new());
    /// #     while !asks.is_empty() || !tells.is_empty() {
    /// #         for action in std::mem::take(&mut asks) {
    /// #             match action {
    /// #                 initiator::Action::Send(m) => {
    /// #                     synth.on_message(store, &Decoded::Message(m), now, &mut tells)
    /// #                 }
    /// #                 initiator::Action::Event(e) => heard.push(*e),
    /// #                 _ => {}
    /// #             }
    /// #         }
    /// #         for action in std::mem::take(&mut tells) {
    /// #             match action {
    /// #                 responder::Action::Send(m) => {
    /// #                     keyboard.on_message(&Decoded::Message(m), now, &mut asks)
    /// #                 }
    /// #                 responder::Action::Event(e) => done.push(e),
    /// #                 _ => {}
    /// #             }
    /// #         }
    /// #     }
    /// #     (heard, done)
    /// # }
    /// # let mut out = Vec::new();
    /// # let mut keyboard = Initiator::new(keyboard_muid, synth_muid, settings, now, &mut out);
    /// # talk(&mut keyboard, &mut synth, &mut store, out, Vec::new());
    /// # let local_on = inquiry::Target::try_from(Defined::LocalOn).unwrap();
    /// let other = inquiry::Target::try_from(Defined::ChannelList).unwrap();
    /// let mut out = Vec::new();
    /// let refused = keyboard.get(&inquiry::Get::new(other), now, &mut out);
    /// assert!(matches!(refused, Err(initiator::InquiryError::Refused(_))));
    /// assert!(out.is_empty());
    /// ```
    pub fn get(
        &mut self,
        get: &inquiry::Get,
        now: Instant,
        out: &mut impl Extend<Action>,
    ) -> Result<InquiryId, InquiryError> {
        get.check_page_target()?;
        if let Some(entry) = self.entry(get.target().resource())? {
            get.check_get(&entry)?;
        }
        let inquiry = self.inquiry_id();
        self.cache.prune(now);
        if let Some(cached) = self.cache.fresh(get.target(), get.page(), now) {
            let got = event(Event::Get {
                inquiry,
                target: get.target().clone(),
                result: Ok(cached.data.clone()),
            });
            out.extend([got]);
            return Ok(inquiry);
        }
        let operation = Operation::Get {
            inquiry,
            target: get.target().clone(),
            page: get.page(),
            drops: self.cache.drops(),
        };
        self.start(transaction::Inquiry::Get(get.into()), operation, now, out)?;
        Ok(inquiry)
    }

    /// Reads a whole list Resource, in pages of `page_size` entries.
    ///
    /// If the device's entry does not allow paging, one request reads it all.
    ///
    /// The next page starts after the entries received, until `totalCount` of them have arrived. A
    /// reply without `totalCount`, or an empty page before the end, fails the inquiry.
    ///
    /// Each page is cached like a [`get`](Self::get): a page still good is not asked for again, and
    /// one with a `cacheTime` is kept for it (§7.4.3).
    ///
    /// # Errors
    ///
    /// Those of [`get`](Self::get), and [`inquiry::RefusedError::NotPaginable`] for a Resource that
    /// is no list.
    ///
    /// # Examples
    ///
    /// A Resource that is no list cannot be paged:
    ///
    /// ```
    /// # use tutti_midi_ci::Muid;
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # use tutti_midi_ci::message::{Decoded, Message};
    /// # use tutti_midi_ci::property_exchange::{Capabilities, SimultaneousRequests};
    /// # use tutti_midi_ci_pe::chunk::{BufferLimit, MessageLimit, ReassemblyLimits};
    /// # use tutti_midi_ci_pe::encoding::BodyLimit;
    /// # use tutti_midi_ci_pe::property::Data;
    /// # use tutti_midi_ci_pe::resource::{Defined, resource_list};
    /// # use tutti_midi_ci_pe::{Responder, Store, responder, transaction};
    /// # use tutti_ump::Instant;
    /// # let (keyboard_muid, synth_muid) = (Muid::new(1).unwrap(), Muid::new(2).unwrap());
    /// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    /// # let capabilities = Capabilities::new(SimultaneousRequests::new(4).unwrap());
    /// # let reassembly = ReassemblyLimits {
    /// #     streams: MessageLimit::new(8).unwrap(),
    /// #     bytes: BufferLimit::new(1 << 16).unwrap(),
    /// # };
    /// # let body_limit = BodyLimit::new(1 << 16).unwrap();
    /// # let settings = transaction::Settings {
    /// #     capabilities,
    /// #     receivable_maximum_sysex_message_size: size,
    /// #     reassembly,
    /// #     body_limit,
    /// # };
    /// # let now = Instant::from_micros(0);
    /// # let device_info = r#"{"manufacturerId":[125,0,0],"familyId":[0,0],"modelId":[0,0],"versionId":[0,0,0,0],"manufacturer":"Acme","family":"Organs","model":"One","version":"1.0"}"#;
    /// # let device_info = tutti_midi_ci_pe::header::Json::try_from(device_info.as_bytes()).unwrap();
    /// # let Ok(tutti_midi_ci_pe::property::Data::DeviceInfo(device_info)) = tutti_midi_ci_pe::property::Data::decode(tutti_midi_ci_pe::resource::Defined::DeviceInfo, &device_info) else { panic!() };
    /// # let mut store = Store::new(device_info);
    /// # let entry = resource_list::Entry::standard(Defined::LocalOn).can_subscribe(true);
    /// # store.declare(entry.build().unwrap()).unwrap();
    /// # store.put(None, Data::LocalOn(true)).unwrap();
    /// # let mut synth = Responder::new(
    /// #     synth_muid,
    /// #     responder::Settings { capabilities, reassembly, body_limit, max_subscriptions: 1 },
    /// # );
    /// # synth.add_peer(keyboard_muid, size);
    /// # use tutti_midi_ci_pe::{Initiator, initiator, inquiry};
    /// # fn talk(
    /// #     keyboard: &mut Initiator,
    /// #     synth: &mut Responder,
    /// #     store: &mut Store,
    /// #     mut asks: Vec<initiator::Action>,
    /// #     mut tells: Vec<responder::Action>,
    /// # ) -> (Vec<initiator::Event>, Vec<responder::Event>) {
    /// #     let now = Instant::from_micros(0);
    /// #     let (mut heard, mut done) = (Vec::new(), Vec::new());
    /// #     while !asks.is_empty() || !tells.is_empty() {
    /// #         for action in std::mem::take(&mut asks) {
    /// #             match action {
    /// #                 initiator::Action::Send(m) => {
    /// #                     synth.on_message(store, &Decoded::Message(m), now, &mut tells)
    /// #                 }
    /// #                 initiator::Action::Event(e) => heard.push(*e),
    /// #                 _ => {}
    /// #             }
    /// #         }
    /// #         for action in std::mem::take(&mut tells) {
    /// #             match action {
    /// #                 responder::Action::Send(m) => {
    /// #                     keyboard.on_message(&Decoded::Message(m), now, &mut asks)
    /// #                 }
    /// #                 responder::Action::Event(e) => done.push(e),
    /// #                 _ => {}
    /// #             }
    /// #         }
    /// #     }
    /// #     (heard, done)
    /// # }
    /// # let mut out = Vec::new();
    /// # let mut keyboard = Initiator::new(keyboard_muid, synth_muid, settings, now, &mut out);
    /// # talk(&mut keyboard, &mut synth, &mut store, out, Vec::new());
    /// # let local_on = inquiry::Target::try_from(Defined::LocalOn).unwrap();
    /// use core::num::NonZeroU32;
    ///
    /// let get = inquiry::Get::new(local_on);
    /// let mut out = Vec::new();
    /// let refused = keyboard.get_list(&get, NonZeroU32::new(10).unwrap(), now, &mut out);
    /// assert!(matches!(
    ///     refused,
    ///     Err(initiator::InquiryError::Refused(inquiry::RefusedError::NotPaginable(_)))
    /// ));
    /// ```
    pub fn get_list(
        &mut self,
        get: &inquiry::Get,
        page_size: NonZeroU32,
        now: Instant,
        out: &mut impl Extend<Action>,
    ) -> Result<InquiryId, InquiryError> {
        if !get.target().resource().is_list() {
            return Err(
                inquiry::RefusedError::NotPaginable(get.target().resource().clone()).into(),
            );
        }
        let paginates = self
            .entry(get.target().resource())?
            .is_some_and(|entry| entry.can_paginate());
        if !paginates {
            return self.get(get, now, out);
        }
        let page = header::Page {
            offset: 0,
            limit: page_size,
        };
        if let Some(entry) = self.entry(get.target().resource())? {
            get.clone().with_page(page).check_get(&entry)?;
        }
        let inquiry = self.inquiry_id();
        let walk = Walk {
            inquiry,
            target: get.target().clone(),
            encoding: get.encoding(),
            size: page_size,
            pages: Vec::new(),
            have: 0,
            requested: page,
            drops: 0,
        };
        self.cache.prune(now);
        self.walk_on(walk, now, out)?;
        Ok(inquiry)
    }

    /// Changes a Resource. Returns the number that the matching [`Event::Set`] repeats.
    ///
    /// # Errors
    ///
    /// As for [`get`](Self::get).
    ///
    /// # Examples
    ///
    /// Turning local control off:
    ///
    /// ```
    /// # use tutti_midi_ci::Muid;
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # use tutti_midi_ci::message::{Decoded, Message};
    /// # use tutti_midi_ci::property_exchange::{Capabilities, SimultaneousRequests};
    /// # use tutti_midi_ci_pe::chunk::{BufferLimit, MessageLimit, ReassemblyLimits};
    /// # use tutti_midi_ci_pe::encoding::BodyLimit;
    /// # use tutti_midi_ci_pe::property::Data;
    /// # use tutti_midi_ci_pe::resource::{Defined, resource_list};
    /// # use tutti_midi_ci_pe::{Responder, Store, responder, transaction};
    /// # use tutti_ump::Instant;
    /// # let (keyboard_muid, synth_muid) = (Muid::new(1).unwrap(), Muid::new(2).unwrap());
    /// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    /// # let capabilities = Capabilities::new(SimultaneousRequests::new(4).unwrap());
    /// # let reassembly = ReassemblyLimits {
    /// #     streams: MessageLimit::new(8).unwrap(),
    /// #     bytes: BufferLimit::new(1 << 16).unwrap(),
    /// # };
    /// # let body_limit = BodyLimit::new(1 << 16).unwrap();
    /// # let settings = transaction::Settings {
    /// #     capabilities,
    /// #     receivable_maximum_sysex_message_size: size,
    /// #     reassembly,
    /// #     body_limit,
    /// # };
    /// # let now = Instant::from_micros(0);
    /// # let device_info = r#"{"manufacturerId":[125,0,0],"familyId":[0,0],"modelId":[0,0],"versionId":[0,0,0,0],"manufacturer":"Acme","family":"Organs","model":"One","version":"1.0"}"#;
    /// # let device_info = tutti_midi_ci_pe::header::Json::try_from(device_info.as_bytes()).unwrap();
    /// # let Ok(tutti_midi_ci_pe::property::Data::DeviceInfo(device_info)) = tutti_midi_ci_pe::property::Data::decode(tutti_midi_ci_pe::resource::Defined::DeviceInfo, &device_info) else { panic!() };
    /// # let mut store = Store::new(device_info);
    /// # let entry = resource_list::Entry::standard(Defined::LocalOn).can_subscribe(true);
    /// # store.declare(entry.build().unwrap()).unwrap();
    /// # store.put(None, Data::LocalOn(true)).unwrap();
    /// # let mut synth = Responder::new(
    /// #     synth_muid,
    /// #     responder::Settings { capabilities, reassembly, body_limit, max_subscriptions: 1 },
    /// # );
    /// # synth.add_peer(keyboard_muid, size);
    /// # use tutti_midi_ci_pe::{Initiator, initiator, inquiry};
    /// # fn talk(
    /// #     keyboard: &mut Initiator,
    /// #     synth: &mut Responder,
    /// #     store: &mut Store,
    /// #     mut asks: Vec<initiator::Action>,
    /// #     mut tells: Vec<responder::Action>,
    /// # ) -> (Vec<initiator::Event>, Vec<responder::Event>) {
    /// #     let now = Instant::from_micros(0);
    /// #     let (mut heard, mut done) = (Vec::new(), Vec::new());
    /// #     while !asks.is_empty() || !tells.is_empty() {
    /// #         for action in std::mem::take(&mut asks) {
    /// #             match action {
    /// #                 initiator::Action::Send(m) => {
    /// #                     synth.on_message(store, &Decoded::Message(m), now, &mut tells)
    /// #                 }
    /// #                 initiator::Action::Event(e) => heard.push(*e),
    /// #                 _ => {}
    /// #             }
    /// #         }
    /// #         for action in std::mem::take(&mut tells) {
    /// #             match action {
    /// #                 responder::Action::Send(m) => {
    /// #                     keyboard.on_message(&Decoded::Message(m), now, &mut asks)
    /// #                 }
    /// #                 responder::Action::Event(e) => done.push(e),
    /// #                 _ => {}
    /// #             }
    /// #         }
    /// #     }
    /// #     (heard, done)
    /// # }
    /// # let mut out = Vec::new();
    /// # let mut keyboard = Initiator::new(keyboard_muid, synth_muid, settings, now, &mut out);
    /// # talk(&mut keyboard, &mut synth, &mut store, out, Vec::new());
    /// # let local_on = inquiry::Target::try_from(Defined::LocalOn).unwrap();
    /// let off = inquiry::Set::full(local_on.clone(), Data::LocalOn(false)).unwrap();
    /// let mut out = Vec::new();
    /// keyboard.set(&off, now, &mut out).unwrap();
    /// talk(&mut keyboard, &mut synth, &mut store, out, Vec::new());
    /// assert_eq!(store.get(&local_on), Some(&Data::LocalOn(false)));
    /// ```
    pub fn set(
        &mut self,
        set: &inquiry::Set,
        now: Instant,
        out: &mut impl Extend<Action>,
    ) -> Result<InquiryId, InquiryError> {
        let flow = match self.entry(set.target().resource())? {
            Some(entry) => {
                set.check(&entry)?;
                if entry.fc_on_set() {
                    FlowControl::On
                } else {
                    FlowControl::Off
                }
            }
            None => FlowControl::Off,
        };
        let (scope, media_type, body) = match set.body() {
            SetBody::Full(data) => {
                let (media_type, bytes) = data.to_wire();
                (Change::Full(()), media_type, bytes)
            }
            SetBody::Partial(update) => (Change::Partial(()), None, update.to_json().encode()),
        };
        let inquiry = self.inquiry_id();
        let operation = Operation::Set {
            inquiry,
            target: set.target().clone(),
        };
        let pe_set = transaction::Set {
            resource: set.target().resource().into(),
            res_id: set.target().res_id().cloned(),
            scope,
            mutual_encoding: set.encoding(),
            flow_control: flow,
            media_type,
            body,
        };
        self.start(transaction::Inquiry::Set(pe_set), operation, now, out)?;
        Ok(inquiry)
    }

    /// Asks to be told when a Resource changes.
    ///
    /// Once the Subscription starts the data is read and kept, and every change is an
    /// [`Event::Updated`].
    ///
    /// # Errors
    ///
    /// As for [`get`](Self::get), and [`inquiry::RefusedError::CannotSubscribe`] if the entry does
    /// not allow subscribing.
    ///
    /// # Examples
    ///
    /// The synth changes its own setting, and the keyboard hears of it:
    ///
    /// ```
    /// # use tutti_midi_ci::Muid;
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # use tutti_midi_ci::message::{Decoded, Message};
    /// # use tutti_midi_ci::property_exchange::{Capabilities, SimultaneousRequests};
    /// # use tutti_midi_ci_pe::chunk::{BufferLimit, MessageLimit, ReassemblyLimits};
    /// # use tutti_midi_ci_pe::encoding::BodyLimit;
    /// # use tutti_midi_ci_pe::property::Data;
    /// # use tutti_midi_ci_pe::resource::{Defined, resource_list};
    /// # use tutti_midi_ci_pe::{Responder, Store, responder, transaction};
    /// # use tutti_ump::Instant;
    /// # let (keyboard_muid, synth_muid) = (Muid::new(1).unwrap(), Muid::new(2).unwrap());
    /// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    /// # let capabilities = Capabilities::new(SimultaneousRequests::new(4).unwrap());
    /// # let reassembly = ReassemblyLimits {
    /// #     streams: MessageLimit::new(8).unwrap(),
    /// #     bytes: BufferLimit::new(1 << 16).unwrap(),
    /// # };
    /// # let body_limit = BodyLimit::new(1 << 16).unwrap();
    /// # let settings = transaction::Settings {
    /// #     capabilities,
    /// #     receivable_maximum_sysex_message_size: size,
    /// #     reassembly,
    /// #     body_limit,
    /// # };
    /// # let now = Instant::from_micros(0);
    /// # let device_info = r#"{"manufacturerId":[125,0,0],"familyId":[0,0],"modelId":[0,0],"versionId":[0,0,0,0],"manufacturer":"Acme","family":"Organs","model":"One","version":"1.0"}"#;
    /// # let device_info = tutti_midi_ci_pe::header::Json::try_from(device_info.as_bytes()).unwrap();
    /// # let Ok(tutti_midi_ci_pe::property::Data::DeviceInfo(device_info)) = tutti_midi_ci_pe::property::Data::decode(tutti_midi_ci_pe::resource::Defined::DeviceInfo, &device_info) else { panic!() };
    /// # let mut store = Store::new(device_info);
    /// # let entry = resource_list::Entry::standard(Defined::LocalOn).can_subscribe(true);
    /// # store.declare(entry.build().unwrap()).unwrap();
    /// # store.put(None, Data::LocalOn(true)).unwrap();
    /// # let mut synth = Responder::new(
    /// #     synth_muid,
    /// #     responder::Settings { capabilities, reassembly, body_limit, max_subscriptions: 1 },
    /// # );
    /// # synth.add_peer(keyboard_muid, size);
    /// # use tutti_midi_ci_pe::{Initiator, initiator, inquiry};
    /// # fn talk(
    /// #     keyboard: &mut Initiator,
    /// #     synth: &mut Responder,
    /// #     store: &mut Store,
    /// #     mut asks: Vec<initiator::Action>,
    /// #     mut tells: Vec<responder::Action>,
    /// # ) -> (Vec<initiator::Event>, Vec<responder::Event>) {
    /// #     let now = Instant::from_micros(0);
    /// #     let (mut heard, mut done) = (Vec::new(), Vec::new());
    /// #     while !asks.is_empty() || !tells.is_empty() {
    /// #         for action in std::mem::take(&mut asks) {
    /// #             match action {
    /// #                 initiator::Action::Send(m) => {
    /// #                     synth.on_message(store, &Decoded::Message(m), now, &mut tells)
    /// #                 }
    /// #                 initiator::Action::Event(e) => heard.push(*e),
    /// #                 _ => {}
    /// #             }
    /// #         }
    /// #         for action in std::mem::take(&mut tells) {
    /// #             match action {
    /// #                 responder::Action::Send(m) => {
    /// #                     keyboard.on_message(&Decoded::Message(m), now, &mut asks)
    /// #                 }
    /// #                 responder::Action::Event(e) => done.push(e),
    /// #                 _ => {}
    /// #             }
    /// #         }
    /// #     }
    /// #     (heard, done)
    /// # }
    /// # let mut out = Vec::new();
    /// # let mut keyboard = Initiator::new(keyboard_muid, synth_muid, settings, now, &mut out);
    /// # talk(&mut keyboard, &mut synth, &mut store, out, Vec::new());
    /// # let local_on = inquiry::Target::try_from(Defined::LocalOn).unwrap();
    /// let mut out = Vec::new();
    /// keyboard.subscribe(&inquiry::Get::new(local_on.clone()), now, &mut out).unwrap();
    /// talk(&mut keyboard, &mut synth, &mut store, out, Vec::new());
    ///
    /// let mut tells = Vec::new();
    /// synth.full(&mut store, &local_on, Data::LocalOn(false), now, &mut tells).unwrap();
    /// let (heard, _) = talk(&mut keyboard, &mut synth, &mut store, Vec::new(), tells);
    /// assert!(heard.iter().any(|e| matches!(
    ///     e,
    ///     initiator::Event::Updated { data: Data::LocalOn(false), .. }
    /// )));
    /// ```
    pub fn subscribe(
        &mut self,
        get: &inquiry::Get,
        now: Instant,
        out: &mut impl Extend<Action>,
    ) -> Result<InquiryId, InquiryError> {
        get.check_page_target()?;
        if let Some(entry) = self.entry(get.target().resource())? {
            get.check_subscribe(&entry)?;
        }
        let inquiry = self.inquiry_id();
        let operation = Operation::Subscribe {
            inquiry,
            target: get.target().clone(),
        };
        self.start(
            transaction::Inquiry::Subscribe(get.into()),
            operation,
            now,
            out,
        )?;
        Ok(inquiry)
    }

    /// Ends a Subscription. Its data is dropped at once.
    ///
    /// # Errors
    ///
    /// [`InquiryError::NoSubscription`] if none with that Id is active.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_ci::Muid;
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # use tutti_midi_ci::message::{Decoded, Message};
    /// # use tutti_midi_ci::property_exchange::{Capabilities, SimultaneousRequests};
    /// # use tutti_midi_ci_pe::chunk::{BufferLimit, MessageLimit, ReassemblyLimits};
    /// # use tutti_midi_ci_pe::encoding::BodyLimit;
    /// # use tutti_midi_ci_pe::property::Data;
    /// # use tutti_midi_ci_pe::resource::{Defined, resource_list};
    /// # use tutti_midi_ci_pe::{Responder, Store, responder, transaction};
    /// # use tutti_ump::Instant;
    /// # let (keyboard_muid, synth_muid) = (Muid::new(1).unwrap(), Muid::new(2).unwrap());
    /// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    /// # let capabilities = Capabilities::new(SimultaneousRequests::new(4).unwrap());
    /// # let reassembly = ReassemblyLimits {
    /// #     streams: MessageLimit::new(8).unwrap(),
    /// #     bytes: BufferLimit::new(1 << 16).unwrap(),
    /// # };
    /// # let body_limit = BodyLimit::new(1 << 16).unwrap();
    /// # let settings = transaction::Settings {
    /// #     capabilities,
    /// #     receivable_maximum_sysex_message_size: size,
    /// #     reassembly,
    /// #     body_limit,
    /// # };
    /// # let now = Instant::from_micros(0);
    /// # let device_info = r#"{"manufacturerId":[125,0,0],"familyId":[0,0],"modelId":[0,0],"versionId":[0,0,0,0],"manufacturer":"Acme","family":"Organs","model":"One","version":"1.0"}"#;
    /// # let device_info = tutti_midi_ci_pe::header::Json::try_from(device_info.as_bytes()).unwrap();
    /// # let Ok(tutti_midi_ci_pe::property::Data::DeviceInfo(device_info)) = tutti_midi_ci_pe::property::Data::decode(tutti_midi_ci_pe::resource::Defined::DeviceInfo, &device_info) else { panic!() };
    /// # let mut store = Store::new(device_info);
    /// # let entry = resource_list::Entry::standard(Defined::LocalOn).can_subscribe(true);
    /// # store.declare(entry.build().unwrap()).unwrap();
    /// # store.put(None, Data::LocalOn(true)).unwrap();
    /// # let mut synth = Responder::new(
    /// #     synth_muid,
    /// #     responder::Settings { capabilities, reassembly, body_limit, max_subscriptions: 1 },
    /// # );
    /// # synth.add_peer(keyboard_muid, size);
    /// # use tutti_midi_ci_pe::{Initiator, initiator, inquiry};
    /// # fn talk(
    /// #     keyboard: &mut Initiator,
    /// #     synth: &mut Responder,
    /// #     store: &mut Store,
    /// #     mut asks: Vec<initiator::Action>,
    /// #     mut tells: Vec<responder::Action>,
    /// # ) -> (Vec<initiator::Event>, Vec<responder::Event>) {
    /// #     let now = Instant::from_micros(0);
    /// #     let (mut heard, mut done) = (Vec::new(), Vec::new());
    /// #     while !asks.is_empty() || !tells.is_empty() {
    /// #         for action in std::mem::take(&mut asks) {
    /// #             match action {
    /// #                 initiator::Action::Send(m) => {
    /// #                     synth.on_message(store, &Decoded::Message(m), now, &mut tells)
    /// #                 }
    /// #                 initiator::Action::Event(e) => heard.push(*e),
    /// #                 _ => {}
    /// #             }
    /// #         }
    /// #         for action in std::mem::take(&mut tells) {
    /// #             match action {
    /// #                 responder::Action::Send(m) => {
    /// #                     keyboard.on_message(&Decoded::Message(m), now, &mut asks)
    /// #                 }
    /// #                 responder::Action::Event(e) => done.push(e),
    /// #                 _ => {}
    /// #             }
    /// #         }
    /// #     }
    /// #     (heard, done)
    /// # }
    /// # let mut out = Vec::new();
    /// # let mut keyboard = Initiator::new(keyboard_muid, synth_muid, settings, now, &mut out);
    /// # talk(&mut keyboard, &mut synth, &mut store, out, Vec::new());
    /// # let local_on = inquiry::Target::try_from(Defined::LocalOn).unwrap();
    /// let mut out = Vec::new();
    /// keyboard.subscribe(&inquiry::Get::new(local_on), now, &mut out).unwrap();
    /// talk(&mut keyboard, &mut synth, &mut store, out, Vec::new());
    /// let id = keyboard.subscriptions().next().unwrap().0.clone();
    ///
    /// let mut out = Vec::new();
    /// keyboard.unsubscribe(&id, now, &mut out).unwrap();
    /// assert_eq!(keyboard.subscriptions().count(), 0);
    /// // A second time there is nothing to end.
    /// assert!(keyboard.unsubscribe(&id, now, &mut out).is_err());
    /// ```
    pub fn unsubscribe(
        &mut self,
        id: &SubscribeId,
        now: Instant,
        out: &mut impl Extend<Action>,
    ) -> Result<InquiryId, InquiryError> {
        let at = self
            .subs
            .iter()
            .position(|s| s.id == *id)
            .ok_or_else(|| InquiryError::NoSubscription(id.clone()))?;
        let inquiry = self.inquiry_id();
        let operation = Operation::Unsubscribe {
            inquiry,
            subscribe_id: id.clone(),
        };
        self.start(
            transaction::Inquiry::Unsubscribe(id.clone()),
            operation,
            now,
            out,
        )?;
        self.subs.remove(at);
        Ok(inquiry)
    }
}
