//! Controlling Machine Control devices: [`Controller`].

use alloc::vec::Vec;
use core::time::Duration;

use tutti_midi1::U7;
use tutti_ump::Instant;
use tutti_units::Unit;

use super::groups::Groups;
use super::{
    Command, Group, InformationField, InformationFieldName, Items, Payload, Reassembler, Sequence,
    SystemMaster, TimeCodeName, Update,
};
use crate::device_id::{DeviceId, Recipient};
use crate::mtc::Rate;
use crate::universal::Read;

/// How long a command that expects a response waits before the loop is taken as open (RP-013
/// p.2).
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(2);
/// How often an open loop is asked for a response.
const POLL_INTERVAL: Duration = Duration::from_secs(2);

/// The number of a group of devices, `0` to `126`.
///
/// It is written where a device ID is, so it must be one no device uses as its own; a
/// [`Controller`] refuses one that is (RP-013 p.39).
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::machine_control::GroupNumber;
///
/// assert_eq!(GroupNumber::new(100).map(GroupNumber::get), Some(100));
/// assert_eq!(GroupNumber::new(127), None); // all devices
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(min = 0, max = 126))]
pub struct GroupNumber(u8);

impl GroupNumber {
    fn id(self) -> DeviceId {
        DeviceId::new(self.get()).expect("0 to 126 is a device ID")
    }
}

/// How a [`Controller`] behaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ControllerConfig {
    /// The most devices it keeps.
    pub devices: usize,
    /// Whether it enables error reports and resets an error it is told of. Turn it off where
    /// several controllers share the devices (RP-013 p.3).
    pub error_detection: bool,
}

impl Default for ControllerConfig {
    fn default() -> Self {
        Self {
            devices: 8,
            error_detection: true,
        }
    }
}

/// Why a [`Controller`] did not take a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
pub enum ControllerError {
    /// It keeps as many devices as it was built for.
    #[error("the controller keeps no more devices")]
    Full,
    /// The device was never added.
    #[error("device {0:?} is not one of the controller's")]
    UnknownDevice(DeviceId),
    /// The device has sent WAIT and not yet RESUME (RP-013 p.74).
    #[error("device {0:?} asked the controller to wait")]
    Waiting(DeviceId),
    /// The loop to the device is open, so errors stay disabled (RP-013 p.54).
    #[error("the loop to device {0:?} is open")]
    OpenLoop(DeviceId),
    /// The controller was built without error detection.
    #[error("error detection is off")]
    ErrorDetectionOff,
    /// A group number that a device uses as its ID, or a group named where a device is due
    /// (RP-013 pp.31 and 39).
    #[error("{0:?} is both a group number and a device ID")]
    GroupNumber(DeviceId),
    /// A list too long for one message.
    #[error("the list is too long for one message")]
    TooLong,
}

/// What a [`Controller`] tells of its devices.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ControllerEvent {
    /// The device sent WAIT: send it nothing but WAIT and RESUME.
    Waiting(DeviceId),
    /// The device sent RESUME.
    Resumed(DeviceId),
    /// A response was due and none came: the loop to the device is open.
    LoopOpen(DeviceId),
    /// A response came from a device whose loop was open.
    LoopClosed(DeviceId),
    /// A message to send now.
    Send(Payload),
}

/// The fields of one response message, or of a whole segmented one, from
/// [`Controller::receive`].
#[derive(Clone, Debug)]
pub struct Response<'a> {
    /// The device that sent them.
    pub from: DeviceId,
    /// The fields. WAIT and RESUME are not among them.
    pub fields: Items<'a, InformationField>,
}

#[derive(Debug)]
struct Peer {
    id: DeviceId,
    /// The groups this controller put the device in.
    groups: Groups,
    loop_open: bool,
    waiting: bool,
    /// When a response is due.
    response_deadline: Option<Instant>,
    /// When an open loop is next asked.
    next_poll: Option<Instant>,
    segments: Reassembler<InformationField>,
}

impl Peer {
    fn is_reached_by(&self, to: Recipient) -> bool {
        match to {
            Recipient::AllCall => true,
            Recipient::Device(to) => to == self.id || self.groups.contains(to),
        }
    }
}

