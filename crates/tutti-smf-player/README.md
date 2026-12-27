# tutti-smf-player

Plays a Standard MIDI File (`.mid`) to a synthesiser or a sound module by the clock: start it
anywhere, repeat it, and play General MIDI Lite and Scalable Polyphony files as they ask to be
played.

It does no input or output and reads no clock. Ask it when its next packets are due, call it at
that time and send what it gives you. It is for a control or a MIDI thread. To play a file on the
audio thread under a transport, use `ClipPlayer` of tutti-nodes instead.

Licensed under either of MIT or Apache-2.0, at your option.
