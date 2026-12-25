<!-- Published on exact.expo.dev. Keep contributor notes, LLPs, and checklists in README.md or issues/. -->

# Build an app-owned module

Check the [standard packages](PACKAGES.md) and the [built-in
features](BUILTINS.md) first. Build an app-owned module for a platform
feature that they do not cover.

Start in an app directory with an `app.json` and an `app.contract`. Run
`exact module new meter`. This adds `local/meter` to `packages` and writes
a small provider for each of web, iOS, Android and macOS. Run the command
once. Edit the files it created directly.

```text
modules/meter/
  module.contract
  web/index.mjs
  ios/Meter.swift
  android/Meter.kt
  macos/Meter.swift
```

The generated declaration exports `async read() -> string`. The starter
returns `"ready"`. To see it on screen, use this component in a test app.

```text
use read from "local/meter"

component App:
  state status = "Waiting"
  mutation answer as shape string then display
  action start:
    send answer = read()
  action display:
    match answer:
      some(value):
        status = value
      none:
        status = "Read failed"
  view:
    column:
      button "Read" press=start
      text (failed(answer) ? "Read failed" : status)
```

From the app directory, run `exact check app.contract`, then
`exact module inspect ios`. Use `android`, `macos` or `web` to inspect
the corresponding target. Press Read to see the result. A missing implementation on a selected host
is a build error. Check `failed(answer)` to display a refused request.
The mutation's `then` action runs on a successful reply.

On a Mac with Xcode, run `exact dev ios` to try the example in Simulator.
Change “Read” to “Read again” and save. Exact reuses the executable,
reinstalls the bundle and relaunches the app. Press Read again to see
“ready”. Edit the return value in `modules/meter/ios/Meter.swift` and
save. Exact names the file and links a new executable.

Reuse lasts for one run of `exact dev`. It covers plain Swift providers,
including shared Apple sources, and one self-contained Swift library in
`ios/SDK/<Product>/`. Use SwiftPM’s default source layout with Swift files
only. For example, import `MeterKit` in `Meter.swift` and return
`reading()` from `read`. Changing the string in
`ios/SDK/MeterKit/Sources/MeterKit/Reading.swift` triggers a new link even
when the provider and `modules/Package.resolved` stay the same.

