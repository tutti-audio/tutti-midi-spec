# Changelog

## Unreleased

- `sender::NoteSender`: a control put back that the output refuses now waits, as a Note Off does, and the next `send` and `flush` offer it again, after the Note Offs. This holds after a Stop, a Reset All Controllers, a System Reset that the output refuses, and `release`. A control the source moves again waits no longer.
- **Breaking:** `NoteSender::pending_offs` is `NoteSender::pending`, and counts the controls that wait with the Note Offs.
