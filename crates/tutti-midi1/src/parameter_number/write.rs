//! Setting Registered Parameters in Control Changes.

use crate::channel_voice::Message;
use crate::control_change::ControllerNumber;

use super::{DataEntry, Rpn};

/// Returns the Control Changes that set each parameter of `values`, then select none.
///
/// Each is CC 101 and 100 to select it, then CC 6 and 38 with the value. After the last, the
/// null parameter (127, 127) is selected once, so that a later Data Entry changes nothing
/// (DLS 2.2 section 1.8.13). With no values there is nothing to send.
///
/// # Examples
///
/// A bend range of 12 semitones:
///
/// ```
/// use tutti_midi1::U7;
/// use tutti_midi1::parameter_number::{DataEntry, Rpn, registered_messages};
///
/// let range = DataEntry::new(U7::new(12).unwrap(), U7::MIN);
/// let sent = registered_messages(&[(Rpn::PITCH_BEND_SENSITIVITY, range)]).count();
/// assert_eq!(sent, 6);
/// ```
pub fn registered_messages(values: &[(Rpn, DataEntry)]) -> impl Iterator<Item = Message> + '_ {
    let control_change = Message::control_change;
    let select = move |rpn: Rpn| {
        [
            control_change(ControllerNumber::RPN_MSB, rpn.bank()),
            control_change(ControllerNumber::RPN_LSB, rpn.index()),
        ]
    };
    let null = (!values.is_empty()).then(|| select(Rpn::NULL));
    values
        .iter()
        .flat_map(move |&(rpn, data)| {
            select(rpn).into_iter().chain([
                control_change(ControllerNumber::DATA_ENTRY_MSB, data.msb()),
                control_change(ControllerNumber::DATA_ENTRY_LSB, data.lsb()),
            ])
        })
        .chain(null.into_iter().flatten())
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::*;
    use crate::U7;

    /// DLS 2.2 section 1.8.13: CC 101, 100, 6, 38 for each, then 101 and 100 at 127 after the
    /// last of several.
    ///
    /// Spec: dls-2.2/1.8.13#1
    #[test]
    fn parameters_are_set_in_order_and_the_null_follows_the_last() {
        let data = |msb| DataEntry::new(U7::new(msb).unwrap(), U7::MIN);
        let values = [
            (Rpn::PITCH_BEND_SENSITIVITY, data(2)),
            (Rpn::CHANNEL_COARSE_TUNING, data(65)),
        ];
        let sent: Vec<[u8; 2]> = registered_messages(&values)
            .map(|message| {
                let Message::ControlChange { controller, value } = message else {
                    unreachable!()
                };
                [controller.get(), value.get()]
            })
            .collect();
        assert_eq!(
            sent,
            [
                [101, 0],
                [100, 0],
                [6, 2],
                [38, 0],
                [101, 0],
                [100, 2],
                [6, 65],
                [38, 0],
                [101, 127],
                [100, 127],
            ]
        );
        assert_eq!(registered_messages(&[]).count(), 0);
    }

    /// MIDI 1.0 p. 12: a change that moves the MSB sends the MSB again, also for the parameter
    /// just set.
    ///
    /// Spec: m1/p.12#13
    #[test]
    fn a_value_with_a_new_msb_sends_it_again() {
        let data = |msb, lsb| DataEntry::new(U7::new(msb).unwrap(), U7::new(lsb).unwrap());
        let values = [
            (Rpn::PITCH_BEND_SENSITIVITY, data(2, 5)),
            (Rpn::PITCH_BEND_SENSITIVITY, data(3, 5)),
        ];
        let entered: Vec<[u8; 2]> = registered_messages(&values)
            .filter_map(|message| match message {
                Message::ControlChange { controller, value } => {
                    Some([controller.get(), value.get()])
                }
                _ => None,
            })
            .filter(|&[controller, _]| controller == 6 || controller == 38)
            .collect();
        assert_eq!(entered, [[6, 2], [38, 5], [6, 3], [38, 5]]);
    }
}
