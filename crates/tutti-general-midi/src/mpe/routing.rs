//! The part of [`Receiver::chase`] that gives a zone's Channels the Control Change each one
//! routes, together with the pedals the routings shape.
//!
//! # What a routing depends on
//!
//! A Member Channel is told no pedal of its own (M1-100 section 2.3.1): a pedal is a Manager
//! Channel's message, read on every Channel of the zone, and a Channel that routes that
//! controller takes its lift alone (General MIDI 2 section 4.6.2), though where the controller
//! is (its position) moves with every message. A Controller Destination Setting that routes
//! another controller returns the one routed before to its default. So, on each Channel, a
//! pedal that is not routed is where the zone's last message put it, or at the default because
//! the Channel routed it since; a routed pedal may also have a value apart from its position,
//! kept from before the routing shielded it. What sets a Channel's pedals is therefore when it
//! took its routing, relative to the last message of each pedal.
//!
//! # The order
//!
//! The successor is given the order, not the history. Each Channel takes its routing once, at
//! a point the following rules bound, and the last message of each pedal is one more point:
//!
//! - a Channel with a pedal at its default, where the zone's is not, takes its routing after
//!   that pedal's message: it routes the pedal and then another controller, which returns it;
//! - a Channel whose routed pedal has a value of its own takes it (the value, or a default by
//!   the same return) before the zone's last message of that pedal, which its routing shields
//!   it from;
//! - a lifted value of its own, which only one lift of the zone can have given, is taken before
//!   any value down of that pedal, since no routing shields from a lift;
//! - a Manager Channel's routing is read on every Channel of the zone, so it is one point for
//!   all of them: a Member Channel routing another controller comes after it, and one routing
//!   the same controller may come before. What the Manager Channel itself returns to a default
//!   comes first of all, each such pedal told to the zone while the Manager Channel routes it.
//!
//! These bounds are true of the history that reached the state, so they never go in a circle,
//! and any order that keeps them rebuilds it: no message sent after a Channel's routing
//! changes what that Channel was given. Controllers that are no pedal and that a routing
//! returned on the way are written again afterwards, and every routing's ranges last, since
//! the same controller routed again changes the ranges alone.
//!
//! # How much
//!
//! For each Channel of a zone this writes at most 48 packets: its two routings' settings, one
//! routing for each pedal it returns and one to leave them, its own value and its routing, its
//! position, the controllers written again, and its share of what the zone is told once. So
//! all zones take at most 768.

use tutti_midi_set::{Set, Slot};
use tutti_midi1::MidiChannel;
use tutti_midi1::control_change::ControllerNumber;
use tutti_mpe::Layout;
use tutti_ump::midi2::{ChannelVoice, ControlValue};
use tutti_ump::{Message, Ump};

use super::{CHANNELS, PEDALS, Receiver, is_pedal};

/// The most packets the routings of the zones take, past what the General MIDI 2 receiver's
/// chase and the zones' own write.
pub(super) const MESSAGES: usize = 48 * CHANNELS;

/// Controllers with no defined job (MIDI 1.0 Detailed Specification, Table III) that
/// Controller Destination Setting can route. A zone has at most 16 Channels, so one of these
/// is routed by none of them.
const UNDEFINED: [u8; 21] = [
    3, 9, 14, 15, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 85, 86, 87, 89, 90,
];

/// The number of pedals.
const PEDAL_COUNT: usize = PEDALS.len();

/// A pedal, by its place in [`PEDALS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Pedal(u8);

impl Pedal {
    fn all() -> impl Iterator<Item = Self> {
        (0..).map_while(Self::from_position)
    }

    /// The pedal `controller` is, if it is one.
    fn from_controller(controller: Option<ControllerNumber>) -> Option<Self> {
        Self::all().find(|pedal| Some(pedal.controller()) == controller)
    }

    fn index(self) -> usize {
        usize::from(self.0)
    }

    fn controller(self) -> ControllerNumber {
        PEDALS[self.index()]
    }
}

impl Slot for Pedal {
    type Bits = u16;

    const SLOTS: u16 = 0x001F;

    fn position(self) -> u8 {
        self.0
    }