/// Sends Machine Control commands and keeps what the responses say of each device.
///
/// Add each device with [`add`](Self::add). Send through [`send`](Self::send), give every
/// received message to [`receive`](Self::receive), and call [`on_timeout`](Self::on_timeout) when
/// [`deadline`](Self::deadline) passes. It reads no clock and opens no port. After
/// [`new`](Self::new) nothing it does allocates.
///
/// - **Loop.** It starts closed. A response due for 2 s and not come opens it, and then the
///   controller asks for one every 2 s. Any response closes it again.
/// - **WAIT.** After a device's WAIT, [`send`](Self::send) refuses all but WAIT and RESUME to it
///   until its RESUME.
/// - **Segments.** Each device's segmented responses are joined apart.
/// - **Errors.** With error detection on, a COMMAND ERROR is answered with COMMAND ERROR RESET.
///
/// Specification: RP-013 pp.2, 3, 39, 43, 73 and 74.
///
/// # Examples
///
/// ```
/// use tutti_ump::Instant;
/// use tutti_universal_sysex::machine_control::{Controller, Sequence};
/// use tutti_universal_sysex::{DeviceId, Recipient};
///
/// let deck = DeviceId::new(5).unwrap();
/// let mut controller = Controller::new(Default::default());
/// controller.add(deck)?;
/// let play = controller.send(&Sequence::play(), Recipient::Device(deck), Instant::from_micros(0))?;
/// assert_eq!(play.as_bytes()[..3], [0x7F, 0x05, 0x06]);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug)]
pub struct Controller {
    config: ControllerConfig,
    peers: Vec<Peer>,
}

impl Controller {
    /// Creates a controller with no devices.
    ///
    /// See [`Controller`] for an example.
    #[must_use]
    pub fn new(config: ControllerConfig) -> Self {
        Self {
            config,
            peers: Vec::with_capacity(config.devices),
        }
    }

    /// Takes on the device `id`, ready and with a closed loop. Adding one twice does nothing.
    ///
    /// # Errors
    ///
    /// - [`ControllerError::Full`] past [`ControllerConfig::devices`].
    /// - [`ControllerError::GroupNumber`] if `id` is in use as a group number.
    ///
    /// See [`Controller`] for an example.
    pub fn add(&mut self, id: DeviceId) -> Result<(), ControllerError> {
        if self.peers.iter().any(|peer| peer.id == id) {
            return Ok(());
        }
        if self.is_group(id) {
            return Err(ControllerError::GroupNumber(id));
        }
        if self.peers.len() >= self.config.devices {
            return Err(ControllerError::Full);
        }
        self.peers.push(Peer {
            id,
            groups: Groups::default(),
            loop_open: false,
            waiting: false,
            response_deadline: None,
            next_poll: None,
            segments: Reassembler::new(),
        });
        Ok(())
    }

