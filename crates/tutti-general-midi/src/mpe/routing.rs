//! The part of [`Receiver::chase`] that gives a zone's Channels the Control Change each one
//! routes, together with the pedals the routings shape.
//!
//! # What a routing depends on
//!
//! A Member Channel is told no pedal of its own (M1-100 section 2.3.1): a pedal is a Manager
//! Channel's message, read on every Channel of the zone. A Channel that routes that controller
//! takes it for where the controller is (its position) and moves no note with it: the routing
//! itself lets the pedal go (General MIDI 2 section 4.6.2). A Controller Destination Setting
//! that routes another controller returns the one routed before to its default. So, on each
//! Channel, a pedal (its value, or the position of a routed one) is where the zone's last
//! message put it, or at the default because the Channel routed it since. What sets a Channel's
//! pedals is therefore when it took its routing, relative to the last message of each pedal.
//!
//! # The order
//!
//! The successor is given the order, not the history. Each Channel takes its routing once, at
//! a point the following rules bound, and the last message of each pedal is one more point:
//!
//! - a Channel with a pedal at its default, where the zone's is not, takes its routing after
//!   that pedal's message: it routes the pedal and then another controller, which returns it;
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
//! routing for each pedal it returns and one to leave them, its routing and its
//! position, the controllers written again, and its share of what the zone is told once. So
//! all zones take at most 768.

use tutti_midi_set::{Set, Slot};
use tutti_midi1::MidiChannel;
use tutti_midi1::control_change::ControllerNumber;
use tutti_mpe::Layout;
use tutti_ump::midi2::{ChannelVoice, ControlValue};

use super::{CHANNELS, PEDALS, Receiver, is_pedal};
use crate::receiver::Sending;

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
/// An undefined controller other than `routed`, for a routing that is to be put away.
pub(super) fn spare(
    routed: impl Iterator<Item = Option<ControllerNumber>> + Clone,
) -> ControllerNumber {
    UNDEFINED
        .into_iter()
        .filter_map(ControllerNumber::new)
        .find(|&spare| !routed.clone().any(|of| of == Some(spare)))
        .unwrap_or(ControllerNumber::MODULATION_WHEEL)
}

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

/// Whether a routed `controller` is the zone's alone to write: the Legato Footswitch, or
/// CC 74, a note's third dimension.
pub(super) fn is_zone_only_controller(controller: ControllerNumber) -> bool {
    controller == ControllerNumber::LEGATO_FOOTSWITCH
        || controller == ControllerNumber::SOUND_CONTROLLER_5
}

/// A value of each pedal on each Channel.
type Pedals = [[ControlValue; PEDAL_COUNT]; CHANNELS];

/// What the original has in one zone, and the successor's routings as the messages so far
/// leave them.
struct Zone {
    manager: MidiChannel,
    members: Set<MidiChannel>,
    /// The controller each Channel routes.
    routes: [Option<ControllerNumber>; CHANNELS],
    /// Each pedal's value, or its position where the Channel routes it.
    positions: Pedals,
    /// Where the zone's last message of each pedal put it: the default when no Channel has it
    /// elsewhere.
    last: [ControlValue; PEDAL_COUNT],
    /// A controller no Channel of the zone routes, routed to return another.
    spare: ControllerNumber,
    /// The successor's routings.
    now_routes: [Option<ControllerNumber>; CHANNELS],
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
}

/// The messages that rebuild one zone's routings, written as the order is walked.
struct Walk<'a, Id, L, F> {
    receiver: &'a Receiver<Id, L>,
    zone: Zone,
    emit: &'a mut F,
}