    fn from_position(position: u8) -> Option<Self> {
        (usize::from(position) < PEDAL_COUNT).then_some(Self(position))
    }
}

/// The places the order has: a Member Channel's routing, a pedal's last message and the
/// Manager Channel's routing, which is last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Node {
    Routing(MidiChannel),
    LastMessage(Pedal),
    ManagerRouting,
}

/// The number of [`Node`]s.
const NODES: usize = CHANNELS + PEDAL_COUNT + 1;

impl Node {
    fn index(self) -> usize {
        usize::from(self.position())
    }
}

impl Slot for Node {
    type Bits = u32;

    const SLOTS: u32 = 0x003F_FFFF;

    fn position(self) -> u8 {
        match self {
            Self::Routing(channel) => channel.get(),
            Self::LastMessage(pedal) => 16 + pedal.0,
            Self::ManagerRouting => 21,
        }
    }

    fn from_position(position: u8) -> Option<Self> {
        match position {
            0..16 => MidiChannel::new(position).map(Self::Routing),
            16..21 => Pedal::from_position(position - 16).map(Self::LastMessage),
            21 => Some(Self::ManagerRouting),
            _ => None,
        }
    }
}

fn is_down(value: ControlValue) -> bool {
    value.to_u7().is_on()
}

/// Whether a routed `controller` is the zone's alone to write: the Legato Footswitch, or
/// CC 74, a note's third dimension.
pub(super) fn is_zone_only_controller(controller: ControllerNumber) -> bool {
    controller == ControllerNumber::LEGATO_FOOTSWITCH
        || controller == ControllerNumber::SOUND_CONTROLLER_5
}

/// A value of each pedal on each Channel.
type Pedals = [[ControlValue; PEDAL_COUNT]; CHANNELS];

/// What the original has in one zone, and the successor as the messages so far leave it.
struct Zone {
    manager: MidiChannel,
    members: Set<MidiChannel>,
    /// The controller each Channel routes.
    routes: [Option<ControllerNumber>; CHANNELS],
    values: Pedals,
    positions: Pedals,
    /// Where the zone's last message of each pedal put it: the default when no Channel has it
    /// elsewhere.
    last: [ControlValue; PEDAL_COUNT],
    /// The lifted value a Channel has apart from the default, if any has one.
    lifted: [ControlValue; PEDAL_COUNT],
    /// A controller no Channel of the zone routes, routed to return another.
    spare: ControllerNumber,
    /// The successor's routings.
    now_routes: [Option<ControllerNumber>; CHANNELS],
    /// The successor's pedals.
    now: Pedals,
}

impl Zone {
    /// The Manager Channel and the Member Channels.
    fn all(&self) -> Set<MidiChannel> {
        self.members | Set::from([self.manager])
    }

    /// The pedals a Channel has at the default where the zone's last message is elsewhere.
    fn returned(&self, channel: MidiChannel) -> Set<Pedal> {
        let positions = &self.positions[channel.index()];
        Pedal::all()
            .filter(|pedal| {
                positions[pedal.index()] == ControlValue::MIN
                    && self.last[pedal.index()] != ControlValue::MIN
            })
            .collect()
    }

    /// The pedal a Channel routes, with its value, when that is apart from the zone's.
    fn own(&self, channel: MidiChannel) -> Option<(Pedal, ControlValue)> {
        let pedal = Pedal::from_controller(self.routes[channel.index()])?;
        let value = self.values[channel.index()][pedal.index()];
        (self.positions[channel.index()][pedal.index()] != ControlValue::MIN
            && value != self.last[pedal.index()])
        .then_some((pedal, value))
    }

    /// The successor's `channel` routes `controller`, which returns the pedal it routed.
    fn take(&mut self, channel: MidiChannel, controller: ControllerNumber) {
        let at = channel.index();
        if self.now_routes[at] != Some(controller)
            && let Some(before) = Pedal::from_controller(self.now_routes[at])
        {
            self.now[at][before.index()] = ControlValue::MIN;
        }
        self.now_routes[at] = Some(controller);
    }

