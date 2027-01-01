# LLP 1096: Sounds an app can schedule

**Type:** RFC
**Status:** Decided
**Governs:** `contract/lower/src/sounds.rs`, `engine/core-engine/src/sounds.rs`, `engine/sounds/`, `web/src/sounds.js`, `apple/sound/`, `apple/src/sounds.rs`, `apple/tool/src/build/sounds.rs`, `android/sound/`, `android/hybrid/src/sounds.rs`, `android/hybrid/sounds.sh`, `android/hybrid/app/src/main/java/exact/android/sounds/`, `host/linux/api/src/sounds.rs`, `host/linux/src/sounds.rs`, `host/linux/src/desktop/sound.rs`, `host/windows/src/sound.rs`, `host/windows/src/win32/speaker.rs`, `host/windows/app/src/sounds.rs`

## D1. Short clips

`sound "assets/kick.wav"` declares an app file of at most ten seconds.
The compiler reads mono or stereo WAV at 8–96 kHz, with 16-bit integer
or 32-bit float PCM. It records the path, digest, frame count, sample
rate and channel count. A host decodes each declared file once. Use
`audio` for long playback.

## D2. Scheduling

`playSound(src[, at=, gain=, group=, playbackRate=, pan=, loop=, session=])` starts one voice.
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

## D6. Loops

`playSound(src, loop=true)` repeats the clip. The first frame follows
the last without a gap at every playback rate, and a glide goes on
across the seam. A loop ends when `stopSounds` or a new hit of its group
ends it, when the page that was in front when it started is left, and
with the session. A page is left when another page covers or replaces
it, or another tab is selected. A route with a modal presentation, and
what it pushes, does not leave the page that it opened over, at any
width. The `navigationPresentation` of a mounted page replaces what its
route declares. A sound without `loop=` plays to its end on the next page.

A loop never runs out, so it keeps its place among the 32 voices. No
other sound takes that place: an excess hit is dropped, and so is a loop
that would take the place of a hit that waits. Each writes one line to
the log. A loop is never late. It starts as soon as its file and the
output are ready.

The hits of `playSounds` do not loop.

## D7. Web output

The document shares one AudioContext. After the first frame, ask for
idle time to decode the content-addressed WAV files, with a two-second
timeout. An earlier press starts decoding at once. Both a press and the
end of the mount cancel any pending frame or idle callback.

Publish the files that a web page can play. Include each literal source,
or every declared file when a source is computed or in a list.
Leave out commands that a `page.platform` test keeps off the web. Fetch
a file that failed to load, or got an error status, again on the next
press.

Resume the context on a gesture, one request at a time. Commands sent
while it opens run in order once it is open. In a page with a loop,
decode each file at its own sample rate, because a file resampled as a
whole does not join at its ends. Drop a hit when no gesture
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

## D8. iOS and macOS output

An app that declares or commands a sound links `apple/sound`. Other
apps link neither it nor AVFAudio. Apps with worlds, account origins and
the shared iOS development host have no player, and refuse sounds.