    /// Returns whether the loop to `id` is open, `None` for a device not added.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::DeviceId;
    /// use tutti_universal_sysex::machine_control::Controller;
    ///
    /// let deck = DeviceId::new(5).unwrap();
    /// let mut controller = Controller::new(Default::default());
    /// assert_eq!(controller.is_loop_open(deck), None);
    /// controller.add(deck)?;
    /// assert_eq!(controller.is_loop_open(deck), Some(false));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn is_loop_open(&self, id: DeviceId) -> Option<bool> {
        self.peers
            .iter()
            .find(|peer| peer.id == id)
            .map(|peer| peer.loop_open)
    }

    /// Returns the message that carries `commands` to `to`, which the caller sends whole.
    ///
    /// A READ or an UPDATE sent at `now` makes a response due from each closed loop it reaches.
    ///
    /// # Errors
    ///
    /// [`ControllerError::Waiting`] if a device it reaches has sent WAIT, unless the commands are
    /// WAIT or RESUME.
    ///
    /// See [`Controller`] for an example.
    pub fn send(
        &mut self,
        commands: &Sequence<Command>,
        to: Recipient,
        now: Instant,
    ) -> Result<Payload, ControllerError> {
        let handshake = commands
            .iter()
            .all(|command| matches!(command, Command::Wait | Command::Resume));
        let expects_response = commands.iter().any(|command| {
            matches!(
                command,
                Command::Read(_) | Command::Update(Update::Begin(_))
            )
        });
        if !handshake
            && let Some(peer) = self
                .peers
                .iter()
                .find(|peer| peer.waiting && peer.is_reached_by(to))
        {
            return Err(ControllerError::Waiting(peer.id));
        }
        for peer in self.peers.iter_mut().filter(|peer| peer.is_reached_by(to)) {
            if expects_response && !peer.loop_open && peer.response_deadline.is_none() {
                peer.response_deadline = now.checked_add(RESPONSE_TIMEOUT);
            }
        }
        if commands.iter().any(|command| command == Command::MmcReset) {
            for peer in self.peers.iter_mut().filter(|peer| peer.is_reached_by(to)) {
                peer.groups = Groups::default();
            }
        }
        Ok(commands.payload(to))
    }

    /// Takes a received message, adds what it says of the devices to `out`, and returns the
    /// fields of a response that is whole.
    ///
    /// A response another controller asked for is returned too.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::{Instant, sysex7};
    /// use tutti_universal_sysex::machine_control::{Controller, ControllerEvent};
    /// use tutti_universal_sysex::{DeviceId, read};
    ///
    /// let deck = DeviceId::new(5).unwrap();
    /// let mut controller = Controller::new(Default::default());
    /// controller.add(deck)?;
    /// let wait = read(sysex7::Message::try_from(&[0xF0, 0x7F, 0x05, 0x07, 0x7C, 0xF7][..])?);
    /// let mut events = Vec::new();
    /// controller.receive(&wait, Instant::from_micros(0), &mut events);
    /// assert_eq!(events, [ControllerEvent::Waiting(deck)]);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn receive<'a>(
        &'a mut self,
        message: &'a Read,
        now: Instant,
        out: &mut impl Extend<ControllerEvent>,
    ) -> Option<Response<'a>> {
        self.on_timeout(now, out);
        let Read::MachineControlResponse { from, fields } = message else {
            return None;
        };
        let from = *from;
        let error_detection = self.config.error_detection;
        let Some(peer) = self.peers.iter_mut().find(|peer| peer.id == from) else {
            let fields = fields.iter();
            return Some(Response { from, fields });
        };
        peer.response_deadline = None;
        peer.next_poll = None;
        if core::mem::take(&mut peer.loop_open) {
            out.extend([ControllerEvent::LoopClosed(from)]);
        }
        let first = fields.iter().next();
        match first {
            Some(InformationField::Wait) => {
                peer.waiting = true;
                out.extend([ControllerEvent::Waiting(from)]);
                return None;
            }
            Some(InformationField::Resume) => {
                peer.waiting = false;
                out.extend([ControllerEvent::Resumed(from)]);
                return None;
            }
            _ => {}
        }
        let fields = if let Some(InformationField::ResponseSegment(segment)) = first {
            peer.segments.push(segment).ok().flatten()?.iter()
        } else {
            peer.segments.cancel();
            fields.iter()
        };
        let error = fields
            .clone()
            .any(|field| matches!(field, InformationField::CommandError(_)));
        if error && error_detection {
            let mut reset = Sequence::new();
            if reset.push(&Command::CommandErrorReset).is_ok() {
                out.extend([ControllerEvent::Send(
                    reset.payload(Recipient::Device(from)),
                )]);
            }
        }
        Some(Response { from, fields })
    }

    /// Opens the loop of each device whose response is overdue at `now`, and asks again of those
    /// already open.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::machine_control::Controller;
    /// use tutti_ump::Instant;
    ///
    /// let mut events = Vec::new();
    /// Controller::new(Default::default()).on_timeout(Instant::from_micros(0), &mut events);
    /// assert!(events.is_empty());
    /// ```
    pub fn on_timeout(&mut self, now: Instant, out: &mut impl Extend<ControllerEvent>) {
        for peer in &mut self.peers {
            if peer
                .response_deadline
                .is_some_and(|deadline| now >= deadline)
            {
                peer.response_deadline = None;
                peer.loop_open = true;
                peer.next_poll = now.checked_add(POLL_INTERVAL);
                out.extend([ControllerEvent::LoopOpen(peer.id)]);
            } else if peer.next_poll.is_some_and(|next| now >= next) {
                peer.next_poll = now.checked_add(POLL_INTERVAL);
                if !peer.waiting
                    && let Some(request) = poll_request(peer.id)
                {
                    out.extend([ControllerEvent::Send(request)]);
                }
            }
        }
    }

    /// Returns when to call [`on_timeout`](Self::on_timeout), or `None` while nothing is due.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::machine_control::Controller;
    ///
    /// assert_eq!(Controller::new(Default::default()).deadline(), None);
    /// ```
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        self.peers
            .iter()
            .filter_map(|peer| peer.response_deadline.or(peer.next_poll))
            .min()
    }

    /// Returns the message that puts `devices` in the group `group`, addressed to all devices.
    ///
    /// # Errors
    ///
    /// - [`ControllerError::GroupNumber`] if `group` is the ID of a device.
    /// - [`ControllerError::TooLong`] for more devices than a message holds.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::DeviceId;
    /// use tutti_universal_sysex::machine_control::{Controller, GroupNumber};
    ///
    /// let deck = DeviceId::new(5).unwrap();
    /// let mut controller = Controller::new(Default::default());
    /// controller.add(deck)?;
    /// let message = controller.assign_group(GroupNumber::new(100).unwrap(), &[deck])?;
    /// assert_eq!(message.as_bytes()[1], 0x7F);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn assign_group(
        &mut self,
        group: GroupNumber,
        devices: &[DeviceId],
    ) -> Result<Payload, ControllerError> {
        let id = group.id();
        if devices.contains(&id) || self.peers.iter().any(|peer| peer.id == id) {
            return Err(ControllerError::GroupNumber(id));
        }
        let message = group_message(Group::Assign {
            group: id,
            devices: recipients(devices)?,
        })?;
        for peer in &mut self.peers {
            if devices.contains(&peer.id) {
                peer.groups.insert(id);
            }
        }
        Ok(message)
    }

    /// Returns the message that takes `devices` out of the group `group`, addressed to all
    /// devices.
    ///
    /// # Errors
    ///
    /// [`ControllerError::TooLong`] for more devices than a message holds.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::DeviceId;
    /// use tutti_universal_sysex::machine_control::{Controller, GroupNumber};
    ///
    /// let mut controller = Controller::new(Default::default());
    /// let group = GroupNumber::new(100).unwrap();
    /// let message = controller.disassign_group(group, &[DeviceId::new(5).unwrap()])?;
    /// assert_eq!(message.as_bytes()[1], 0x7F);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn disassign_group(
        &mut self,
        group: GroupNumber,
        devices: &[DeviceId],
    ) -> Result<Payload, ControllerError> {
        let id = group.id();
        let message = group_message(Group::Disassign {
            group: Recipient::Device(id),
            devices: recipients(devices)?,
        })?;
        for peer in &mut self.peers {
            if devices.contains(&peer.id) {
                peer.groups.remove(id);
            }
        }
        Ok(message)
    }

    /// Returns the message that names `master` as the system master.
    ///
    /// # Errors
    ///
    /// [`ControllerError::GroupNumber`] if it names a group.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::machine_control::{Controller, SystemMaster};
    ///
    /// let controller = Controller::new(Default::default());
    /// let message = controller.assign_system_master(SystemMaster::Nobody)?;
    /// assert_eq!(message.as_bytes()[1], 0x7F);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn assign_system_master(&self, master: SystemMaster) -> Result<Payload, ControllerError> {
        if let SystemMaster::Device(id) = master
            && self.is_group(id)
        {
            return Err(ControllerError::GroupNumber(id));
        }
        let mut commands = Sequence::new();
        commands
            .push(&Command::AssignSystemMaster(master))
            .map_err(|_| ControllerError::TooLong)?;
        Ok(commands.payload(Recipient::AllCall))
    }

    /// Returns the message that sets which errors `id` reports, `0` for none (RP-013 p.54).
    ///
    /// # Errors
    ///
    /// - [`ControllerError::UnknownDevice`] for a device not added.
    /// - [`ControllerError::ErrorDetectionOff`] or [`ControllerError::OpenLoop`] for a `level`
    ///   other than `0` then.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U7;
    /// use tutti_universal_sysex::DeviceId;
    /// use tutti_universal_sysex::machine_control::Controller;
    ///
    /// let deck = DeviceId::new(5).unwrap();
    /// let mut controller = Controller::new(Default::default());
    /// controller.add(deck)?;
    /// assert!(controller.set_error_level(deck, U7::MAX).is_ok());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn set_error_level(&self, id: DeviceId, level: U7) -> Result<Payload, ControllerError> {
        let loop_open = self
            .is_loop_open(id)
            .ok_or(ControllerError::UnknownDevice(id))?;
        if level != U7::MIN {
            if !self.config.error_detection {
                return Err(ControllerError::ErrorDetectionOff);
            }
            if loop_open {
                return Err(ControllerError::OpenLoop(id));
            }
        }
        let commands = write_commands(&[InformationField::CommandErrorLevel(level)], None)?;
        Ok(commands.payload(Recipient::Device(id)))
    }

    /// Returns the message that changes the time standard of `to` cleanly: MMC RESET, then TIME
    /// STANDARD (RP-013 p.55).
    ///
    /// MMC RESET also takes the devices out of their groups.
    ///
    /// # Errors
    ///
    /// [`ControllerError::Waiting`] as [`send`](Self::send) does.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::Instant;
    /// use tutti_universal_sysex::Recipient;
    /// use tutti_universal_sysex::machine_control::Controller;
    /// use tutti_universal_sysex::mtc::Rate;
    ///
    /// let mut controller = Controller::new(Default::default());
    /// let now = Instant::from_micros(0);
    /// let message = controller.set_time_standard(Rate::Fps25, Recipient::AllCall, now)?;
    /// assert_eq!(message.as_bytes()[3], 0x0D);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn set_time_standard(
        &mut self,
        rate: Rate,
        to: Recipient,
        now: Instant,
    ) -> Result<Payload, ControllerError> {
        let commands = write_commands(
            &[InformationField::TimeStandard(rate)],
            Some(Command::MmcReset),
        )?;
        self.send(&commands, to, now)
    }

    fn is_group(&self, id: DeviceId) -> bool {
        self.peers.iter().any(|peer| peer.groups.contains(id))
    }
}

