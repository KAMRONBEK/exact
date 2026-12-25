# LLP 1096: Sounds an app can schedule

**Type:** RFC
**Status:** Decided
**Governs:** `contract/lower/src/sounds.rs`, `engine/core-engine/src/sounds.rs`, `web/src/sounds.js`

## D1. Short clips

`sound "assets/kick.wav"` declares an app file of at most ten seconds.
The compiler reads mono or stereo WAV at 8–96 kHz, with 16-bit integer
or 32-bit float PCM. It records the path, digest, frame count, sample
rate and channel count. A host decodes each declared file once. Use
`audio` for long playback.

## D2. Scheduling

`playSound(src[, at=, gain=, group=, playbackRate=, pan=])` starts one voice.
`playSounds(hits)` plays records in list order. Each record has `src`,
`at`, `gain` and `group` in that order, optionally followed by
`playbackRate` and then `pan`. Times are milliseconds on the
`performanceNow()` clock. An omitted or past time means now.

Gain defaults to 1 and stays within 0–1. Playback rate defaults to 1
and stays within 0.25–4. Doubling it raises the pitch one octave and
halves the duration. Pan defaults to 0 and stays within −1 (left) and
1 (right). Clamp computed values. Drop a hit with an undeclared source
or a nonfinite number and log one line.

## D5. Voice lifetime

Voices overlap unless they share a nonempty group. At each start the
new voice ends the preceding voice in that group. For tied starts the
last command wins. At most 32 voices sound and 256 wait per session.
Check overlapping intervals before taking a slot or cutting another
voice. Drop an excess hit and log one line. `stopSounds([group=])`
ends matching voices and cancels their scheduled starts. Omit the
group for all voices, and pass an empty one for the voices without a
group. Hot reload retains the table and playing voices.
Ending the session stops them all.

## D7. Web output

The document shares one AudioContext. Decode content-addressed WAV
files on the first press or at idle after the first frame, whichever
comes first. Publish the files that a web page can play: each literal
source, or every declared file when a source is computed or in a list.
Leave out commands that a `page.platform` test keeps off the web. Fetch
a file that failed to load, or got an error status, again on the next
press.

Resume the context on a gesture, one request at a time. Commands sent
while it opens run in order once it is open. Drop a hit when no gesture
has come, or when opening the device or decoding the file leaves it more
than 100 ms late.

A voice counts towards the limits while its file loads. It ends the
preceding voice in its group only when it starts itself, so a file that
fails or comes too late cuts nothing. A glide sent meanwhile keeps its
own time, and the voice starts at the value then reached.

Convert the session deadline to
document time and use the [output timestamp](https://developer.mozilla.org/en-US/docs/Web/API/AudioContext/getOutputTimestamp)
to schedule the source against speaker time. Without a timestamp,
measure the remaining delay against the context clock.

## D11. Commit

Only committed commands reach the table, in statement order. The
session supplies the time. The native reducer returns ordered play,
change, end and diagnostic operations. Each play has a session-local
identity so a scheduled end can address exactly that voice.

## D14. Continuous control

`setSounds(group=, gain=, playbackRate=, pan=, ramp=)` changes one or
more of gain, rate and pan. Omit the group to change every voice.
Waiting voices take the values immediately. Playing voices move
linearly from their current values over `ramp` milliseconds (default
20, minimum 0). A new change during a glide starts at the value
already reached. Integrate the playback rate over elapsed time to
determine when the clip runs out.

## Verification

The engine's `sounds::tests` exercise the bounds, group ordering,
commit and cancellation rules. The limits and the group order are in one
table of cases, `engine/core-engine/tests/fixtures/sounds.json`, which
the web test also runs against the browser player. The web browser test renders three
starts spaced 125 ms apart in Chrome, checks each within 3 ms, measures
pitch and sample continuity across a rate change, and checks silence
after stopping. It also delays the device and the file, and answers one
request with an error status.
