use super::*;
use tutti_midi_ci::{management, property_exchange};

impl ResourceResponder {
    /// What an Initiator says about a transaction of ours: a reply under Flow Control
    /// or a Subscription message.
    pub(super) fn on_signal(
        &mut self,
        store: &mut ResourceStore,
        peer: Muid,
        transaction: PeTransaction,
        signal: PeSignal,
        now: Instant,
        out: &mut impl Extend<ResponderAction>,
    ) {
        let id = signal.request_id();
        match transaction {
            PeTransaction::Get => {
                let Some(at) = self
                    .streams
                    .iter()
                    .position(|s| s.peer == peer && s.id == id)
                else {
                    return;
                };
                match signal {
                    PeSignal::TimeoutWait { wait, .. } => {
                        self.streams[at].wait = wait.extended(self.streams[at].wait);
                    }
                    PeSignal::SendNext { chunk, .. } => {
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
                        s.wait = now.checked_add(PE_TIMEOUT);
                        self.send_chunks(peer, PeMessageKind::GET_REPLY, vec![next], out);
                    }
                    PeSignal::Resend { .. } => {
                        if self.streams[at].resends < MAX_RESENDS {
                            self.resend(at, now, out);
                        } else {
                            self.streams.remove(at);
                            let terminate = PeSignal::Terminate {
                                request_id: id,
                                by: PeTerminator::Responder,
                            };
                            out.extend([self.signal(peer, PeMessageKind::GET_INQUIRY, terminate)]);
                        }
                    }
                    PeSignal::Terminate { .. }
                    | PeSignal::OutOfSequence { .. }
                    | PeSignal::Malformed { .. }
                    | PeSignal::TimedOut { .. } => {
                        self.streams.remove(at);
                    }
                }
            }
            PeTransaction::Subscription => {
                let Some(at) = self
                    .outgoing
                    .iter()
                    .position(|o| o.peer == peer && o.id == id)
                else {
                    return;
                };
                match signal {
                    PeSignal::TimeoutWait { wait, .. } => {
                        self.outgoing[at].wait = wait.extended(self.outgoing[at].wait);
                    }
                    PeSignal::SendNext { .. } | PeSignal::Resend { .. } => {}
                    PeSignal::Terminate { .. }
                    | PeSignal::OutOfSequence { .. }
                    | PeSignal::Malformed { .. }
                    | PeSignal::TimedOut { .. } => {
                        let gone = self.outgoing.remove(at);
                        self.release(peer, gone.id);
                        self.drain(store, peer, now, out);
                    }
                }
            }
            PeTransaction::Set => {
                // The Responder is the side that expects a Set's chunks: a Terminate
                // ends the reassembly, and the transaction is concluded with no reply.
                if matches!(signal, PeSignal::Terminate { .. }) {
                    self.reassembler.terminate(set_stream(peer, id));
                }
            }
        }
    }

    pub(super) fn on_chunk(
        &mut self,
        store: &mut ResourceStore,
        peer: Muid,
        kind: PeMessageKind,
        chunk: PeChunk,
        now: Instant,
        out: &mut impl Extend<ResponderAction>,
    ) {
        let inquiry = [
            PeMessageKind::GET_INQUIRY,
            PeMessageKind::SET_INQUIRY,
            PeMessageKind::SUBSCRIPTION_INQUIRY,
            PeMessageKind::SUBSCRIPTION_REPLY,
        ];
        if !inquiry.contains(&kind) {
            return;
        }
        let request_id = chunk.request_id();
        match self
            .reassembler
            .push(peer, kind, chunk, PeFlowControl::Off, now)
        {
            Ok(PeStep::Pending { send }) => {
                if kind == PeMessageKind::SET_INQUIRY
                    && self.state_refused_midway(peer, request_id, out)
                {
                    return;
                }
                out.extend(send.map(|s| self.signal(peer, kind, s)));
            }
            Ok(PeStep::Complete { message, send }) => {
                out.extend(send.map(|s| self.signal(peer, kind, s)));
                self.complete(store, *message, now, out);
            }
            Ok(PeStep::Abandoned) => {}
            Err(refused) => out.extend(refused.send.map(|s| self.signal(peer, kind, s))),
        }
    }

