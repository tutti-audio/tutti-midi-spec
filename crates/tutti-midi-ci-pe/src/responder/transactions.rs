use super::*;
use crate::resource;
use crate::store;
use alloc::vec;
use alloc::vec::Vec;
use tutti_midi_ci::message as ci_message;
use tutti_midi_ci::property_exchange as ci_property_exchange;
use tutti_midi_ci::property_exchange;

impl Responder {
    /// What an Initiator says about a transaction of ours: a reply under Flow Control
    /// or a Subscription message.
    pub(super) fn on_signal(
        &mut self,
        store: &mut store::Store,
        peer: Muid,
        transaction: ci_property_exchange::Transaction,
        signal: Signal,
        now: Instant,
        out: &mut impl Extend<Action>,
    ) {
        let id = signal.request_id();
        match transaction {
            ci_property_exchange::Transaction::Get => {
                let Some(at) = self
                    .streams
                    .iter()
                    .position(|s| s.peer == peer && s.id == id)
                else {
                    return;
                };
                match signal {
                    Signal::TimeoutWait { wait, .. } => {
                        self.streams[at].wait = wait.extended(self.streams[at].wait);
                    }
                    Signal::SendNextChunks { chunk, .. } => {
                        let s = &mut self.streams[at];
                        // An ACK of an earlier chunk is a repeat.
                        if usize::from(chunk.get()) != s.sent {
                            return;
                        }
                        if s.sent >= s.chunks.len() {
                            self.streams.remove(at);
                            return;
                        }
                        let next = s.chunks[s.sent].clone();
                        s.sent += 1;
                        s.resends = 0;
                        s.wait = now.checked_add(TIMEOUT);
                        self.send_chunks(peer, MessageKind::GET_REPLY, vec![next], out);
                    }
                    Signal::ResendMostRecentChunk { .. } => {
                        if self.streams[at].resends < MAX_RESENDS {
                            self.resend(at, now, out);
                        } else {
                            self.streams.remove(at);
                            let terminate = Signal::Terminate {
                                request_id: id,
                                ended_by: Role::Responder,
                            };
                            out.extend([self.signal(peer, MessageKind::GET_INQUIRY, terminate)]);
                        }
                    }
                    Signal::Terminate { .. }
                    | Signal::OutOfSequence { .. }
                    | Signal::Malformed { .. }
                    | Signal::TimeoutHasOccurred { .. } => {
                        self.streams.remove(at);
                    }
                }
            }
            ci_property_exchange::Transaction::Subscription => {
                let Some(at) = self
                    .outgoing
                    .iter()
                    .position(|o| o.peer == peer && o.id == id)
                else {
                    return;
                };
                match signal {
                    Signal::TimeoutWait { wait, .. } => {
                        self.outgoing[at].wait = wait.extended(self.outgoing[at].wait);
                    }
                    Signal::SendNextChunks { .. } | Signal::ResendMostRecentChunk { .. } => {}
                    Signal::Terminate { .. }
                    | Signal::OutOfSequence { .. }
                    | Signal::Malformed { .. }
                    | Signal::TimeoutHasOccurred { .. } => {
                        let gone = self.outgoing.remove(at);
                        self.release(peer, gone.id);
                        self.drain(store, peer, now, out);
                    }
                }
            }
            ci_property_exchange::Transaction::Set => {
                // The Responder is the side that expects a Set's chunks: a Terminate
                // ends the reassembly, and the transaction is concluded with no reply.
                if matches!(signal, Signal::Terminate { .. }) {
                    self.reassembler.terminate(set_stream(peer, id));
                }
            }
        }
    }

    pub(super) fn on_chunk(
        &mut self,
        store: &mut store::Store,
        peer: Muid,
        kind: MessageKind,
        chunk: Chunk,
        now: Instant,
        out: &mut impl Extend<Action>,
    ) {
        let inquiry = [
            MessageKind::GET_INQUIRY,
            MessageKind::SET_INQUIRY,
            MessageKind::SUBSCRIPTION_INQUIRY,
            MessageKind::SUBSCRIPTION_REPLY,
        ];
        if !inquiry.contains(&kind) {
            return;
        }
        let request_id = chunk.request_id();
        match self
            .reassembler
            .push(peer, kind, chunk, FlowControl::Off, now)
        {
            Ok(chunk::Step::Pending { send }) => {
                if kind == MessageKind::SET_INQUIRY
                    && self.state_refused_midway(peer, request_id, out)
                {
                    return;
                }
                out.extend(send.map(|s| self.signal(peer, kind, s)));
            }
            Ok(chunk::Step::Complete { message, send }) => {
                out.extend(send.map(|s| self.signal(peer, kind, s)));
                self.complete(store, *message, now, out);
            }
            Ok(chunk::Step::Abandoned) => {}
            Err(refused) => out.extend(refused.send.map(|s| self.signal(peer, kind, s))),
        }
    }