    /// The successor reads `value` of `pedal` on the Manager Channel.
    fn hear(&mut self, pedal: Pedal, value: ControlValue) {
        for channel in self.all() {
            let at = channel.index();
            if Pedal::from_controller(self.now_routes[at]) != Some(pedal) || !is_down(value) {
                self.now[at][pedal.index()] = value;
            }
        }
    }
}

/// The messages that rebuild one zone's routings, written as the order is walked.
struct Walk<'a, Id, L, F> {
    receiver: &'a Receiver<Id, L>,
    zone: Zone,
    emit: &'a mut F,
}

impl<Id: Copy + Eq, L: Layout, F: FnMut(Ump)> Walk<'_, Id, L, F> {
    /// Routes `controller` of the Member Channel `channel` to nothing.
    fn route(&mut self, channel: MidiChannel, controller: ControllerNumber) {
        if self.zone.now_routes[channel.index()] != Some(controller) {
            let receiver = &self.receiver.general_midi;
            receiver.chase_routing_away(channel, controller, &mut *self.emit);
            self.zone.take(channel, controller);
        }
    }

    /// Routes `controller` of the Manager Channel, so of every Channel, to nothing.
    fn route_all(&mut self, controller: ControllerNumber) {
        let receiver = &self.receiver.general_midi;
        receiver.chase_routing_away(self.zone.manager, controller, &mut *self.emit);
        for channel in self.zone.all() {
            self.zone.take(channel, controller);
        }
    }

    /// Returns every Member Channel to the controller that shields no pedal.
    fn part(&mut self) {
        for channel in self.zone.members {
            self.route(channel, self.zone.spare);
        }
    }

    /// Tells the zone `value` of `pedal`.
    fn hear(&mut self, pedal: Pedal, value: ControlValue) {
        let voice = ChannelVoice::control_change(pedal.controller(), value);
        let packet = self.receiver.packet(self.zone.manager, voice);
        (self.emit)(packet);
        self.zone.hear(pedal, value);
    }

    /// Writes what a routed `channel`'s third dimension is kept at.
    fn kept_timbre(&mut self, channel: MidiChannel) {
        let emit = &mut *self.emit;
        self.receiver.zones.chase_kept_timbre(|ump| {
            if matches!(ump.decode(), Ok(Message::Midi2ChannelVoice(address, _))
                if address.channel == channel)
            {
                emit(ump);
            }
        });
    }

    /// Writes what the Manager Channel returned to a default, before anything else is given:
    /// it routes each such pedal, the zone is told it, and it moves on. Says which pedals.
    fn manager_returns(&mut self) -> Set<Pedal> {
        let manager = self.zone.manager;
        let at = manager.index();
        if self.zone.routes[at].is_none() {
            return Set::EMPTY;
        }
        let returned = self.zone.returned(manager);
        // Its routed pedal at the default while the zone's position is not: returned too.
        let routed = Pedal::from_controller(self.zone.routes[at]).filter(|pedal| {
            self.zone.values[at][pedal.index()] == ControlValue::MIN
                && self.zone.positions[at][pedal.index()] != ControlValue::MIN
        });
        let visited = returned | routed.into_iter().collect();
        for pedal in visited {
            self.route_all(pedal.controller());
            self.part();
            let value = if returned.contains(pedal) {
                self.zone.last[pedal.index()]
            } else {
                self.zone.lifted[pedal.index()]
            };
            if value != ControlValue::MIN {
                self.hear(pedal, value);
            }
        }
        if !visited.is_empty() {
            self.route_all(self.zone.spare);
            self.part();
        }
        visited
    }

    /// Walks the order: see the module docs.
    fn walk(&mut self) {
        let visited = self.manager_returns();
        let manager = self.zone.manager;
        let returned_by_manager = match self.zone.routes[manager.index()] {
            Some(_) => self.zone.returned(manager),
            None => Set::EMPTY,
        };
        for pedal in Pedal::all() {
            let lifted = self.zone.lifted[pedal.index()];
            if !visited.contains(pedal) && lifted != ControlValue::MIN {
                self.hear(pedal, lifted);
            }
        }

        let order = Order::new(&self.zone, returned_by_manager);
        let mut done = Set::EMPTY;
        // The lowest node whose bounds are met, so the Manager Channel's routing only when
        // nothing else can come first. No bound goes against the history that made the state,
        // so a node is ready until none is left.
        while let Some(node) = (order.nodes - done)
            .iter()
            .find(|node| order.after[node.index()].is_subset(done))
        {
            done.insert(node);
            match node {
                Node::Routing(channel) => self.member_routing(channel),
                Node::LastMessage(pedal) => self.hear(pedal, self.zone.last[pedal.index()]),
                Node::ManagerRouting => self.manager_routing(done, order.lift_again),
            }
        }
    }

    /// The Manager Channel's routing, with its own value of the pedal it routes, and the Member
    /// Channels still to come moved off it.
    fn manager_routing(&mut self, done: Set<Node>, lift_again: bool) {
        let manager = self.zone.manager;
        let at = manager.index();
        let Some(routed) = self.zone.routes[at] else {
            return;
        };
        let pedal = Pedal::from_controller(Some(routed));
        if let Some(pedal) = pedal {
            let value = self.zone.values[at][pedal.index()];
            if self.zone.positions[at][pedal.index()] != ControlValue::MIN
                && value != ControlValue::MIN
                && self.zone.now[at][pedal.index()] != value
            {
                self.hear(pedal, value);
            }
        }
        self.receiver
            .general_midi
            .chase_control_routing(manager, &mut *self.emit);
        for channel in self.zone.all() {
            self.zone.take(channel, routed);
        }
        for channel in self.zone.members {
            if done.contains(Node::Routing(channel)) {
                continue;
            }
            let at = channel.index();
            let moves = self.zone.routes[at] != Some(routed)
                || !self.zone.returned(channel).is_empty()
                || pedal.is_some_and(|pedal| {
                    self.zone.now[at][pedal.index()] != self.zone.values[at][pedal.index()]
                });
            if moves {
                self.route(channel, self.zone.spare);
            }
        }
        if let Some(pedal) = pedal
            && lift_again
        {
            self.hear(pedal, self.zone.lifted[pedal.index()]);
        }
    }

    /// A Member Channel's routing, with what it returns and what it keeps.
    fn member_routing(&mut self, channel: MidiChannel) {
        let at = channel.index();
        let Some(routed) = self.zone.routes[at] else {
            return;
        };
        let pedal = Pedal::from_controller(Some(routed));
        let mut returned = self.zone.returned(channel);
        let right = pedal.is_none_or(|pedal| {
            self.zone.now[at][pedal.index()] == self.zone.values[at][pedal.index()]
        });
        if self.zone.now_routes[at] == Some(routed) && returned.is_empty() && right {
            return;
        }
        if let Some((pedal, ControlValue::MIN)) = self.zone.own(channel) {
            returned.insert(pedal);
        }
        for pedal in returned {
            self.route(channel, pedal.controller());
        }
        if !returned.is_empty() || self.zone.now_routes[at] == Some(routed) {
            self.route(channel, self.zone.spare);
        }
        match pedal {
            Some(pedal) => {
                let value = self.zone.values[at][pedal.index()];
                if self.zone.positions[at][pedal.index()] != ControlValue::MIN
                    && value != ControlValue::MIN
                    && self.zone.now[at][pedal.index()] != value
                {
                    self.hear(pedal, value);
                }
            }
            None if !is_zone_only_controller(routed) => {
                self.receiver.tell(channel, routed, &mut *self.emit);
            }
            None => {}
        }
        self.kept_timbre(channel);
        self.route(channel, routed);
    }
}