Each session has one player with one
[AVAudioEngine](https://developer.apple.com/documentation/avfaudio/avaudioengine).
A voice takes an `AVAudioPlayerNode` and an `AVAudioUnitVarispeed` from
a pool, which grows to the most voices that have sounded at once. The
player decodes the declared files and loads the audio units off the main
thread after the first frame, without opening the output. A hit whose
file or output is not ready plays as soon as it is, or is dropped once
it is more than 100 ms late.

A record carries `at` in milliseconds on the session's clock, which counts
the time asleep. Audio host times do not, so the player adds it. It reads
which frame a node renders and when it is heard, and schedules the
buffer on the frame that is heard at `at`. It passes no host time,
because one before the node's first frame aborts the app. The varispeed
unit delays a buffer by its reported latency, and at a rate of 2 or more
by a further part of a slice, by which the node's render time trails the
unit's. The player reads both and starts the buffer that much earlier.
A new rate moves the frame, so it schedules a waiting voice again. A
glide moves gain, rate and pan in steps of 5 ms.

Starting a node waits for a slice, so a node keeps running between
voices. A hit whose frame the node has passed starts with the next
slice.

The engine starts with the first voice, half a second before it is due
when there is notice, and stops 5 seconds after the last one. An
interruption, a new or lost output device, a media reset or a changed
engine configuration ends the voices that sound. So does entering the
background on iOS, unless `UIBackgroundModes` has `audio`. A loop then
starts again as soon as there is an output for it: at once after a
change of output, and otherwise when the interruption ends or the app
returns. After a
change of output a waiting hit starts the engine again. After an
interruption or in the background it does not, because that could take
the output back from the app that has it: hits that fall due are
dropped until the interruption ends, the app returns or it plays a new
sound.

On iOS a voice uses the category chosen by `audio_session` in `app.json`
unless its `playSound` names the literal `session="ambient"`. This voice
mixes with other apps and follows the silent switch. Other hosts ignore
the option.

Check an ambient voice when it is due, even if its file is still loading.
Skip it while another sound, audio or video holds playback. An instrument
wins a tie. End a chime when the instrument starts, keeping later chimes.
Preparing the instrument up to 500 ms early must leave an earlier chime
time to play.

Only the players that selected playback can return it to ambient. A
change of route or category clears that ownership. To leave exclusive
playback, stop the idle engine and deactivate the session with
`notifyOthersOnDeactivation` before activating ambient. A mixing session
can keep its engine running.

An `audio` element applies the app's choice on audible Play,
including Play from the system controls. Without the key it leaves the
session alone. With `playback` it selects the
[long-form audio route](https://developer.apple.com/documentation/avfoundation/supporting-airplay-in-your-app)
so a chapter can play through AirPlay.

Both players hold the same session monitor as `ExactAudioHold` (LLP 1172.008)
from reading the category through activation. Neither takes the session
from a recorder or call. A chapter can upgrade a short sound's route to
long-form audio. A short sound keeps the chapter's route.

## D9. Android output

An app that declares a sound or runs a sound command links
`libexact_sound.so`. No other app has the library or loads AAudio. An
installed toolchain has it beside the host library of such an app, and
the recipe digest that selects the host covers both. The library mixes
the voices in the data callback of one low-latency
[AAudio](https://developer.android.com/ndk/guides/audio/aaudio/aaudio)
stream. The mixer is `engine/sounds`, which Linux shares. The callback allocates nothing and takes no lock: operations
reach it through a ring of fixed size, and its voices have fixed slots.
Pan follows the equal-power law of Web Audio, so a hit is as loud as on
the web.

The session's clock counts from the launch. The host turns each `at`
into a time of `CLOCK_MONOTONIC` when it takes the operation. The stream's
[timestamps](https://developer.android.com/ndk/reference/group/audio#aaudiostream_gettimestamp)
read the same clock. The mixer places `at` on the frame that
the speaker plays then. A stamp moves that placement only when it
differs by more than 2 ms, so two hits keep their distance to the
sample. Ignore a stamp that puts the next frame in the past or more
than 2 s ahead, which a stream that has just opened can give, and count
the frames in the buffer instead.

The stream opens with the first hit. A person who presses a button
expects its sound, so a hit whose time passes while the stream opens
starts as soon as the stream runs, if it is at most 250 ms late. Drop a
later one. A hit for now is never late.

The files are read and the library is loaded with the first hit. The
stream closes 5 s after the last voice.

Request exclusive low-latency output for declared sounds. Accept a shared
stream or retry in shared mode if opening fails. Ask for two bursts before
starting. Every 250 ms the sound thread checks the underrun count. If it
increased, ask for one burst more than the current size. Android may
limit the size. On disconnect the same thread closes the old stream and
tries once to replace it, keeping the mixer and resetting the speaker
clock and buffer for the new device.

With `host.android.fastSound` set to true, a resumed activity may try
to move a mixer effect off the output when AAudio refuses low latency.
Sample the delay from the timestamp to the next frame to write on three
successive polls. Start a silent low-latency loop, then a silent
power-saving loop 60 ms later. Reopen the stream with the same mixer and
measure again. Keep the tracks only if the median fell. A missing stamp
ends the trial. Release both tracks on pause, disconnect or stream close.
When reverting on a live output, reopen it without the tracks.

A failed replacement, a lost or refused audio focus, a stream that
does not start and the background all have one effect: the stream closes,
and every voice ends, playing, waiting or looping. The engine hears of it before
the commands of its next turn. Only a new hit opens the stream again,
once, while the app is in front. After another app took the focus for a
moment, as a phone call does, a hit is dropped until Android gives the
focus back.

`audio_session` in `app.json` chooses how the app shares the speaker:

| Session | Usage | Audio focus |
|---|---|---|
| `ambient` or none | `USAGE_ASSISTANCE_SONIFICATION` | none |
| `playback` | `USAGE_MEDIA` | from the first sound to the end of the last |
| `playback-mix` | `USAGE_MEDIA` | none |

An app whose own `audio` plays in the background asks for the focus
that lets other sound continue at a lower volume, because its `audio`
holds the focus too. Android itself lowers the volume when another app
allows that.

## D10. Tests

`expect sound has|missing "src"` reads a record of the sounds since launch or the last `reload`,
which a test session keeps without a player. The record takes the operations that a player would
take, from the same voice table and at the end of each turn, so limits, groups and glides need no
second rule and a timer's sound gets the time of its timer.

The end of a sound is known when it is scheduled, and a later command moves it. The step refuses
a path that the app does not declare, because `missing` would always hold for it. A sound beyond
the limits is dropped as a player drops it. Beside a `sequence` it fails the turn, since the
sequence would then lose a beat unnoticed.

## D11. Commit

Only committed commands reach the table, in statement order. The
session supplies the time. The native reducer returns ordered play,
change, end and diagnostic operations. Each play has a session-local
identity so a scheduled end can address exactly that voice.

## D12. Linux output

A GTK window plays declared sounds if its presenter has the `sounds`
feature. The presenter's protocol then ends with `+sounds`, and the build
asks for it only for an app with a sound. Another app loads GStreamer only
through presenters that were installed with the feature. The build copies
the files beside the program. An update carries no files, so an app with
signed updates refuses sounds, as does a window with a game or a drawing of
its own Rust.

The worker of the window takes the operations in the turn that made them
and sends them to a thread of the session. The thread reads the files with
the first hit and mixes periods of 10 ms with the mixer of Android.
[`appsrc`](https://gstreamer.freedesktop.org/documentation/app/appsrc.html)
hands each period to the loudspeaker with its time. The pipeline runs on
`CLOCK_MONOTONIC`, as the session's clock does. A period is heard at its
time plus the
[latency](https://gstreamer.freedesktop.org/documentation/additional/design/latency.html)
that the pipeline reports, so the mixer places `at` on the frame that is
heard then. The loudspeaker holds 40 ms. When it reports a changed latency,
the thread plays on with the known one until it can read the new one.

The output opens with the first hit and closes 5 s after the last voice.
Hits wait until it runs. The rule for a late one is that of Android. If the
output fails or takes longer than 5 s to start, every voice ends, also one
asked for before the session knew of it, and only a new hit opens it again.
When an account window signs in, signs out or locks, the player ends with
the screen, because the next screen counts its voices anew.

## D13. Windows output

An app that declares a sound or runs a sound command gets a program with
the `sounds` feature. No other program links the player (LLP 1271.000).
The package holds the WAV files, at most 64 MiB together.

The window's engine thread hands each turn's operations to a thread of the
window as soon as the turn ends. `engine/sounds` has the part of that thread
which Linux shares: it reads the files with the first hit, keeps the mixer
between outputs and tells the session of a lost one. The output is a
[shared-mode stream](https://learn.microsoft.com/windows/win32/coreaudio/exclusive-mode-streams)
on the default device with a buffer of 40 ms, and its event asks for more.
Windows converts the 48 kHz stereo to the format of the device.

[`IAudioClock::GetPosition`](https://learn.microsoft.com/windows/win32/api/audioclient/nf-audioclient-iaudioclock-getposition)
gives the frame that is heard and the performance counter at that moment,
which the session's clock reads too. The mixer places `at` on the frame that
is heard then. One report can be wrong by more than a sample, so the
placement counts its own frames and takes over a hundredth of each
difference. Two hits thus keep their distance to the sample. A difference of
20 ms or more means that the stream skipped, and the placement follows at
once.

The output opens with the first hit and closes 5 s after the last voice.
Hits wait until it runs. The rule for a late one is that of Android. When the
device goes or [the default changes](https://learn.microsoft.com/windows/win32/api/mmdeviceapi/nf-mmdeviceapi-immnotificationclient-ondefaultdevicechanged),
the thread opens the new default and the voices go on there. It looks for
one second, because Windows names the next default shortly after a device is
unplugged. If it finds none, or an output does not start within 5 s, every
voice ends and only a new hit opens an output again. Closing the window ends
the thread.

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

`apple/tool/tests/sound_playback.rs` renders the Apple player without a
device. It finds three starts within 0.5 ms at rates of 1, 2 and 0.5, and
measures the pitch and pan of a change, silence after a stop, the drop
of a late hit, a change of output and the idle stop. Its Mac Catalyst
build runs the iOS half with exclusive and mixed playback. It checks
chimes before and during an instrument, during audio and video, across
players and after a route change, plus interruption and background stops.
The iOS simulator stops a short sound and a chapter in turn just before
each writes the category. Both orders
must leave the long-form route in place. The voice note app plays its
first take while recording the second and checks the recording category
and speaker option.

`cargo test -p exact-linux --lib --features origin,sounds -- sound::`
presses a button in a window whose loudspeaker is a sink that plays by the
clock. Two sounds start 100 ms apart to the sample and overlap, and the
first plays within one period of its time. A press after an output that did
not open is heard in full. Later presses change, replace and stop a loop while
the output is open. With `account` and `signed-updates`, it also checks that a
loop ends with its account and that an update with a sound is refused.

`cargo test -p exact-windows --features sounds --lib sound::` presses
buttons in a page on a clock that the test moves, and reads the samples that
a stand-in for the output gets. It checks the starts, the overlap, a wavering
clock, a loop that is changed and stopped, a lost output with and without
another one, no output, the idle close and a closed window. No test opens a
device, so the stream itself is checked by ear on a Windows machine.
`seeded_an_app_links_the_player_only_when_it_declares_a_sound` in
`cli/src/ops/windows/providers/tests/sounds.rs` compiles each kind of app with
and without a sound and compares the programs.

`cargo test -p exact-android-sound` runs the same three starts, rate
change and stop from the app's actions to the samples of the Android
mixer. It also checks a late device, the background, a clip of each
format, the clock and that the callback does not use the heap.
`sounds_end_together_and_start_only_with_a_new_hit` in
`android/hybrid/tests/jvm_regressions.rs` runs the Android player against
a stand-in library: a changed device, each change of the audio focus, the
background, a failed start, the idle close and the end of the window.
