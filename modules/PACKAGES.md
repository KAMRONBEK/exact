<!-- Published on exact.expo.dev. Keep contributor notes, LLPs, and checklists in README.md or issues/. -->

# Standard packages

Exact includes 17 standard packages, named `@exact/<name>`. Their
declarations ship with the toolchain. Check which operations your hosts can run
before adding a package to
[`packages` in `app.json`](../contract/reference/APP-JSON.md#packages-and-modules).

## Where packages run

On **iOS, Android, macOS and Linux**, Contract can call
`writeText(text=value)` from `@exact/clipboard` as a statement.

- Standalone iOS, Android and macOS apps without collections can call
  [`openBrowser`](#exactin-app-browser) from a button press. On iOS
  and macOS, the app must also omit `worlds`. On iOS, it must also omit
  app-defined Canvas drawers.
- Standalone iOS, macOS and Android apps without collections can record
  audio and read the level with [`@exact/media`](#exactmedia).
  On iOS this requires an app without Canvas drawers or `worlds`.
- Standalone iOS and Android apps without collections can read the device's
  position with [`@exact/location`](#exactlocation). On iOS, the app must
  also omit Canvas drawers and `worlds`.
- Standalone iOS, macOS and Android apps without collections can read the
  device's details and follow its network with [`@exact/device`](#exactdevice).
  On iOS, the app must also omit Canvas drawers and `worlds`.
- Standalone iOS apps without collections, Canvas drawers or `worlds`
  can also record video with sound through [`@exact/media`](#exactmedia)
  and call `scheduleLocal`, `subscribePush` and `unsubscribePush`
  from [`@exact/notifications`](#exactnotifications).
- Standalone macOS apps without collections can call `scheduleLocal`.
- On Linux, ordinary apps and device-local collections can call
  `scheduleLocal` and `cancelLocal` with or without `app.ts`. Omit `host.linux.updates`
  and `host.linux.drawing`.

Standalone macOS apps without collections can display a [map](#exactmaps)
with MapKit, embed a [browser tab](#exactwebview) and [translate text](#exacttranslation)
on the device. On iOS, the app must also omit Canvas drawers and `worlds`.

On **Windows**, Contract cannot call any standard package.

For other device features, check the [built-ins](BUILTINS.md) or supply
an [app-owned module](AUTHORING.md) for each target. The built-ins table
omits Windows. Run `exact check windows` to find unsupported built-ins
in your app.

When `exact check ios` reports `modules.send`, it names each operation
the host cannot run, even if you imported it under an alias. Adding a
grant cannot supply a missing implementation. The JSON finding groups
the related command, send and completion errors under `consequences`.

On the **web**, use the operations in the last column. “Refused” means
that no Contract call from that package passes the web target check.
An explicit platform exclusion gives `contract-module-target-unsupported`.
Check each package's entry for browser requirements.

| Package | Declared purpose | On the web |
|---|---|---|
| [`@exact/auth-session`](#exactauth-session) | Sign in through the system browser | `openAuthSession` |
| [`@exact/background`](#exactbackground) | Recurring and one-shot background sync | Refused |
| [`@exact/clipboard`](#exactclipboard) | Read and write the clipboard | `readText`, `writeText`, `writeHtml` |
| [`@exact/device`](#exactdevice) | Device and network details | `getInfo`, `getNetwork`, `networkChanges` |
| [`@exact/in-app-browser`](#exactin-app-browser) | Read a link in the system browser | `openBrowser` |
| [`@exact/keyboard`](#exactkeyboard) | Hide the software keyboard | `dismiss` |
| [`@exact/local-auth`](#exactlocal-auth) | Biometric or passcode check | Refused |
| [`@exact/local-server`](#exactlocal-server) | Listen on a local port | Refused |
| [`@exact/location`](#exactlocation) | Find where the device is | `getCurrentPosition`, `geolocationPermission` |
| [`@exact/maps`](#exactmaps) | Draw routes, areas and markers and read the visible bounds | `Map` with MapLibre GL JS |
| [`@exact/media`](#exactmedia) | Record audio or video and take photos | `startAudioRecording`, `stopAudioRecording`, `audioLevel`, `takePhoto` |
| [`@exact/notifications`](#exactnotifications) | Local reminders and push notifications | `scheduleLocal`, `cancelLocal`, `subscribePush`, `unsubscribePush`, `pushEvents` |
| [`@exact/oauth`](#exactoauth) | OAuth 2.0 and OpenID Connect | Refused |
| [`@exact/photos`](#exactphotos) | Pick photos and videos | `pickMedia` |
| [`@exact/sign-in`](#exactsign-in) | Sign in with Apple or Google | `signInWithApple` and `signInWithGoogle` with the provider's SDK, plus `getAppleCredentialState` |
| [`@exact/translation`](#exacttranslation) | Check and prepare language pairs and translate offline | Refused |
| [`@exact/webview`](#exactwebview) | Private browser tabs and web view storage partitions | Refused |

Contract imports operations, result shapes, the `Map` view from
`@exact/maps`, the macOS `Browser` view from `@exact/webview`, the
`audioLevel` stream from `@exact/media`, the `networkChanges` stream from
`@exact/device` and, on the web, the `pushEvents` stream from
`@exact/notifications`.
For other standard streams and views, such as `transferProgress` or
`Viewfinder`, `exact check` reports
`contract-module-stream-unsupported` or
`contract-module-view-unsupported`.

## Call a package from TypeScript

`app.ts` can import a package's operations and types. Each operation takes
one options object and returns a promise. List the package and its grants in
`app.json`, as you would for Contract.

```ts
import { getCurrentPosition } from "@exact/location";

export async function whereAmI(): Promise<{ text: string }> {
  const place = await getCurrentPosition();
  return { text: place.coords ? `${place.coords.latitude}` : place.status };
}
```

| Host | Operations `app.ts` can call |
|---|---|
| Web | Those in the table above, except the ones that need a press, plus `writePng` |
| iOS | `getInfo`, `getNetwork`, `getCurrentPosition`, `geolocationPermission`, `stopAudioRecording`, `stopVideoRecording`, `setVideoRecordingMuted`, `scheduleLocal`, `subscribePush`, `unsubscribePush`, `translate` and `translationStatus` |
| Android | `getInfo`, `getNetwork`, `getCurrentPosition`, `geolocationPermission`, `startAudioRecording` and `stopAudioRecording` |
| macOS | `getInfo`, `getNetwork`, `stopAudioRecording`, `scheduleLocal`, `translate` and `translationStatus` |

An operation that needs a press runs only from a Contract action. Importing
one, such as `openBrowser`, `readText` or `pickMedia`, reports
`contract-ts-press`. Streams and views also stay in Contract. On iOS,
Android, macOS and Linux, call `writeText` in Contract. On Linux, send and
dismiss reminders there too. On iOS and macOS, start an audio recording
there, and ask for permission to notify: `scheduleLocal` with
`requestPermission: true` needs a press. `tapUrl` is a Contract option.

You can leave out an optional field. An absent field in a reply is
`undefined`. When a package refuses a call, its promise rejects.

In `exact test`, `answer call "getCurrentPosition" with …` answers the call
from either language.

## Add a package

Name the package under `packages` in `app.json`. Add the grants that the
operations you call require under `grants`.

```json
{
  "app": { "id": "com.example.notes", "name": "Notes" },
  "packages": ["@exact/clipboard"],
  "grants": ["clipboard.read", "clipboard.write"]
}
```

Put a package's settings under `config`, keyed by the package name.
For example, a web app that signs in with Google needs its client ID.

```json
{
  "app": { "id": "com.example.notes", "name": "Notes" },
  "packages": ["@exact/sign-in"],
  "grants": ["signin.google"],
  "config": {
    "@exact/sign-in": { "google.serverClientId": "1234-abcd.apps.googleusercontent.com" }
  }
}
```

`packages` lists the standard packages and the [app-owned
modules](AUTHORING.md) that Contract imports. The separate `modules` key
names code that the app ships in its own `modules/` folder, such as a
custom view tag or the browser code for its app sources. See the [web
data guide](../web/DATA.md).

For `app.contract`, `exact check` compares the operations the app calls
with the grants, settings and permissions in `app.json`. It checks each
of `web`, `ios`, `macos`, `android`, `linux` and `windows` listed under
`host`, even if the host's settings are empty. Run `exact check web`, for
example, to check only the web.

If the entry file has another name or none of those hosts is configured,
plain `exact check` can miss a required grant. Name the target you plan
to build. With no target, `exact check --strict` also checks the preview
used by `exact open` and `exact test`.

| Diagnostic | Cause |
|---|---|
| `manifest-package-unlisted` | Contract imports a package that `packages` does not list. |
| `manifest-package-unused` | `packages` lists a package that no Contract file imports. |
| `manifest-grant-missing` | A called operation needs a grant that `grants` does not list. |
| `manifest-config-missing` | A called operation needs a `config` value that is missing or empty. |
| `manifest-usage-description-missing` | An Apple target needs a usage description under `apple.permissions`. |
| `manifest-android-permission-missing` | Android needs a permission under `permissions`. |
| `contract-module-target-unsupported` | The package does not run on the selected target. |

## Call an operation

This example reads device information. Import the operations
and result shapes you need with `use`. Send an operation that returns a
value to a mutation. The mutation's `then`
action runs after a successful reply. Call an operation that returns
nothing as a statement. Pass options by name.

```contract
use getInfo, DeviceInfo from "@exact/device"

component App:
  state summary = "Not read"
  mutation info as shape DeviceInfo then show
  action read:
    send info = getInfo()
  action show:
    match info:
      some(value):
        summary = value.os + " on " + value.arch
      none:
        summary = "No reply"
  view:
    column:
      button "Read device" press=read
      text (failed(info) ? "Read failed" : summary)
```

A refused or failed call leaves the mutation failed. Read its code with
`match failure(info) { case some(x) => x.code, case none => "" }`.

## Packages

The tables list all declared operations, including those a host refuses.
Each row includes the grants of the part of the package it belongs to.

### `@exact/auth-session`

Web only. Opens a sign-in page in a popup and returns the callback URL
after checking the `state` value.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `openAuthSession` | `url: string`, `callback: string`, `state: string`, `ephemeral?: bool` | `AuthResult` | `auth.callback` |

`AuthResult` is `{ callbackUrl: string, ephemeral: bool }`. The `url` must
use `https`, or `http` on a loopback address. On the web, also list the
callback in `grants` as `"auth.callback <callback URL>"`, or the call
fails with `GrantDenied`.

### `@exact/background`

All six targets refuse these Contract calls. Separately, a standalone
iOS build can register [background tasks](../contract/reference/APP-JSON.md#system-integration)
from `background_tasks` in `app.json`. Registration does not make
`registerSync` or `requestSync` callable.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `queryAvailability` | none | `BackgroundAvailability` | `background.sync` |
| `registerSync` | `taskId: string`, `minIntervalMs: number` | `bool` | `background.sync` |
| `requestSync` | `taskId: string`, `minDelayMs?: number` | `bool` | `background.sync` |
| `unregisterSync` | `taskId: string` | `bool` | `background.sync` |
| `enqueueTransfer` | `transferId: string`, `url: string` | `TransferReceipt` | `background.transfer`, `net.fetch` for the origin of `url` |

`BackgroundAvailability` is
`{ supported: bool, lifetime: "system-relaunch" | "while-running" | "none", minRecurringIntervalMs?: number, reason?: string }`.
`TransferReceipt` is `{ transferId: string, bytesTransferred: number }`.
Android and the web exclude `enqueueTransfer` with
`contract-module-target-unsupported`. On iOS, macOS, Linux and Windows
the check reports `manifest-grant-scope-owed` because the manifest cannot
scope a standard package grant to an origin.

### `@exact/clipboard`

The web, iOS, Android, macOS and Linux accept `writeText` as a statement.
Windows refuses it. Use the [`copyText` built-in](BUILTINS.md#copy-text)
with the `clipboard.write` grant on Windows.

Only the web supports `readText` and `writeHtml`.
`writeHtml` sanitizes the HTML, writes it with a plain-text copy and
returns the sanitized HTML. The HTML keeps `ruby`, `rt` and `rp` without
their attributes. The plain text omits the contents of `rt` and `rp`, so
`<ruby>日<rt>ひ</rt></ruby>` pastes as `日` into a plain-text field.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `readText` | none | `ClipboardText` | `clipboard.read` |
| `writeText` | `text: string` | none | `clipboard.write` |
| `writeHtml` | `html: string` | `string` | `clipboard.write` |
| `writePng` | `png: bytes` | none | `clipboard.write` |

`ClipboardText` is `{ text: string? }`, with no text when the clipboard
is empty. Call `readText` from an action that a person starts, such as a
button press. All six targets refuse a Contract import of `writePng` with
`contract-module-bytes` because Contract cannot pass its `bytes` argument.
On the web, [call it from `app.ts`](#call-a-package-from-typescript) with a
`Uint8Array`.

### `@exact/device`

On iOS, Android, macOS and the web, reads details about the device and
follows its network connection. Add `"@exact/device"` to `packages` in
`app.json`. On Android, an app with any of these operations also needs
`permissions["android.permission.ACCESS_NETWORK_STATE"]`, which Android
grants without asking the person.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `getInfo` | none | `DeviceInfo` | none |
| `getNetwork` | none | `NetworkState` | none |

The [`networkChanges` stream](#send-again-after-a-reconnect) follows
`NetworkState`. It needs no grant.

`DeviceInfo` is `{ os: string, arch: string, logicalCpus: number }`. On
the web, `os` is `"web"`. `NetworkState` has these fields:

| Field | Value |
|---|---|
| `connection` | `"unknown"`, `"none"`, `"wifi"`, `"cellular"` or `"ethernet"` |
| `isInternetReachable` | Whether the system has a route to the internet, or none if it cannot say |
| `saveData` | Whether the person asked to use less data |
| `revision` | A number that grows with each change the package sees. On iOS and macOS, that includes a change of the route that alters no other field |

#### Send again after a reconnect

`networkChanges()` gives the current state, then the latest state after each
change while its component is mounted. In a native app it stops watching the
network when the last such component leaves.

Several changes within one frame arrive as one value. If Wi-Fi drops and
returns within a frame, the new value differs from the old one only in
`revision`. Compare `revision` to notice the reconnect. Do not count with
it: a change can raise it by more than one, and it starts over when the app
restarts.

The state describes the device's path to the network and says nothing about
your server. Ask the server, and use a change as the moment to ask again.
This app checks whether an edit was saved. When a check fails, it asks
again, once for each `revision`. The delay lets a brief change settle.

```contract
use networkChanges, NetworkState from "@exact/device"

type Receipt = { saved: bool }

source receipt() -> Receipt:
  url "https://notes.example/edits/42"
  timeout 20000

component App:
  resource link = networkChanges() as shape NetworkState
  resource edit = receipt()
  state asked = 0
  derive reachable = current(link) && link.connection != "none"
  task wake when failed(edit) && reachable && link.revision != asked:
    after(1, ask)
  action ask:
    asked = link.revision
    refresh edit
  view:
    column:
      text link.connection testId="connection"
      text `${link.revision}` testId="revision"
      text (failed(edit) ? "Not confirmed" : pending(edit) ? "Checking" : edit.saved ? "Saved" : "Not saved") testId="edit"
```

In `app.test.contract`, send changes to the resource with
`answer events`. Times are milliseconds from the start of the test.

```contract
test "The network returns within one frame":
  answer events "link" with [at 0 {"connection":"wifi","isInternetReachable":true,"saveData":false,"revision":1}, at 100 {"connection":"wifi","isInternetReachable":true,"saveData":false,"revision":3}]
  fail fetch "https://notes.example/edits/42"
  clock +50
  expect text "connection" == "wifi"
  expect text "edit" == "Not confirmed"
  expect fetch "https://notes.example/edits/42" times == 2
  answer fetch "https://notes.example/edits/42" with 200 {"saved":true}
  clock +100
  expect text "revision" == "3"
  expect text "edit" == "Saved"
  expect fetch "https://notes.example/edits/42" times == 3
```

### `@exact/in-app-browser`

Add `"@exact/in-app-browser"` to `packages` in `app.json`. Call
`openBrowser` directly from a press with an absolute `http` or `https`
URL of up to 4096 UTF-8 bytes. Use `send` to receive the result.

On iOS, macOS and Android, use a standalone app without collections.
On iOS and macOS, omit `worlds` and use a toolchain that includes the
package's Swift provider. On iOS, omit app-defined Canvas drawers.
On Android, build without `--host-pack` so the build can include the
Custom Tabs provider.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `openBrowser` | `url: string` | `BrowserResult` | none |

`BrowserResult` is `{ dismissed: bool }`. On iOS, a Safari sheet opens
over the calling screen. Android prefers the default browser if it supports
Custom Tabs. Otherwise it looks for another browser that handles the URL
scheme and supports Custom Tabs. Closing the sheet or tab returns
`dismissed: true`.

Cancelling the call retires the reply. iOS closes the sheet. Android asks
the system to finish only the activity started for that call. A browser
that runs the tab in a separate task may keep it open.

On the web, the call opens a new tab and returns `dismissed: true` when
the tab closes. A site's opener policy can cut the connection earlier.
The app then sees the tab as closed. Cancelling stops the wait and asks
the browser to close the tab. The browser may keep a cross-origin tab open.
On macOS the default browser takes over. The call returns
`dismissed: false` as soon as the browser accepts the URL.

An invalid URL, missing browser or blocked popup fails the mutation.

```contract
use openBrowser, BrowserResult from "@exact/in-app-browser"
component App:
  mutation reader as shape BrowserResult
  derive done = match reader { case some(r) => r.dismissed, case none => false }
  action read:
    send reader = openBrowser(url="https://example.org/")
  view:
    column:
      button "Source" press=read testId="source"
      text (failed(reader) ? "Failed" : done ? "Dismissed" : "Ready") testId="status"
```

In `app.test.contract`, supply the reply before the press.

```contract
test "Dismiss":
  answer call "openBrowser" with {"dismissed":true}
  tap "source"
  expect text "status" == "Dismissed"
```

### `@exact/keyboard`

Web only. Removes focus from a text field in the app.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `dismiss` | none | none | none |

### `@exact/local-auth`

All six targets refuse the biometric and device passcode operations.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `canAuthenticate` | none | `LocalAuthCapabilities` | `local-auth` |
| `authenticate` | `reason: string` | `bool` | `local-auth` |

`LocalAuthCapabilities` is `{ biometry: string, canProtectSecrets: bool }`,
where `biometry` is `"none"`, `"weak-class2"` or `"strong-class3"`.

### `@exact/local-server`

All six targets refuse the listener operations.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `bindLoopback` | `host: string`, `port: number` | `ListenerInfo` | `net.listen.loopback` |
| `bindUnixSocket` | `path: string` | `ListenerInfo` | `ipc.listen` |
| `closeListener` | `listenerId: number` | `bool` | `net.listen.loopback` |

`ListenerInfo` is `{ listenerId: number, address: string }`. `host` is
`127.0.0.1`, `::1` or `localhost`, and port `0` picks a free port.

### `@exact/location`

Add `"@exact/location"` to `packages` and `"geolocation"` to `grants`
in `app.json`. Explain the request for each platform you ship.

```json
{
  "app": { "id": "com.example.nearby", "name": "Nearby" },
  "packages": ["@exact/location"],
  "grants": ["geolocation"],
  "apple": { "permissions": { "NSLocationWhenInUseUsageDescription": "Shows what is near you." } },
  "permissions": { "android.permission.ACCESS_COARSE_LOCATION": "Shows what is near you." }
}
```

| Operation | Options | Result | Grants |
|---|---|---|---|
| `getCurrentPosition` | none | `GeolocationResult` | `geolocation` |
| `geolocationPermission` | none | `GeolocationPermission` | `geolocation` |

`getCurrentPosition` asks for permission if needed and reads the position
once. `GeolocationResult` is `{ status, coords? }`. `coords` is
`{ latitude, longitude, accuracy }` in degrees and metres. It is present
only when `status` is `"located"`.

| `status` | Meaning |
|---|---|
| `"located"` | `coords` holds the position. |
| `"prompt"` | Android needs a press before it can ask. Call again from a button. |
| `"denied"` | The person or a device setting refused. |
| `"unavailable"` | The device cannot find its position, or the person left an Android app before it could. |
| `"timeout"` | No position arrived within 15 seconds. |

These outcomes are replies, so the mutation succeeds. iOS and the web can
ask when the app opens. Android asks only after a press, but reads the
position when the app opens if permission was given earlier.

`geolocationPermission` reads the current choice without asking.
`GeolocationPermission` is `{ state }`, which is `"prompt"`, `"granted"`
or `"denied"`. Android reports a refusal as `"prompt"`.

The position is approximate, typically within a few hundred metres. A
browser can answer with a reading up to a minute old. Android blurs the
position by a few kilometres and refreshes it at most every ten minutes, so
`coords` can lag behind someone who is moving. The package does not follow
movement, watch regions or read the position in the background.

```contract
use getCurrentPosition, GeolocationResult from "@exact/location"
component App:
  mutation place as shape GeolocationResult
  derive found = match place { case some(p) => p.status, case none => "waiting" }
  action locate:
    send place = getCurrentPosition()
  view:
    column:
      button "Find me" press=locate testId="locate"
      text found testId="status"
```

In `app.test.contract`, supply the reply before the press.

```contract
test "A refusal":
  answer call "getCurrentPosition" with {"status":"denied","coords":null}
  tap "locate"
  expect text "status" == "denied"
```

### `@exact/maps`

Add `"packages": ["@exact/maps"]` to `app.json`. On iOS and macOS,
`map` displays a MapKit view. It needs no API key or location permission.
On a Mac with Xcode, run `exact dev ios` to try the map in the iOS
simulator. Exact links the app again on every save. The command stops if
the app uses a feature that this preview cannot link, such as an HTTP data
source, `app.ts`, `share_target`, `dataActor`, `frame_health` in `"core"`
mode, an associated domain or background audio. For these, build a
[standalone Simulator app](https://exact.expo.dev/docs/platforms/ios#build-a-standalone-simulator-app)
from a clone of Exact. The
[simulator build plan](AUTHORING.md#build-for-a-phone) lists other features
that prevent linking.

On the web, run `npm install maplibre-gl@5.24.2` in the app and set
`"config": { "@exact/maps": { "styleUrl": "/style.json" } }` in `app.json`.
Serve your [style](https://maplibre.org/maplibre-style-spec/) and its tile sources.
The browser needs WebGL 2 and permission to run blob workers.
Other targets refuse the package by name.

```contract
use Map, MapCenter, MapRegion from "@exact/maps"

component App:
  state north = 0
  state selected = "Choose a price"
  derive a = MapCenter(latitude=37.78, longitude=-122.42)
  derive b = MapCenter(latitude=37.78, longitude=-122.40)
  derive c = MapCenter(latitude=37.80, longitude=-122.42)
  action select(id: string):
    selected = id
  action moved(region: MapRegion):
    north = region.bounds.north
  view:
    column:
      map center=a zoom=12 width="100%" height=320 onregionchange=moved markerpress=select unavailable=select:
        map-polygon id="area" coordinates=[a, b, c] color="#164985" fillColor="#64b5f680" width=2 zIndex=0
        map-polyline id="metro" coordinates=[a, b] color="#d42e12" width=4 zIndex=1
        map-marker id="flat" coordinate=a label="$249"
      text selected
      text `North: ${north}`
```

Give the map a width and height. The center uses degrees. Each increase
of one in `zoom` doubles the scale. Both the requested and reported zoom
are clamped to the range 0 to 22. MapKit may limit the scale further.

If a card covers the bottom of the map, bind
`cameraPaddingBottom=(card ? 88 : 0)` for an 88 px card. This lifts the
logo, legal link and bottom controls and centers the camera in the
remaining area. Use a nonnegative height in CSS pixels. If the bottom
34 px of the screen are unsafe, a map that reaches the screen edge
reserves 122 px. A map ending at the safe edge reserves 88 px. Omit the
prop or set it to zero to keep only MapKit’s safe insets. See the
[places example](packages/maps/tests/places/app.contract).

After a pan, pinch or camera update settles, `onregionchange` receives
the visible `center` and `bounds` along with `zoom`. The bounds have `north`,
`south`, `east` and `west` in degrees. When the map crosses the
antimeridian, `east` is less than `west`.

Filtering places or changing the padding preserves a pan. The bounds
describe the area above the card. To recenter, bind both values to state, update
them from each settled region, then set them to the starting values.

Keep each `id` unique within its kind. Keep it stable to edit a child in
place. Put an `if` around one child to hide or show it. For a list from
data, bind `polylines`, `polygons` or `markers` to a list of `MapPolyline`,
`MapPolygon` or `MapMarker` records with the same fields.

Use two distinct points for a line and three for a polygon. The map closes
the polygon. Use positive widths in logical pixels and `#rrggbb` or
`#rrggbbaa` colors. Higher `zIndex` draws later. Ties follow list order,
polygons first. Markers sit above both and send their ID to `markerpress`.
Invalid data on first use prevents the map from opening. Once the map is
open, an invalid center or child sends a message to `unavailable` and
leaves the last valid map in place.

### `@exact/media`

Records audio from the microphone, takes photos with the camera and
records video with sound. The web records audio and takes photos.
Standalone iOS, Android and macOS apps can use the two audio operations
[where packages run](#where-packages-run). The same iOS apps can use the
three video operations. All four hosts support the
[`audioLevel` stream](#show-a-live-recording-level).

| Operation | Options | Result | Grants |
|---|---|---|---|
| `startAudioRecording` | none | none | `media.microphone` |
| `stopAudioRecording` | none | `RecordingOutput` | `media.microphone` |
| `startVideoRecording` | none | none | `media.camera`, `media.microphone` |
| `setVideoRecordingMuted` | `muted: bool` | none | `media.camera`, `media.microphone` |
| `stopVideoRecording` | none | `RecordingOutput` | `media.camera`, `media.microphone` |
| `takePhoto` | none | `string` | `media.camera` |

On iOS, add both `NSCameraUsageDescription` and `NSMicrophoneUsageDescription`
under `apple.permissions` for video. Call `startVideoRecording()` from a button
press to record the front camera at 640 × 480 and the microphone together.
The first video frame starts the file. On iOS 16, video follows the app
window’s orientation at the start of the take and defaults to portrait
when the orientation is unknown.
Use `setVideoRecordingMuted(muted=true)` for silence and `muted=false` to
restore sound. Finish with `send stopped = stopVideoRecording()`, where
`stopped` is a mutation of shape `RecordingOutput`. The result points to one
MP4 with H.264 video and AAC audio.

Stop before ten minutes and keep the app in the foreground. An interruption,
a clock failure or reaching the limit discards the take. You can start
again immediately. Muting or stopping a discarded take reports
`NotRecording`. Only one recording can run at a time.

`RecordingOutput` is `{ durationMs: number, fragmentedMp4: bool, path: string? }`.
On iOS and the web, match `result.path` and pass the string in `some(path)` to a
`local/` provider. Each finished clip has its own `app:/tmp/` file.
Cancelling before the microphone opens yields no file.

Declare `requires fs.read` in the provider's `module.contract` and add
`"fs.read app:/tmp"` to the app's `grants`. To discard a clip, declare `requires fs.write` and
grant `"fs.write app:/tmp"`. Each read returns a fresh copy. The session
deletes any remaining clips when it ends.

- On iOS, add `apple.permissions.NSMicrophoneUsageDescription` to
  `app.json` and start recording from a foreground user action. Capture
  stops after ten minutes or when iOS interrupts it. Call
  `stopAudioRecording()` to finish early or collect the finished clip
  before starting another. Its duration comes from the audio frames.
  An interruption can leave a shorter clip. If the encoder fails or
  the file has no frames, the call fails.
  In the Swift provider, use `try await self.context.readFile(path, for: call)`
  for the bytes and `try await self.context.removeFile(path, for: call)`
  to discard them. Pass the operation's `CallContext` as `call`.
- On the web, use `await storage.fs.readFile(path)` and
  `await storage.fs.rm(path)` in `implementation({storage})`.

`takePhoto` returns a `blob:` URL for the photo. It fails with
`CameraUnavailable` when the browser refuses camera access or finds no
camera.

#### Offer a recording control on iOS

For a standalone, single-window development build from source, copy the
[recording example](packages/media/tests/record-control/app.json). Set
`host.ios.minimumOS` to `"18.0"` or later and include `"audio"` in
`host.ios.backgroundModes`. The `controls` entry adds a WidgetKit button,
a recording intent and a Live Activity with elapsed time. With
`"authentication": "always"` the intent requests no unlock.

Use [both recording actions](packages/media/tests/record-control/app.contract).
Run `exact build ios --sdk simulator` in the app directory. Record and stop
once in the app to grant microphone access and clear the first take. A press
without permission starts a Live Activity that says to open the app, and the
app asks for the microphone there. Collect a control recording with the same
Stop action. It stays available if iOS closes the window in the background. An
`audioLevel()` reader can join a take in progress or follow the next press.
Recording while locked still needs verification on a signed phone.

#### Show a live recording level

Add `@exact/media` to `packages` and `media.microphone` to `grants`.
Explain the microphone use in `apple.permissions.NSMicrophoneUsageDescription`
on iOS and macOS and in `permissions["android.permission.RECORD_AUDIO"]`
on Android. Start recording from a foreground button press.

`audioLevel()` reads the recorder's linear peak amplitude every 60 ms.
Silence is 0 and full scale is 1. A slow view gets the latest peak.
Subscribing never opens the microphone. Stopping returns the level to 0,
and it stays 0 while a video records.
Cancelling the resource stops observation and leaves the recording alone.
If the browser blocks Web Audio, the level resource fails and the recorder
can still finish the clip.

The voice meter keeps the last 28 readings. Each tick keeps at most 27 old
bars and adds the latest peak. Starting a new recording clears the old bars.

```contract
use audioLevel, startAudioRecording, stopAudioRecording, RecordingOutput from "@exact/media"

component App:
  resource level = audioLevel() as shape number
  mutation clip as shape RecordingOutput
  state active = false
  state bars: number[28] = []
  action record:
    bars = []
    active = true
    startAudioRecording()
  action stop:
    active = false
    send clip = stopAudioRecording()
  action sample:
    bars = bars.slice(-27).concat([level])
  task history when active:
    every(60, sample)
  view:
    column:
      button "Record" disabled=active press=record
      button "Stop" disabled=(!active) press=stop
      text `Level ${level}`
      row testId="bars" align-items="center" gap=2 height=60:
        for peak, i in bars key=i:
          row width=6 height=max(2, peak * 60) background-color="AccentColor"
```

### `@exact/notifications`

The web supports local reminders and Web Push. Standalone macOS apps
without collections support `scheduleLocal`. Linux also supports device-local
collections and an optional `app.ts` worker. Omit `app.ibc`, `rust.module.package`,
`host.linux.updates`, `host.linux.drawing`, kept secrets and live activity
calls such as `startActivity`. Linux reminder windows also exclude command
controls such as checkboxes and shortcuts, clipboard writes, `exactPage`,
network requests, remote images and other native modules or views.
Standalone iOS apps without
collections, Canvas drawers or `worlds` support both `scheduleLocal` and
registration with Apple Push Notification service (APNs).

| Operation | Options | Result | Grants |
|---|---|---|---|
| `scheduleLocal` | `id: string`, `title: string`, optional `body: string`, `requestPermission: bool` and `tapUrl: string` (Linux) | none | `notifications.deliver` |
| `cancelLocal` | `id: string` (Linux) | none | `notifications.deliver` |
| `subscribePush` | none | `PushSubscription` | `notifications.push` |
| `unsubscribePush` | none | none | `notifications.push` |

`PushSubscription` is `{ token: string, apnsEnvironment: string? }`.

Add `@exact/notifications` to `packages` and `notifications.deliver` to
`grants` in `app.json`. To ask for permission and show a notification,
call the operation directly from a button press.

```contract
use scheduleLocal from "@exact/notifications"
component App:
  action remind:
    scheduleLocal(id="review", title="Read", body="Chapter 3", requestPermission=true)
  view:
    button "Notify" press=remind
```

The body can use up to 4096 UTF-8 bytes. Omit `requestPermission` to post
without asking. The person can change a prior denial in system or site
settings. On the web, use a [secure context](https://developer.mozilla.org/en-US/docs/Web/API/Notification/requestPermission_static)
with support for page notifications. Apple uses the app's
[notification authorization](https://developer.apple.com/documentation/usernotifications/unusernotificationcenter/requestauthorization%28options%3Acompletionhandler%3A%29).
The notification belongs to the current session. On Linux, installed apps
can leave reminders with a destination on screen after the session ends.

On Linux, the [XDG notification portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Notification.html)
takes the title and optional body. The desktop controls whether to
display the reminder. `requestPermission` opens no prompt. A missing
portal fails the call with `Unavailable` and an explicit denial with
`PermissionDenied`.

Use an id with at least one non-whitespace character. The id, title and
body must be free of null characters. Reuse the exact id to replace a
reminder. For each id in an action, only the last valid post or
cancellation goes to the portal. Each session can post up to 128 distinct
ids. Linux does not support push registration.

On Linux, pass `tapUrl=path("note", note.id)` to open a declared route
when the user clicks the reminder. A running app presents its window
and handles the path as an external navigation. Install the Debian
package for launch after exit. Its desktop entry and D-Bus service
open the app directly at the path. This requires xdg-desktop-portal
1.20 or later. Each click target works once. If an upgrade removed the
destination, the app launches at its start page. On exit, the app withdraws
reminders without a destination and all reminders from uninstalled builds.

To dismiss a Linux reminder, import `cancelLocal` from the same package
and call `cancelLocal(id="review")`. It uses the same grant and withdraws
only the current session's post. An unknown or already withdrawn id has
no effect. The app can reuse the id to post again.

In `exact test`, put `prefer permission.notifications granted` or
`prefer permission.notifications denied` before the step that calls
`scheduleLocal`. Put the preference above the first test to set a default
for the file. A denial fails the call with `PermissionDenied`. You can
also supply a reply with `answer call "scheduleLocal" with null` or
`fail call "scheduleLocal" as unavailable times 1`. Without a preference
or a reply, the test fails when the app calls `scheduleLocal`.

#### Register for push

Add `notifications.push` to `grants`. On iOS, enable push on the app identifier
and use a matching provisioning profile. On the web, set the public key as
described below. Request registration from a button press.

```contract
use PushSubscription, subscribePush, unsubscribePush from "@exact/notifications"
component Alerts:
  mutation registered as shape PushSubscription
  action enable:
    send registered = subscribePush()
  action disable:
    unsubscribePush()
  view:
    column:
      button "Enable alerts" press=enable
      button "Stop alerts" press=disable
```

On iOS, send the returned hex token and `apnsEnvironment` to your service
over HTTPS. The development build uses `sandbox` and a distribution
build uses `production`. Refresh registration on subsequent launches.
Unregistering applies to the app on this device. Remove the token
from your server when the user opts out. The OS delivers visible alerts.
Silent background wakes and notification actions are outside this API.
See [Registering your app with APNs](https://developer.apple.com/documentation/usernotifications/registering-your-app-with-apns).

#### Web Push

Set `config["@exact/notifications"]["web.vapidPublicKey"]` in `app.json`
to your sender's public VAPID key, an uncompressed 65-byte P-256 point
encoded as base64url without padding. Keep the private key on the server.

Serve the app over HTTPS. If you set a Content Security Policy, allow
`worker-src 'self'`. Only a build that uses push registration ships
`exact-pkg/notifications/push-worker.js`. The worker's scope is that
directory, leaving the page's own worker in place.

`subscribePush()` requests permission if needed. A refusal gives
`PermissionDenied` and a browser without Web Push gives `Unavailable`.
Send `token` to your server over HTTPS. It holds the browser's
[subscription](https://developer.mozilla.org/en-US/docs/Web/API/PushManager/subscribe)
as JSON with an endpoint and keys. The web leaves `apnsEnvironment` empty.
When the user opts out, call `unsubscribePush()` and remove the subscription
on your server.

Send a [declarative payload](https://webkit.org/blog/16535/meet-declarative-web-push/)
such as this one.

```json
{
  "web_push": 8030,
  "notification": {
    "title": "Review", "body": "Chapter 3", "tag": "note",
    "navigate": "https://example.org/notes/3", "data": {"id": 3}
  }
}
```

The worker shows the notification even with the page closed. A click
focuses or opens the destination under the app's base URL. If the destination
is missing or outside the app, the worker uses the app root and leaves
`navigate` empty on both receipt and click.

In an open web page, import `PushEvent, pushEvents` and declare
`resource alert = pushEvents() as shape PushEvent` as in
[Alerts](packages/notifications/tests/alerts/app.contract).
`alert.kind` is `push` on display and `notificationclick` on a click.
The other fields are strings. Read `title`, `body`, `tag`, `action`,
`navigate` and the JSON text in `data`. The stream needs only the
`notifications.push` grant and never prompts for permission.

### `@exact/oauth`

All six targets refuse the OAuth sign-in and refresh operations.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `signIn` | `issuer: string` | `TokenBundle` | `net.fetch` for the origin of `issuer` |
| `refresh` | none | `TokenBundle` | `net.fetch` for the issuer's origin |

`TokenBundle` is `{ accessToken: string, expiresAtSecs: number }`.
`exact check` refuses both operations on every target with
`manifest-grant-scope-owed`, because `app.json` cannot yet scope a grant
to an origin. For an app that signs in to its own backend, see the
[account sign-in](BUILTINS.md#sign-in-to-an-account) built-ins.

### `@exact/photos`

On the web, use `pickMedia` to let the user choose photos and videos.
The browser picker returns only the selected files. `exact check web`
refuses `queryLibrary` even with the `photos.library` grant. The five
native targets refuse both calls.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `pickMedia` | none | `PhotoAsset[]` | none |
| `queryLibrary` | none | `PhotoAsset[]` | `photos.library` |

`PhotoAsset` is `{ id: string, kind: string }`, where `kind` is `"image"`
or `"video"`. `pickMedia` opens the system picker and needs no grant. Call
it from an action that a person starts. Closing the picker without choosing
a file fails the call with `Cancelled`.

On iOS, if the images are in Files, use
`input type="file" accept="image/*" multiple change=picked aria-label="Choose images"`.
The document picker passes the selected files to
`action picked(files: Picked[])`. To respond when a person cancels the
picker, add `cancel=stop` to the input and declare `action stop` without
parameters. The Photos library needs a separate picker.

### `@exact/sign-in`

Web only. The sign-in operations return an identity token for the app's
server.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `signInWithApple` | `nonce: string` | `SignInCredential` | `signin.apple` |
| `getAppleCredentialState` | `userId: string` | `enum<"authorized", "revoked", "not-found", "transferred">` | `signin.apple` |
| `signInWithGoogle` | `nonce: string` | `SignInCredential` | `signin.google` |

`SignInCredential` is `{ provider: string, identityToken: string,
userId: string }`, where `provider` is `"apple"` or `"google"`. Pass a new
nonce of 16 to 256 bytes to each sign-in. The Apple operations need
`apple.clientId` under `config["@exact/sign-in"]`, and the Google operation
needs `google.serverClientId` in the same object.

On the web, load Sign in with Apple JS (`AppleID.auth`) or Google Identity
Services (`google.accounts.id`) before calling the corresponding operation.
The page includes the client ID for each provider the app uses. A sign-in
call fails with `Unavailable` if its SDK is missing, and with `Cancelled`
when the person closes the provider's prompt.
`getAppleCredentialState` reports `"authorized"` for a user who signed in
with Apple in this session and `"not-found"` for an unknown user.

### `@exact/translation`

Translate a sentence inline on iOS 26 and macOS 26 or later. Use a
standalone app without collections. On iOS, leave out Canvas drawers and
`worlds` too. Add `"packages": ["@exact/translation"]` in `app.json`.
Pass both languages as BCP 47 tags.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `translationStatus` | `source: string`, `target: string` | `string` | none |
| `prepareTranslation` | `source: string`, `target: string` | `string` | none |
| `translate` | `source: string`, `target: string`, `text: string`, `id: string` | `TranslatedText` | none |

```contract
use translationStatus, prepareTranslation, translate, TranslatedText from "@exact/translation"

component App:
  state status = ""
  state translation = ""
  mutation pair as shape string then checked
  mutation setup as shape string then checkPair
  mutation result as shape TranslatedText then translated
  action checkPair:
    send pair = translationStatus(source="ja", target="en")
  action checked:
    match pair:
      some(value):
        status = value
        if value == "installed":
          send result = translate(source="ja", target="en", text="お茶を飲む", id="tea")
      none:
        status = ""
  action prepare:
    send setup = prepareTranslation(source="ja", target="en")
  action translated:
    match result:
      some(value):
        if value.id == "tea":
          translation = value.text
      none:
        translation = ""
  view:
    column:
      text "お茶を飲む"
      button "Open card" press=checkPair
      if status == "supported":
        button "Set up" press=prepare
      text translation
```

`translationStatus` reads the pair without displaying anything.
`installed` means the pair is ready. `supported` means the languages
still need to finish installing. `unsupported` means inline translation
is unavailable for the pair or the OS is too old.

Call `prepareTranslation` from a press. Only this operation can request
a download. It returns the current status, which can still be `supported`
during a download. If setup fails or the reader declines, keep Set up
available. Check again when the card opens.

`translate` uses only installed languages. If a language disappears,
the mutation fails without a prompt. `TranslatedText` contains the
supplied `id` and the translated `text`. For a list of cards, use a
fresh ID per visit, clear the previous translation when switching cards
and display a reply only if its ID matches the current visit.

### `@exact/webview`

A standalone macOS app can mount a separate browser for each tab. Give each
mount an ID and keep it mounted to preserve its page and history. The
[two-page example](packages/webview/tests/panel/app.contract) uses a local
HTTP server on port 8080.

```contract
use Browser as browser-tab, BrowserState from "@exact/webview"

component App:
  state title = ""
  action changed(page: BrowserState):
    title = page.title
  action back:
    browser-tab.back(target="article")
  view:
    column:
      button "Back" press=back
      text title
      browser-tab id="article" src="https://example.org/" onstate=changed height=320
```

Change `src` to navigate. Use HTTPS or HTTP on `127.0.0.1`. Each tab has private
storage and admits navigation only to origins the app has supplied through
`src`. A repeated value preserves the page after a history move. Use
`back`, `forward`, `reload`, `stop` and `focus` with the same `target`.
`zoom` takes a `factor` from 0.25 through 5. `find` takes a `query` and
`backwards` flag and reports a match through `onfind`.

`onstate` reports `url`, `title`, `icon`, `loading`, `canGoBack` and
`canGoForward`. An absent or disallowed icon has an empty URL. Handle
`onpopup` to offer an allowed link in another tab and `onfailure` to show a
load error or a `src` that the tab refuses. A refused `src` leaves the page
in place, or opens an empty tab, and the next address loads. An empty `src`
does the same without an event. The app owns the tab bar.

A `Browser` tab cancels downloads, including a response that the server
marks as an attachment. To save files, show the page in a macOS
[native view of your own](AUTHORING.md#build-a-widget). Import
`ExactWebview` in its Swift provider and pass a `WKDownloadDelegate` to
`makeBrowser`:

```swift
let events = ExactNativeEvents(
  emit: { _, text in print(text) }, onIntrinsicSize: { _ in })
let browser = try makeBrowser(src: props.src, events: events, downloads: files)
```

- Add `browser.page`, a `WKWebView`, to your view.
- Handle the tab's own events, such as `onstate` and `onfailure`, in `emit`.
  Each arrives as JSON text. Do not pass your view's `events` here.
- `files` is your delegate. Keep a strong reference to it for as long as the
  tab accepts downloads. It receives them only from the main frame and only
  from origins supplied through `src`.
- Keep `browser.instance` and call its `destroy()` when your view closes.
- Show a `Browser` in the app's Contract too, so that the build links the
  package before your provider. An unused import does not link it.

All six targets refuse the storage partition operations.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `listPartitions` | none | `PartitionSummary[]` | `webview.partition.admin`, `webview.partition.attach` |
| `deletePartition` | `partitionId: string` | none | `webview.partition.admin`, `webview.partition.attach` |

`PartitionSummary` is `{ partitionId: string }`. The package's `WebView`
view cannot be imported from Contract.

## Features without a standard package

The Exact 2 docs name packages that are not in this list, such as
`@exact/geolocation`, `@exact/contacts`, `@exact/calendar`,
`@exact/health`, `@exact/nfc`, `@exact/passkeys`, `@exact/payments`,
`@exact/purchases`, `@exact/push`, `@exact/speech-recognition` and
`@exact/widgets`. `exact check` refuses an import from one of them with
`contract-use-standard-unavailable`. To read one foreground position on
iOS, Android or the web, use the [location package](#exactlocation). For
push registration on iOS or Web Push, use the
[notifications package](#exactnotifications). Check each package's
[native app limits](#where-packages-run). Build an [app-owned
module](AUTHORING.md) for the other features.