/// Which node comes after which.
struct Order {
    nodes: Set<Node>,
    after: [Set<Node>; NODES],
    /// The Manager Channel's routing and every node after it.
    past_manager: Set<Node>,
    /// Whether a Member Channel moved off the Manager Channel's routing needs its pedal's
    /// lifted value told again.
    lift_again: bool,
}

impl Order {
    fn after(&mut self, later: Node, earlier: Node) {
        if self.nodes.contains(later) && self.nodes.contains(earlier) {
            self.after[later.index()].insert(earlier);
        }
    }

    fn close(&mut self) {
        if !self.nodes.contains(Node::ManagerRouting) {
            return;
        }
        let mut past = Set::from([Node::ManagerRouting]);
        loop {
            let more: Set<Node> = (self.nodes - past)
                .iter()
                .filter(|node| !self.after[node.index()].is_disjoint(past))
                .collect();
            if more.is_empty() {
                break;
            }
            past |= more;
        }
        self.past_manager = past;
    }

    /// The bounds of the module docs, `told` being the pedals the Manager Channel has already
    /// told the zone while it returned them.
    fn new(zone: &Zone, told: Set<Pedal>) -> Self {
        let manager = zone.manager.index();
        let routed = zone.routes[manager];
        let mut order = Self {
            nodes: Set::EMPTY,
            after: [Set::EMPTY; NODES],
            past_manager: Set::EMPTY,
            lift_again: false,
        };
        for channel in zone.members {
            if zone.routes[channel.index()].is_some() {
                order.nodes.insert(Node::Routing(channel));
            }
        }
        for pedal in Pedal::all() {
            if zone.last[pedal.index()] != ControlValue::MIN && !told.contains(pedal) {
                order.nodes.insert(Node::LastMessage(pedal));
            }
        }
        if routed.is_some() {
            order.nodes.insert(Node::ManagerRouting);
        }
        // The lifted value a Channel keeps, if it keeps one apart from the zone's.
        let keeps_lift = |channel| {
            zone.own(channel)
                .filter(|&(_, value)| !is_down(value) && value != ControlValue::MIN)
                .map(|(pedal, _)| pedal)
        };
        // Members that are told a value down of the pedal they route.
        let told_down: Set<MidiChannel> = zone
            .members
            .iter()
            .filter(|channel| {
                let at = channel.index();
                Pedal::from_controller(zone.routes[at]).is_some_and(|pedal| {
                    zone.positions[at][pedal.index()] != ControlValue::MIN
                        && is_down(zone.values[at][pedal.index()])
                })
            })
            .collect();
        let told_down_of = |pedal| {
            told_down
                .iter()
                .filter(move |channel| {
                    Pedal::from_controller(zone.routes[channel.index()]) == Some(pedal)
                })
                .map(Node::Routing)
        };
        for channel in zone.members {
            let node = Node::Routing(channel);
            for pedal in zone.returned(channel) {
                order.after(node, Node::LastMessage(pedal));
            }
            if let Some((pedal, value)) = zone.own(channel) {
                order.after(Node::LastMessage(pedal), node);
                if !is_down(value) && value != ControlValue::MIN {
                    for other in told_down_of(pedal) {
                        order.after(other, node);
                    }
                }
            }
            if let (Some(routed), Some(own)) = (routed, zone.routes[channel.index()])
                && routed != own
            {
                order.after(node, Node::ManagerRouting);
                if let Some(pedal) = Pedal::from_controller(Some(routed))
                    && zone.positions[channel.index()][pedal.index()] != ControlValue::MIN
                {
                    order.after(Node::LastMessage(pedal), Node::ManagerRouting);
                }
            }
        }
        let Some(pedal) = Pedal::from_controller(routed) else {
            order.close();
            return order;
        };
        // The Manager Channel's own value of the pedal it routes, and whether it has one.
        let value = zone.values[manager][pedal.index()];
        let position = zone.positions[manager][pedal.index()];
        if position != ControlValue::MIN && value != zone.last[pedal.index()] {
            order.after(Node::LastMessage(pedal), Node::ManagerRouting);
            if !is_down(value) {
                for other in told_down_of(pedal) {
                    order.after(other, Node::ManagerRouting);
                }
            }
        }
        order.close();
        // A Member Channel that routes what the Manager Channel does, but takes it past that
        // routing, leaves it first and so loses the zone's value of it.
        loop {
            let before = order.after;
            for channel in zone.members {
                if !order.past_manager.contains(Node::Routing(channel))
                    || zone.routes[channel.index()] != routed
                    || zone.returned(channel).is_empty()
                {
                    continue;
                }
                if zone.positions[channel.index()][pedal.index()] != ControlValue::MIN {
                    order.after(Node::LastMessage(pedal), Node::ManagerRouting);
                }
                if keeps_lift(channel) == Some(pedal) {
                    order.lift_again = true;
                    for other in told_down_of(pedal) {
                        order.after(other, Node::ManagerRouting);
                    }
                    for other in zone.members {
                        if zone.routes[other.index()] == routed
                            && zone.own(other) == Some((pedal, ControlValue::MIN))
                        {
                            order.after(Node::Routing(other), Node::ManagerRouting);
                        }
                    }
                }
            }
            order.close();
            if order.after == before {
                return order;
            }
        }
    }
}