impl<Id: Copy + Eq + core::hash::Hash, L: Layout, F: FnMut(Sending)> Walk<'_, Id, L, F> {
    /// Routes `controller` of the Member Channel `channel` to nothing.
    fn route(&mut self, channel: MidiChannel, controller: ControllerNumber) {
        if self.zone.now_routes[channel.index()] != Some(controller) {
            self.receiver
                .chase_routing_away(channel, controller, &mut *self.emit);
            self.zone.now_routes[channel.index()] = Some(controller);
        }
    }

    /// Routes `controller` of the Manager Channel, so of every Channel, to nothing.
    fn route_all(&mut self, controller: ControllerNumber) {
        self.receiver
            .chase_routing_away(self.zone.manager, controller, &mut *self.emit);
        for channel in self.zone.all() {
            self.zone.now_routes[channel.index()] = Some(controller);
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
        (self.emit)(Sending::voice(self.zone.manager, voice));
    }

    /// Writes what the Manager Channel returned to a default, before anything else is given:
    /// it routes each such pedal, the zone is told it, and it moves on.
    fn manager_returns(&mut self) {
        let manager = self.zone.manager;
        let at = manager.index();
        if self.zone.routes[at].is_none() {
            return;
        }
        let returned = self.zone.returned(manager);
        for pedal in returned {
            self.route_all(pedal.controller());
            self.part();
            self.hear(pedal, self.zone.last[pedal.index()]);
        }
        if !returned.is_empty() {
            self.route_all(self.zone.spare);
            self.part();
        }
    }

    /// Walks the order: see the module docs.
    fn walk(&mut self) {
        self.manager_returns();
        let manager = self.zone.manager;
        let returned_by_manager = match self.zone.routes[manager.index()] {
            Some(_) => self.zone.returned(manager),
            None => Set::EMPTY,
        };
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
                Node::ManagerRouting => self.manager_routing(done),
            }
        }
    }

    /// The Manager Channel's routing, with the Member Channels still to come moved off it.
    fn manager_routing(&mut self, done: Set<Node>) {
        let manager = self.zone.manager;
        let Some(routed) = self.zone.routes[manager.index()] else {
            return;
        };
        self.receiver
            .chase_control_routing(manager, &mut *self.emit);
        for channel in self.zone.all() {
            self.zone.now_routes[channel.index()] = Some(routed);
        }
        for channel in self.zone.members {
            if done.contains(Node::Routing(channel)) {
                continue;
            }
            let moves = self.zone.routes[channel.index()] != Some(routed)
                || !self.zone.returned(channel).is_empty();
            if moves {
                self.route(channel, self.zone.spare);
            }
        }
    }

    /// A Member Channel's routing, with what it returns.
    fn member_routing(&mut self, channel: MidiChannel) {
        let at = channel.index();
        let Some(routed) = self.zone.routes[at] else {
            return;
        };
        let returned = self.zone.returned(channel);
        if self.zone.now_routes[at] == Some(routed) && returned.is_empty() {
            return;
        }
        for pedal in returned {
            self.route(channel, pedal.controller());
        }
        if !returned.is_empty() || self.zone.now_routes[at] == Some(routed) {
            self.route(channel, self.zone.spare);
        }
        self.route(channel, routed);
    }
}

/// Which node comes after which.
struct Order {
    nodes: Set<Node>,
    after: [Set<Node>; NODES],
    /// The Manager Channel's routing and every node after it.
    past_manager: Set<Node>,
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
        for channel in zone.members {
            let node = Node::Routing(channel);
            for pedal in zone.returned(channel) {
                order.after(node, Node::LastMessage(pedal));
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
        order.close();
        let Some(pedal) = Pedal::from_controller(routed) else {
            return order;
        };
        // A Member Channel that routes what the Manager Channel does, but takes it past that
        // routing, leaves it first and so loses the zone's value of it.
        loop {
            let before = order.after;
            for channel in zone.members {
                if order.past_manager.contains(Node::Routing(channel))
                    && zone.routes[channel.index()] == routed
                    && !zone.returned(channel).is_empty()
                    && zone.positions[channel.index()][pedal.index()] != ControlValue::MIN
                {
                    order.after(Node::LastMessage(pedal), Node::ManagerRouting);
                }
            }
            order.close();
            if order.after == before {
                return order;
            }
        }
    }
}

impl<Id: Copy + Eq + core::hash::Hash, L: Layout> Receiver<Id, L> {
    /// Writes the Control Change each Channel of the zone of `manager` routes, with no
    /// destinations yet but the Manager Channel's, and the pedals as the routings leave them.
    /// Returns the controller it routed to return others.
    pub(super) fn chase_zone_controls(
        &self,
        manager: MidiChannel,
        emit: &mut impl FnMut(Sending),
    ) -> ControllerNumber {
        let members: Set<MidiChannel> = self
            .members()
            .filter(|&(_, of)| of == manager)
            .map(|(channel, _)| channel)
            .collect();
        let zone_channels = members | Set::from([manager]);
        let mut routes = [None; CHANNELS];
        let mut positions = [[ControlValue::MIN; PEDAL_COUNT]; CHANNELS];
        for channel in zone_channels {
            let at = channel.index();
            routes[at] = self.routed_controller(channel);
            for (pedal, &controller) in PEDALS.iter().enumerate() {
                positions[at][pedal] = self.position(channel, controller);
            }
        }
        let mut last = [ControlValue::MIN; PEDAL_COUNT];
        for at in zone_channels.iter().map(MidiChannel::index) {
            for pedal in 0..PEDAL_COUNT {
                if positions[at][pedal] != ControlValue::MIN {
                    last[pedal] = positions[at][pedal];
                }
            }
        }
        let spare = spare(routes.iter().copied());
        let zone = Zone {
            manager,
            members,
            routes,
            positions,
            last,
            spare,
            now_routes: [None; CHANNELS],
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
        emit: &mut impl FnMut(Sending),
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
                emit(Sending::voice(channel, voice));
            }
        });
    }
}