Exact links on every save for packages with dependencies, custom target
paths, exclusions, build settings or resources. It builds a library that
uses `#filePath` or another source location directive in place so it sees
the original paths. Toolchain and Rust providers, frameworks, resource
bundles and inputs Exact cannot verify also require a new link.
Check the [simulator build plan](#build-for-a-phone) if a feature
prevents linking.

The installed CLI uses the simulator SDK pinned by the toolchain.
If you built the CLI from source, keep Git and the Exact checkout available.
Each invocation prepares the SDK from that checkout, including `--once`.
Keep `exact dev ios` open to share that work across saves.

Use lowercase words separated by hyphens for the slug.
Keep the directory under the app root. Provider files must be regular files.

Then read the part you need:

- [Install a device module](#install-a-device-module): the ready-made camera, scanner, storage and other modules.
- [Port a label scanner](#port-a-label-scanner): read text in a photo on the device.
- [Keep files between launches](#keep-files-between-launches): durable, cached and account files.
- [Send a batch to Supabase on Android](#send-a-batch-to-supabase-on-android).
- [Tell a refresh from a relaunch](#tell-a-refresh-from-a-relaunch): read a process identifier.
- [Choose the public interface](#choose-the-public-interface): members, records and 64-bit integers.
- [Read a page from a local module](#read-a-page-from-a-local-module).
- [Cancel a thumbnail read when its key changes](#cancel-a-thumbnail-read-when-its-key-changes): stop work that a row no longer needs.
- [Implement the same member on each host](#implement-the-same-member-on-each-host): the entry file, libraries and resources for each host.
- [Pin Swift dependencies](#pin-swift-dependencies): one lock for every module's Swift packages.
- [Reuse a Swift package result](#reuse-a-swift-package-result): convert a package's type to the module's.
- [Build for a phone](#build-for-a-phone): preview builds and development signing.
- [Build a widget](#build-a-widget): a native view with props and events.
- [Ask for access](#ask-for-access): grants, permission prompts and location.
- [Open a link in the app](#open-a-link-in-the-app): declare a route for a custom link.
- [Rebuild after a native edit](#rebuild-after-a-native-edit): what a build can reuse.
- [Check an update](#check-an-update): which packages an update can select.

## Install a device module

Run `exact module install camera` from the app directory. Replace `camera`
with another name from the table for each feature you need. The command
writes the provider under `modules/` and adds its `local/` import to
`packages`. Commit the files with your app. Installation leaves permission
decisions to you. Put each grant in `grants` and give each Apple purpose
key a sentence in `apple.permissions` explaining how the app uses the data.

| Name | Hosts | Grants | Apple purpose keys |
| --- | --- | --- | --- |
| [`audio`](#schedule-short-sounds) | Standalone iOS, Android, web | None | None |
| `camera` | iOS, macOS, web | `media.camera` | `NSCameraUsageDescription` |
| `contacts` | iOS, macOS | `contacts.read` | `NSContactsUsageDescription` |
| [`global-shortcuts`](https://exact.expo.dev/docs/platforms/windows#hear-a-shortcut-in-any-program) | Windows | `device.global-shortcuts` | None |
| [`maps`](#draw-routes-and-areas-on-the-web) | web | None | None |
| [`midi`](#read-notes-from-a-midi-keyboard) | Standalone iOS, Android, web | `device.midi` | None |
| `reminders` | iOS 17+, macOS 14+ | `reminders.write` | `NSRemindersFullAccessUsageDescription` |
| `scanner` | iOS, macOS | None for image bytes | None |
| `speech` | iOS, macOS | `speech.recognize`, `media.microphone` | `NSSpeechRecognitionUsageDescription`, `NSMicrophoneUsageDescription` |
| [`speech-synthesis`](#highlight-the-spoken-text) | iOS, macOS, Android, web | None | None |
| [`storage`](#keep-files-between-launches) | iOS, macOS, Android | `storage.files` | None |

Import the members you use, for example
`use { requestCamera, camera-preview } from "local/camera"`.
Start permission requests from a button press. Show a fallback when the
call fails or the user declines.

- Mount `camera-preview(width="100%", height=160, unavailable=onError)`
  after `requestCamera()` returns true. The error action takes a string.
  Removing the view stops the live feed. On the web use HTTPS or localhost.
- `findContacts(query="Lin")` returns up to 50 matching `AddressEntry`
  values with an identifier, name, first phone number and first email.
  An absent phone number or address is an empty string.
- `addReminder(title="Read", timeZone="America/Los_Angeles", year=2028, month=2, day=29, hour=16, minute=30)`
  saves an alarm on the default list and returns its identifier. Use a
  named time zone. A local time skipped by a clock change fails.
- `startListening(locale="en-US")` needs on-device recognition for that
  locale. If it returns true, `stopListening()` releases the microphone and
  returns the words spoken until then. It waits up to five seconds for the
  recognizer to finish, and returns the words heard so far if it does not.

Run `exact check ios` or the corresponding host check, then rebuild the
app. Exercise the prompt and denial paths on a device with the hardware
you plan to use.

### Schedule short sounds

Run `exact module install audio` for standalone iOS, Android or web.
Start from a button press. Put your short samples in `samples.json`,
an array of base64 strings. Encode each sample as signed little-endian
16-bit mono PCM at 48 kHz, without a file header. Use standard padded
base64 without line breaks. To try the clock silently, use `["AAA="]`.

The [practice example](schema/src/local/install/audio/practice.contract)
reads the bank with `data samples: string[] from "./samples.json"`. It
places the first sample at 250 and 750 milliseconds in a two-second take.

```text
send take = scheduleSounds(durationMs=2000, samples=samples, cues=[
  SoundCue(sample=0, atMs=250, gain=1),
  SoundCue(sample=0, atMs=750, gain=0.5)
])
```

Use 1 to 16 samples totaling at most 128,000 encoded characters and
1 to 128 cues. Each cue names a zero-based sample index, a nonnegative
offset in milliseconds and a gain from 0 to 1. Overlapping cues mix.
The whole take lasts 1 to 10,000 whole milliseconds. Every sample must
finish within it after rounding the start to the nearest frame at 48 kHz.
An invalid batch leaves a pending or playing take alone.

A successful call replaces the take and returns its number. Take numbers
increase within a session and may skip values. Read `transportTime()` for
the take number and its playback position in milliseconds. The clock
holds at the end. `stopTransport()` clears both values to zero. The
position measures progress through the audio buffer. Output latency
varies by device and route. `startClockMs` tells when the first frame
of the take reached the output, on the device's steady clock and as the
platform reports it. It is `none` until the platform has a reading, a
few frames into the take, and stays after the end. A very short take,
or one during which the app was too busy to look, can end without one.
If playback stalls, the value moves along with the sounds that follow.

On iOS, playback uses the app's current audio session. The default
[`soloAmbient` category](https://developer.apple.com/documentation/avfaudio/avaudiosession/category-swift.struct/soloambient)
respects Silent mode. If the engine stops before playback finishes,
the clock resets to zero.

### Read notes from a MIDI keyboard

Run `exact module install midi` for standalone iOS, Android or web and
add `device.midi` to `grants` in `app.json`. The app decides which
keyboards to hear and reads the notes at its own pace. Each note carries
the time that the MIDI driver gave it, so the pace does not change the
score.

The [play-along example](schema/src/local/install/midi/play-along.contract)
starts a take of the [audio module](#schedule-short-sounds) and shows how
far into the take each note was played.

```text
task listen when open:
  every(50, read)
action read:
  if !pending(heard):
    send clock = transportTime()
    send heard = readMidi()
```

Keep the `pending(heard)` test. A read takes the waiting notes with it, and
a second `send` drops the answer to the first.

- `openMidi()` answers `granted`, `denied` or `unavailable`. Call it from
  a button press, since a browser asks the user. A browser without
  [Web MIDI](https://developer.mozilla.org/en-US/docs/Web/API/Web_MIDI_API),
  such as Safari, and a device without MIDI answer `unavailable`. On the
  web use HTTPS or localhost.
- `connectInput(id=…)` starts listening to an input and answers whether it
  could. It stays connected until `disconnectInput(id=…)`. Connect as many
  as you like. Declare the mutation `queue`, or a second `send` cancels a
  connection that is still opening.
- `readMidi()` returns the inputs that are present now and the notes since
  the last read. A note has its `input`, a `channel` from 1 to 16, a `note`
  from 0 to 127, where 60 is middle C, a `velocity`, `down` and `clockMs`.
- `closeMidi()` stops all of it.

`clockMs` and the `startClockMs` of `transportTime()` read the same clock.
Subtract them to place a note in the take. For example, a note at 1012 with
a start of 500 was played 512 milliseconds into the take. A note from
before the take is negative, and one after its end is later than the
duration. Compare against `startClockMs` and not `timeMs`, which moves on
while you read. An audio module installed before this field was added
needs the new files. Take `local/audio` out of `packages`, move
`modules/audio` away and install it again.

Up to 512 notes wait for a read. Later ones are left out and counted in
`missed`. Treat every held note as released when `missed` is not zero.
When a keyboard is unplugged or disconnected during a held note, the read
returns one release for each key still down, with a velocity of zero.

The module lists USB keyboards, and Bluetooth keyboards that the system
is already connected to. It does not pair a Bluetooth keyboard, send MIDI or
report pedals and other controllers.

### Draw routes and areas on the web

Run `exact module install maps` and `npm install --prefix modules/maps`
from the app directory. Commit the generated lockfile. The web build
bundles MapLibre GL JS and its styles with the view. Supply your own
[map style](https://maplibre.org/maplibre-style-spec/) and tile sources.
The browser needs WebGL 2 and permission to run blob workers.

```contract
use { map-view, MapCoordinate, MapPolyline, MapMarker } from "local/maps"

component App:
  derive a = MapCoordinate(latitude=10, longitude=20)
  derive b = MapCoordinate(latitude=10.01, longitude=20.02)
  derive line = MapPolyline(id="metro", coordinates=[a, b], color="#d42e12", width=4, zIndex=1)
  derive price = MapMarker(id="flat", coordinate=a, label="$249")
  view:
    map-view styleUrl="/style.json" center=a zoomLevel=12 polylines=[line] markers=[price] width="100%" height=400
```

Serve the style at `/style.json` or change `styleUrl`. Bind `markerpress`
to an action taking the marker ID as a string. Bind `unavailable` to
receive one message per failed style load or rejected edit. If an edit
leaves a route with only one point, for example, the map keeps the
previous route and camera until you supply a valid update.

In the [metro example](schema/src/local/install/maps/metro.contract),
select a price to open an 88 px card. The view binds
`cameraPaddingBottom=(card ? 88 : 0)` to lift the attribution and bottom
controls and keep the center pin above the card. Supply a nonnegative
height in CSS pixels. While the map’s bottom edge is in the screen’s
bottom safe area, the view adds the distance from that edge to the safe
boundary. Zero or an omitted value clears all web map padding.

Toggle the route to see the search area alone. Pass `polygons=[area]` with a `MapPolygon`
that adds `fillColor` to the line fields. Supply at least two distinct
points for a line or three for a polygon. The map closes the polygon.
Use positive widths in CSS pixels and `#rrggbb` or `#rrggbbaa` colors.
Higher `zIndex` paints later. Ties follow list order, polygons first.
Each list needs unique, nonempty IDs. Keep the ID to edit an item and
remove it from the list to hide it. Markers stay above both layers.

## Highlight the spoken text

Run `exact module install speech-synthesis`. Start speech from a button
and pass the language of the text as a BCP 47 tag. A new call replaces
the current utterance, even while the voice loads. The `speech` module
is for microphone input.

```contract
use speak, cancelSpeech, speechSynthesisState, SpeechUtteranceInfo, SpeechSynthesisState from "local/speech-synthesis"

component Reader:
  resource word = speechSynthesisState() as shape SpeechSynthesisState
  mutation reading as shape SpeechUtteranceInfo
  action tea:
    send reading = speak(text="🍵を飲む", lang="ja-JP")
  action stop:
    cancelSpeech()
  view:
    column:
      button "Read" press=tea
      button "Stop" press=stop
      if word.charLength > 0:
        text `Start ${word.charIndex}, length ${word.charLength}`
```

`speak` returns a fresh `id`. The latest sample gives that ID in
`word.utterance`. Use `word.charIndex` and `word.charLength` to paint a
highlight over the original string without moving the selection. Both
count UTF-16 code units. In `🍵を飲む`, start 2 and length 1 select `を`.

Clear the highlight when the length is zero. Stop, completion and errors
clear the ID too. The voice chooses the boundaries. Some browsers and
Android engines speak without reporting a usable range. On the web,
canceling this module’s active utterance clears the window’s speech
queue. Calling `cancelSpeech()` while the module is idle leaves the
queue alone.

## Port a label scanner

Run `exact module install scanner`. If your old app passed a label photo
to a server, keep the existing image picker and pass its encoded JPEG
or PNG bytes to the new source instead. The scanner uses Apple Vision
on the device. It never asks for camera access. Capture needs its own
permission.

```ts
import { readBarcodes, recognizeText } from "local/scanner";

export async function label(image: Uint8Array): Promise<string> {
  const values = await readBarcodes({ image });
  if (values.length > 0) return values[0];
  return (await recognizeText({ image })).join(" ");
}
```

Each call processes the first image with its orientation applied and
limits the longer side to 4,096 pixels. No matches produce an empty
array. An unreadable image fails the call. Display the result for review
before saving it. To customize recognition, edit
`modules/scanner/apple/Provider.swift` and rebuild the app. For example,
turn on `usesLanguageCorrection` for prose. Keep it off for serial numbers.

## Keep files between launches

For named TypeScript sources on iOS, macOS and Android, run
`exact module install storage` and add `"storage.files"` to the
`grants` array in `app.json`. Use the generated imports from `app.ts`.

```ts
import { listFiles, readFile, writeFile, removeFile } from "local/storage";

export async function enqueue(chunk: Uint8Array): Promise<number> {
  await writeFile({ name: "outbox", cache: false, data: chunk, append: true });
  const pending = await readFile({ name: "outbox", cache: false });
  return pending.length;
}
```

Use `cache: false` for a durable queue or a picture the user saved.
With `cache: true`, the system may reclaim space. A write replaces the
file atomically. Setting `append: true` preserves existing bytes under
the same lock. Supply your own record separators. For large queues,
write each item under a unique name and list them with
`await listFiles({ cache: false })`. A missing file fails a read.
`await removeFile({ name: "outbox", cache: false })` returns false
when the file was already absent.

A name has 1 to 191 ASCII letters, digits, hyphens, underscores or dots.
Start with a character other than a dot. Ordinary apps share one directory
across logins. Keep credentials in the account host.

### Files for a signed-in account on iOS

In a standalone app with `partition account keep-sealed`, install storage
and declare the same grant. Call the functions above from `app.ts` after
sign-in. The host selects a directory for the current account. Signing out
closes it and rejects pending operations from that login. Files stay on
the device and reopen when the same account signs in again. A signed-out
operation fails. Remove files before sign-out if the app must delete them.

The account worker implements the standard `local/storage` interface.
It uses separate `Files` and `FileCache` directories inside the partition.
It does not run changes to the installed Swift provider or import files
from the app-wide directory. Keep other local modules out of this product.

### Import Exact 2 files on Apple platforms

This example migrates two required files on an in-place upgrade with
the same bundle ID and container. Quit other writers, including
extensions. In the installed `modules/storage/apple/Provider.swift`,
insert the following just before `return try files.locked(use)`.
Set the list to your app's durable keys. Check the old app's configured
data directory if it used a shared app group or a custom root.

```swift
if !cache {
  let previous = base.appendingPathComponent("exact")
    .appendingPathComponent(id).appendingPathComponent("data")
  if FileManager.default.fileExists(atPath: previous.path) {
    _ = try files.importIfAbsent(from: previous, keys: ["queue", "photo.jpg"])
  }
}
```

The example reads the default Exact 2 `storage.fs.directories.data`
under Application Support. It copies flat files into a sibling staging
directory and compares each copy byte for byte. An exclusive rename
makes the whole set visible at once. If any required key is missing,
unreadable or a symbolic link, the operation fails before activation.
Surface that error and retry after repair. Creating the destination
first, even by listing files, would skip the migration.

The helper leaves the original directory intact. Once the new store
exists it never overwrites it. Test upgrading a copy, writing another
queue item and reopening the app. Verify that both items and the saved
photo survive before retiring the old files. A reinstall that removes
the old sandbox needs an export or backup.

## Send a batch to Supabase on Android

The [Android example](../android/hybrid/tests/fixtures/supabase/README.md)
uses an app-owned `local/supabase` module. A function in `app.ts` calls
`pushNotes({ login, bodies })`. The module restores the anonymous session,
refreshes it if needed and saves the new credentials before the insert.
Only a login identifier crosses into app code. A `secret.keep` grant alone
doesn't give a TypeScript function a store.

## Tell a refresh from a relaunch

If your app saves a marker to detect an interrupted run, save the process
identifier with it. A refresh can start a new runtime in the same process.
Checking the marker alone can make the refresh look like a crash.

The [example screen](../apps/process-identity/app.contract) reads an
identifier on startup and when you press **Read again**. Copy
[the module](../apps/process-identity/modules/diagnostics/) into your
app's `modules/` directory and add `local/diagnostics` to `packages`
in [app.json](../apps/process-identity/app.json). In
[app.ts](../apps/process-identity/app.ts), await the operation each time
you check the marker.

```ts
import { processIdentity } from "local/diagnostics";

export async function readHost(): Promise<string> {
  return await processIdentity();
}
```

Keep one immutable random string in the app's native code. Use a
`static let` in [Swift](../apps/process-identity/modules/diagnostics/apple/Diagnostics.swift)
on iOS and macOS or a top-level `val` in
[Kotlin](../apps/process-identity/modules/diagnostics/android/Diagnostics.kt)
on Android. Storing the value on the module instance gives each session
its own identifier. Creating it in `app.ts` can give you a new value
on the next call.

Compare the strings only for equality. A match means the process survived,
even if the app runtime restarted. Stop the app and launch it again to
see a new value. A different value alone cannot tell you why the previous
process ended. If the read fails, leave the result unknown.

On the [web](../apps/process-identity/modules/diagnostics/web/index.mjs),
the value lasts for one document load. Serve the example over HTTPS or
localhost. Reloading the page changes the value even when the browser
process survives.

## Choose the public interface

Edit `module.contract`. Each package has one public surface. Scope it to
the permissions and dependencies you want to include together. For example,
a decoder that reads bytes and a scanner that uses a camera can share
a record type while shipping independently.

```text
type Reading = {
  value: string,
}

module:
  async describe(label: string) -> Reading
  async import(label: string) -> string
  value ready: boolean
  stream samples: string lossless(8)
  view meter-view:
    prop label: string
    event changed(value: string)
    command focus() once
```

A declaration describes all the members the provider must implement.
Keep helper functions private. Import a shared record with
`use Reading from "local/meter"` in another declaration. Both packages
must be listed. An import used only for its type brings in no provider.

- Use `read` for a single result that a Contract resource can request
  again when its arguments change or the app calls `refresh`.
- Use `async` for an operation that a Contract action sends to a mutation.
  Keep writes here so a resource cannot repeat them.
- Use `present` in place of `async` for foreground UI. Initiate the call
  from a user action. Handle busy, denied and cancelled results.
- Read a published value or a stream as a Contract resource, for example
  `resource last = samples() when shown as shape string else empty()`.
  Closing the gate retires the request. Stop the producer on cancellation.
  An adapter for a push API must bound its own buffering and honor the
  declared delivery policy. Choose `latest-value`, `lossless(n)` or
  `loss-tolerant(n)`. Use a lossless source when every sample matters.
- A view has typed props, events with zero or one payload, and commands.
  Give each command target a stable, unique `id`. Call
  `meter-view.focus(target="first")` from an action after mounting
  `meter-view id="first" label="Meter" height=60`. The view owns cleanup.
  Commands targeting a hidden or retired instance can fail.

In an async function in `app.ts`, you can await an `async` or `present`
operation. For example, add `import { describe as describeMeter } from "local/meter"`
and call `await describeMeter({ label: "A" })`.

TypeScript imports use the declared operation name. Since
`import` is a keyword, give it a local alias with
`import { import as importWord } from "local/meter"` and call
`await importWord({ label: "A" })`.

Use `Uint8Array` for bytes. Keep `read` operations, subscriptions,
published values and view bindings in Contract.

On iOS and macOS, a Swift operation can throw `ModuleCallError.busy` or
`ModuleCallError.invalidArgument`. In an app session, check the rejected
error's `code` in TypeScript or `Failure.code` in Contract for `busy` or
`invalidArgument`. For example, offer a retry for `busy`. The resource,
field and detail stay private. Other Swift errors have no TypeScript code
and use `error` in Contract. An iOS background handler receives the same
TypeScript codes. When a provider throws, both callers receive the
message `native provider declined the request`.

In `exact test`, set up a reply before the step that makes `app.ts` call
a local module operation. For the starter's `read`, add
`answer call "read" with "A"`. This answers every call to `read` in the
test until you replace the reply. To fail one call, use
`fail call "read" as unavailable times 1`.

Use the declared operation name even if `app.ts` imports it under an
alias. If two modules export the same name, use the distinct name shown
in each `No double for` message. An unanswered call fails the test, even
when the `app.ts` function catches the rejection, wins a race without it
or does not await it.

### Share a client across calls in one session

On iOS and macOS, store the client in an instance property of your Swift
module. See the
[iOS counter example](https://exact.expo.dev/docs/learn/typescript#keep-a-client-for-one-ios-session).

On Android, make your client class implement `AutoCloseable`. For a class
named `Reader`, call `context.service(Reader::class.java) { Reader() }` in
each operation or stream that needs it. Calls and streams share one instance
per class in that session. Leave the client open when a call returns or a
stream ends. Exact calls `close()` once when the session ends.

### Keep different kinds of IDs distinct

Use `Id<T>` in `module.contract` when two strings identify different kinds of objects.

```text
type Moved = { card: Id<Card>, deck: Id<Deck> }
module:
  async move(card: Id<Card>, destination: Id<Deck>) -> Moved
```

In Contract, use `parseId<Card>("01")` to create a card ID. In Swift, use
`ExactId_Card(rawValue: "01")` and read its `rawValue` to get the original string.
Both compilers reject a card ID passed as the destination. JSON, Kotlin,
Rust and TypeScript keep the string `"01"`. Local modules require string IDs.

For a view prop, you can declare a default in `module.contract` with
`prop card: Id<Card> = "01"`. Omit the prop to use that ID or pass a typed
value such as `card=parseId<Card>("02")` to override it.

### Read a picked file in place

On iOS, pass the selected `Picked.path` to a Swift provider. This input
filters for ZIP archives without registering the app to open ZIP files.
In `app.contract`, send the path to a mutation and read progress from a stream.

```contract
use importDictionary, importProgress, ImportResult from "local/dictionary"

component App:
  mutation result as shape ImportResult
  resource fraction = importProgress() as shape number
  action pick(files: Picked[]):
    let path = match files.at(0) { case some(f) => f.path, case none => "" }
    if path != "":
      send result = importDictionary(path=path)
  view:
    column:
      input type="file" accept=".zip" change=pick aria-label="Import dictionary"
      progress value=fraction max=1 aria-label="Import progress"
      text (match result { case some(r) => `Entries: ${r.count}`, case none => "" })
```

Grant read access to temporary files in `app.json`.

```json
{
  "app": {"name": "Reader", "id": "org.example.reader"},
  "packages": ["local/dictionary"],
  "grants": ["fs.read app:/tmp"]
}
```

In `modules/dictionary/module.contract`, declare the same capability.

```text
type ImportResult = { count: int }

module:
  requires fs.read
  async importDictionary(path: string) -> ImportResult
  stream importProgress: number latest-value
```

Put this provider in `modules/dictionary/ios/Dictionary.swift`. It counts
entries in a single-disk ZIP with no archive comment or ZIP64 records.
It reads the trailer and the fixed part of each directory entry. Use
your archive library inside `withFile` to validate and import the entries.
This example uses one progress subscription and imports one archive at a time.
Subscribe before starting the import.

```swift
import ExactAppModules
import ExactModules
import Foundation

final class DictionaryModule: ExactModule {
  private var progress: AsyncStream<Double>.Continuation?

  func importProgress(context: CallContext) -> AsyncStream<Double> {
    progress?.finish()
    return AsyncStream(bufferingPolicy: .bufferingNewest(1)) { continuation in
      progress = continuation
      continuation.yield(0)
    }
  }

  func importDictionary(context: CallContext, args: LocalDictionary_ImportDictionaryArgs)
    async throws -> ImportResult
  {
    try await self.context.withFile(args.path, for: context) { [progress] url in
      let file = try FileHandle(forReadingFrom: url)
      defer { try? file.close() }
      let invalid = CocoaError(.fileReadCorruptFile)
      let size = try file.seekToEnd()
      guard size >= 22 else { throw invalid }
      try file.seek(toOffset: size - 22)
      guard let end = try file.read(upToCount: 22), end.count == 22,
        end.starts(with: [80, 75, 5, 6, 0, 0, 0, 0]), end.suffix(2).elementsEqual([0, 0])
      else { throw invalid }
      func number(_ data: Data, _ range: Range<Int>) -> UInt64 {
        data[range].reversed().reduce(0) { ($0 << 8) + UInt64($1) }
      }
      let count = number(end, 10..<12)
      var offset = number(end, 16..<20)
      guard count < 65535, count == number(end, 8..<10),
        offset + number(end, 12..<16) == size - 22
      else { throw invalid }
      progress?.yield(count == 0 ? 1 : 0)
      for index in 0..<count {
        try Task.checkCancellation()
        try file.seek(toOffset: offset)
        guard let entry = try file.read(upToCount: 46), entry.count == 46,
          entry.starts(with: [80, 75, 1, 2])
        else { throw invalid }
        offset += 46 + number(entry, 28..<30) + number(entry, 30..<32) + number(entry, 32..<34)
        guard offset <= size - 22 else { throw invalid }
        progress?.yield(Double(index + 1) / Double(count))
      }
      guard offset == size - 22 else { throw invalid }
      try Task.checkCancellation()
      return ImportResult(count: Int64(count))
    }
  }
}
```

The URL names a private read-only copy. Keep all reads inside the closure.
When the call is cancelled, `Task.checkCancellation()` throws at the next
entry. Exact waits for the closure to finish before deleting the copy.
The picked file remains available for retry until you remove it or the
session ends. For small files,
`try await self.context.readFile(args.path, for: context)` returns all the
bytes. To discard the pick, also declare `requires fs.write`, grant
`"fs.write app:/tmp"` and call `try await self.context.removeFile(args.path, for: context)`.

### Keep 64-bit IDs and revisions exact

An `int` in `module.contract` is an `Int64` in Swift and a `number` in
Contract and TypeScript. The safe range is **−9007199254740991 through
9007199254740991**, inclusive. On iOS and macOS, an operation rejects
the whole result if any `int` falls outside that range, even inside a
record or list. In `app.ts`, the promise rejects before the caller sees
a rounded value.

If a SQLite row ID or revision counter can use all 64 bits, declare it
as a `string` in `modules/ledger/module.contract`.

```text
type Row = { id: string, revision: string }
module:
  async latest() -> Row
```

Convert each integer directly to decimal in the Swift provider.

```swift
func latest(context: CallContext, args: LocalLedger_LatestArgs) async throws -> Row {
  let row = try await store.latest()
  return Row(id: String(row.id), revision: String(row.revision))
}
```

Keep both strings in `app.ts`. Converting them to numbers would make
`"9007199254740992"` and `"9007199254740993"` compare equal.

```ts
import { latest } from "local/ledger"

export async function rowKey(): Promise<string> {
  const row = await latest()
  return row.id + "/" + row.revision
}
```

## Read a page from a local module

Use `read` for a query that returns one result and is safe to repeat.
Declare it in `modules/cards/module.contract` and add `"local/cards"`
to `packages` in `app.json`.

```text
type SearchPage = { title: string }
module:
  read searchCards(deckID: string, query: string, offset: number) -> SearchPage
```

In `app.contract`, import the operation and its result. Contract checks
the named arguments against the declaration. No `app.ts` is needed.

```contract
use searchCards, SearchPage from "local/cards"

component App:
  state deckID = "birds"
  state query = "red"
  state offset = 0
  resource page = searchCards(deckID=deckID, query=query, offset=offset) as shape SearchPage
  action blue:
    query = "blue"
  action next:
    offset = offset + 1
  action again:
    refresh page
  view:
    column padding=32 gap=20:
      if failed(page):
        text "Search failed"
      if !pending(page) && !failed(page):
        text page.title testId="title"
      button "Blue" press=blue testId="blue"
      button "Next" press=next testId="next"
      button "Refresh" press=again testId="again"
```

On iOS and macOS, put this provider in `modules/cards/apple/Cards.swift`.
Replace the example lookup with your database query.

```swift
import ExactAppModules
import struct ExactModules.CallContext

final class CardsModule: ExactModule {
  func searchCards(context: CallContext, args: LocalCards_SearchCardsArgs) async throws -> SearchPage {
    let bird = args.query == "red" ? "red kite" : (args.offset == 0 ? "blue jay" : "blue tit")
    return SearchPage(title: args.deckID + " / " + bird)
  }
}
```

Press **Blue** and **Next** to see “blue jay” and “blue tit”. A late
“red kite” cannot replace either page. **Refresh** repeats the current
query. To try a view edit with the same linked provider, change only
`state query = "red"` to `state query = "blue"` and rebuild the plan.
The first page now shows “blue jay”. Changing an operation from `async`
to `read` changes the module interface and requires a new app build.

Android, the web and Linux use their own [provider entries](#implement-the-same-member-on-each-host)
with the same Contract. Linux supports required scalar arguments and
scalar results or records of scalars.

## Cancel a thumbnail read when its key changes

On iOS and macOS, key the row by photo ID and the read by size and URL.
Resizing the window can then request a new thumbnail without replacing
the row.

Declare one operation in `modules/thumbnail/module.contract` and add
`"local/thumbnail"` to `packages` in `app.json`.

```text
module:
  async dimensions(url: string, size: number) -> string
```

A direct Contract call to this `async` operation needs a mutation. To
use it as a read, expose a named source in `app.ts`.

```ts
import { dimensions } from "local/thumbnail";

export async function readSize(url: string, size: number): Promise<string> {
  return await dimensions({ url, size });
}
```

In `app.contract`, declare the resource over `photos` in the root component.
A component inside a `for` row cannot own this request. Changing a `task`
key restarts its timer. It leaves any call the action already sent in flight.

```contract
type Window = {
  width: number,
}

type Photo = {
  id: number,
  url: string,
}

component App:
  state photos: Photo[2] = [Photo(id=1, url="a.jpg"), Photo(id=2, url="b.jpg")]
  resource window = exactViewport() as shape Window
  derive size = window.width < 600 ? 64 : 128
  resource labels = readSize(p.url, size) for p in photos key=`${size}:${p.url}` as shape string
  action remove(id: number):
    photos = photos.filter(p => p.id != id)
  view:
    column:
      for p, i in photos key=p.id:
        row gap=12 align-items="center":
          text p.url
          text (match labels.at(i) { case some(label) => label, case none => "" })
          button "Remove" press=remove(p.id) testId=`remove-${p.id}`
      if failed(labels):
        text "Could not read a thumbnail"
```

`labels` follows the order of `photos`, even when replies arrive out of
order. Rows with the same URL and size share a read. Removing the last
photo with that key retires its request. Scrolling the row out of view
leaves it in `photos`, so the read continues.

In `modules/thumbnail/apple/Thumbnail.swift`, supply your own async
`readThumbnailSize(url:size:)` helper. Have it resolve the relative URL,
decode off the main actor and return a label such as `64 × 48`.

```swift
import ExactAppModules
import struct ExactModules.CallContext

final class ThumbnailModule: ExactModule {
  func dimensions(
    context: CallContext, args: LocalThumbnail_DimensionsArgs
  ) async throws -> String {
    try Task.checkCancellation()
    let label = try await readThumbnailSize(url: args.url, size: args.size)
    try Task.checkCancellation()
    return label
  }
}
```

Shrink the window from 900 to 480 points. When Exact commits the change,
it retires the 128-pixel requests and asks for 64-pixel thumbnails.
The Apple host calls `cancel()` on each old Swift task still running
when it receives the notice. Cancellation is cooperative. The reader
can stop early or finish anyway. If it returns after cancellation,
the second `Task.checkCancellation()` throws.

Return the label to Exact and let Contract display it. The host discards
a cancelled task's result. Even if the reply races ahead of the host's
cancellation notice, the engine rejects replies to retired requests.
A late 128-pixel answer cannot overwrite the 64-pixel label.

## Implement the same member on each host

The [Shop example](../apps/shop/modules/) contains complete providers
for a reusable input and the operation that normalizes its text. The
[screen](../apps/shop/app.contract) imports them as follows.

```text
use normalize as normalizeItemCode from "local/item-code"
use item-entry from "local/item-entry"
```

When the input emits `entered`, the screen sends
`normalizeItemCode(value=value)` to its `itemCode` mutation. Only a
successful reply updates the query. The text field and service can be
replaced separately.

A Contract source in an installed package can import the same
`local/<slug>` providers. Each app that uses the package resolves the
import against its own `packages` list in `app.json` and its own
`modules/<slug>/` directory.

| Host | Provider entry | Libraries and resources |
|---|---|---|
| Web | Export operations from one `web/index.mjs`, `index.js` or `index.ts`. Each receives an options object and a context with an abort signal. Export `implementation(context)` for per-session state. | Use statically resolvable imports within the app. The publisher bundles lazy imports into the same content-addressed module. A second output such as an extracted CSS file requires separate packaging. |
| iOS and macOS | Put shared Swift in `apple/`, and platform-specific files in `ios/` or `macos/`. Give each selected file a distinct name. Import `ExactAppModules`, subclass `ExactModule` and implement the generated method signature. An operation, stream or published value named after a Swift keyword keeps its name, written in backticks, as in `` func `import`(context: CallContext, args: LocalMeter_ImportArgs) async throws -> String ``. The generator also puts backticks around Swift keywords used to name arguments, record types and fields, view properties or view commands, as in `` public let `default`: String ``. Wire keys and argument validation errors use the declared names without backticks. | Put a Swift package under `SDK/<Product>/Package.swift` in the platform directory. Use the product name for its directory. [Pin Swift dependencies](#pin-swift-dependencies) in `modules/Package.resolved`. Use `Resources/*.bundle` and `Frameworks/<sdk>/*.framework` for native inputs. Put Metal shaders (`.metal`) and their headers beside the Swift files. A shader in `ios/` or `macos/` includes a shared header as `"../apple/Name.h"`. The build compiles the shaders of all selected modules into the app's default library, which [`makeDefaultLibrary()`](https://developer.apple.com/documentation/metal/mtldevice/makedefaultlibrary()) and SwiftUI's [`ShaderLibrary.default`](https://developer.apple.com/documentation/swiftui/shaderlibrary) open, so give each function a name of its own. An iOS module without Swift sources can [answer its operations in Rust](#write-an-ios-provider-in-rust). |
| Android | Put Kotlin sources under `android/` in the generated package. Implement a suspending function with `ExactModuleContext` first, followed by the declared arguments in order. | Place JARs and AARs alongside the Kotlin provider. Give resource libraries distinct namespaces. A byte-identical shared archive is packaged once. |
| Linux | Put the provider in one `linux/lib.rs`. Any other file or directory in `linux/` is refused. Import the generated `super::api` module. For `async` and `read` operations, implement `Operations` on a `pub struct Provider` that implements `Default`. For `present` operations, implement `Presentations` on a `pub struct Presenter`. For a view, implement the view's `Implementation` on a `pub struct` named after the view in PascalCase, such as `ItemEntry`. Its `widget` method returns a `gtk::Widget`. | The provider builds against the `exact-linux` crate alone, and any other compiler input is refused. Keep it self-contained in `lib.rs`. Use GTK from `exact_linux::desktop::views::gtk`. Operation arguments and view props must be required `bool`, `number`, `string` or `Id<T>` values, and view events take no payload or one of those types. A result can also be `unit` or a record of such fields. A Linux module can require at most one capability: `clipboard.write` or `media.camera`. With a capability, it needs at least one operation, and every operation must be `present` and return `bool` (`media.camera` also allows `string` or `Id<T>` and needs a view). A view command must use `once` and take only required `bool`, `number`, `string` or `Id<T>` arguments, none named `target`. Streams and published values are refused. An app that uses Linux modules cannot also use an `app.ts` worker, a Rust query worker or custom protocol handlers. |
| Windows | Put the provider in one `windows/lib.rs`, written as for Linux. For `async` and `read` operations, implement `Operations` on a `pub struct Provider` that implements `Default`. Any other file or directory in `windows/` is refused. | Call Win32 through `super::api::windows_sys`, the [`windows-sys`](https://docs.rs/windows-sys) crate. The provider can use no other crate. Arguments and results are those of a Linux operation. A module can require `clipboard.write` and `device` grants that the app lists. An `image` can show a file that the provider saved in `data_dir()`, as `app:/data/modules/<name>/<file>`. For a stream, the function also takes a `Sender`, and a stream can have arguments. `present` operations, published values and views are refused. The app can also have an `app.ts`, though `app.ts` cannot call the module. |

For a Swift package that returns records, see [Reuse a Swift package
result](#reuse-a-swift-package-result).

### Write an iOS provider in Rust

Put the provider in `modules/<slug>/rust/lib.rs`, written as for Linux.
iOS builds it when `ios/` and `apple/` contain no Swift, so delete the file
that `exact module new` put in `ios/`. For a module that declares
`read catalog(source: string, limit: number) -> Page`, which a Contract
[resource can request](#read-a-page-from-a-local-module), the provider can
be as follows.

```rust
use super::api::{CatalogArgs, Context, Operations, Page};

#[derive(Default)]
pub struct Provider;

impl Operations for Provider {
    fn catalog(&mut self, _: &Context, args: CatalogArgs) -> Result<Page, String> {
        let entries = catalog::read(&args.source, args.limit as usize)?;
        Ok(Page { title: entries.title, count: entries.rows.len() as f64 })
    }
}
```

To use other crates, add a `Cargo.toml` to `rust/`, run
`cargo generate-lockfile` there and check in the `Cargo.lock`. For a crate in
the app’s `catalog` folder, the manifest can be as follows.

```toml
[package]
name = "library"
version = "0.1.0"
edition = "2024"

[lib]
path = "lib.rs"

[dependencies]
catalog = { path = "../../../catalog" }

[workspace]
```

A dependency can name one of the app’s own crates by `path`. Keep that crate
in a folder of its own, because a change to a file there requires a new
[native release](#check-an-update). The build compiles the provider as a
static library in one codegen unit, with the dependencies, features,
patches and `[profile.release]` settings of its manifest. It ignores the
`rustflags`, the compiler and the wrappers of a Cargo configuration. It
refuses a build script in the provider’s own package, vendored crates, and
a local crate that only a Cargo configuration names or only a downloaded
crate uses.

The provider and its crates compile without your environment variables, such
as `RUSTFLAGS` or one that `env!` names. Put a value that they need in the
`[env]` table of `rust/.cargo/config.toml`. The Cargo configuration of your
computer applies too, but [an update](#check-an-update) does not notice a
change to it.

A dependency’s build script or macro can generate code from the files of
its crate. Keep what it reads or links there, because an update does not
notice a change to a file elsewhere. The build refuses one that the script
names in `rerun-if-changed`, even if it does not exist yet, and cannot see
one that nothing names. It also refuses a path that goes through a link, or
through another folder and back, as in `../other/../words/list.txt`. If a
macro reads hidden files or tests of the crate that calls it, give that
crate a build script, so that an update notices a change to them.

The provider compiles only inside the app, where `super::api` exists. Put
logic that you want to test with `cargo test` in a crate of its own.

Each session has its own provider, which opens on the first call, runs on
its own thread and answers one call at a time. Stop long work when
`context.cancelled()` answers `true`. An `Err` or a panic fails the call
with the message `native provider declined the request`. After a panic, the
module’s later calls in that session fail too. Save files under
`context.data_dir()`. Create the directory first.

Arguments are those of a Linux operation. A result can also hold lists,
optional fields and other records, as in
`type Page = { rows: Row[], best: Row? }`, but no bytes or enums. Views,
streams, published values and `present` operations need Swift. The build needs
[Rust](https://rustup.rs) and the target `aarch64-apple-ios`, or
`aarch64-apple-ios-sim` for the simulator. Each module in Rust brings its
own copy of the standard library, so keep related operations in one module.
Two modules cannot use the same distributed slice, as in `linkme`.
`exact dev ios` watches the app’s folder. Press `r` after an edit in a crate
outside it.

For a dynamic Apple framework, select the platform directory
`iphoneos`, `iphonesimulator` or `macosx` inside `Frameworks/`. Supply the
matching architecture, deployment target, bundle identifier, executable
and `FMWK` package type. Give the binary an install name such as
`@rpath/Reader.framework/Reader`. A versioned macOS framework can use
`@rpath/Reader.framework/Versions/A/Reader` with the normal relative
aliases. Include each non-system framework dependency separately on
the same platform. Keep nested executable code out of the bundle.
The simulator and macOS builders sign the embedded code before the app.
A device build needs a provisioning profile and a signature before installation.

An Android AAR can supply compiled classes, resources and native libraries.
Approve the permissions it requests in `app.json` under `android.permissions`
and [its native code](#approve-native-code-in-an-android-library) under
`android.contributions`. The builder compiles resources with `aapt2`. Check
resource names for conflicts across packages.
Files in `res/raw` can also have no extension or end in `.binarypb`.

The builder collects nonempty `third_party_licenses.txt` files from AARs
in the app’s `ExactNotices.txt` asset. Each distinct text appears once,
under the name of the first archive that supplies it. To display the
licenses, read the asset with Android’s `AssetManager.open` method.
The builder omits the asset when no library supplies license text.

An AAR cannot raise the app's minimum Android API. The default is 29.
If your library needs Android 11 and you can drop support for Android 10,
set `host.android.minSdkVersion` to the integer `30` in `app.json`.

```json
{
  "host": {
    "android": {
      "applicationId": "org.example.shop",
      "minSdkVersion": 30
    }
  }
}
```

Choose an API from 29 through 36 that the installed NDK supports.
Write an integer without a decimal point. Apps with an embedded game
world require exactly 33. The app targets API 36 even if an AAR names a
different target. Omit `android:targetSdkVersion` from your module’s own
manifest fragment. Without NDK metadata, `exact check` checks the declared
minimum against the API bounds alone.
On Windows, restage the host pack after changing the minimum.
If a library needs a higher API than the app supports, select a compatible
version of the library or raise the app minimum and rebuild.

### Approve Android library declarations

Create `android/AndroidManifest.xml` at the app root. Copy the declarations
you accept from the selected libraries. Match their Android attributes.
The following example approves a service query and an optional feature,
then removes one library’s permission request.

```xml
<manifest xmlns:android="http://schemas.android.com/apk/res/android"
          xmlns:tools="http://schemas.android.com/tools">
  <queries>
    <intent><action android:name="example.store.BIND"/></intent>
  </queries>
  <uses-feature android:name="android.hardware.wifi" android:required="false"/>
  <uses-permission android:name="android.permission.ACCESS_WIFI_STATE"
                   tools:node="remove" tools:selector="example.store"/>
</manifest>
```

A library query can name a package or an intent with one literal action.
Inside `<application>`, copy a literal `<meta-data>` name and value or a
private `<activity>` with a fully qualified class name, explicit
`android:exported="false"` and no children. An activity can also specify
`android:configChanges`, `android:launchMode` and `android:theme`.
Only requested declarations enter the app. A module’s own manifest
cannot approve a library. Besides permissions it can declare
[services of its own](#run-an-android-service-from-a-module) and the query
for the `android.intent.action.TTS_SERVICE` intent.

For a provider, copy its authority, export and enablement settings,
permissions, metadata and intent filters. Keep `${applicationId}` in
authorities and callback hosts so a package override also changes them.
It can stand alone or precede a suffix such as `.sync`. Each provider
needs a distinct authority after substitution.
On the application, copy `android:supportsRtl="true"` if the library requests it
and `android:appComponentFactory` if the library sets it, as AndroidX Core does
with `androidx.core.app.CoreComponentFactory`.

```xml
<application>
  <provider android:name="example.SyncProvider"
            android:authorities="${applicationId}.sync"
            android:exported="false">
    <meta-data android:name="example.mode" android:value="local"/>
  </provider>
</application>
```

An exported service, receiver, activity alias or enabled provider needs an
explicit permission. If you have not approved a component, or your copy
differs, the error prints the element to add. Several libraries can declare
parts of one service, such as the entries of a component registry. Approve
one element that holds every part.

AndroidX declares a permission under `${applicationId}` with the protection
level `signature`. Only your app can hold it. Copy the `<permission>` element.
It also approves the request for it, which needs no entry in `app.json`.

Approve the target of an activity alias as an
activity. An exported activity must have an intent filter. Copy its actions,
categories and any scheme and host pairs. If the activity declares a theme,
copy the full reference, such as `@style/Auth` or
`@android:style/Theme.Translucent.NoTitleBar`. Keep library callback schemes
out of the app’s `protocol_handlers` so each link has one recipient.

Use literal metadata values under `androidx.startup.InitializationProvider`.
The value `androidx.startup` identifies an initializer by its class name.
Providers, receivers, services and initializers need a public no-argument
constructor.
To omit Profile Installer, remove its provider contribution and receiver with
`tools:selector="androidx.profileinstaller"`. Remove the provider from
`androidx.startup` only if no other selected library still declares it.

A removal must match one declaration. It can also drop a component that Exact
refuses, such as an exported service without a permission. Copies of the same
AAR count once.
Use the library manifest’s package as `tools:selector` to distinguish
libraries. Omit the selector for a unique match in an AAR without a
package. Required features cannot be removed.

To keep an independent app permission, declare it in this file without
the marker and approve it in `app.json` under `android.permissions`.
Android grants the permission to the whole app, including its libraries.
To prompt with `context.requestPermission` after removing a library’s
request, add the same `<uses-permission>` to the calling module’s
`modules/<slug>/android/AndroidManifest.xml` and call from a `present`
operation.

Run `exact check android` or `exact build android --plan` to check selected
module manifests and adjacent AARs and JARs. Archive inspection requires
`python3`. Neither command runs Gradle. A full build also checks the libraries
Gradle produces and resolves any remaining removals. Choose libraries
without embedded assets. An AAR can hold AIDL files that only declare its
own classes as parcelable, not interfaces. The builder leaves out a
library’s baseline profile, which speeds up launches but changes no behavior.

### Approve native code in an Android library

An AAR can carry compiled C or C++ code under `jni/`. Approve each file for
`arm64-v8a` in `app.json`. Name a library from Gradle by its Maven coordinate
with the version, and an AAR in the module by its path there.

```json
{
  "android": {
    "contributions": {
      "org.maplibre.gl:android-sdk-opengl:13.6.1": [
        "jni/arm64-v8a/libmaplibre.so"
      ],
      "android/meter.aar": ["jni/arm64-v8a/libmeter.so"]
    }
  }
}
```

If an approval is missing, `exact check android` or the build prints the name
and the entry to add. Native code runs with every permission of the app.

Android apps from Exact run on 64-bit Arm. The builder skips the files for
other processors, and `prefab/`, which only C++ builds use. Each approved file
must support [16 KB pages](https://developer.android.com/guide/practices/page-sizes).
It can load the [NDK libraries](https://developer.android.com/ndk/guides/stable_apis)
of Android 10 and other approved files. Two libraries can include the same
file, such as `libc++_shared.so`, only if the bytes match.

In an app with approved native code, the shrinker keeps `native` methods and
everything marked `@Keep` from `androidx.annotation` in all Android libraries,
as Android's default rules do. If native code finds another class or method by
name, keep it with a consumer rule.

### Keep Android classes used through reflection

Ship consumer rules in the AAR’s `proguard.txt` or under `META-INF/proguard/`
in a JAR. For example, a library that calls `Bridge.ping` by name can keep
the class and that method with this rule.

```proguard
-keep class example.bridge.Bridge {
    public static java.lang.String ping();
}
```

Selecting the library approves its rules. A rule and its `-if` condition
can match the classes of the library, of the libraries that it depends on
and of those that use it. The provider Kotlin of your modules uses every
library. A locked Gradle project names the dependencies. An adjacent AAR
or JAR names none, so it counts as using every library of its module and
as used by them. A rule never matches a class of the Exact host.

Exact replaces each class pattern with the names that it matches there. A
class name can refer to a wildcard in the class name or in a type of the
condition, such as `<1>JsonAdapter`. The build leaves out three kinds of
rules:

- A rule that matches no class. The build prints its archive, file and line.
- An `-assumenosideeffects`, `-assumevalues` or other `-assume…` rule. It only
  lets R8 remove more code, and R8 also applies it to superclasses and
  subclasses outside the library.
- An `-identifiernamestring` rule. It updates strings that name a renamed
  class, and Exact renames no class.

`assets/ExactKeep.json` in the APK lists the rules of the last two kinds.

Exact refuses an app-wide switch, a file include or a request to write
output and reports the archive, file and line. Remove that option from the
library’s consumer rules.

For `ServiceLoader`, put the public provider’s binary name on a line in
`META-INF/services/<service binary name>`. Supply the service class and
a public no-argument constructor on the provider, and make the provider
implement the service. Exact does not check that. Exact combines providers
once per name and checks the descriptors and classes in the signed APK.

### Run an Android service from a module

Work that has to go on after the user leaves the app, such as recording a
track, needs a [foreground service](https://developer.android.com/develop/background-work/services/fgs).
Write the class in the module’s Kotlin package and declare it in the module’s
`android/AndroidManifest.xml`, here for `local/recorder`:

```xml
<manifest xmlns:android="http://schemas.android.com/apk/res/android">
  <uses-permission android:name="android.permission.FOREGROUND_SERVICE"/>
  <uses-permission android:name="android.permission.FOREGROUND_SERVICE_LOCATION"/>
  <application>
    <service android:name="exact.local.recorder.RecorderService"
             android:exported="false"
             android:foregroundServiceType="location"/>
  </application>
</manifest>
```

The app decides. Copy the `<service>` element to the app’s own
`android/AndroidManifest.xml` and list the permissions in `app.json` under
`android.permissions`. If the copy is missing or differs, `exact check android`
prints the element to add.

Start the service from a `present` operation, while the app is visible:

```kotlin
suspend fun start(context: ExactModuleContext): String {
    if (!context.requestPermission("android.permission.ACCESS_FINE_LOCATION")) return "denied"
    val app = context.androidContext ?: return "unavailable"
    app.startForegroundService(Intent(app, RecorderService::class.java))
    return "started"
}
```

The service has to call `startForeground` with a notification within a few
seconds. Each [type](https://developer.android.com/develop/background-work/services/fgs/service-types)
has its own permission. Google Play asks for the reason that an app uses it.

### Lock a Gradle library

To use a Gradle library, keep the Kotlin adapter alongside a standalone
`android/SDK/` project. Supply a Java library or an Android library with
a release variant, settings and build files, `gradle.lockfile` and
`gradle/verification-metadata.xml`. Enable
`dependencyLocking { lockAllConfigurations() }`. With the project's
Gradle and JDK installed, generate the lock and checksums from the SDK
directory. For a Java library use the following command.

```sh
gradle --write-locks --write-verification-metadata sha256 assemble dependencies --configuration runtimeClasspath
```

For an Android library use `assembleRelease` and `releaseRuntimeClasspath`.
Review and check in the pins. Exact invokes Gradle offline on a copy of
the selected inputs. Warm the cache or include a local Maven repository
in the SDK. All build profiles use the same locked release selections.

An app has one Kotlin standard library, the one of the compiler that builds
it. The Android Gradle plugin asks for its own version, and a library can ask
for a newer one. In an Android library's `build.gradle`, set the version that
`kotlinc -version` prints:

```groovy
kotlin { coreLibrariesVersion = '2.1.20' }
dependencies {
    constraints {
        api('org.jetbrains.kotlin:kotlin-stdlib') { version { strictly '2.1.20' } }
    }
}
```

Align the versions and checksums of shared libraries. If two JARs define a
class, keep one copy or share
the same JAR byte for byte, as the Stocktake camera and labels providers do.

## Pin Swift dependencies

If two modules depend on remote Swift packages, resolve them together.
Running `swift package resolve` inside one SDK sees only its dependencies.
SwiftPM ignores that SDK's lock when building the app. Exact builds the
selected products together for each target. Both iOS and macOS read
`modules/Package.resolved` with automatic resolution disabled.

Set the minimum OS each library supports in its `Package.swift`. For
example, a package using SQLiteData 1.13.0 can declare
`platforms: [.iOS(.v16), .macOS(.v13)]`. SwiftPM builds each dependency
at its own minimum. The provider and app keep the app’s `minimumOS`,
which must be high enough to use the selected products.

To create the shared lock, give SwiftPM one temporary package that
depends on every selected product. Start with an empty `.exact/SwiftPins/`
in your app and save this as `.exact/SwiftPins/Package.swift`. Replace
the paths and product names with yours.

```swift
// swift-tools-version: 6.0
import PackageDescription

let package = Package(
  name: "SwiftPins",
  dependencies: [
    .package(path: "../../modules/books/ios/SDK/BookKit"),
    .package(path: "../../modules/labels/ios/SDK/LabelKit")
  ],
  targets: [
    .target(name: "SwiftPins", dependencies: [
      .product(name: "BookKit", package: "BookKit"),
      .product(name: "LabelKit", package: "LabelKit")
    ])
  ]
)
```

Here the `macos/SDK/` packages require the same dependencies as their
`ios/SDK/` counterparts, so each product appears once. Include any
macOS-only products with their `macos/SDK/` paths. A shared dependency
needs a version that satisfies both platforms.

Run this from the app directory to create the lock or refresh it after
a manifest change. SwiftPM keeps existing pins that still satisfy the
requirements. If resolution fails, the app's lock stays untouched.

```sh
(
  set -e
  pins=.exact/SwiftPins
  mkdir -p "$pins/Sources/SwiftPins"
  touch "$pins/Sources/SwiftPins/Anchor.swift"
  if [ -f modules/Package.resolved ]; then
    cp modules/Package.resolved "$pins/"
  fi
  xcrun swift package --package-path "$pins" resolve
  cp "$pins/Package.resolved" modules/
)
```

To [update dependencies](https://docs.swift.org/main/documentation/packagemanagerdocs/resolvingpackageversions/)
within the declared ranges, replace `resolve` with `update`. To request an
update for one package, use its `identity` from the lock, for example
`update pagestore`.

Review and commit `modules/Package.resolved` with the SDK manifests.
Leave `.exact/SwiftPins/` out of version control. From a clean checkout,
run `exact build ios --sdk simulator` and `exact build macos`. Both builds
should use the committed pins without changing the lock.

## Reuse a Swift package result

On iOS and macOS, a provider must return the Swift type Exact generates
from `module.contract`. A package type with the same fields is a different
Swift type. For a small, one-shot query, use `Codable` to convert the
result without writing another struct or copying each field by hand.
This costs one extra JSON encode and decode per call.

Suppose your `Lexicon` package uses SQLiteData and returns this row.

```swift
import Foundation
import SQLiteData

@Table("words")
public struct WordSummary: Codable, Sendable {
  public let id: String
  public let spelling: String
  public let reading: String?
  public let due: Date?
  public let day: String
}
```

Keep the database and query in the package. Inside
`public func lookup(id: String) async throws -> WordSummary`, use the
package's open database and its error for a missing row.

```swift
return try await database.read { db in
  guard let row = try WordSummary.find(id).fetchOne(db) else {
    throw LookupError.missing
  }
  return row
}
```

Add `"local/words"` to `packages` in `app.json`. Give the reply a distinct
name in `modules/words/module.contract`.

```text
type WordReply = { id: string, spelling: string, reading: string?, due: number?, day: string }

module:
  async lookup(id: string) -> WordReply
```

Put the `Lexicon` package in `modules/words/ios/SDK/Lexicon/` for iOS
and `modules/words/macos/SDK/Lexicon/` for macOS. [Pin its dependencies](#pin-swift-dependencies)
in `modules/Package.resolved`. For C imports such as `GRDBSQLite`, select
an Xcode whose `xcrun swift build --help` lists `swiftbuild` under
`--build-system`. Exact reads the module maps and header paths from
Swift Build’s `manifest.pif` and passes them to Swift.
Use the same provider in `modules/words/apple/Words.swift` on both hosts.

```swift
import ExactAppModules
import struct ExactModules.CallContext
import Foundation
import Lexicon

final class WordsModule: ExactModule {
  func lookup(
    context: CallContext, args: LocalWords_LookupArgs
  ) async throws -> WordReply {
    let word = try await Lexicon.lookup(id: args.id)
    let encoder = JSONEncoder()
    encoder.dateEncodingStrategy = .millisecondsSince1970
    let data = try encoder.encode(word)
    return try JSONDecoder().decode(WordReply.self, from: data)
  }
}
```

In `app.ts`, add `import { lookup } from "local/words"` and call
`await lookup({ id: "1" })` inside an async function. Check that the
package's JSON keys and types match the declaration. Swift's decoder
ignores extra keys.

Use Unix milliseconds for an instant. Foundation’s default encodes midnight
UTC on 2001-01-01 as `0`. That number decodes successfully but displays
1970-01-01. With the encoder above, `due` is `978307200000` and
`formatDate(978307200000, 0, "iso")` returns `"2001-01-01"`. Unwrap
`due` with `match` before calling `formatDate`. Keep a calendar day such
as `"2024-02-29"` in `day` as a `YYYY-MM-DD` string so a time zone change
cannot shift it.

For `{"id":"1","spelling":"猫","day":"2024-02-29"}`, Swift decodes both
`reading` and `due` as `nil`. Exact sends both keys with `null`. A reading
of `"ねこ"` passes through unchanged. A missing `id`, `spelling` or `day`
throws `DecodingError.keyNotFound`.

When saving a `WordReply` back to Swift, set the matching strategy on
the decoder that constructs the package row.

```swift
let decoder = JSONDecoder()
decoder.dateDecodingStrategy = .millisecondsSince1970
let word = try decoder.decode(WordSummary.self, from: JSONEncoder().encode(reply))
```

### Stream a Swift fetch model

On iOS and macOS 26 or later, expose one [SQLiteData model per window](https://exact.expo.dev/docs/platforms/macos#open-a-persistent-store-while-windows-load).
Set each target's `minimumOS` to `"26.0"`. If you put the example's
`WordKit` in `SDK/WordKit/`, declare `platforms: [.iOS("26.0"), .macOS("26.0")]`
in its `Package.swift`. [Pin the dependencies](#pin-swift-dependencies)
and let SwiftPM build them at their own minimums. This lets
`PerceptionCore` 2.0.12 use `Bindable`, which is obsolete on iOS 17 and
macOS 14. Add `"local/words"` to `packages` and start the account before
creating the providers.

Use this declaration in `modules/words/module.contract`.

```text
type WordPage = { rows: string[], total: int, loading: bool, readFailed: bool, failedAttempt: int }
module:
  stream words: WordPage latest-value
  async retryOpen(attempt: int) -> bool
  async addWord(word: string) -> bool
```

Use the generated initializer to convert each snapshot. In
`modules/words/apple/Words.swift`, capture the login once. A delayed
write from this window must never reach the next login.

```swift
import ExactAppModules
import struct ExactModules.CallContext
import WordKit

final class WordsModule: ExactModule {
  private weak var account = Account.current
  private var output: AsyncStream<WordPage>.Continuation?

  func words(context: CallContext) -> AsyncStream<WordPage> {
    output?.finish()
    return AsyncStream(bufferingPolicy: .bufferingNewest(1)) { continuation in
      output = continuation
      guard let account else { return continuation.finish() }
      account.observe(continuation, makePage: WordPage.init)
    }
  }

  func retryOpen(context: CallContext, args: LocalWords_RetryOpenArgs) async throws -> Bool {
    guard let account else { throw CancellationError() }
    return account.retry(args.attempt)
  }

  func addWord(context: CallContext, args: LocalWords_AddWordArgs) async throws -> Bool {
    guard let account else { throw CancellationError() }
    try await account.insert(args.word)
    return true
  }

  override func destroy() {
    output?.finish()
    output = nil
  }
}
```

Mount one resource per window. Closing it cancels the reader through
`onTermination`. A fast open can replace the loading snapshot before
the first frame, so also check `current(page)`.

```contract
use WordPage, words, retryOpen, addWord from "local/words"

component App:
  resource page = words() as shape WordPage
  mutation retried as shape bool
  mutation added as shape bool
  action retry:
    send retried = retryOpen(attempt=page.failedAttempt)
  action add:
    send added = addWord(word="oak")
  view:
    column:
      if !current(page) || page.loading:
        text "Loading"
      elif page.failedAttempt > 0:
        button "Retry" press=retry disabled=pending(retried)
      else:
        text `Total: ${page.total}`
        text page.rows.slice(0, 50).join(" ")
        if page.readFailed:
          text "Read failed"
        button "Add oak" press=add
      if failed(added) || failed(retried):
        text "Action failed"
```

### Rebuild the Swift adapter with the app

On iOS and macOS, a precompiled library can own the query and return
`Lexicon.WordSummary` through its own interface. Keep references to
generated types in `modules/words/apple/Words.swift`. The 1.x guarantee for
generated Swift covers rebuilding that source with the app. Only an
explicitly versioned external interface can carry a binary guarantee.

For a live list that needs just three fields, use this smaller reply
in place of the dated one.

```text
type WordReply = { id: string, spelling: string, reading: string? }
type LeftResult = { items: WordReply[] }
```

Put the initializer alongside the provider. Swift checks each property
access, so renaming `spelling` in the library breaks the build here.

```swift
extension WordReply {
  init(_ row: Lexicon.WordSummary) {
    self.init(id: row.id, spelling: row.spelling, reading: row.reading)
  }
}

func page(_ rows: [Lexicon.WordSummary]) -> LeftResult {
  let items = rows.map(WordReply.init)
  return LeftResult(items: items)
}
```

This skips the intermediate JSON conversion. The generated encoder sends
`null` for an absent reading and leaves private columns in the library.
For an `Int64` ID declared as `id: int`, it rejects values outside
±9,007,199,254,740,991.

If a package schema adds an **omittable** `tag`, the same call to
`LeftResult(items: items)` rebuilds with `tag` set to `nil`. The initializer
symbol changes to `init(items:tag:)`. A precompiled caller still needs the
old symbol. In a local `module.contract`, `tag: string?` is a required field
with a nullable value. Pass `tag: nil` explicitly there.

### Keep SQLiteData dependencies inside a static framework

To hide the package’s imports from the provider, build the query and
conversion together in a static framework. If you only need an earlier
deployment target, [declare it in the package](#pin-swift-dependencies)
and import `Lexicon` directly.

Create `WordReader/` next to `Lexicon/`. In `WordReader/Package.swift`,
enable library evolution so the public interface can omit the internal
import.

```swift
// swift-tools-version: 6.1
import PackageDescription

let package = Package(
  name: "WordReader",
  platforms: [.iOS(.v16), .macOS(.v13)],
  products: [.library(name: "WordReader", type: .static, targets: ["WordReader"])],
  dependencies: [.package(path: "../Lexicon")],
  targets: [
    .target(
      name: "WordReader",
      dependencies: ["Lexicon"],
      swiftSettings: [.unsafeFlags(["-enable-library-evolution"])]
    )
  ]
)
```

In `Sources/WordReader/WordReader.swift`, take the reply type as an
argument so the package can decode it without importing the app.

```swift
import Foundation
internal import Lexicon

public func lookup<Reply: Decodable & Sendable>(
  id: String, as type: Reply.Type
) async throws -> Reply {
  let word = try await Lexicon.lookup(id: id)
  let encoder = JSONEncoder()
  encoder.dateEncodingStrategy = .millisecondsSince1970
  let data = try encoder.encode(word)
  return try JSONDecoder().decode(type, from: data)
}
```

Use the same Swift toolchain as the app. This command builds the macOS
library from `WordReader/` on an Apple silicon Mac.

```sh
swift build -c release --product WordReader --triple arm64-apple-macos13.0 \
  --sdk "$(xcrun --sdk macosx --show-sdk-path)"
```

For each target, substitute the SDK and triple from the table. Repeat
the command with `--show-bin-path` to locate the products. Under
the matching directory below, create `WordReader.framework/`. Copy
`libWordReader.a` there as `WordReader`, and copy `WordReader.swiftmodule/`
into its `Modules/` directory. Put the product's `.bundle` directories in
`Resources/` next to `Frameworks/`.

| SDK | Target triple | Directory under `modules/words/` |
|---|---|---|
| `macosx` | `arm64-apple-macos13.0` | `macos/Frameworks/macosx/` |
| `iphonesimulator` | `arm64-apple-ios16.0-simulator` | `ios/Frameworks/iphonesimulator/` |
| `iphoneos` | `arm64-apple-ios16.0` | `ios/Frameworks/iphoneos/` |

Keep `Lexicon` outside the app's `SDK/` directories to avoid linking
it twice. In `Words.swift`, replace `import Lexicon` with
`import WordReader` and replace the method body with
`try await WordReader.lookup(id: args.id, as: WordReply.self)`. Rebuild
the framework when the query or its dependencies change.

## Build for a phone

Start with the toolchain pinned by the app. Use Xcode on a Mac for iOS
modules or the Android SDK, NDK, Kotlin and JDK 17 for Android. On macOS
and Linux, Android builds also need `python3` and `zip` on your `PATH`.
Run `exact setup --check` to check these Android tools. The first build
fetches the matching platform part. Later builds reuse verified files.

```sh
exact build ios --profile app-drop --unsigned
exact build android --profile app-drop
```

These commands prepare an unsigned device IPA and a test-signed APK. Upload the file
shown by the command to AppDrop when ready to share it. Omit `--release`
for an iOS preview. Use `--sdk simulator` with the direct profile to test
locally on an iOS simulator. Run `exact build macos` for a development
build. Add `--release` for a Mac release. Choose a toolchain that publishes
the matching host recipe.

The pinned release determines available native features. If the required
host is missing, select a release that includes it. A build plan inspects
the pin without downloading a host. A build checks the actual native links.

For iOS development builds, `exact build ios` links a local module in an
app that also uses HTTP data sources, links, gestures, layout pans,
`image` elements, UIKit glass or custom fonts. An older host pack can
lack these features. The refusal then asks you to update the pack.
Listing a module in `packages` alone does not link it.

Run `exact build ios --plan --json` for a device or add `--sdk simulator`
for the Simulator. If both `stampable` and `module_link` are false, check
`native_reasons` for blockers. For a feature that `exact build ios`
cannot link, [build a standalone Simulator app from a clone of Exact](https://exact.expo.dev/docs/platforms/ios#run-the-app-in-the-simulator)
with `exact-apple-tool`.

With a source toolchain, set `ANDROID_HOME` to the installed Android SDK
and select JDK 17. Run `exact build android --release --out dist`.
The builder compiles the native host and verifies `dist/app.apk`.
This APK uses a local test key. Use it on test devices. The Play profile
and unsigned output are unavailable through this command. Use `--plan`
to inspect the host selection without producing an APK.

For streams, return an async iterator on web or an `AsyncStream` on Apple.
The Kotlin function takes a final suspending `emit` callback and returns
its terminal value. Keep work scoped to the supplied context. Never route
a result to whichever screen happens to be current.

### Sign a development build for your iPhone

On a Mac with Xcode, use an Apple Development identity already in your
Keychain and a current [development provisioning profile](https://developer.apple.com/documentation/technotes/tn3125-inside-code-signing-provisioning-profiles).
The profile must cover the certificate, phone, app ID and requested
entitlements and allow debugging (`get-task-allow`).

Find the identity with `security find-identity -v -p codesigning`. In the
app directory, supply its 40-digit SHA-1 fingerprint or the certificate’s
64-digit SHA-256 fingerprint and the path to the profile. An exact
certificate name works only if it identifies one valid identity.

```sh
exact build ios --sdk device --sign-identity <fingerprint> \
  --provisioning-profile <path> --device <UDID>
```

Omit `--device` to skip the check for a specific phone. Exact reads the
team and App ID prefix separately from the profile. It signs only for
this build. It never registers devices or creates credentials.

Use the original profile file, up to 2 MiB. Exact accepts the standard
Apple XML plist declaration and binary plists. It refuses symbolic links,
internal DTD subsets and entity declarations. These checks catch mismatches
early. Exact decodes the profile without verifying its CMS signature.
The iPhone verifies the profile at installation and can reject a build
that passed the local checks.

Exact signs the frameworks first and the app last. It verifies the code
signatures and reads back the signing certificate, entitlements and
embedded profile before publishing the app in
`.exact/build/ios/device-signed/` or your chosen `--out` directory.
A failed build leaves the previous output intact. Keep the signed copy
private because it contains the profile.

Use Xcode’s Devices and Simulators window to install the app. This path
is **unverified on a physical iPhone** until a device test installs and
launches the app, upgrades it in place and confirms the saved data survives.
Its tests sign with a self-signed identity and a synthetic profile, so no
Apple-issued development certificate or iOS profile has been through it.

#### Sign externally

For CI or a separate signer, run `exact build ios --sdk device --unsigned`.
AppDrop also requires `--unsigned` and signs its own preview archives.
Use separate output directories for signed and unsigned builds.

`product.json` lists the complete entitlement template under
`signing_inputs.entitlements`. The sibling `entitlements.plist` lists
the app’s requests alone. Replace `$(AppIdentifierPrefix)` with the profile’s
App ID prefix **including a trailing period** and `$(TeamIdentifier)` with
the team ID. These values can differ. Sign a private copy.

```sh
set -eu
profile="$HOME/Downloads/Development.mobileprovision"
identity="REPLACE_WITH_IDENTITY_HASH"
out=.exact/build/ios/device
record="$out/product.json"
work=$(mktemp -d)
security cms -D -i "$profile" -o "$work/profile.plist"
prefix=$(plutil -extract ApplicationIdentifierPrefix.0 raw "$work/profile.plist")
team=$(plutil -extract TeamIdentifier.0 raw "$work/profile.plist")
plutil -extract signing_inputs.entitlements xml1 -o "$work/template.plist" "$record"
sed -e "s/\$(AppIdentifierPrefix)/$prefix./g" -e "s/\$(TeamIdentifier)/$team/g" \
  "$work/template.plist" > "$work/entitlements.plist"
plutil -p "$work/entitlements.plist"
```

Check the expanded values against the profile. See Apple’s
[`codesign` guidance on nested code and DER entitlements](https://developer.apple.com/documentation/xcode/using-the-latest-code-signature-format).
Sign the listed frameworks in order, each without a profile or entitlements.
Sign the app last with the original profile embedded. Start with a trusted
unsigned build. Apple does not support command-line re-signing of iOS apps.

```sh
name=$(basename "$(plutil -extract bundle raw "$record")")
app="$work/$name"
ditto "$out/$name" "$app"
cp "$profile" "$app/embedded.mobileprovision"
count=$(plutil -extract signing_inputs.nested_code raw "$record")
i=0
while [ "$i" -lt "$count" ]; do
  item=$(plutil -extract "signing_inputs.nested_code.$i" raw "$record")
  codesign --force --sign "$identity" --timestamp=none "$app/$item"
  codesign --verify --strict "$app/$item"
  i=$((i + 1))
done
codesign --force --sign "$identity" --timestamp=none --generate-entitlement-der \
  --entitlements "$work/entitlements.plist" "$app"
codesign --verify --strict "$app"
codesign -d --entitlements - --xml "$app"
echo "$app"
```

Compare the displayed entitlements with the expanded template. Install
the printed app path through Xcode’s Devices and Simulators window.
Only the device can confirm that the profile authorizes the installation.

## Build a widget

Use [the input declaration](../apps/shop/modules/item-entry/module.contract)
and its five providers to see the same prop, `prompt`, and event, `entered`,
on each host. The binding names below follow the package `local/item-entry`
and exported view `item-entry`.

- On web, export a `roster` with an entry for each declared view. The view
  must be constructible with `new`. Use a class or ordinary function.
  It receives its mount element, initial props and event sink. A package with
  operations also exports `implementation(context)`. Resolve a presentation
  after the SDK has dismissed its UI, including on cancel.
- On iOS and macOS, import `ExactAppModules`. Register the generated view
  factory in `ItemEntryModule.views`. Subclass `LocalItemEntry_ItemEntry`,
  return the native control from `view`, update it in `update(_ props: Props)`
  and call `try emitEntered(value)` from its action. An operation returning
  `string` uses `async throws -> String`, as in [ItemCode](../apps/shop/modules/item-code/ios/ItemCode.swift).
- On Android, export `fun exactModule(context: ExactModuleContext): ExactModule`.
  Override `views` with a map from the tag to an `ExactNativeFactory`.
  The factory receives the module, props and events. Return an
  `ExactNativeInstance` whose `view` is the Android control.
- On Linux, implement `super::api::item_entry::Implementation` on
  `pub struct ItemEntry`. Build the GTK control in `new(events: Events)`,
  return it from `widget`, update it in `update(&mut self, props: Props)` and
  call `events.emit_entered(value)` from its signal handler.

For a command, implement `command(name, args)` on web,
`override fun command(name: String, arguments: Map<String, Any?>)` on
Android, `override func perform(_ command: Command) throws` on Apple and
`fn command(&mut self, command: Command)` on Linux. Switch on the
generated Swift cases or Rust `Command` variants. A
`command shutter(delay: boolean) once` declaration produces
`case .shutter(let delay)` in Swift and `Command::Shutter { delay }` in
Rust.

For a presented Swift operation, give the awaited result an explicit type.
A Boolean result uses `let accepted: Bool = try await self.context.present(context) { presenter, reply in … }`.
The callback receives an `ExactSDKReply<Bool>`. Call `reply.send(true)`
after dismissal, or `reply.send(false)` on cancel. Return a closure from the
presentation block to dismiss the UI if the request is revoked.

A web widget can mount a native input and remove it when its screen closes.

```js
class ItemEntry {
  constructor({ element, props, events }) {
    this.input = element.ownerDocument.createElement("input")
    this.input.onchange = () => events.emit("entered", this.input.value)
    this.setProps(props)
    element.append(this.input)
  }
  setProps({ prompt }) {
    this.input.setAttribute("aria-label", prompt)
  }
  destroy() {
    this.input.remove()
  }
}

export const roster = { "item-entry": { view: ItemEntry } }
```

`exact check` checks the declaration and its callers. Build each target to
compile its provider. Exercise the widget in the built app to check mounting,
event payloads, commands and cleanup. If a hostless walk reaches a call it cannot
answer, `exact verify` reports `verify.incomplete`. Test that call on its target.

On iOS and macOS, a mounted widget can start an animation in `update(_:)`, for
example with `UIView.animate` or `NSAnimationContext.runAnimationGroup`. A
`CALayer` that you add yourself animates a change on its own, as it does outside
Exact. Set it inside a `CATransaction` with `setDisableActions(true)` to change
it at once.

The first update of a new view runs without animations. So does an update inside
another animation: on iOS one that moves the page, such as the keyboard, a
rotation, a window resize or a sheet, and on macOS an animation group with
`allowsImplicitAnimation`. To animate then, start the animation in
`DispatchQueue.main.async`.

On iOS and macOS, if a Swift widget fails its first update, the app shows
“Native view unavailable” in its place. In a development build, look for
`initial update failed` in the log. The message includes the widget tag and
Swift error type and appears only once until an update succeeds. For example,
`DecodingError.typeMismatch at lines[]` means an element of `lines` has the
wrong type. The log replaces array indices and dynamic keys with `[]` and
omits prop values and error descriptions.

For widgets, follow [the web roster](../apps/shop/modules/item-entry/web/index.mjs),
[the UIKit provider](../apps/shop/modules/item-entry/ios/ItemEntry.swift),
[the Kotlin factory](../apps/shop/modules/item-entry/android/ItemEntry.kt),
[the AppKit provider](../apps/shop/modules/item-entry/macos/ItemEntry.swift)
or [the GTK provider](../apps/shop/modules/item-entry/linux/lib.rs).
Explicit width and height work across hosts. On Android, a widget can
call `events.intrinsicSize(width, height)` with positive dimensions in dp
when its preferred size changes. The host ignores stale mount updates.

On Android, a widget is a view behind the page, seen through an opening cut
in it. The opening also removes text, images and borders that come before the
widget and lie inside its box, even where the widget is transparent. Only
backgrounds and gradients of those earlier elements stay visible. Put the
widget first, then the text to draw over it with `position="relative"`.

Test navigation away and back, two widgets
at once, focus, button overlays and denied permission on every target.

### Show a live picture on macOS

The [viewer](../apps/live-video/app.contract) uses an app-owned Swift
provider. Run `exact build macos` in `apps/live-video`. For a local test,
start a generated picture before opening the viewer.

```sh
ffmpeg -re -f lavfi -i testsrc2=size=960x540:rate=60 -an -c:v mjpeg -f mpjpeg -listen 1 http://127.0.0.1:8090/frames
```

To use it in another app, copy [the module](../apps/live-video/modules/live-video/)
to `modules/live-video/`, add `"local/live-video"` to `packages` in `app.json`
and import `live-video`, `VideoSize` and `VideoInput` as in the viewer.
Rebuild the app after changing the provider. Other hosts refuse this import.

Point `source` at a trusted HTTPS endpoint. The view makes a GET
request without shared credentials or cookies. The server must return
`200 OK` without a redirect. For local testing, plain HTTP works with
`127.0.0.1` and `[::1]`.

Choose the response body with `format`.

- `mjpeg` accepts a sequence of JPEGs, including a multipart response.
- `avcc` accepts a sequence of records. Begin each with a four-byte
  big-endian length covering the one-byte tag and the payload. Send an
  AVC decoder configuration record (tag 1), then an H.264 keyframe (2)
  and dependent frames (3) in decode order without B-frames. Each frame
  contains length-prefixed NAL units. Repeat the configuration and keyframe
  after a size change. Send periodic keyframes so the view can recover from
  a dropped reference. Tag 4 carries an independent JPEG preview.

Keep each JPEG or record within 8 MiB and the configuration within 65,535
bytes. Each side can be at most 8,192 pixels and the image at most 16,777,216
pixels. Set `description` to the accessible name. Set `rotation` to 0, 90,
180 or 270 clockwise degrees. The picture fits inside the view.

`playing` gives the encoded width and height on the first picture of each
connection and whenever the dimensions change. `stalled` reports interruption
or three seconds without a picture. The view retries after half a second.
Set `paused=true` to close the connection while keeping the view mounted.
Set `paused=false` to reconnect and wait for `playing` before showing the
stream as live. Hiding or removing the view also stops decoding.

#### Send input from the picture

Set `interactive=true` and handle `interaction(value: VideoInput)`. A click
inside the picture focuses the view. Read `kind` to interpret the record.

- `pointerdown`, `pointermove`, `pointerup` and `pointercancel` carry `x`
  and `y` in the original, unrotated picture. Both range from 0 to 1 with
  the origin at top left. Presses in the margins are ignored. A drag
  outside the picture ends at the nearest edge.
- `scroll` carries the same position and AppKit scroll deltas `dx` and
  `dy` along the original picture axes. A wheel step counts as ten points.
- `keydown` and `keyup` carry the macOS virtual key `code`. A key press
  includes `text` and `repeated`. The `modifiers` bits are Shift (1),
  Control (2), Option (4) and Command (8). Command shortcuts stay local.
- `focus` and `blur` delimit keyboard input. Losing focus cancels the drag
  and releases any held keys before `blur`. Pressing Command also releases
  them, because macOS does not report a key that comes up while Command is
  down.

The viewer shows event names locally. To exercise a round trip, keep the
generated stream running on port 8090. From `apps/live-video`, run the
[example receiver](../apps/live-video/receiver.mjs) and the app from the
same shell so they share a fresh token.

```sh
exact build macos --out build
export VIEWER_INPUT_TOKEN="$(openssl rand -hex 32)"
bun receiver.mjs &
receiver=$!
build/Viewer.app/Contents/MacOS/Viewer
kill "$receiver"
unset VIEWER_INPUT_TOKEN
```

Choose **Send input to loopback** and click the picture. The receiver
prints event names. Choose **Stop sending** to disconnect. The example
accepts only the local source shown above and connects to
`ws://127.0.0.1:8091/input`. The receiver checks the host, origin and bearer
token before accepting the socket. Keep `relay` off for other sources.
Your app can send the typed events over its own authenticated connection.

### Recognize selected strokes on iPad

Start with the [transparent canvas](https://github.com/expo/exact/blob/main/apple/tool/tests/appearance/ink/app.contract).
For a two-character exercise, draw one character in each half. Split
the strokes by the center of their ink bounds. Only the request number
and answer cross back to Contract. For a lasso, use its selected IDs
in place of the half-width test.

Use the iOS 27 SDK. Replace the fixture's `modules` entry with
`"packages": ["local/ink"]` and replace its provider with the one below.
Declare the view in `modules/ink/module.contract`.

```text
type Recognition = { request: int, text: string }
module:
  view ink-canvas:
    prop request: int
    prop choice: string
    event recognized(result: Recognition)
```

In `app.contract`, change the request on every selection, retry, clear
and manual edit. A result queued before the props changed can arrive
afterwards, so check its number in the action too.

```contract
use ink-canvas, Recognition from "local/ink"

component App:
  state request = 0
  state choice = "idle"
  state answer = ""
  action select(side: string):
    request = request + 1
    choice = side
    answer = ""
  action edit(value: string):
    request = request + 1
    choice = "idle"
    answer = value
  action receive(result: Recognition):
    if result.request == request:
      answer = result.text
  view:
    column:
      column position="relative" width=240 height=120:
        view position="absolute" left=119 width=2 height=120 background-color="-exact-separator"
        ink-canvas position="absolute" inset=0 request=request choice=choice recognized=receive
      button "Left" press=select("left")
      button "Right" press=select("right")
      button "Clear" press=select("clear")
      input value=answer input=edit aria-label="Answer"
```

In `modules/ink/ios/Ink.swift`, give each request its own
[recognizer](https://developer.apple.com/documentation/pencilkit/pkstrokerecognizer).
An old drawing update can then finish without changing the new
recognizer's input.

```swift
import ExactAppModules
import PencilKit
import UIKit

final class InkModule: ExactModule {
  override class var views: [String: ExactNativeFactory] {
    [Ink.tag: Ink.factory { _, events in Ink(events: events) }]
  }
}

private final class Ink: LocalInk_InkCanvas {
  private let canvas = PKCanvasView()
  private var active: Int64?
  private var work: Task<Void, Never>?
  override var view: UIView { canvas }

  override init(events: ExactNativeEvents) {
    super.init(events: events)
    canvas.isOpaque = false
    canvas.backgroundColor = .clear
    canvas.drawingPolicy = .anyInput
    canvas.tool = PKInkingTool(.pen, color: .label, width: 3)
  }

  override func update(_ props: Props) {
    guard active != props.request else { return }
    work?.cancel()
    active = props.request
    if props.choice == "clear" { canvas.drawing = PKDrawing() }
    guard #available(iOS 27, *), props.choice == "left" || props.choice == "right",
      let language = PKStrokeRecognizer.supportedLanguages.first(where: {
        $0.languageCode?.identifier == "ja"
      })
    else { return }
    let drawing = canvas.drawing
    let selectedIDs = Set(drawing.strokes.filter {
      ($0.renderBounds.midX < canvas.bounds.midX) == (props.choice == "left")
    }.map(\.id))
    guard !selectedIDs.isEmpty else { return }

    work = Task { [weak self, request = props.request] in
      let recognizer = PKStrokeRecognizer(preferredLanguages: [language])
      await recognizer.updateDrawing(drawing)
      guard !Task.isCancelled,
        let text = await recognizer.recognizedText(strokeIDs: selectedIDs),
        !Task.isCancelled, let self, active == request, canvas.drawing == drawing
      else { return }
      do {
        try emitRecognized(Recognition(request: request, text: text))
      } catch {
        NSLog("Could not send the handwriting result")
      }
    }
  }

  override func destroy() {
    active = nil
    work?.cancel()
  }
}
```

Keep the input available on older systems, when Japanese is absent or
when recognition returns `nil`. Test Japanese on a supported iPad.
In a test double, suspend the left reply, select **Right** and resume
the left reply. Repeat with **Clear**. Neither reply should emit.
Queue a matching event, type an answer before dispatch and check that
the typed answer survives.

### Host a SwiftUI chart and present Translate

Use one local module for a Swift Charts view and a Translate button.
The [panel fixture](https://github.com/expo/exact/blob/main/host/macos/tests/package/Panel.contract) shows
how to place multiple instances on one screen. For this example, set
`host.ios.minimumOS` to `"17.4"` and `host.macos.minimumOS` to `"14.4"`
or later. Add `"local/stats"` to `packages` and save this as
`modules/stats/module.contract`.

```text
type Day = { id: string, count: int }
module:
  view daily-counts:
    prop counts: Day[]
    event selected(day: string)
  view translation-anchor:
    prop sentence: string
    command show(sentence: string) once
```

In `app.contract`, give each paragraph a positioned box. The paragraph
sets the height and its anchor fills the same box. Put the button
outside the box. The paragraph and the anchor read the same sentence
in the same revision.

```contract
use Day, daily-counts, translation-anchor from "local/stats"

component App:
  state selectedDay = ""
  state count = 3
  state firstSentence = "猫がいます。"
  state sentence = "犬が走ります。"
  action select(day: string):
    selectedDay = day
  action add:
    count = count + 1
  action showFirst:
    translation-anchor.show(target="first", sentence=firstSentence)
  action showSecond:
    translation-anchor.show(target="second", sentence=sentence)
  view:
    column:
      daily-counts counts=[Day(id="Mon", count=count), Day(id="Tue", count=5)] selected=select width="100%" height=160
      text selectedDay
      button "Add one" press=add
      column position="relative":
        text firstSentence
        translation-anchor id="first" position="absolute" inset=0 pointer-events="none" sentence=firstSentence
      button "Translate first" press=showFirst
      column position="relative":
        text sentence
        translation-anchor id="second" position="absolute" inset=0 pointer-events="none" sentence=sentence
      button "Translate second" press=showSecond
```

Put both widgets in `modules/stats/apple/Stats.swift`. Create the model
and hosting view once per mount. On iOS,
[UIHostingConfiguration](https://developer.apple.com/documentation/swiftui/uihostingconfiguration)
supplies a content view. On Mac use
[NSHostingView](https://developer.apple.com/documentation/swiftui/nshostingview).
Give each day a stable, unique ID. Update the counts in place.
Only a selection sends an event.

```swift
import Charts
import ExactAppModules
import SwiftUI
import Translation

final class StatsModule: ExactModule {
  override class var views: [String: ExactNativeFactory] {
    [
      Bars.tag: Bars.factory { _, events in Bars(events: events) },
      Anchor.tag: Anchor.factory { _, events in Anchor(events: events) }
    ]
  }
}

@MainActor private final class ChartModel: ObservableObject {
  @Published var days: [Day] = []
  @Published var selected: String?
  var send: ((String) -> Void)?

  func choose(_ id: String) {
    guard days.contains(where: { $0.id == id }), id != selected else { return }
    selected = id
    send?(id)
  }
}

private struct Counts: View {
  @ObservedObject var model: ChartModel

  var body: some View {
    Chart(model.days, id: \.id) { day in
      BarMark(x: .value("Day", day.id), y: .value("Count", day.count))
        .foregroundStyle(day.id == model.selected ? Color.orange : Color.accentColor)
    }
    .accessibilityRepresentation {
      ForEach(model.days, id: \.id) { day in
        Button("\(day.id), \(day.count)") { model.choose(day.id) }
      }
    }
    .chartOverlay { chart in
      GeometryReader { layout in
        Color.clear.contentShape(Rectangle()).onTapGesture { point in
          guard let frame = chart.plotFrame, layout[frame].contains(point),
            let id: String = chart.value(atX: point.x - layout[frame].minX)
          else { return }
          model.choose(id)
        }
      }
    }
  }
}

private final class Bars: LocalStats_DailyCounts {
  private let model = ChartModel()
  private lazy var hosted: ExactNativeView = { [model] in
    #if os(iOS)
      UIHostingConfiguration { Counts(model: model) }.makeContentView()
    #else
      NSHostingView(rootView: Counts(model: model))
    #endif
  }()
  override var view: ExactNativeView { hosted }

  override init(events: ExactNativeEvents) {
    super.init(events: events)
    model.send = { [weak self] id in
      do { try self?.emitSelected(id) }
      catch { NSLog("Could not send the selected day") }
    }
  }

  override func update(_ props: Props) { model.days = props.counts }
  override func destroy() { model.send = nil }
}
```

On iOS, Translate needs a presenter. Give the anchor its own
[child hosting controller](https://developer.apple.com/documentation/uikit/creating-a-custom-container-view-controller).
Attach it to the nearest controller when the anchor enters the window
and remove it when the anchor leaves. On Mac, the hosting view can
present directly.

Match the command's text to the current prop
before presenting. Dismiss when that prop changes or the mount closes.
Leave out the replacement action so the system handles language
selection and dismissal without editing the paragraph.

```swift
@MainActor private final class TranslationModel: ObservableObject {
  @Published var showing = false
  @Published var sentence = ""
}

private struct TranslationTarget: View {
  @ObservedObject var model: TranslationModel

  var body: some View {
    Color.clear
      .accessibilityHidden(true)
      .translationPresentation(isPresented: $model.showing, text: model.sentence)
  }
}

private final class Anchor: LocalStats_TranslationAnchor {
  private let model = TranslationModel()
  private lazy var hosted: ExactNativeView = { [model] in
    #if os(iOS)
      return PassiveTarget(model: model)
    #else
      return PassiveTarget(rootView: TranslationTarget(model: model))
    #endif
  }()
  override var view: ExactNativeView { hosted }

  override func update(_ props: Props) {
    if model.sentence != props.sentence {
      model.showing = false
      model.sentence = props.sentence
    }
  }

  override func perform(_ command: Command) throws {
    switch command {
    case .show(let sentence):
      guard sentence == model.sentence, !sentence.isEmpty,
        hosted.window != nil, !hosted.bounds.isEmpty
      else { throw CancellationError() }
      model.showing = true
    }
  }

  override func destroy() { model.showing = false }
}

#if os(iOS)
  private final class PassiveTarget: UIView {
    private let controller: UIHostingController<TranslationTarget>

    init(model: TranslationModel) {
      controller = UIHostingController(rootView: TranslationTarget(model: model))
      super.init(frame: .zero)
      isUserInteractionEnabled = false
      controller.view.backgroundColor = .clear
    }

    required init?(coder: NSCoder) { nil }

    override func didMoveToWindow() {
      super.didMoveToWindow()
      var ancestor: UIResponder? = window == nil ? nil : next
      while let node = ancestor, !(node is UIViewController) { ancestor = node.next }
      let parent = ancestor as? UIViewController
      guard parent !== controller.parent else { return }
      if controller.parent != nil {
        controller.willMove(toParent: nil)
        controller.view.removeFromSuperview()
        controller.removeFromParent()
      }
      if let parent {
        parent.addChild(controller)
        controller.view.frame = bounds
        controller.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        addSubview(controller.view)
        controller.didMove(toParent: parent)
      }
    }
  }
#else
  private final class PassiveTarget: NSHostingView<TranslationTarget> {
    override func hitTest(_ point: NSPoint) -> NSView? { nil }
  }
#endif
```

Select **Mon** and press **Add one**. Change appearance and resize the
window. The selected bar should stay orange, with one event in total.
Press **Translate second**, dismiss the [system translation view](https://developer.apple.com/documentation/swiftui/view/translationpresentation%28ispresented%3Atext%3Aattachmentanchor%3Aarrowedge%3Areplacementaction%3A%29)
and press **Translate first**. On iPad or Mac, check the popover's
sentence and attachment each time. Both paragraphs should stay unchanged.

### Tell the system which rows are selected

On iOS and macOS, a list with `bind` keeps the keys of selected rows after
the rows scroll away. Pass those keys to a view in your module and let it
map each one to your
[App Entity](https://developer.apple.com/documentation/appintents/appentity).
The system asks for the identifiers when it needs them, on iOS 18.4 and
macOS 15.4 or later.

Add `"local/library"` to `packages` and save this as
`modules/library/module.contract`.

```text
module:
  view article-selection:
    prop keys: string[]
```

Put the list and the view in one positioned box. With `pointer-events="none"`
the rows keep their taps and clicks.

```contract
use article-selection from "local/library"

component App:
  state articles: string[100] = ["A", "B", "C"]
  state selected: string[100]? = some([])
  derive keys = match selected { case some(ids) => ids, case none => [] }
  view:
    column position="relative":
      list virtualized=true bind=selected height=290 estimated-item-height=48:
        for article in articles key=article:
          button article height=48
      article-selection keys=keys position="absolute" inset=0 pointer-events="none"
```

In `modules/library/apple/Library.swift`, set the view's
[`appEntityUIElementProvider`](https://developer.apple.com/documentation/uikit/uiview/appentityuielementprovider)
whenever the keys change. Import UIKit or AppKit by name, because Swift adds
this property only to a file that imports it beside App Intents. Replace
the entity and its query with your own.

```swift
import AppIntents
import ExactAppModules

#if os(macOS)
  import AppKit
#else
  import UIKit
#endif

struct ArticleEntity: AppEntity {
  static let typeDisplayRepresentation: TypeDisplayRepresentation = "Article"
  static let defaultQuery = ArticleQuery()
  let id: String
  var displayRepresentation: DisplayRepresentation { .init(title: "\(id)") }
}

struct ArticleQuery: EntityQuery {
  func entities(for ids: [String]) async throws -> [ArticleEntity] {
    ids.map(ArticleEntity.init)
  }
}

final class LibraryModule: ExactModule {
  override class var views: [String: ExactNativeFactory] {
    [Selection.tag: Selection.factory { _, events in Selection(events: events) }]
  }
}

private final class Selection: LocalLibrary_ArticleSelection {
  private let anchor = ExactNativeView()
  override var view: ExactNativeView { anchor }

  override func update(_ props: Props) {
    guard #available(iOS 18.4, macOS 15.4, *) else { return }
    let keys = props.keys
    anchor.appEntityUIElementProvider = { view, context in
      guard context.requests.contains(.selected) else { return [] }
      return keys.map { key in
        AppEntityUIElement(
          identifier: EntityIdentifier(for: ArticleEntity.self, identifier: key),
          bounds: view.bounds, state: .init(isSelected: true))
      }
    }
  }
}
```

The provider reports the selection only. Each element has the bounds of the
list, because a selected row may have no view. For number keys, declare the
prop as `int[]` and convert each key to your entity's identifier.

On iOS, `bind` on a list needs a standalone app, so
[build one from a clone of Exact](https://exact.expo.dev/docs/platforms/ios#build-a-standalone-simulator-app)
to try this in Simulator. Siri also needs your entity type in the app's App
Intents metadata, which Exact does not extract from a module yet.

### Show a hosted page on iOS

For a hosted checkout, use an app-owned widget in place of `iframe`.
Run `exact module new hosted-page` and replace the contents of
`modules/hosted-page/module.contract` with this declaration.

```text
module:
  view hosted-page:
    prop url: string
    event navigated(url: string)
    event navigationFailed(reason: string)
```

Add `use hosted-page from "local/hosted-page"` to `app.contract`. In
`ios/HostedPage.swift`, replace the starter `read` method with a view factory
as in [Shop’s UIKit provider](../apps/shop/modules/item-entry/ios/ItemEntry.swift).
Return a `WKWebView` from `view`. Load `props.url` on the first update and
when it changes.

Choose which HTTPS origins to allow. Check the initial URL, links and
redirects against that list. Use the
[navigation delegate](https://developer.apple.com/documentation/webkit/wknavigationdelegate)
to report when the main page loads or fails. Decide whether to allow new
windows in the [UI delegate](https://developer.apple.com/documentation/webkit/wkuidelegate).
In `destroy()`, stop loading and set both delegates to `nil`.

If the widget can switch documents, add `prop requestID: number` and
include `requestID` in both event payloads. In Contract, increment the ID
for each load or retry, even when returning to the same URL. Keep the ID
when only the tint changes.

In Swift, start a load only when the ID changes. Pair the ID with the
`WKNavigation` returned by `load` and ignore callbacks for other
navigations. Return the paired ID with each event. The selection can
change after Swift emits the event, so check that the ID still matches
in Contract before changing state. The native views recipe in the Contract
reference shows both checks under “Matching delayed events to a page load”.

### Fit a short HTML note to the pane on iOS and macOS

For a `WKWebView` between native rows, set the width in Contract and leave
the height automatic. Call `events.intrinsicSize` with **the assigned width
and the height measured at that width**. Exact uses the last pair as an
aspect ratio until the next report. A 320 × 120 note can briefly occupy
640 × 240 after a resize. If the text now needs 60 points, send 640 × 60.

The built-in reader's measurement helper is internal. This widget measures
a block of trusted HTML from the app. It assumes static content in normal
flow, no viewport insets and no links or scripts. It passes input through
so the outer Contract view handles scrolling.

Add `"local/note"` to `packages` in `app.json`. In
`modules/note/module.contract`, declare the HTML fragment.

```text
module:
  view inline-note:
    prop html: string
```

In `app.contract`, give WebKit a one-point minimum so it can lay out
before the first measurement.

```text
use inline-note from "local/note"

component App:
  state narrow = false
  state note = "Keep your <strong>receipt</strong> until the return period ends."
  action shorten:
    note = "All done."
  action resize:
    narrow = !narrow
  view:
    scroll overflow-y="scroll" width="100%" height="100%":
      column width=(narrow ? 160 : 320):
        button "Change width" press=resize
        inline-note html=note width="100%" min-height=1
        button "Shorten note" press=shorten
```

Put the shared provider in `modules/note/apple/Note.swift`. A change in
the pane's width can happen without a prop update. Check `bounds.width`
after native layout and when the current navigation finishes. Ignore
height-only changes so applying a report cannot start a measurement loop.

```swift
import ExactAppModules
import WebKit

final class NoteModule: ExactModule {
  override class var views: [String: ExactNativeFactory] {
    [Note.tag: Note.factory { _, events in Note(events: events) }]
  }
}

private final class Note: LocalNote_InlineNote {
  private let page = NotePage()
  override var view: ExactNativeView { page }

  override func update(_ props: Props) {
    page.show(props.html, events: events)
  }

  override func destroy() {
    page.events = nil
    page.navigationDelegate = nil
    page.stopLoading()
  }
}

private final class NotePage: WKWebView, WKNavigationDelegate {
  weak var events: ExactNativeEvents?
  private var navigation: WKNavigation?
  private var ready = false
  private var lastWidth: CGFloat = 0
  private var request = 0

  func show(_ html: String, events: ExactNativeEvents) {
    self.events = events
    request += 1
    ready = false
    navigationDelegate = self
    #if os(iOS)
      isUserInteractionEnabled = false
      scrollView.contentInsetAdjustmentBehavior = .never
    #endif
    navigation = loadHTMLString(
      """
      <!doctype html><meta name="viewport" content="width=device-width,initial-scale=1">
      <style>body{margin:0;font:18px/24px system-ui}main{display:flow-root}</style>
      <main>\(html)</main>
      """, baseURL: nil)
  }

  func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
    guard let navigation, navigation === self.navigation else { return }
    ready = true
    lastWidth = 0
    measure()
  }

  #if os(iOS)
    override func layoutSubviews() {
      super.layoutSubviews()
      measure()
    }
  #else
    override func layout() {
      super.layout()
      measure()
    }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }
  #endif

  private func measure() {
    let width = bounds.width
    guard ready, events != nil, width != lastWidth else { return }
    lastWidth = width
    request += 1
    guard width > 0 else { return }
    readHeight(width, request, attempt: 0)
  }

  private func readHeight(_ width: CGFloat, _ stamp: Int, attempt: Int) {
    guard stamp == request, events != nil, bounds.width == width else { return }
    callAsyncJavaScript(
      """
      const box = document.querySelector("main").getBoundingClientRect();
      if (Math.abs(innerWidth - width) >= 1 || Math.abs(box.width - width) >= 1) return null;
      return Math.max(1, Math.ceil(box.height));
      """, arguments: ["width": width], in: nil, in: .defaultClient
    ) { [weak self] result in
      guard let self, self.request == stamp, self.bounds.width == width,
        case .success(let value) = result
      else { return }
      if value is NSNull, attempt < 8 {
        DispatchQueue.main.asyncAfter(deadline: .now() + .milliseconds(1 << attempt)) {
          [weak self] in self?.readHeight(width, stamp, attempt: attempt + 1)
        }
        return
      }
      guard let h = value as? NSNumber, h.doubleValue.isFinite, h.doubleValue > 0 else { return }
      self.events?.intrinsicSize(CGSize(width: width, height: h.doubleValue))
    }
  }
}
```

At the initial scale, one CSS pixel is one point. WebKit can report a
640-point viewport while the text still wraps at 320 points. Check both
the viewport and the full-width `main` box, allowing for rounding. Read
the box height in the same turn. The document's scroll height can include
the old viewport and prevent shrinkage.

A hidden document can miss animation frames. Swift retries a width
mismatch up to eight times, doubling the delay from 1 to 128 milliseconds.
If the widths still disagree, it sends nothing.

The navigation check ignores a previous load. The request number rejects
late measurements even if the pane returns to the same width. Clearing
`events` on teardown stops delivery when the row retires.

Press **Change width** twice. The lower button should move down and
then back up. Press **Shorten note** at the original width. The button
should move up again as the new document fits on one line.

## Ask for access

Add a line such as `requires media.camera` inside the module section.
Authorize the same capability in the app's `grants`. A declaration and a
platform prompt serve different purposes. The person using the device
can still deny access.

On iOS, macOS and Android, check, module inspection and build preflight
refuse `requires notifications.push` in a selected app-owned module.
Registration events for these modules are deferred to 1.0. For one iOS
registration result, remove the requirement, keep the app grant and call
`subscribePush()` from [`@exact/notifications`](PACKAGES.md#exactnotifications).

Local reminders need no push grant. On iOS and macOS, use `scheduleLocal`
with `notifications.deliver` or request authorization directly from
`UNUserNotificationCenter` in your provider. On Linux, use `scheduleLocal`
with the same grant in an app that meets its
[Linux requirements](PACKAGES.md#exactnotifications). On Android, declare
`android.permission.POST_NOTIFICATIONS` in the module's
`android/AndroidManifest.xml`, approve it in the app's `android.permissions`
and request it from a foreground `present` operation.

For camera capture, supply a localized, nonblank purpose in
`apple.permissions.NSCameraUsageDescription`. On Android, declare
`android.permission.CAMERA` as a literal `uses-permission` in the package's
`android/AndroidManifest.xml` and approve it in `android.permissions`.
Ask for access from the foreground request. For example, call
`try await self.context.request(.camera, for: call)` in Swift or
`context.requestPermission("android.permission.CAMERA")` in Kotlin.

On Apple, `media.microphone` needs a nonblank purpose in
`apple.permissions.NSMicrophoneUsageDescription`, and `photos.library`
needs one in `apple.permissions.NSPhotoLibraryUsageDescription`.

For Sign in with Apple on iOS and macOS, declare `requires signin.apple`
in the provider's `module.contract` and add `"signin.apple"` to `grants`
in `app.json`. When the app links that provider, Exact requests the
[Sign in with Apple entitlement](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.developer.applesignin)
with the value `["Default"]`. Enable the capability for the app ID. When
signing for an iOS device, use a provisioning profile that includes it.

On macOS, Exact cannot embed the provisioning profile this provider
needs. It refuses ad hoc signing, any `--sign-identity` and `exact dev macos`.
Run `exact build macos --unsigned`, adding `--release` for a release.
For example, the builder writes `Probe.entitlements.plist` beside
`Probe.app`. It prints the plist path (`result.entitlements_path` with
`--json`).

Exact reports `build.entitlements-conflict`
(`exact explain build.entitlements-conflict` prints its full text)
if it cannot verify an existing plist or if a directory, symlink or other
non-regular entry blocks the digest path (`work/Probe.entitlements.sha`
in this example). Rebuild with a fresh `--out` directory. To reuse the
same directory, first move aside the plist, if present, and any entry
blocking the digest path.

Embed a Mac development or Mac App Store provisioning profile that sets
`com.apple.developer.applesignin` to `["Default"]`, then sign the app
externally with the generated entitlements. A
[Developer ID profile cannot authorize Sign in with Apple](https://developer.apple.com/help/account/reference/supported-capabilities-macos/).

For these local iOS providers, use the bare grant in both `module.contract`
and `app.json`. Put the purpose text in `apple.permissions`.

| Grant | Purpose key |
|---|---|
| `device.photos-add` | `NSPhotoLibraryAddUsageDescription` |
| `device.health-read` | `NSHealthShareUsageDescription` |
| `device.health-write` | `NSHealthUpdateUsageDescription` |
| `local-auth` | [`NSFaceIDUsageDescription`](https://developer.apple.com/documentation/bundleresources/information-property-list/nsfaceidusagedescription) |

Use `device.photos-add` alone to save photos without requesting library
read access. When a selected iOS provider requires either health grant,
the builder writes the corresponding purpose to `Info.plist` and requests
the [HealthKit entitlement](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.developer.healthkit).
Enable HealthKit for the App ID and regenerate the provisioning profile
before signing. Background delivery requires a separate capability.

A Swift provider that starts its own
[Live Activity](https://developer.apple.com/documentation/activitykit) on iOS declares
`requires device.live-activities`, and the app adds `"device.live-activities"` to `grants`.
The builder then writes
[`NSSupportsLiveActivities`](https://developer.apple.com/documentation/bundleresources/information-property-list/nssupportsliveactivities)
to `Info.plist`. This needs no purpose text. The widget extension that draws the activity
is not part of the build: add it to the finished app and sign the app again.

Changing a selected purpose requires a new native release.

Run `exact check ios` to see which keys in `apple.permissions` the selected
providers leave out of `Info.plist`. Use `--strict` to fail the check on a
warning.

On Apple, use `self.context.present(call)` to receive the presenter and
a single-use reply. Use `withSDKResult` for a dedicated callback channel.
Return cleanup code that unregisters the callback or dismisses the view.

On iOS, an Attach button inside a Contract sheet can use the same
`try await self.context.present(context) { presenter, reply in … }` as a
button on the main page. Present the picker from `presenter` and dismiss
only the picker before sending the reply. The pending state can disable
the button or replace its row with a progress indicator. The same action
can also make the button's screen `inert`, for example to open a recorder
over it. The picker stays with the nearest container from the press that
is still mounted.
Give each draft its own mounted container so replacing the draft
dismisses the picker and discards its reply.

If the sheet closes before presentation, another page or sheet covers
the button's page or the sheet is in transition, `failure(result)`
reports the code `busy` for a send named `result`. Start the call from
a regular button in the page or in a native bar. Native alert actions do
not grant user activation.

For browser authentication, declare `requires auth.redirect` and register
a dedicated callback scheme in `host.ios.urlSchemes` or
`host.macos.urlSchemes`. Use
`self.context.authenticate(call, start: url, callback: redirect)`.
The selected provider reserves those schemes for outstanding requests.
If a Mac app uses this grant and omits `host.macos.urlSchemes`, its
custom protocol handlers serve as callbacks for compatibility.

To find out why `authenticate` rejected a response, catch
`ModuleCallError.declaredRefusal(let reason)` in your Swift provider.
If the host gets no URL it can read, the reason is
`Missing authorization response`. For a URL that fails validation,
the host returns a fixed code without the URL or any parameter values.

- `CallbackFragment` means the URL contains a fragment, even if the
  service put `state` there. Exact expects `state` in the query.
- `StateMismatch` means the query has a missing or incorrect `state`.
  `DuplicateState` means it has more than one `state` parameter.
- After removing the query, the host requires the exact callback URL.
  A difference of one trailing slash gives `CallbackTrailingSlashMismatch`.
  Other address differences give `CallbackMismatch`.

On Android, `context.present(intent)` returns an `ExactActivityResult`
with a result code and optional data. Use `context.onStop` to release
observers. For a widget with a separate drawing surface, declare
`separateSurface = true` on the factory. See the
[scanner trial](../android/hybrid/tests/fixtures/scanner/DEVICE.md)
for the tested placements and the retry behavior.

A web `present` operation receives the calling document and an abort signal
in its second argument. Use the document's window for UI. Each live root
owns its pending presentation. A second presentation while the first is
outstanding returns a busy error.

On Linux, a `present` operation in `Presentations` returns `Editor` for a
modal GTK dialog, `WriteText` for `clipboard.write` or `RequestCamera` for
`media.camera` (re-exported from `super::api`). After camera access is
granted, the module's view calls `events.camera(mode, receive)` to stream
frames or scan barcodes. A second presentation while one is pending returns
a busy error.

### Bring a call transport to iOS

If your Swift provider handles calls while the app is running, declare
both requirements in its `module.contract`. For example, a calling app
can expose a button to start a call.

```text
module:
  requires media.microphone
  requires device.calls
  present start() -> bool
```

Approve both capabilities in `app.json`. Put the microphone explanation
in `apple.permissions`. Use the bare grant names in both files.

```json
{
  "packages": ["local/transport"],
  "grants": ["media.microphone", "device.calls"],
  "apple": {
    "permissions": {
      "NSMicrophoneUsageDescription": "Let the other caller hear you."
    }
  }
}
```

Use the provider in the app and run `exact check ios`. Rebuild the binary.
Exact adds `audio` and `voip` to
[`UIBackgroundModes`](https://developer.apple.com/documentation/bundleresources/information-property-list/uibackgroundmodes).
Leave both out of `host.ios.backgroundModes`. The transport already supplies
both modes. Microphone access alone adds neither.

Keep call handling in one provider. It owns microphone authorization, audio
and call teardown. UIKit video, the `@exact/media` recorder and a separate
provider that requires both `speech.recognize` and `media.microphone` can
replace the call's audio session. Exact refuses to link them alongside the
transport. This includes the installed `local/speech` provider.

This grant adds no launch code. A stopped app still needs
[PushKit registration at launch](https://developer.apple.com/documentation/pushkit/pkpushregistry)
and a host that reports the call to CallKit. Exact 3 refuses `device.calls-push`.

### Continue audio playback on iOS

If a Swift module plays an alarm that should keep sounding after the
screen locks, request background audio in `app.json`.

```json
{
  "app": { "name": "AlarmDemo", "id": "com.example.alarmdemo" },
  "packages": ["local/alarm"],
  "host": { "ios": { "backgroundModes": ["audio"] } }
}
```

Call the module from the app so the builder links the player. Listing
the package alone leaves it unlinked. Leave out `link` when using the
installed module SDK.

Build a standalone app. The builder writes `audio` once in
`UIBackgroundModes`. Check the selection with `exact module inspect ios`.
Adding the mode requires a new binary. For the App Store, use
`ios-archive` to import an externally signed archive.
The built-in `audio` and `video` elements can also use this setting. They
need an [`audio_session`](BUILTINS.md#keep-listening-in-the-background).

The module owns the player and audio session. For playback, set the
[`AVAudioSession` category to `.playback`](https://developer.apple.com/documentation/avfaudio/avaudiosession/category-swift.struct/playback),
activate the session when playback starts and handle interruptions.
The mode doesn't schedule an alarm or launch the app. Verify playback
through screen lock on a physical iPhone. The simulator can keep playing
even without the mode.

### Record a route on iOS

For foreground location, declare `requires geolocation` in `module.contract`,
approve `geolocation` in the app's `grants` and supply a nonblank
`apple.permissions.NSLocationWhenInUseUsageDescription`. Call
`requestWhenInUseAuthorization()` and handle denial in the provider.

**Recording while locked is unverified on a physical iPhone.** To test a
recording that the user starts in the foreground, follow the
[TrackProbe example](../apple/tool/tests/fixtures/track-probe/). Declare both
requirements in the recording provider.

```text
module:
  requires geolocation
  requires geolocation.background-updates
  present start() -> string
  present stop() -> string
  stream samples: string loss-tolerant(32)
```

Approve both names in `app.json` and explain what happens after lock.

```json
{
  "grants": ["geolocation", "geolocation.background-updates"],
  "apple": {
    "permissions": {
      "NSLocationWhenInUseUsageDescription": "Record your route while the screen is locked, until you press Stop."
    }
  }
}
```

The builder adds `location` to `UIBackgroundModes` when it links the
recorder. Leave it out of `host.ios.backgroundModes`. Remove the extra
grant when removing the last recorder. A map can keep using `geolocation`.
Adding recording or changing the purpose requires a new binary.

Use a `present` operation for Start. Check the live foreground session with
`self.context.present(call)` and recheck authorization before starting
updates. Never start on a scheduled wake or resume after termination.
Always authorization is refused. Stop updates on Stop, permission
revocation and `destroy()`.

The mode applies to the whole app. Only the approved recorder should
enable it. Guard the assignment even when reusing the same Swift source
in a foreground build. [Core Location terminates the app](https://developer.apple.com/documentation/corelocation/cllocationmanager/allowsbackgroundlocationupdates)
if the flag is true without the mode. `exact check ios` checks declarations
and cannot detect every Swift assignment.

```swift
let modes = Bundle.main.object(forInfoDictionaryKey: "UIBackgroundModes") as? [String]
manager.allowsBackgroundLocationUpdates = modes?.contains("location") == true
```

Use a bounded `lossless(n)` stream or buffer in the provider when every
sample matters. Use `loss-tolerant(n)` if dropping samples is acceptable.
A `latest-value` stream flushes on `CADisplayLink`, which pauses while the
screen is locked.

## Open a link in the app

Declare an app route in `app.json` for a custom link that can start the
app or open a screen in an existing session.

```json
{
  "protocol_handlers": [
    { "protocol": "orders-demo", "url": "/open?source=%s" }
  ]
}
```

Declare the `/open` route in Contract. Read the original link with
`searchParam(top(nav), "source")` when that route is active. That call
declares the query parameter. You can also declare it on the route, as in
`open "/open" ?source: string = ""`. A query parameter preserves slashes,
the inner query and the fragment. A path parameter refuses decoded
slashes. Treat the link as external input. Validate its contents before
starting a new operation.

For iOS, macOS and Android, `exact check <host>` and `exact build <host>`
(also with `--plan`) resolve an example link against the app's routes.
The command fails if no route other than `notfound` matches, `%s` fills a
path parameter, the query parameter is undeclared or its type cannot hold
the link. Handlers for `http` and `https`, and those with
`distribution_only: true`, skip this check.

Keep authentication callbacks on distinct schemes. A link cannot resume
an operation from a previous process. The receiving activity, scene or
window owns the navigation.

## Rebuild after a native edit

Use the same development build command and output directory. The builder
can reuse the host for a Swift or Kotlin edit or a change to the provider
list when the app still needs the same host features. A new service, SDK,
compiler or target can require a fresh build. The build still links and
packages the current app. Launch the new artifact to exercise the change.

This applies to eligible standalone Apple development builds and the
Android host classes. Apple release builds and some host combinations
retain the full build.

The [Stocktake example](../apps/stocktake/README.md) uses one shared Swift
provider per module and two Android modules with the same external library.
Change a file in `apple/` to rebuild both Apple targets. Put resources,
frameworks and package dependencies under the appropriate platform directory.

## Check an update

Listing a package makes it available. An import used at runtime selects
it. To include a package for a later update, list its full ID in
`app.json` under `link` as well. Every public member of a selected package
enters its target's linked surface. Every grant must already be approved.

On iOS, you can remove the last runtime import and keep the local packages
in your project. The development build can use the prebuilt template again
if nothing else requires a native link. Remove any unused `link` entries
and native settings. Keep only declared package directories and the optional
`Package.resolved` file in `modules/`.

For a native update, obtain `ExactModules.json` from the original signed
artifact. Keep that file as the release baseline. From the updated app
directory, run these commands, substituting the target of that artifact.

```sh
exact module inspect ios --receipt candidate.json
exact push --check --recovery ExactModules.json --candidate candidate.json
```

The first command creates a new file. The second checks compatibility
locally. It does not upload the app or authenticate the source of either
file. A different app, target, public contract, implementation or new
grant requires a new native release. So does adding a protocol handler
or changing its destination. An update can drop a package or
start using a public sibling that was already linked.

For web, publish the complete site together and keep earlier hashed assets
available to open pages. Roll back the whole publication together.