impl<Id: Copy + Eq, L: Layout> Receiver<Id, L> {
    /// Writes the Control Change each Channel of the zone of `manager` routes, with no
    /// destinations yet but the Manager Channel's, and the pedals as the routings leave them.
    /// Returns the controller it routed to return others.
    pub(super) fn chase_zone_controls(
        &self,
        manager: MidiChannel,
        emit: &mut impl FnMut(Ump),
    ) -> ControllerNumber {
        let lower = self
            .general_midi
            .universal_receiver()
            .channel_voice_receiver();
        let members: Set<MidiChannel> = self
            .members()
            .filter(|&(_, of)| of == manager)
            .map(|(channel, _)| channel)
            .collect();
        let zone_channels = members | Set::from([manager]);
        let mut routes = [None; CHANNELS];
        let mut values = [[ControlValue::MIN; PEDAL_COUNT]; CHANNELS];
        let mut positions = values;
        for channel in zone_channels {
            let at = channel.index();
            routes[at] = self.routed_controller(channel);
            for (pedal, &controller) in PEDALS.iter().enumerate() {
                values[at][pedal] = lower.channel(channel).controller(controller);
                positions[at][pedal] =
                    self.general_midi.positions(channel)[usize::from(controller.get())];
            }
        }
        let mut last = [ControlValue::MIN; PEDAL_COUNT];
        let mut lifted = last;
        for at in zone_channels.iter().map(MidiChannel::index) {
            for pedal in 0..PEDAL_COUNT {
                if positions[at][pedal] != ControlValue::MIN {
                    last[pedal] = positions[at][pedal];
                }
                let value = values[at][pedal];
                if value != ControlValue::MIN && !is_down(value) {
                    lifted[pedal] = value;
                }
            }
        }
        let spare = UNDEFINED
            .into_iter()
            .filter_map(ControllerNumber::new)
            .find(|&spare| !routes.contains(&Some(spare)))
            .unwrap_or(ControllerNumber::MODULATION_WHEEL);
        let zone = Zone {
            manager,
            members,
            routes,
            values,
            positions,
            last,
            lifted,
            spare,
            now_routes: [None; CHANNELS],
            now: [[ControlValue::MIN; PEDAL_COUNT]; CHANNELS],
        };
        let mut walk = Walk {
            receiver: self,
            zone,
            emit,
        };
        walk.walk();
        spare
    }