fn recipients(devices: &[DeviceId]) -> Result<Sequence<Recipient>, ControllerError> {
    let mut list = Sequence::new();
    for &device in devices {
        list.push(&Recipient::Device(device))
            .map_err(|_| ControllerError::TooLong)?;
    }
    Ok(list)
}

fn group_message(group: Group) -> Result<Payload, ControllerError> {
    let mut commands = Sequence::new();
    commands
        .push(&Command::Group(group))
        .map_err(|_| ControllerError::TooLong)?;
    Ok(commands.payload(Recipient::AllCall))
}

fn write_commands(
    fields: &[InformationField],
    before: Option<Command>,
) -> Result<Sequence<Command>, ControllerError> {
    let mut written = Sequence::new();
    for field in fields {
        written.push(field).map_err(|_| ControllerError::TooLong)?;
    }
    let mut commands = Sequence::new();
    for command in before.into_iter().chain([Command::Write(written)]) {
        commands
            .push(&command)
            .map_err(|_| ControllerError::TooLong)?;
    }
    Ok(commands)
}

/// The READ of SELECTED TIME CODE an open loop is asked with.
fn poll_request(id: DeviceId) -> Option<Payload> {
    let mut names = Sequence::new();
    let name = InformationFieldName::from(TimeCodeName::SelectedTimeCode);
    names.push(&name).ok()?;
    let mut commands = Sequence::new();
    commands.push(&Command::Read(names)).ok()?;
    Some(commands.payload(Recipient::Device(id)))
}
