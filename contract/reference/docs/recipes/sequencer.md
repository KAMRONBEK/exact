# Recipe: a step sequencer

For a count-in or a short backing pattern on standalone iOS, Android
and web, run `exact module install audio`. Use the
[practice example](../../../../modules/AUTHORING.md#schedule-short-sounds)
to place all the cues on one clock. The app supplies the samples and
converts beats to millisecond offsets.

The built-in `sequence`, `playSounds`, `exactTransport()` and `exactMIDI()`
remain unavailable.

A syntax rewrite can succeed and `exact check app.contract` can pass even
when the app cannot run. Check a copy with `exact check web`, `exact check ios`
or `exact check android` for each platform you ship.

To score notes against the take, [read a MIDI keyboard](../../../../modules/AUTHORING.md#read-notes-from-a-midi-keyboard)
on the same clock. For voice notes,
[`@exact/media`](../../../../modules/PACKAGES.md#exactmedia) can return a
finished recording on the web and standalone iOS, Android and macOS. Contract cannot import
its live `pcmTap` stream. The beta has no `@exact/media-capture` package.