    /// Asks the device about the body so far of a State being set, and ends the
    /// transfer with a Terminate Transaction NAK (M2-103 §12.1.1) when it refuses
    /// (M2-111 §3.3). Returns whether it did.
    pub(super) fn state_refused_midway(
        &mut self,
        peer: Muid,
        request_id: RequestId,
        out: &mut impl Extend<Action>,
    ) -> bool {
        let Some(device) = self.device.as_mut() else {
            return false;
        };
        let Some(kept) = self.reassembler.incomplete(set_stream(peer, request_id)) else {
            return false;
        };
        let header::Data::Request(request) = kept.header else {
            return false;
        };
        if resource::Resource::from_name(&request.resource) != Defined::State {
            return false;
        }
        let Some(id) = request
            .res_id
            .as_ref()
            .and_then(|r| StateId::new(r.as_str()))
        else {
            return false;
        };
        let prefix = match request.mutual_encoding.unwrap_or(Mutual::Ascii) {
            Mutual::Ascii => Some(kept.data.to_vec()),
            // The rest of a group waits for its chunk.
            Mutual::Mcoded7 => crate::encoding::mcoded7::decode_vec(
                tutti_midi1::sysex::eight_bit::whole_groups(kept.data),
            )
            .ok(),
            Mutual::ZlibMcoded7 => None,
        };
        let Some(prefix) = prefix else {
            return false;
        };
        if device.check(&id, Arrival::Prefix(&prefix)) != StateCheck::Invalid {
            return false;
        }
        self.reassembler.terminate(set_stream(peer, request_id));
        let terminate = Signal::Terminate {
            request_id,
            ended_by: Role::Responder,
        };
        out.extend([self.signal(peer, MessageKind::SET_INQUIRY, terminate)]);
        out.extend([Action::Event(Event::StateRefused {
            peer,
            state_id: id,
            refused_at: RefusedAt::Midway,
        })]);
        true
    }

    pub(super) fn signal(&self, peer: Muid, kind: MessageKind, signal: Signal) -> Action {
        Action::Send(signal.message(kind.transaction, self.header(), peer))
    }

    pub(super) fn complete(
        &mut self,
        store: &mut store::Store,
        received: chunk::DataSet,
        now: Instant,
        out: &mut impl Extend<Action>,
    ) {
        let (peer, kind, request_id) = (received.peer, received.kind, received.request_id);
        let answer = match (&received.header, kind) {
            (header::Data::Request(request), k) if k == MessageKind::GET_INQUIRY => {
                self.get(store, request)
            }
            (header::Data::Request(request), k) if k == MessageKind::SET_INQUIRY => {
                self.set(store, peer, request, &received.body, now, out)
            }
            (header::Data::Subscription(sub), k) if k == MessageKind::SUBSCRIPTION_INQUIRY => {
                self.subscription(store, peer, sub, out)
            }
            (header::Data::Reply(reply), k) if k == MessageKind::SUBSCRIPTION_REPLY => {
                self.update_replied(store, peer, request_id, reply, now, out);
                return;
            }
            _ => Err(refusal(
                status::Code::BadRequest,
                "not the header of this kind of message",
            )),
        };
        let reply_kind = MessageKind {
            transaction: kind.transaction,
            reply: true,
        };
        match answer {
            Ok(Handled::Reply(reply, body)) => {
                self.reply(peer, reply_kind, request_id, reply, &body, false, now, out);
            }
            Ok(Handled::Streamed(reply, body)) => {
                self.reply(peer, reply_kind, request_id, reply, &body, true, now, out);
            }
            Ok(Handled::Defer(target, wait)) => {
                out.extend([Action::Event(Event::TimeoutWait {
                    peer,
                    target: target.clone(),
                })]);
                let signal = Signal::TimeoutWait {
                    request_id,
                    wait,
                    chunk: None,
                };
                out.extend([self.signal(peer, kind, signal)]);
                self.deferred.push(Deferred {
                    received,
                    target,
                    wait,
                    renew: now.checked_add(wait.duration()),
                });
            }
            Err((status, why)) => {
                let mut reply = header::Reply::new(status);
                reply.message = header::Message::new(&why);
                self.reply(peer, reply_kind, request_id, reply, &[], false, now, out);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn reply(
        &mut self,
        peer: Muid,
        kind: MessageKind,
        id: RequestId,
        reply: header::Reply,
        body: &[u8],
        flow: bool,
        now: Instant,
        out: &mut impl Extend<Action>,
    ) {
        let Some(max) = self.peer(peer).map(|p| p.max_sysex) else {
            return;
        };
        let chunks = split_message(id, &header::Data::Reply(reply), body, max)
            .or_else(|_| split_message(id, &header::Data::Reply(too_large_reply()), &[], max));
        let Ok(chunks) = chunks else { return };
        if flow && let Some(first) = chunks.first().cloned() {
            self.streams.retain(|s| !(s.peer == peer && s.id == id));
            self.streams.push(Stream {
                peer,
                id,
                chunks,
                sent: 1,
                resends: 0,
                wait: now.checked_add(TIMEOUT),
            });
            self.send_chunks(peer, kind, vec![first], out);
        } else {
            self.send_chunks(peer, kind, chunks, out);
        }
    }

    pub(super) fn send_chunks(
        &self,
        peer: Muid,
        kind: MessageKind,
        chunks: Vec<Chunk>,
        out: &mut impl Extend<Action>,
    ) {
        for chunk in chunks {
            out.extend([Action::Send(ci_message::Message::PropertyExchange(
                property_exchange::Message::from_kind(kind, self.header(), peer, chunk),
            ))]);
        }
    }
}

/// The answer in place of a reply that does not fit what the peer can take (M2-103 §7.4).
fn too_large_reply() -> header::Reply {
    let mut reply = header::Reply::new(status::Code::PayloadTooLarge);
    reply.message = header::Message::new("the reply does not fit your message size");
    reply
}