    /// Writes the value `channel` has of `controller`, whatever the successor's is.
    pub(super) fn tell(
        &self,
        channel: MidiChannel,
        controller: ControllerNumber,
        emit: &mut impl FnMut(Ump),
    ) {
        if is_pedal(controller) {
            return;
        }
        let lower = self
            .general_midi
            .universal_receiver()
            .channel_voice_receiver();
        let state = lower.channel(channel);
        // A successor already has the start value here where neither this Channel nor the
        // Manager Channel, whose writes reach every Channel of the zone, moved the number.
        let manager = self.manager_of(channel).unwrap_or(channel);
        if !self.moved_from_start(channel, controller)
            && !self.moved_from_start(manager, controller)
        {
            return;
        }
        // One that differs in the controller and its LSB, so the chase writes both.
        let mut other = *state;
        let unlike = |of| ControlValue::new(!state.controller(of).get());
        if let Some(lsb) = controller.lsb() {
            other.set_controller(lsb, unlike(lsb));
        }
        other.set_controller(controller, unlike(controller));
        state.chase(&other, |voice| {
            if matches!(voice, ChannelVoice::ControlChange { controller: of, .. }
                if of == controller || controller.lsb() == Some(of))
            {
                let voice = self.general_midi.with_position(channel, voice, &other);
                emit(self.packet(channel, voice));
            }
        });
    }
}