    /// Asks the device about the body so far of a State being set, and ends the
    /// transfer with a Terminate Transaction NAK (M2-103 §12.1.1) when it refuses
    /// (M2-111 §3.3). Returns whether it did.
    pub(super) fn state_refused_midway(
        &mut self,
        peer: Muid,
        request_id: PeRequestId,
        out: &mut impl Extend<ResponderAction>,
    ) -> bool {
        let Some(device) = self.device.as_mut() else {
            return false;
        };
        let Some(held) = self.reassembler.held(set_stream(peer, request_id)) else {
            return false;
        };
        let PeHeader::Request(request) = held.header else {
            return false;
        };
        if PeResource::from_name(&request.resource) != StandardResource::State {
            return false;
        }
        let Some(id) = request
            .res_id
            .as_ref()
            .and_then(|r| StateId::new(r.as_str()))
        else {
            return false;
        };
        let prefix = match request.mutual_encoding.unwrap_or(PeEncoding::Ascii) {
            PeEncoding::Ascii => Some(held.data.to_vec()),
            // Whole groups of 8 bytes decode; the rest waits for its chunk.
            PeEncoding::Mcoded7 => {
                crate::encoding::mcoded7::decode_vec(&held.data[..held.data.len() / 8 * 8]).ok()
            }
            PeEncoding::ZlibMcoded7 => None,
        };
        let Some(prefix) = prefix else {
            return false;
        };
        if device.judge(&id, Arrival::Prefix(&prefix)) != StateVerdict::Refuse {
            return false;
        }
        self.reassembler.terminate(set_stream(peer, request_id));
        let terminate = PeSignal::Terminate {
            request_id,
            by: PeTerminator::Responder,
        };
        out.extend([self.signal(peer, PeMessageKind::SET_INQUIRY, terminate)]);
        out.extend([ResponderAction::Event(ResponderEvent::StateRefused {
            peer,
            state_id: id,
            at: RefusedAt::Midway,
        })]);
        true
    }

    pub(super) fn signal(
        &self,
        peer: Muid,
        kind: PeMessageKind,
        signal: PeSignal,
    ) -> ResponderAction {
        ResponderAction::Send(match signal.answer(kind.transaction) {
            PeAnswer::Ack(ack) => {
                CiMessage::Management(management::Message::Ack(management::Ack {
                    header: self.header(),
                    destination: peer,
                    ack,
                }))
            }
            PeAnswer::Nak(nak) => {
                CiMessage::Management(management::Message::Nak(management::Nak {
                    header: self.header(),
                    destination: peer,
                    nak,
                }))
            }
        })
    }

    pub(super) fn complete(
        &mut self,
        store: &mut ResourceStore,
        received: PeReceived,
        now: Instant,
        out: &mut impl Extend<ResponderAction>,
    ) {
        let (peer, kind, request_id) = (received.peer, received.kind, received.request_id);
        let answer = match (&received.header, kind) {
            (PeHeader::Request(request), k) if k == PeMessageKind::GET_INQUIRY => {
                self.get(store, request)
            }
            (PeHeader::Request(request), k) if k == PeMessageKind::SET_INQUIRY => {
                self.set(store, peer, request, &received.body, now, out)
            }
            (PeHeader::Subscription(sub), k) if k == PeMessageKind::SUBSCRIPTION_INQUIRY => {
                self.subscription(store, peer, sub, out)
            }
            (PeHeader::Reply(reply), k) if k == PeMessageKind::SUBSCRIPTION_REPLY => {
                self.update_replied(store, peer, request_id, reply, now, out);
                return;
            }
            _ => Err(refusal(
                PeStatus::BadRequest,
                "not the header of this kind of message",
            )),
        };
        let reply_kind = PeMessageKind {
            transaction: kind.transaction,
            reply: true,
        };
        match answer {
            Ok(Answer::Reply(reply, body)) => {
                self.reply(peer, reply_kind, request_id, reply, &body, false, now, out);
            }
            Ok(Answer::Streamed(reply, body)) => {
                self.reply(peer, reply_kind, request_id, reply, &body, true, now, out);
            }
            Ok(Answer::Defer(target, wait)) => {
                out.extend([ResponderAction::Event(ResponderEvent::Deferred {
                    peer,
                    target: target.clone(),
                })]);
                let signal = PeSignal::TimeoutWait {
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
                let mut reply = PeReply::new(status);
                reply.message = PeMessage::new(&why);
                self.reply(peer, reply_kind, request_id, reply, &[], false, now, out);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn reply(
        &mut self,
        peer: Muid,
        kind: PeMessageKind,
        id: PeRequestId,
        reply: PeReply,
        body: &[u8],
        flow: bool,
        now: Instant,
        out: &mut impl Extend<ResponderAction>,
    ) {
        let Some(max) = self.peer(peer).map(|p| p.max_sysex) else {
            return;
        };
        let chunks = split_message(id, &PeHeader::Reply(reply), body, max).or_else(|_| {
            split_message(
                id,
                &PeHeader::Reply(PeReply::new(PeStatus::PayloadTooLarge)),
                &[],
                max,
            )
        });
        let Ok(chunks) = chunks else { return };
        if flow && let Some(first) = chunks.first().cloned() {
            self.streams.retain(|s| !(s.peer == peer && s.id == id));
            self.streams.push(Stream {
                peer,
                id,
                chunks,
                sent: 1,
                resends: 0,
                wait: now.checked_add(PE_TIMEOUT),
            });
            self.send_chunks(peer, kind, vec![first], out);
        } else {
            self.send_chunks(peer, kind, chunks, out);
        }
    }

    pub(super) fn send_chunks(
        &self,
        peer: Muid,
        kind: PeMessageKind,
        chunks: Vec<PeChunk>,
        out: &mut impl Extend<ResponderAction>,
    ) {
        for chunk in chunks {
            out.extend([ResponderAction::Send(CiMessage::PropertyExchange(
                property_exchange::Message {
                    header: self.header(),
                    destination: peer,
                    message: PeCiMessage::Chunk { kind, chunk },
                },
            ))]);
        }
    }
}
