use tutti_midi_receiver as channel_voice;
use tutti_midi_receiver::PutBacks;
use tutti_midi_set::Set;
use tutti_midi1::MidiChannel;
use tutti_midi1::channel_voice::Message;
use tutti_ump::Group;
use tutti_ump::midi2::ChannelVoice;
use tutti_ump::stream::Protocol;
use tutti_universal_sysex::Addressed;
use tutti_universal_sysex::receiver::{ChaseRecord, Checkpoint, Config, Receiver};

/// What the player has sent, and the channels it sends nothing of. A chase against it passes
/// those over without recording them, so it writes them once they are unmuted.
#[derive(Debug)]
pub(crate) struct Record {
    pub(crate) sent: Checkpoint,
    pub(crate) muted: Set<MidiChannel>,
}

impl Record {
    pub(crate) fn new(config: Config, group: Group) -> Self {
        let mut sent = Checkpoint::new(config);
        channel_voice::ChaseRecord::set_group(&mut sent, group);
        Self {
            sent,
            muted: Set::EMPTY,
        }
    }
}

impl channel_voice::ChaseRecord for Record {
    fn channel_voice(&self) -> &channel_voice::Receiver<u8> {
        channel_voice::ChaseRecord::channel_voice(&self.sent)
    }

    fn record_put_backs(&mut self, put_backs: PutBacks) {
        self.sent.record_put_backs(put_backs);
    }

    fn set_group(&mut self, group: Group) {
        channel_voice::ChaseRecord::set_group(&mut self.sent, group);
    }

    fn translate(&mut self, channel: MidiChannel, message: Message) -> Option<ChannelVoice> {
        self.sent.translate(channel, message)
    }

    fn record_sent(&mut self, channel: MidiChannel, message: ChannelVoice) {
        self.sent.record_sent(channel, message);
    }

    fn skips(&self, channel: MidiChannel, message: &ChannelVoice, protocol: Protocol) -> bool {
        channel_voice::ChaseRecord::skips(&self.sent, channel, message, protocol)
    }

    fn skips_channel(&self, channel: MidiChannel) -> bool {
        self.muted.contains(channel)
    }
}

impl ChaseRecord for Record {
    fn universal_receiver(&self) -> &Receiver<u8> {
        self.sent.universal_receiver()
    }

    fn record_sent_universal(&mut self, sent: &Addressed) {
        self.sent.record_sent_universal(sent);
    }
}
