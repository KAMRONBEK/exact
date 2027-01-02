<!-- Published on exact.expo.dev. Keep contributor notes, LLPs, and checklists in README.md or issues/. -->

# Standard packages

Exact includes 32 standard packages, named `@exact/<name>`. Their
declarations ship with the toolchain. Check which operations your hosts can run
before adding a package to
[`packages` in `app.json`](../contract/reference/APP-JSON.md#packages-and-modules).

Beside them, `@exact/convex` is a TypeScript package for
[live Convex queries, sign-in, paged lists and file uploads](../docs/site/pages/typescript.md#use-convex).
Import it in `app.ts` and leave it out of `packages`.

## Where packages run

On all six hosts, Contract can call
`writeText(text=value)` from `@exact/clipboard` as a statement. Check the
[clipboard limits by host](#clipboard-limits-by-host).

On iOS and macOS, an app with `surfaces` or `worlds` can link Swift providers
when built from an Exact checkout. On iOS, a Canvas drawer in `data/` uses
a host that cannot link these providers.

- Standalone iOS, Android and macOS apps without collections can call
  [`openBrowser`](#exactin-app-browser) from a button press.
- Standalone iOS, macOS and Android apps without collections can record
  audio and read the level with [`@exact/media`](#exactmedia). On iOS,
  macOS and [Android](#record-video-on-android), these apps can also
  record video with sound.
- Standalone iOS, macOS and Android apps without collections, and Linux and Windows
  apps, can read the clipboard's text with
  [`readText`](#exactclipboard), copy HTML with `writeHtml`,
  copy addresses with `writeUrl` and report changes with `clipboardKinds`.
  They can copy a picture with `writeImage` and [paste one](#paste-a-picture)
  with `readImage`. Linux apps with an account collection can copy pictures
  but cannot paste them. Android can also mark a copy as sensitive, and iOS
  can let one expire.
- Standalone iOS and Android apps without collections can read the device's
  position with [`@exact/location`](#exactlocation).
- Standalone iOS and Android apps without collections can let a person
  choose contacts with [`@exact/contacts`](#exactcontacts) and search the
  photo library with [`@exact/photos`](#find-a-photo-by-its-capture-time).
- Standalone iOS, macOS and Android apps without collections can let a person
  choose photos or videos with [`pickMedia`](#exactphotos).
- Standalone iOS, macOS and Android apps without collections can read the
  device's details and follow its network with [`@exact/device`](#exactdevice).
  The Android apps can also read [how the app ended before](#read-how-the-app-ended-before)
  and [offer a widget](#offer-a-widget-of-the-app).
- Standalone iOS, macOS and Android apps without collections can ask the
  [on-device language model](#exactlanguage-model) a question.
- Standalone iOS, macOS and Android apps without collections can ask for
  Face ID, a fingerprint or the device passcode with
  [`@exact/local-auth`](#exactlocal-auth).
- Standalone iOS, macOS, Android and Linux apps without collections can find
  devices on the network with [`@exact/local-network`](#exactlocal-network).
- Standalone iOS apps without collections or Canvas drawers in `data/`
  can call `scheduleLocal`, `cancelLocal`, `pushSubscription`, `subscribePush` and `unsubscribePush`
  from [`@exact/notifications`](#exactnotifications).
- The same iOS apps, Mac apps with or without a local collection, installed
  web apps in supported browsers and, from a Contract action, Windows apps
  and Linux apps that can post local reminders can
  [show a number on the app's icon](#show-a-number-on-the-apps-icon).
- Standalone iOS and Android apps without collections can find nearby
  Bluetooth LE devices and exchange packets with
  [`@exact/bluetooth`](#exactbluetooth).
- With [`@exact/calls`](#exactcalls) and a
  [call transport](AUTHORING.md#bring-a-call-transport-to-ios), a standalone
  iOS app can receive calls even when closed. It can keep a local call
  history or use one account collection in a single window. Omit Canvas drawers in `data/`.
- Standalone iOS, macOS and Android apps without collections, and web apps, can scan
  codes with the camera through
  [`@exact/barcode-scanner`](#exactbarcode-scanner).
- Standalone iOS and macOS apps without collections can read labels and find
  faces in still pictures with [`@exact/vision`](#exactvision). Standalone
  Android apps without collections can find faces with `detectFaces`. On iOS,
  macOS, Android and the web you can [upload a crop](#accept-only-a-photo-of-a-whole-face).
- Standalone iOS, macOS and Android apps without collections, and web apps,
  can read the [level of a playing sound](#show-the-level-of-a-playing-sound).
  On iOS, the player requires an app without Canvas drawers or
  `worlds`.
- Standalone iOS, macOS and Android apps without collections, and web apps,
  can use [`@exact/passkeys`](#exactpasskeys).
- Standalone iOS and macOS apps without collections can use
  [`@exact/dictionary`](#exactdictionary).
- Standalone iOS and Android apps without collections can change their icon
  with [`@exact/app-icon`](#exactapp-icon).
- Mac apps with or without a local collection and standalone Android apps
  without collections can call `scheduleLocal` and `cancelLocal`. Those Android
  apps can also call `subscribePush` and `unsubscribePush`, and read
  `pushSubscription` and `pushEvents`.
- Linux apps with no collection or a device-local collection can call
  `scheduleLocal` and `cancelLocal` from Contract or `app.ts`. Call `setAppBadge`
  and `clearAppBadge` from Contract. The [Linux reminder limits](#exactnotifications)
  apply to all four calls.
- Linux and macOS apps, also those with collections, can
  [open at login](#exactlogin-item) with `@exact/login-item`.
- On Windows, Contract and `app.ts` can call `scheduleLocal` and `cancelLocal`.
  Use Contract for `at`, `daily`, `tapUrl`, buttons and text replies.

Standalone macOS apps without collections can display a [map](#exactmaps)
with MapKit, embed a [browser tab](#exactwebview) and
[translate text](#exacttranslation) on the device. Standalone iOS apps
without collections or Canvas drawers in `data/` can display the map,
translate text and receive [Apple Pencil gestures](#exactpencil) on iPad.
In other iOS apps, `exact check ios` names the line of each such view.

On the web and in standalone Android apps without collections, MapLibre
draws the [map](#exactmaps). Set `config["@exact/maps"].styleUrl` in
`app.json` on both hosts. On the web, also install the `maplibre-gl` npm
package.

On **Windows**, a Contract action can [paste text at the selection](#exactclipboard),
[copy HTML or an address](#copy-html-or-an-address) or [copy a picture](#copy-a-picture-by-its-address)
with `writeImage`. A button press can [paste one](#paste-a-picture) with `readImage`,
and standalone apps without collections can [open at login](#exactlogin-item) with `@exact/login-item`.
`appIcon()` reports that the app keeps its original icon. A call to
`setAppIcon` fails because Windows keeps the icon fixed.
`scheduleLocal` and `cancelLocal` [show and remove a reminder](../docs/site/pages/platforms/windows.md#show-a-reminder).
When a Contract action passes `at` or `daily`, Windows can show the reminder
[at a set time](#remind-at-a-set-time), even after the app has closed. A
Contract action can also
[show a number on the taskbar button](#show-a-number-on-the-apps-icon).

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
| [`@exact/age-range`](#exactage-range) | Check age requirements and ask someone to share their age range on iOS and Android | Refused |
| [`@exact/app-icon`](#exactapp-icon) | Let a person choose the app's icon on standalone iOS or Android | `appIcon()` reports `available = false`. `setAppIcon` fails. |
| [`@exact/auth-session`](#exactauth-session) | Sign in through the system browser | `openAuthSession` |
| [`@exact/background`](#exactbackground) | Recurring and one-shot background sync on iOS | Refused |
| [`@exact/vision`](#exactvision) | Crop or resize a picture, read barcodes and text, or find faces | `cropImage`, `resizeImage` |
| [`@exact/barcode-scanner`](#exactbarcode-scanner) | Show the camera and report barcodes and QR codes | `barcode-scanner`, `getSupportedFormats` |
| [`@exact/bluetooth`](#exactbluetooth) | Find nearby Bluetooth LE devices and exchange packets | Refused |
| [`@exact/calls`](#exactcalls) | Receive calls on iOS even when the app is closed | Refused |
| [`@exact/clipboard`](#exactclipboard) | Read and write the clipboard | `readText`, `readImage`, `writeText`, `writeHtml`, `writeUrl`, `writeImage` |
| [`@exact/contacts`](#exactcontacts) | Let a person choose contacts | `selectContacts` |
| [`@exact/device`](#exactdevice) | Device and network details | `getInfo`, `getNetwork`, `networkChanges` |
| [`@exact/dictionary`](#exactdictionary) | Look a word up in the system dictionary | Refused |
| [`@exact/in-app-browser`](#exactin-app-browser) | Read a link in the system browser | `openBrowser` |
| [`@exact/keyboard`](#exactkeyboard) | Hide the software keyboard | `dismiss` |
| [`@exact/language-model`](#exactlanguage-model) | Stream text from the on-device model | Refused |
| [`@exact/local-auth`](#exactlocal-auth) | Biometric or passcode check | Refused |
| [`@exact/login-item`](#exactlogin-item) | Open a Mac, Windows or Linux app at login | Refused |
| [`@exact/local-network`](#exactlocal-network) | Find devices on the local network | Refused |
| [`@exact/local-server`](#exactlocal-server) | Listen on a local port | Refused |
| [`@exact/location`](#exactlocation) | Find where the device is | `getCurrentPosition`, `geolocationPermission` |
| [`@exact/maps`](#exactmaps) | Draw routes, areas, markers and thousands of places and read the visible bounds | `Map` with MapLibre GL JS |
| [`@exact/media`](#exactmedia) | Record audio or video, take photos and read the level of a playing sound | `startAudioRecording`, `stopAudioRecording`, `audioLevel`, `takePhoto`, `startVideoRecording`, `setVideoRecordingMuted`, `stopVideoRecording`, `playbackLevel`, the `Viewfinder` view |
| [`@exact/notifications`](#exactnotifications) | Local reminders, push notifications and the number on the app's icon | `notificationStatus`, `requestNotificationPermission`, `scheduleLocal`, `notificationshow`, `notificationclick`, `pushSubscription`, `subscribePush`, `unsubscribePush`, `pushEvents`, `setAppBadge`, `clearAppBadge` |
| [`@exact/oauth`](#exactoauth) | OAuth 2.0 and OpenID Connect | Refused |
| [`@exact/passkeys`](#exactpasskeys) | Create a passkey and sign in with it | `create`, `get`, `isSupported`, `getClientCapabilities`, `signalCurrentUserDetails` |
| [`@exact/pencil`](#exactpencil) | Handle Apple Pencil double taps and squeezes on iPad | Refused |
| [`@exact/photos`](#exactphotos) | Pick photos and videos, or find photos in the library by capture time | `pickMedia` |
| [`@exact/sensors`](#exactsensors) | Follow the hinge angle and status | Refused |
| [`@exact/shader`](#exactshader) | Draw a WGSL fragment shader in a canvas | The `shader` surface, with WebGPU |
| [`@exact/sign-in`](#exactsign-in) | Sign in with Apple or Google | `signInWithApple` and `signInWithGoogle` with the provider's SDK, plus `getAppleCredentialState` |
| [`@exact/translation`](#exacttranslation) | Check and prepare language pairs and translate offline | Refused |
| [`@exact/webview`](#exactwebview) | Private browser tabs and web view storage partitions | Refused |

Contract imports operations, result shapes, sets of names such as
`BarcodeFormat`, the `Map` view from `@exact/maps`, the iOS, Android and web
`Viewfinder` from `@exact/media`, the iOS, macOS, Android and web `barcode-scanner`
view from `@exact/barcode-scanner`, the iOS `pencil-interaction` view from
`@exact/pencil`, the `shader` surface from `@exact/shader` on the web, Android,
iOS and macOS, the
macOS `Browser` view from `@exact/webview`, the `audioLevel` and
`playbackLevel` streams from `@exact/media`, the `networkChanges` stream and
the iOS, macOS and Android `exitReasons` stream from `@exact/device`, the
`hingeChanges` stream from `@exact/sensors`, the `state`,
`scan` and `notifications` streams from `@exact/bluetooth`, the iOS
`callEvents` stream from `@exact/calls`, the `clipboardKinds` stream from
`@exact/clipboard`, the `nearbyServices` stream from `@exact/local-network`,
the macOS, Windows and Linux `loginItem` stream from `@exact/login-item`, the iOS, macOS and
Android `promptStreaming` stream from `@exact/language-model`, the iOS, macOS
and web event `notificationshow`, the iOS, macOS, Android, Linux, Windows and web event
`notificationclick`, the iOS event `pushmessage` and the Android and web
stream `pushEvents` from `@exact/notifications`.
For other standard streams and views, such as `transferProgress`, `exact check` reports
`contract-module-stream-unsupported` or
`contract-module-view-unsupported`.

## Apple Watch

A Watch app can use these operations in Contract and compiled code. Use
the package's usual grants and Apple purpose strings. The Watch builds its
own selection, even when the phone and Watch share one source file.

| Package | Operations on watchOS |
|---|---|
| `@exact/auth-session` | `openAuthSession` uses the [system authentication browser](https://developer.apple.com/documentation/authenticationservices/aswebauthenticationsession). Grant `auth.callback` for the callback URL. |
| `@exact/bluetooth` | `requestBluetooth`, `state`, `scan`, `notifications` and `write` use [Core Bluetooth](https://developer.apple.com/documentation/corebluetooth/cbcentralmanager) in the foreground. |
| `@exact/calls` | `callEvents` receives [PushKit VoIP](https://developer.apple.com/documentation/pushkit/pkpushtype/voip) and CallKit events. Sign the Watch app for push. |
| `@exact/device` | `getInfo`, `getNetwork` and `networkChanges`. The Watch has neither MetricKit exit reports nor a widget pin request. |
| `@exact/local-auth` | `canAuthenticate` and `authenticate` use the [device owner policy](https://developer.apple.com/documentation/localauthentication/lapolicy/deviceownerauthentication). Omit the iOS secret and hold options. |
| `@exact/local-network` | `nearbyServices` browses the Bonjour types in the app's `net.dns-sd` grants, subject to [Watch networking limits](https://developer.apple.com/documentation/technotes/tn3135-low-level-networking-on-watchos). |
| `@exact/location` | `geolocationPermission` reads the current permission. `getCurrentPosition` asks when necessary. |
| `@exact/media` | `startAudioRecording`, `audioLevel` and `stopAudioRecording` use the [audio recorder](https://developer.apple.com/documentation/avfaudio/avaudiorecorder). Camera capture and the playback view's level are unavailable. |
| `@exact/notifications` | `notificationStatus`, `notificationSettings`, `requestNotificationPermission`, `scheduleLocal`, `cancelLocal`, `subscribePush`, `pushSubscription` and `unsubscribePush`. The Watch reports `notSupported` for badges. The phone's notification event handlers do not run here. |
| `@exact/passkeys` | `getClientCapabilities` checks device security. `isSupported` returns false because watchOS lacks the [platform credential provider](https://developer.apple.com/documentation/authenticationservices/asauthorizationplatformpublickeycredentialprovider) for creation, authentication and account updates. |
| `@exact/sign-in` | `signInWithApple`, `getAppleCredentialState` and `signInWithGoogle`. Register the Watch bundle with the identity provider. |
| `@exact/vision` | `cropImage` and `resizeImage` use [Image I/O](https://developer.apple.com/documentation/imageio). Grant `fs.read` for input folders. Vision detection requests are unavailable. |

The other Swift providers depend on interfaces the Watch app cannot use.

| Package | Why it is unavailable |
|---|---|
| `@exact/age-range` | The Declared Age Range service is unavailable. |
| `@exact/app-icon`, `@exact/clipboard`, `@exact/dictionary`, `@exact/keyboard` | WatchKit has no alternate app icon, general pasteboard, reference library controller or UIKit keyboard responder. |
| `@exact/background` | The sync coordinator uses BGTaskScheduler. Use Watch application refresh and background URL sessions in compiled code. |
| `@exact/barcode-scanner`, `@exact/photos` | Camera metadata capture, the photo picker and PhotoKit library access are unavailable. |
| `@exact/contacts` | The package only exports `selectContacts`, which needs the [contact picker](https://developer.apple.com/documentation/contactsui/cncontactpickerviewcontroller). Compiled code can use [CNContactStore](https://developer.apple.com/documentation/contacts/cncontactstore) directly. |
| `@exact/in-app-browser`, `@exact/webview` | The Safari view controller and WKWebView are unavailable. |
| `@exact/language-model`, `@exact/translation` | SystemLanguageModel and TranslationSession are unavailable. |
| `@exact/local-server` | The provider binds a BSD listener. [Physical watches do not support BSD sockets](https://developer.apple.com/documentation/technotes/tn3135-low-level-networking-on-watchos). |
| `@exact/login-item` | Login items require macOS. |
| `@exact/maps`, `@exact/pencil` | Their native views require MKMapView or pencil interaction. |
| `@exact/oauth` | The Swift session requires an issuer transport and the package cannot scope its issuer grant. Use `@exact/auth-session` to open the authorization page. |
| `@exact/sensors` | Its only stream, `hingeChanges`, needs UIHingeInteraction. Compiled code can use Core Motion. |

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
| iOS | `canAuthenticate`, `getClientCapabilities`, `getInfo`, `getNetwork`, `getCurrentPosition`, `geolocationPermission`, `isSupported`, `stopAudioRecording`, `stopVideoRecording`, `setVideoRecordingMuted`, `scheduleLocal`, `cancelLocal`, `notificationSettings`, `setAppBadge`, `clearAppBadge`, `subscribePush`, `unsubscribePush`, `translate`, `translationStatus`, `hasProbableWebURL`, `writeHtml`, `writeImage`, `writePng`, `writeText` and `writeUrl` |
| Android | `canAuthenticate`, `getClientCapabilities`, `getInfo`, `getNetwork`, `getCurrentPosition`, `geolocationPermission`, `isSupported`, `startAudioRecording`, `stopAudioRecording`, `stopVideoRecording`, `setVideoRecordingMuted`, `scheduleLocal`, `cancelLocal`, `notificationSettings`, `subscribePush`, `unsubscribePush`, `writeHtml`, `writeImage`, `writePng`, `writeText` and `writeUrl` |
| macOS | `canAuthenticate`, `getClientCapabilities`, `getInfo`, `getNetwork`, `isSupported`, `stopAudioRecording`, `stopVideoRecording`, `setVideoRecordingMuted`, `scheduleLocal`, `cancelLocal`, `notificationSettings`, `setAppBadge`, `clearAppBadge`, `translate`, `translationStatus`, `hasProbableWebURL`, `writeHtml`, `writeImage`, `writePng`, `writeText` and `writeUrl` |
| Linux | `scheduleLocal`, `cancelLocal`, `writeHtml`, `writeImage`, `writePng` and `writeUrl` |
| Windows | `scheduleLocal` and `cancelLocal` |

An operation that needs a press runs only from a Contract action. Importing
one, such as `authenticate`, `openBrowser`, `readText` or `pickMedia`, reports
`contract-ts-press`. Use a Contract resource for streams and reads such as
`getSupportedFormats`, `exitReasons` and `hasDefinition`. Importing one in
`app.ts` reports `contract-module-kind`. Views also stay in Contract. On Linux and
Windows, call `writeText` in Contract because the host handles plain text
as a foreground command. Set the number on the icon in Contract on those
hosts too. On iOS and macOS, start an audio recording from a Contract action.
Ask for permission to notify from a press.

`app.ts` and [compiled code](../docs/site/pages/rust.md) take the same
package options. Pass `tapUrl`, `actions` and either `at` or `daily` to
[`scheduleLocal`](#exactnotifications). For clipboard writes, choose
[`sensitive`, `expiresIn` and `localOnly`](#exactclipboard) according to
the protections the host can provide.

If a platform refuses one of a package's operations in `app.ts`, import the
others by name. `exact check` refuses `const m = media` after
`import * as media from "@exact/media"` for iOS, because `m` could start a
recording.

You can leave out an optional field. An absent field in a reply is
`undefined`. When a package refuses a call, its promise rejects.

In `exact test`, `answer call "getCurrentPosition" with …` answers the call
from either language. Clipboard calls work the same way, except a
`writeText` statement in Contract. For example,
`answer call "writeHtml" with "clean"` supplies a reply, and
`fail call "writeText" as error "PERMISSION_DENIED" times 1` refuses a
`writeText` call in `app.ts`.

A `writeText` statement in Contract needs no answer, and `fail call` cannot
refuse it. If no `writeText` call in `app.ts` uses the failure, the test
fails with `matched no release`.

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

A package can be for some platforms only. List it in `packages` once, and
[call it on those platforms only](#call-a-package-on-some-platforms-only).

If the entry file has another name or none of those hosts is configured,
plain `exact check` can miss a required grant. Name the target you plan
to build. With no target, `exact check --strict` also checks the preview
used by `exact open` and `exact test`.

| Diagnostic | Cause |
|---|---|
| `manifest-package-unlisted` | Contract imports a package that `packages` does not list. |
| `manifest-package-unused` | `packages` lists a package that the app's files use on no platform. |
| `manifest-grant-missing` | A called operation needs a grant that `grants` does not list. |
| `manifest-config-missing` | A called operation needs a `config` value that is missing or empty. |
| `manifest-usage-description-missing` | An Apple target needs a usage description under `apple.permissions`. |
| `manifest-android-permission-missing` | Android needs a permission under `permissions`. |
| `contract-module-target-unsupported` | The package does not run on the selected target. |

## Call a package on some platforms only

Not every package runs on every platform. Put the call under a condition on
`page.platform`, in an action or in a view. `exact check` then judges it only
for the platforms that run it, and a build for another platform has nothing of
the package:

```contract
use setAppBadge from "@exact/notifications"
type Page = { platform: string }

component App:
  resource page = exactPage() as shape Page
  state due = 3
  action review:
    let left = due - 1
    due = left
    if page.platform == "ios" || page.platform == "macos":
      setAppBadge(count=left)
  view:
    button "Review" press=review disabled=(due == 0)
```

- The comparison is `==` or `!=` with a platform's name. `&&`, `||` and `!`
  can join it to other conditions.
- A function can make the comparison, also one imported from another file. With
  `fn onApple(p: Page) -> bool = p.platform == "ios" || p.platform == "macos"`,
  write `if onApple(page):`. Write the platform names in the function, and pass
  it the page. Any other argument must be a literal, such as `true`. If an
  argument reads state, `exact check` judges the call for every platform, even
  if the function ignores that argument. Put a condition that reads state
  beside the call, as in `if onApple(page) && on:`.
- An action that only such a condition starts is left out with it.
- Call the package from Contract. A build includes each package that `app.ts`
  imports, whatever condition a function there tests.
- For more than a few lines, give the platform its own file, such as
  `links.ios.contract`, chosen with
  [`by platform`](../docs/site/pages/contract.md#use-another-file-on-one-platform).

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

On the web, a call that waits for the person, such as a file picker or a
permission prompt, does not hold the calls of other packages. Set its mutation
to `none` to cancel it. A later answer is then dropped.

## Packages

The tables list all declared operations, including those a host refuses.
Each row includes the grants of the part of the package it belongs to.

### `@exact/age-range`

Add `"@exact/age-range"` to `packages` and `"device.age-range"` to
`grants` in `app.json`. In a shared app, place each store's
calls in a component selected by `page.platform`.

On Android, call `requestPlayAgeSignals` from a press. The build links
[Play Age Signals](https://developer.android.com/google/play/age-signals/request-age-signals)
only when the app uses the call. Play Console sets the age bands.

```contract
use requestPlayAgeSignals, PlayAgeSignals, requestAgeRange, AgeRangeResult from "@exact/age-range"
type Page = { platform: string }

component App:
  resource page = exactPage() as shape Page
  view:
    column:
      if page.platform == "android":
        AndroidAge()
      if page.platform == "ios":
        AppleAge()

component AndroidAge:
  mutation age as shape PlayAgeSignals
  action ask:
    send age = requestPlayAgeSignals(mandatoryOnly=true)
  view:
    column:
      button "Check age" press=ask
      match age:
        some(value):
          text value.status
        none:
          text "Ready"

component AppleAge:
  mutation age as shape AgeRangeResult
  action ask:
    send age = requestAgeRange(ageGates=[13, 16, 18])
  view:
    column:
      button "Check age" press=ask
      match age:
        some(value):
          text value.status
        none:
          text "Ready"
```

Android has one operation.

| Operation | Arguments | Result | Grant |
|---|---|---|---|
| `requestPlayAgeSignals` | `mandatoryOnly: bool` | `PlayAgeSignals` | `device.age-range` |

With `mandatoryOnly=true`, the call returns `notRequired` without asking
for access if Play reports no mandatory sharing. With `false`, Play may
show a consent dialog. `notShared` includes a declined request and a
setting that prevents sharing. `verificationRequired` means the person
needs to visit the Play Store. `unknown` means Play supplied no usable
range or access status. Only `shared` carries `lowerBound` and an optional
inclusive `upperBound`. The separate `significantChangeStatus` is
`approved`, `pending` or `declined` when Play supplies a decision or
reports that one is pending, even if the range is unknown.

An Android `--offline` build can still ask the Play Store for age signals.
The app has no network permissions, but the Play Store may need a
connection to answer.

Handle `networkError`, `playServicesMissing`, `playServicesOutdated`,
`playStoreMissing`, `playStoreOutdated`, `unavailable` and `failed` separately
from a sharing decision. To try an answer without an account, put this
before tapping the button in a Contract test.

```text
answer call "requestPlayAgeSignals" with {"status":"shared","lowerBound":13,"upperBound":15,"significantChangeStatus":"pending"}
```

On iOS, build a standalone app with Xcode 27 or later. Enable
[Declared Age Range](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.developer.declared-age-range)
for the App ID and regenerate the provisioning profile.

iOS has three operations.

| Operation | Arguments | Result | Grant |
|---|---|---|---|
| `isEligibleForAgeFeatures` | none | `AgeEligibility` | `device.age-range` |
| `requiredRegulatoryFeatures` | none | `AgeRequirements` | `device.age-range` |
| `requestAgeRange` | `ageGates: int[3]` | `AgeRangeResult` | `device.age-range` |

Read both checks as resources. Neither opens a sheet. Refresh them when the
app regains focus. Only a press can ask the person to share a range.

```contract
use isEligibleForAgeFeatures, AgeEligibility, requiredRegulatoryFeatures, AgeRequirements, requestAgeRange, AgeRangeResult from "@exact/age-range"
type Page = { hasFocus: bool }

component App:
  resource page = exactPage() as shape Page
  resource eligibility = isEligibleForAgeFeatures() as shape AgeEligibility
  resource rules = requiredRegulatoryFeatures() as shape AgeRequirements
  mutation answer as shape AgeRangeResult
  action recheck:
    refresh eligibility
    refresh rules
  task returned when page.hasFocus key=page.hasFocus:
    change(recheck)
  action ask:
    send answer = requestAgeRange(ageGates=[13, 16, 18])
  view:
    column:
      text eligibility.status
      text rules.status
      button "Share age range" press=ask
      match answer:
        some(value):
          text value.status
        none:
          text "Local search"
```

On iOS 26.2 or later, `eligibility.eligible` tells you whether age assurance
applies. It says nothing about the person's age. On iOS 26.4 or later,
`rules` reports `declaredAgeRangeRequired`,
`significantAppChangeRequiresParentalConsent` and
`significantAppChangeRequiresAdultNotification`. These flags have values
only when the corresponding check returns `status == "available"`.

The request needs iOS 26 or later. Pass one to three whole ages from 0
through 150 in ascending order, at least two years apart. Contract rejects
a literal list with more than three ages. An empty list, an age outside
the range or a gap under two years returns `invalidRequest` before the
sheet opens. iOS can also reject the request with that status. When the person shares,
`status` is `shared`. Use the optional `lowerBound` and `upperBound` that
[iOS returns](https://developer.apple.com/documentation/declaredagerange/requesting-people-share-their-age-range-with-your-app).
Either end can be open and the system can apply different gates.
A refusal to share returns `declined`. No other status carries bounds.

Each operation returns `unsupported` on earlier systems, `unavailable`
when the service or account is unavailable, and `failed` for other errors
such as a network failure. The app decides when to retry. Closing the
originating screen cancels its pending request and drops a late answer.

### `@exact/app-icon`

Let a person choose the app's icon on iOS or Android. Use a standalone app
without collections. Build iOS alternate icons with Xcode. On macOS,
Linux, Windows and the web, `appIcon()` returns `available = false`, `icon = none`
and an empty `icons` list. Hide the choices with `if now.available` as below.
On these hosts `setAppIcon` fails because the icon is fixed. tvOS refuses
the package.

List the icons in `app.json`. Each needs a PNG:

```json
{
  "packages": ["@exact/app-icon"],
  "icons": [{ "src": "assets/icon.png", "sizes": "1024x1024" }],
  "alternate_icons": [
    { "name": "paper", "icons": [{ "src": "assets/icon-paper.png", "sizes": "1024x1024" }] }
  ]
}
```

| Operation | Options | Result | Grants |
|---|---|---|---|
| `appIcon` | none | `AppIcon` | none |
| `setAppIcon` | `icon?: string` | `AppIcon` | none |

```contract
use appIcon, setAppIcon, AppIcon from "@exact/app-icon"

component Settings:
  resource current = appIcon() as shape AppIcon
  mutation changed as shape AppIcon
  derive now = changed ?? current
  action paper:
    send changed = setAppIcon(icon="paper")
  action original:
    send changed = setAppIcon()
  view:
    column:
      if now.available:
        button "Paper" press=paper aria-pressed=(now.icon == some("paper"))
        button "Original" press=original aria-pressed=(now.icon == none)
```

`AppIcon` is `{ available: bool, icon: string?, icons: [string] }`. `icon` is
`none` for the app's own icon, and on iOS and Android `icons` has the names from `app.json`.
Without `alternate_icons`, `available` is `false` unless iOS still has a retired
icon selected. In that case the person can restore the original.

Call `setAppIcon` from a press. iOS shows an alert after the change.
While iOS is changing the icon, a second call fails with `busy` for `app-icon`.
On Android the launcher can take a few seconds to show the new icon and
Recents keeps the app's own icon. The compiler refuses a literal name that
`app.json` does not list. If the app computes the name, the call checks it
at runtime.

#### Keep the icons of a release

If an update lacks the icon that a person chose, their phone has no icon for
the app. `exact build android --release` and `--profile app-drop` therefore
add the names to `android-app-icons.txt` beside `app.json`. A build for Play
stops after it adds one, so build again. Commit the file.

If you run `android/hybrid/build.sh` directly, it records names even with
`--profile host-dev`. For local testing, use `exact build android` or pass
`--all-features` to the script. These development builds leave the file alone.

To drop an icon, remove it from `alternate_icons` and write `retired` after
its name in the file:

```text
paper retired
```

A phone that had it shows the app's own icon after the update. Keep the line in
every later release. Choose a new name that differs from every current and
retired name even when you ignore case. `AppIcon` is reserved.

The first update with `alternate_icons` can remove the app from the home screen
and add it again, because its launcher entry gets another name.

### `@exact/auth-session`

On the web, opens a sign-in page in a popup. On Apple Watch, opens the
system authentication browser. Both return the callback URL after
checking the `state` value.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `openAuthSession` | `url: string`, `callback: string`, `state: string`, `ephemeral?: bool` | `AuthResult` | `auth.callback` |

`AuthResult` is `{ callbackUrl: string, ephemeral: bool }`. The `url` must
use `https`, or `http` on a loopback address. List the callback in `grants` as `"auth.callback <callback URL>"`, or the call
fails with `GrantDenied`.

On the web, one window is open at a time, and other calls of the page go on meanwhile.

- If the person closes the window, the call stays pending: a browser can
  report an open sign-in page as closed. The next `openAuthSession` ends
  that call with `Cancelled` and opens a new window. So keep the sign-in button
  enabled while the call is pending.
- Set the mutation to `none` to cancel. This closes the window.
- While the window is open, a second call fails with `Busy`. Sending the same
  mutation again replaces the window, unless it is `parallel` or `queue`.
- A call without an answer fails with `Cancelled` after five minutes.

### `@exact/background`

A standalone iOS app schedules the tasks that it declares in
[`background_tasks`](../contract/reference/APP-JSON.md#background-tasks-on-ios).
The other targets refuse these calls by name. The recipe
[work that runs while the app is unseen](../contract/reference/docs/recipes/background-work.md)
has a switch that turns a refresh on and off.

- `queryAvailability()` describes what the host supports. On iOS it returns
  `{ supported: true, lifetime: "system-relaunch" }` even in the Simulator or
  with Background App Refresh off. Check the result of the scheduling call
  to learn whether iOS accepted the request.
- `registerSync` runs the task again and again, at least `minIntervalMs` apart. iOS
  chooses the time, and the first run is no sooner than one interval from the call.
  A repeated call with the same interval keeps the date, also after a new launch.
- `requestSync` runs the task once, no sooner than `minDelayMs` from the call.
- `unregisterSync` withdraws both. It answers `false` when nothing was scheduled.
- `taskId` is the `id` of a task of kind `refresh` or `processing`. `exact check ios`
  refuses any other id written in the call. One computed at run time fails with
  `invalidArgument`.
- A schedule belongs to the app, so it outlives the page that made it.
- `registerSync` and `requestSync` fail with `PermissionDenied` when iOS schedules no
  background work for the app: the person turned
  [Background App Refresh](https://developer.apple.com/documentation/uikit/uiapplication/backgroundrefreshstatus)
  off, or the app runs in the Simulator.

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

### `@exact/vision`

For live avatar animation on iOS, macOS or Android, install
[`face-tracking`](AUTHORING.md#install-a-device-module). It delivers expression
weights and head and eye rotations directly to a native renderer.

Add `"packages": ["@exact/vision"]` to `app.json`. iOS and macOS support all
five calls. The web supports `cropImage` and `resizeImage`. Android supports
those two and `detectFaces`. Only `detectFaces` bundles the offline ML Kit detector.
Grant read access to the file or its folder, for example
`"grants": ["fs.read app:/data/visitor.jpg"]` or `"grants": ["fs.read app:/data"]`.
On iOS, macOS and the web you can also pass the `id` from `pickMedia`.
On iOS you can pass the string from `takePhoto` while the viewfinder
still shows the shot. Each viewfinder keeps its own shot. These session
pictures need no file grant. Changing the paths that Vision may read
requires a new binary.

| Operation | Options | Result |
|---|---|---|
| `cropImage` | `image: string`, `crop: VisionBox` | Temporary PNG path (`string`) |
| `detectBarcodes` | `image: string`, optional `formats: string[]` | `DetectedBarcodes` |
| `detectFaces` | `image: string`, optional `maxDetectedFaces: int` | `DetectedFaces` |
| `detectText` | `image: string` | `DetectedText` |
| `resizeImage` | `image: string`, optional `crop: VisionBox`, `maxSide: int`, `maxBytes: int`, `quality: number` | `ResizedImage` |

```contract
use detectBarcodes, DetectedBarcodes, detectText, DetectedText from "@exact/vision"

component App:
  state photo = "app:/data/label.png"
  mutation codes as shape DetectedBarcodes
  mutation words as shape DetectedText

  action scan:
    send codes = detectBarcodes(image=photo, formats=["qr_code", "ean_13"])
    send words = detectText(image=photo)

  view:
    button "Scan" press=scan()
```

Each detector returns `width` and `height` after turning the picture upright and
reducing its longer side to at most 4096 pixels. Each item in `barcodes`,
`faces` or `lines` has a `boundingBox` with `x`, `y`, `width` and `height`
in those pixels, measured from the top left. Barcodes and lines also have
`rawValue`. No matches means an empty list. Check recognized text before saving it.

A barcode also has a `format`. Omit `formats` or pass an empty list to read all
formats. To narrow the search, choose from `aztec`, `codabar`, `code_39`,
`code_93`, `code_128`, `data_matrix`, `ean_8`, `ean_13`, `itf`, `pdf417`, `qr_code` and `upc_e`.
Vision reads UPC-A as EAN-13 with a leading zero. An unknown format gives `NotSupportedError`.

A missing or expired picture gives `NotFoundError`. A file over 50 MiB or
one that cannot be decoded gives `InvalidStateError`. Android also gives
`InvalidStateError` for pictures over 128 megapixels. A path outside the
read grants gives `NotAllowedError`. Omit `maxDetectedFaces` or pass a positive
count. Zero and negative counts give `invalidArgument`.

#### Make a photo small enough to upload

`resizeImage` writes a JPEG copy of a picture and returns its `path`, `size` in bytes,
`width` and `height`. Use it for every photo that leaves the device, even a
small one: a phone photo can hold the place where it was taken, and the copy
holds none of the original's metadata.

```contract
use resizeImage, ResizedImage from "@exact/vision"

component SendPhoto(photo: string):
  mutation small as shape ResizedImage then upload
  mutation status as shape number

  action prepare:
    send small = resizeImage(image=photo, maxSide=2048, maxBytes=2000000)
  action upload:
    send status = sendPhoto(small?.path ?? "")

  view:
    button "Send photo" press=prepare
```

Write `sendPhoto` as [for a crop](#accept-only-a-photo-of-a-whole-face), with
`"Content-Type": "image/jpeg"`. The copy lasts as long as the session.

The copy is upright, in sRGB, with white behind transparent parts. It is never larger
than the original picture in pixels. `maxSide` limits its longer side: 2048 if you omit it, and at
most 4096. `quality` goes from 0 to 1 and is 0.9 if you omit it. With `maxBytes`, the call lowers
the quality to 0.75 and then the size until the file fits, and gives
`OperationError` if it cannot. To send part of a photo, pass a `crop`
measured like the boxes of the detectors. A number out of range gives `invalidArgument`.

On the web, `image` can also be a `blob:` address, until the page revokes it.
`takePhoto` and [`readImage`](#paste-a-picture) return such addresses, and your
[`pickFiles`](../web/DATA.md) can return one that it made with
`URL.createObjectURL(file)`. `cropImage` takes them too.

The web refuses pictures over 64 megapixels with `InvalidStateError`, and HEIC
photos in a browser that cannot show them.

#### Accept only a photo of a whole face

`detectFaces` lists the largest face first. `maxDetectedFaces` limits the list
and must be at least 1. Finding a face does not mean that the photo shows all
of it, or that the person looks at the camera. Check these fields:

| Field of a face | Meaning |
|---|---|
| `boundingBox` | The face, about from the forehead to the chin. If the edge of the photo cuts the face off, the box reaches past that edge: `x` or `y` is negative, or the far side lies beyond `width` or `height`. |
| `pose` | Angles in degrees. `yaw` is positive when the person turns to their left, `pitch` when they look up, and `roll` when they lean their head to their left. |
| `landmarks` | Outlines of the features found, each with a `type` (`eye`, `mouth` or `nose`) and its points in `locations`. Vision also guesses the features it cannot see, so two eyes and a mouth do not prove a whole face. |
| `faceCaptureQuality` | From 0 to 1, or `none`. Use it to compare photos of the same person. |
| `android` | On Android, `leftEyeOpenProbability` and `rightEyeOpenProbability` are each a number from 0 to 1 or `none`. On Apple hosts the whole record is `none`. |

The names follow the
[Shape Detection API](https://wicg.github.io/shape-detection-api/#face-detection-api).
The iOS simulator gives boxes and angles, but no landmarks or quality. Check
those on a device or a Mac.

This app for iOS and macOS refuses a photo without a face, with half a face at
the edge, or with the head turned, raised or leaning by more than 25 degrees.
It previews a square around the face and uploads that square when the visitor
agrees. Add `@exact/photos` and `@exact/vision` to `packages`. The picker and
the crop need no file grant. The upload needs the grants in `app.ts` below.

```contract
use pickMedia, PhotoAsset from "@exact/photos"
use cropImage, detectFaces, DetectedFace, DetectedFaces, VisionBox from "@exact/vision"

fn whole(box: VisionBox, width: number, height: number) -> bool = box.x >= 0 && box.y >= 0 && box.x + box.width <= width && box.y + box.height <= height
fn level(angle: number) -> bool = angle >= -25 && angle <= 25
fn frontal(face: DetectedFace) -> bool = level(face.pose.yaw) && level(face.pose.pitch) && level(face.pose.roll)

component App:
  state photo = ""
  mutation picked as shape PhotoAsset[] then look
  mutation found as shape DetectedFaces

  action choose:
    send picked = pickMedia()
  action look:
    match picked:
      some(photos):
        match photos.at(0):
          some(first):
            photo = first.id
            send found = detectFaces(image=first.id, maxDetectedFaces=1)
          none:
            photo = ""
      none:
        photo = ""

  view:
    column gap=12 padding=20:
      button "Choose a photo" press=choose
      if pending(found):
        text "Looking for a face…"
      elif failed(found):
        text "Could not read this photo."
      else:
        match found:
          some(page):
            match page.faces.at(0):
              some(face):
                if !whole(face.boundingBox, page.width, page.height):
                  text "Show the whole face."
                elif !frontal(face):
                  text "Look straight at the camera."
                else:
                  Portrait(src=photo, box=face.boundingBox, width=page.width, height=page.height)
              none:
                text "No face found."
          none:
            text "The photo must show a whole face."

component Portrait(src: string, box: VisionBox, width: number, height: number):
  derive side = min(min(width, height), 1.5 * max(box.width, box.height))
  derive left = max(0, min(width - side, box.x + (box.width - side) / 2))
  derive top = max(0, min(height - side, box.y + (box.height - side) / 2))
  derive scale = 240 / side
  mutation cropped as shape string then upload
  mutation status as shape number

  action prepare:
    send cropped = cropImage(image=src, crop=VisionBox(x=left, y=top, width=side, height=side))
  action upload:
    send status = sendPhoto(cropped ?? "")

  view:
    column:
      box position="relative" width=240 height=240 overflow="hidden":
        image src alt="Visitor" position="absolute" width=(width * scale) left=(0 - left * scale) top=(0 - top * scale)
      if pending(cropped) || pending(status):
        text "Sending…"
      else:
        button "Send portrait" press=prepare
        if failed(cropped) || failed(status):
          text "Could not send the portrait."
        elif (status ?? 0) > 0:
          text `HTTP ${status ?? 0}`
```

Use the same rectangle for the preview and `cropImage`. The call includes
every pixel the rectangle touches. An empty rectangle or one entirely
outside the upright picture fails with `invalidArgument`. Android clips a
partly visible rectangle to the picture. Keep the entire rectangle inside
the picture on iOS, macOS and the web. The original stays unchanged.
Pass the temporary path to `exactBodyFrom` while the session
is open. Only the path passes through app code.

In `app.ts`, replace the upload origin in both places with your own.

```ts
import { fetch } from "exact:http"
export const grants = "net.fetch https://uploads.example.com\nfs.read app:/tmp/picked"
export function sendPhoto(path: string): number {
  return fetch("https://uploads.example.com/visitor", {
    method: "PUT", headers: {"Content-Type": "image/png"}, exactBodyFrom: path
  }).status
}
```

On the web, supply the rectangle yourself. Use the same `cropImage` call
with the picked photo ID or a saved file under `app:/data` or `app:/cache`.
Enable `"modules": ["app-sources"]` in `app.json` and make `sendPhoto`
asynchronous. For a same-origin upload use `net.fetch self` and return
`(await fetch("/visitor", {method: "PUT", exactBodyFrom: path})).status`.
The browser keeps the PNG in memory until sign-out or the page closes.

On Android, grant `fs.read app:/tmp` to check a photo from `pickMedia`
or the path from `takeStillPhoto` before discarding it.
For a saved photo under `app:/data`, grant `fs.read app:/data` and use
[the visitor example](packages/vision/tests/visitor/app.contract).
After the checks pass, use the face box directly for a tight portrait.
Import `cropImage` from `@exact/vision`, use `sendPhoto` from the example
above and show `Portrait(src=photo, box=face.boundingBox)` in the accepted
branch. The PNG contains no EXIF location or other EXIF data.

```contract
component Portrait(src: string, box: VisionBox):
  mutation cropped as shape string then upload
  mutation status as shape number

  action prepare:
    send cropped = cropImage(image=src, crop=box)
  action upload:
    send status = sendPhoto(cropped ?? "")

  view:
    button "Send portrait" press=prepare
```

To catch a blink, ask for another photo when either available eye probability
is below 0.3. ML Kit returns points for the eyes and nose and up to three for
the mouth. It reports no capture quality. The detector works on a copy with
at most 2048 pixels per side and looks for faces about a tenth of its width
or larger. Use the dimensions in the answer for the box and points.
Check thresholds on the devices you use. The two detectors can disagree
by several degrees.

### `@exact/barcode-scanner`

On iOS, macOS, Android and the web, `barcode-scanner` shows the picture of a camera
and reports the codes in it. Other targets refuse the package by name.

In `app.json`, add the package and the grant, and say why the app uses the
camera. iOS and macOS show that text when they ask for permission. Android
asks in words of its own, and `exact check android` requires the text under `permissions`.
For the web, also run `npm install zxing-wasm@3.1.9` in the app.

```json
{
  "app": { "id": "com.example.tickets", "name": "Tickets" },
  "packages": ["@exact/barcode-scanner"],
  "grants": ["media.camera"],
  "permissions": {
    "android.permission.CAMERA": "Scan the code on a ticket."
  },
  "apple": {
    "permissions": {
      "NSCameraUsageDescription": "Scan the code on a ticket."
    }
  }
}
```

```contract
use barcode-scanner, DetectedBarcode, ScannerRefusal from "@exact/barcode-scanner"

component App:
  state open = false
  state lit = false
  state front = false
  state status = "Scan a ticket"
  action start:
    open = true
  action light:
    lit = !lit
  action turn:
    front = !front
  action found(code: DetectedBarcode):
    status = code.rawValue
    open = false
  action refuse(refusal: ScannerRefusal):
    status = refusal.message
    open = false
  view:
    column gap=12:
      barcode-scanner active=open facing=(front ? "user" : "environment") torch=lit formats=["qr_code", "ean_13"] detect=found unavailable=refuse width="100%" height=320 border-radius=24
      text status
      button "Scan" press=start
      button "Light" press=light
      button "Turn the camera" press=turn
```

Give the view a width and height. The picture fills it and is cropped to fit.

| Property | Value |
|---|---|
| `active` | `false` stops the camera. The default is `true`. The camera also stops while the view is not on screen. It keeps running under a dialog and with `visibility="hidden"`, so set `active` to `false` there. |
| `facing` | `"environment"` for the back camera, which is the default, or `"user"` for the front camera. A new value switches the camera while the view stays. A device without that camera uses another one, such as the webcam of a laptop. |
| `formats` | The kinds of code to report. The default is all of them: `aztec`, `codabar`, `code_39`, `code_93`, `code_128`, `data_matrix`, `ean_8`, `ean_13`, `itf`, `pdf417`, `qr_code`, `upc_a` and `upc_e`. The scan leaves out a kind that the camera cannot read. |
| `torch` | `true` lights the torch while the camera runs. A device without one ignores it. |

`detect` receives a `DetectedBarcode` for each new code. A code that stays in
the picture is reported once. It is reported again after it was out of the
picture for one second, or after the camera stopped and started or changed. The
fields have the names of the [Barcode Detection API](https://wicg.github.io/shape-detection-api/#detectedbarcode-section):

| Field | Value |
|---|---|
| `rawValue` | The text of the code |
| `format` | One of the names above |
| `boundingBox` | `{ x, y, width, height }` |
| `cornerPoints` | Points `{ x, y }`, normally four, clockwise. The first is the corner at the top left when the code is held upright |

As in the Barcode Detection API, the corners belong to the code, not to the
picture: the first corner of a code that is upside down is at the bottom right.
Coordinates are CSS pixels from the top left corner of the view. The picture of
the front camera is mirrored, because people expect a mirror. The box and the
corners follow the mirrored picture, so a frame that you draw with them lies
over the code. On a Mac, the scanner looks for the requested direction among
built-in, external and Continuity cameras. If a Mac camera reports no position,
the scanner mirrors it like a front camera even when you ask for
`facing="environment"`. Hiding, closing or minimizing the window stops the
camera. On the web, only `facing="user"` mirrors the picture. A webcam that
stands in for the back camera shows it as it is.

An `ean_13` code that starts with `0` is also a UPC-A code. It arrives as
`upc_a` with 12 digits when `formats` includes `upc_a`, and otherwise as
`ean_13`.

The view asks for the camera when it is first active on screen. `unavailable`
receives a `ScannerRefusal` when the camera cannot run. Its `message` can be
shown to a person, and its `reason` is `denied` (no permission), `missing` (no
camera, as in the iOS simulator) or `failed` (the camera did not start, it
stopped, or it can read none of the `formats`). The camera is then off. Change
`active` or `facing` to try again. On the web, returning to the tab or to the
view does not ask again. After `denied`, iOS and macOS do not ask again.
Android asks again when `active` next becomes `true`, unless the person has
refused for good. The person can then allow the camera in Settings. Offer a
text field for the code in these cases.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `getSupportedFormats` | none | `BarcodeFormat[]` | none |

`getSupportedFormats` lists the formats that the device can read, with the
names above. Read it with a resource. It needs no grant, does not start the
camera and works without the view. All four hosts list all 13 formats.
An iOS app with collections or Canvas drawers in `data/` cannot call it, and
`exact check` says so.

```contract
use getSupportedFormats, BarcodeFormat from "@exact/barcode-scanner"

component App:
  resource formats = getSupportedFormats() as shape BarcodeFormat[]
  view:
    scroll width="100%" height="100%":
      for name in formats key=name:
        text name
```

On Android the build of an app with the view links
[ZXing](https://github.com/zxing/zxing), which reads the codes. It needs Gradle
on `PATH`, as `exact check android` says when it is missing, and downloads the
library once. A device without a camera can install
the app, and the view then reports `missing`. The first corner of an `aztec`
code is there the one nearest the top left of the picture.

On the web, serve the page over HTTPS. The page reads codes with the browser's
[`BarcodeDetector`](https://developer.mozilla.org/en-US/docs/Web/API/BarcodeDetector)
if that knows the `formats`. Otherwise it loads the decoder, about 340 KB
compressed, when the camera starts, and decodes in a worker. To use the
browser's detector in more places, list only the `formats` you need. If you set
a Content Security Policy, allow `worker-src 'self'`. If the server sends one
with `exact-pkg/barcode-scanner/*/decoder.mjs`, it must allow
`'wasm-unsafe-eval'` in `script-src`. The page itself does not need that.

A site that [opens without a connection](../web/REFERENCE.md#open-without-a-connection)
stores the decoder on the first visit. To store it once a page has used it,
name the package in `app.json`:

```json
{"host": {"web": {"offline": {"except": ["@exact/barcode-scanner"]}}}}
```

`"@exact/barcode-scanner/zxing_reader.wasm"` names only the larger of its two
files.

### `@exact/bluetooth`

In a standalone iOS or Android app without collections, grant
`device.bluetooth` and explain the permissions. Call `requestBluetooth()`
from a press. Read `state()` for availability and `scan(services=["180D"])`
for nearby devices. An empty filter fails with `InvalidServices`.

Read `notifications(device, service, characteristic)` with named arguments
to connect and subscribe. Each packet has a sequence number and a hex value.
Use `write` with the same arguments and a hex `value` for an acknowledged
write. See [Read a heart rate strap](AUTHORING.md#read-a-heart-rate-strap).

| Operation | Options | Result |
|---|---|---|
| `requestBluetooth` | none | `bool` |
| `write` | `device: string`, `service: string`, `characteristic: string`, `value: string` (hex) | `bool` |

### `@exact/calls`

An incoming call can ring a standalone iOS app even when the app is closed.
Canvas drawers in `data/` and other hosts cannot use `callEvents`.

First [bring a call transport to iOS](AUTHORING.md#bring-a-call-transport-to-ios)
that requires both `device.calls` and `media.microphone`, and keep those grants
and the microphone purpose. Then add `@exact/calls` to `packages` in `app.json`,
and add `app.launch` and `device.calls-push` to `grants`. Enable Push
Notifications for the app ID and sign a new build with a matching provisioning
profile.

Keep one `callEvents()` resource on the root component and keep the transport
in use in the same app so the build links it. In the
[example transport](packages/calls/tests/ios/modules/transport/module.contract),
`signalCall` is an asynchronous operation that takes the call ID and kind. Use
it to start signaling on `answer`, reject the call on `decline` and release
media on `end`. Key the task on both fields so two incoming calls with
different IDs each reach the transport.

```contract
use callEvents, CallEvent from "@exact/calls"
use signalCall from "local/transport"

component App:
  resource event = callEvents() as shape CallEvent
  task follow when event.id != "" key=`${event.id}/${event.kind}`:
    change(forward)
  action forward:
    signalCall(id=event.id, kind=event.kind)
  view:
    text event.kind
```

`CallEvent` is
`{ kind: string, id: string, displayName: string, video: bool, token: string, registration: string }`.
When `event.kind` is `token`, send `event.token` to your server over an
authenticated connection. It is the hexadecimal VoIP token. An empty token
revokes the registration. The other events (`incoming`, `answer`, `decline`
and `end`) carry `id`, `displayName` and `video` instead.

#### Send a VoIP push payload

Use the APNs environment for the build, push type `voip`, topic
`<bundle id>.voip` and expiration `0`. Send a fresh UUID for every call.

```json
{
  "aps": {},
  "exact-call": {
    "id": "04d6934d-e146-488f-b671-5bb609bfdf29",
    "displayName": "Front desk",
    "video": false
  }
}
```

The host
[reports the call to CallKit](https://developer.apple.com/documentation/pushkit/responding-to-voip-notifications-from-pushkit)
inside the PushKit callback. In a standalone app, the first valid call starts a
session at `/` if no window has opened. The first window takes over that
session and its subscription. If the session fails to open, the host logs the
failure and ends the call as failed once CallKit accepts it. Canvas apps still
need a scene.

In apps without accounts, use a Contract action that calls the Swift module
directly, as in the example above. Make any network request in that module.
The carriers for `app.ts`, app Rust queries and Contract HTTP requests start
with the scene. Wait for CallKit to activate audio before starting the
microphone, and
[forward activation and deactivation](AUTHORING.md#bring-a-call-transport-to-ios)
to the media engine.

#### Keep a local call history

With a local collection, the host opens the database after reporting the call.
The subscription waits for the initial read so the first event can write a row,
even if a scene connects without laying out its window. The first window uses
the same database and reader. Keep signaling in the Swift module that requires
`device.calls`. Other local providers cannot run alongside a collection. If
file protection prevents the open, the call fails and the app receives no
actions from it.

For an [account collection](packages/calls/tests/ios/account.contract),
keep one window and send `event.registration` with `event.token` to your
authenticated registration endpoint. Copy the registration into
`exact-call.registration` on each push. The host reports an unnamed call
first. It reveals the caller and delivers actions only to the matching
login. Missing or stale registrations and unavailable credentials end
the call. Register again on the next sign-in, even for the same account.

To keep a local call history, add this declaration above `component App` and
write the event in `forward`. The
[complete example](packages/calls/tests/ios/history.contract) shows the rows in
a virtualized list.

```text
type Entry = {
  id: string,
  kind: string,
}

collection history: Entry key id origin:
  order (id)
```

```text
  action forward:
    write history.add(Entry(kind=event.kind))
    signalCall(id=event.id, kind=event.kind)
```

#### Event order, single reader and queue limits

An `incoming` event is followed by `decline` or by `answer` and then `end`. A
report failure or provider reset can also end a call before answer. An invalid
UUID, blank name, missing field, nonboolean `video` value or duplicate UUID
produces a separate failed report and no app event. A UUID stays in use while
the call is active or any of its events remain unread. For example, if Answer
and End arrive while the database opens, a retry with the same UUID cannot
start a second call.

Only one window can read `callEvents`. Another window or a second subscription
gets `busy`. After cancellation, the first window can subscribe again and read
the next queued event.

The queue holds 32 events, including space reserved for each active call's
remaining actions and one slot for a token. When full, a new token supersedes
the last unread token. If there is no room for a new call and its actions, the
host still reports it to CallKit and immediately ends it as failed. The app
receives no events for that call.

#### Test on a locked iPhone

The queue lives in the launched process. Test on a signed iPhone with the app
process stopped and the phone locked. Try Answer and End, then Decline on a
second call. Check on your server that each action arrived once with the
expected ID before unlocking. Open the app and check that no action runs again.

### `@exact/clipboard`

All six hosts support `readText`, `writeText`, `writeHtml` and `writeUrl`. To receive what
a person pastes into a field, use its
[`paste` event](BUILTINS.md#read-the-html-of-a-paste), which needs no grant.

On every host except the web, use `clipboardKinds` to decide when to show Paste.
All six hosts support `writeImage` and [`readImage`](#paste-a-picture).
When a call is unavailable, `exact check` suggests an alternative. On iOS and Android, an app with collections can use
only `writeText`. Omit the options on iOS. On Android, only `localOnly` may
be present and it has no effect. For other restrictions, see
[clipboard limits by host](#clipboard-limits-by-host).

| Operation | Options | Result | Grants |
|---|---|---|---|
| `readText` | none | `ClipboardText` | `clipboard.read` |
| `readImage` | none | `ClipboardImage` | `clipboard.read` |
| `hasProbableWebURL` | none | `bool` | `clipboard.read` |
| `writeText` | `text: string` and the [options of a copy](#keep-a-copy-short-or-private) | none | `clipboard.write` |
| `writeHtml` | `html: string`, `text: string?` and the [options of a copy](#keep-a-copy-short-or-private) | `string` | `clipboard.write` |
| `writeItems` | `items: ClipboardItem[256]` | `bool` | `clipboard.write` |
| `writeUrl` | `url: string`, `title: string?` | none | `clipboard.write` |
| `writeImage` | `source: string` | `unit` when sent to a mutation | `clipboard.write` |
| `writePng` | `png: bytes` | none | `clipboard.write` |

On iOS and macOS, import `writeItems` and `ClipboardItem` from
`"@exact/clipboard"` and declare `mutation copied as shape bool`. In a
button action, use `send copied = writeItems(items=items)` to copy 1 to 256
items in order. Each `ClipboardItem` has three strings. Other apps receive
only its nonblank `text`. The session keeps its `type` and `data` private.
Start the type with `x-exact/`, followed by one or more ASCII letters,
digits or characters from `-._+`, as in `x-exact/card`. All fields together
can occupy at most 1 MiB in UTF-8. On other hosts, use `copyText`.

On iPad and macOS, give a bound list a `paste=` action that takes a
`ClipboardEvent`. Command-V delivers the original items in order through
`e.items` while the session's copy is still on the pasteboard. For text
from another app, `e.items` is empty and `e.text` holds the public text.
The paste action needs no clipboard read grant.

The [`clipboardKinds` stream](#show-paste-only-when-it-can-paste) follows
the kinds of content on the clipboard. It needs no grant.

`ClipboardText` is `{ text: string? }`, with no text when the clipboard
is empty or holds only pictures or files. Send `readText` to a mutation
from an action that a person starts, such as a button press.

```contract
use readText, ClipboardText from "@exact/clipboard"

component App:
  mutation pasted as shape ClipboardText
  derive address = match pasted { case some(c) => c.text ?? "Nothing to paste", case none => "" }
  action paste:
    send pasted = readText()
  view:
    column:
      button "Paste an address" press=paste
      text (failed(pasted) ? "Could not read the clipboard" : address)
```

On Windows, add `@exact/clipboard` to `packages` and `clipboard.read` to
`grants` in `app.json`. Select a word in the field and press Paste to replace
it in one edit. If the clipboard changes before the press and has no text,
the selection stays intact.

```contract
use readText, ClipboardText, clipboardKinds, ClipboardKinds from "@exact/clipboard"

component App:
  state note = "Milk"
  resource kinds = clipboardKinds() as shape ClipboardKinds
  mutation pasted as shape ClipboardText then insert
  derive clip = match pasted { case some(c) => c.text ?? "", case none => "" }
  action paste:
    send pasted = readText()
  action insert:
    if clip != "":
      setRangeText("note", clip)
  view:
    column:
      textarea id="note" bind=note aria-label="Note"
      if kinds.text:
        button "Paste" press=paste
      if failed(pasted):
        text "Could not read the clipboard"
```

Keep the window active until the paste finishes. A busy clipboard or an owner
that takes longer than five seconds to supply the text gives `UNAVAILABLE`.

A menu command is a press too. On macOS this one works while no field has
the focus:

```contract
button "Open URL from Clipboard" press=paste -exact-menu="file" aria-keyshortcuts="Meta+Shift+V"
```

A timer or a task at launch cannot read the clipboard: the call fails, and
the system shows the person nothing. Except on the web, the call also fails
for more than 1 MiB of text.

| Host | What the person can see |
|---|---|
| iOS | A question before the app reads text from another app, unless the person has set Paste from Other Apps for the app in Settings |
| macOS | A question, if the person has set Paste from Other Apps to Ask for the app in System Settings |
| Android 12 and later | A notice that the app pasted from the clipboard |
| Web | A question or a paste button, as the browser decides |

If the person denies a read, `failure(pasted)?.code` is `PermissionDenied`
on iOS, macOS and the web. To handle older web builds too, accept both
spellings in the component that declares `pasted`.

```contract
  derive code = failure(pasted)?.code ?? ""
  derive denied = code == "PermissionDenied" || code == "PERMISSION_DENIED"
```

A denied web write still gives `PERMISSION_DENIED`. On Linux a read fails
after five seconds if the app that copied the text does not answer. Meanwhile
the app can open a dialog, copy or read again.

On some Macs the iOS simulator cannot show the question, and the call fails
at once. After the first try, open Settings in the simulator, choose Apps,
your app and Paste from Other Apps, and select Allow.

To copy a mounted element on iOS or macOS, use the built-in
[`copyImage("#chart")`](BUILTINS.md#copy-a-picture) with `clipboard.write`.
The host takes the picture and writes the PNG.

To copy a picture by its address, use
[`writeImage`](#copy-a-picture-by-its-address).

All six targets refuse a Contract import of `writePng` with
`contract-module-bytes` because Contract cannot pass its `bytes` argument.
On iOS, macOS, Android, Linux and the web, [call it from `app.ts`](#call-a-package-from-typescript)
with a `Uint8Array`. Keep the bytes in TypeScript and call this helper from
the function that creates the image.

```ts
import { writePng } from "@exact/clipboard";

export const grants = `clipboard.write`;

async function copyPicture(png: Uint8Array): Promise<void> {
  await writePng({ png });
}
```

The other app gets the pixels without the comments, dates and place that a PNG
can hold. On iOS, macOS and Linux the app must still be active when the
sanitized PNG is ready. On Android the other app reads the picture from a file in
your app's cache, which stays until the next picture. It can read that file
only after a person pastes, and cannot change it. Invalid PNG data fails with
`INVALID_PNG`, and more than 64 MiB with `PAYLOAD_TOO_LARGE`. On Linux, a
picture of more than 64 million pixels fails that way too. After a refusal
the clipboard keeps what it had. If a later copy starts on Linux before the
picture is ready, the later one stays and `writePng` fails.

#### Paste a picture

Call `readImage` from a button press to paste a picture. In `app.json`, list
`@exact/clipboard` in `packages` and `clipboard.read` in `grants`.

```contract
use readImage, ClipboardImage from "@exact/clipboard"

component App:
  mutation pasted as shape ClipboardImage
  derive path = match pasted { case some(picture) => picture.path ?? "", case none => "" }
  derive empty = match pasted { case some(picture) => picture.path == none, case none => false }
  action paste:
    send pasted = readImage()
  view:
    column gap=12:
      button "Paste a picture" press=paste
      if failed(pasted):
        text "Could not read the picture"
      elif path != "":
        image path alt="Pasted picture" width=240 height=160 object-fit="contain"
      elif empty:
        text "There is no picture to paste"
```

The first picture on the clipboard becomes a PNG without the place, dates and
other data of the file. `ClipboardImage` gives its `path`, its `type`
(`image/png`), and its `width` and `height` in pixels after rotation. All four
fields are absent when there is no picture. On Windows, Linux and the web,
a copied file counts only if the app that copied it also offers its pixels.

On Windows, keep the app in front while it pastes. Exact tries PNG, JPEG,
WebP and Windows bitmaps in that order. If one format is damaged, it tries
the next format of the same copy. If the other app takes more than five
seconds to supply a format, the call fails with `UNAVAILABLE`. Another press
while that app is still preparing the picture also gives `UNAVAILABLE`.
Switching away before the picture is ready gives `PermissionDenied`.

On Android, press Paste while the window has focus. The other app must
offer an `image/*` clip with a `content://` address. Exact reads the picture
through that app's provider. A denied read gives `PermissionDenied`.
A read that takes longer than 1.5 seconds gives `UNAVAILABLE`, even if the
window loses focus while waiting. If the window lacks focus when the picture
arrives before the deadline, Exact discards it and gives `PermissionDenied`.
A file named `photo.png` that contains text gives `INVALID_IMAGE`.

Give `path` to `image`. It lasts until the window or page closes, so do not
save it. On the web it is a `blob:` address, and on the other hosts it is below
`app:/tmp/picked/`.

Both the input and the resulting PNG must fit in 64 MiB and 64 million
pixels. A window on Windows or Linux keeps at most 512 pasted pictures
and 512 MiB of them. The limits for displaying a picture are lower. On
Windows, `image` shows up to 32 MiB, 8192 pixels per side and 16 megapixels.
See also the [Linux display limits](../docs/site/pages/platforms/linux.md#show-a-picture-that-a-module-saved).

On the web, `readImage` reads at once, as Safari requires. It does not wait for
a copy that has not finished, even one that the same action started. A refused
paste reports one of these values in the failure's `code`.

| Code | Reason |
|---|---|
| `PermissionDenied` | The person, provider or browser refused the read. Linux does not ask |
| `UNAVAILABLE` | The clipboard does not give the picture. A web page without HTTPS has no clipboard to read |
| `INVALID_IMAGE` | The host cannot decode the picture |
| `PAYLOAD_TOO_LARGE` | The picture is over a limit |
| `SAVE_FAILED` | The app cannot store the picture |

In a test, answer it with
`answer call "readImage" with {"path":"assets/map.jpg","type":"image/png","width":240,"height":160}`.

#### Copy a picture by its address

`writeImage` copies a picture file of the app.

```contract
use writeImage from "@exact/clipboard"

component App:
  action copy:
    writeImage(source="assets/map.jpg")
  view:
    column:
      image "assets/map.jpg" alt="Map of the trail" width=240 height=160
      button "Copy the map" press=copy
```

| Host | What `source` can name |
|---|---|
| iOS, macOS, Android | A picture below `assets/`, or a file of the app below `app:/data/`, `app:/cache/` or `app:/tmp/`, such as one from `pickMedia` |
| Linux | A PNG, JPEG or WebP below `assets/`, or one below `app:/data/` |
| Windows | A PNG, JPEG or WebP below `assets/` named in full in the call, one below `app:/data/`, or a path from `readImage` in this window |
| Web | A picture below `assets/`, or an address that the page can fetch. Another origin must [allow it with CORS](https://developer.mozilla.org/en-US/docs/Web/HTTP/Guides/CORS) |

Windows puts a bitmap on the clipboard and composites transparent pixels
on white. The other hosts supply a PNG. Each host applies the orientation
and leaves out the place, dates and other data of the file. Android
turns a PNG only if `image` shows it turned there. The colors of a file with a
color profile, such as Display P3, can change a little on Linux, and in a PNG
on every host. A PNG turns only if its EXIF data comes before its pixels, as in
a browser.

The web publishes only the pictures that Contract names in full or that
[`assets`](../contract/reference/APP-JSON.md) in `app.json` lists. If `app.ts`
names the picture, or your app computes the name, list the picture there.

A picture can have at most 64 MiB and 64 million pixels. In the app
package, a Linux app can hold 32 MiB per picture and 64 MiB in total.
The Linux build leaves out a picture that is larger, damaged or a symbolic
link and names it in a warning. It stops if Contract names the picture. A Windows package can hold 64 MiB
of pictures used only for copying. A picture shown on the page must also
meet the display limits.

On iOS, macOS and Windows, the copy is canceled if the app is in the
background when the picture finishes loading or the clipboard has changed.
On Android, it fails if the app is in the background when the picture
finishes loading. On Linux, it fails if the app's window is not active.

For shared Rust operations use a [compiled provider](AUTHORING.md#write-a-provider-in-rust).
The Windows adapter also has a helper to copy a capture from memory. List `local/snip`
under `packages` and `clipboard.write` under `grants` in `app.json`.
In `modules/snip/module.contract`, ask for the grant.

```text
module:
  requires clipboard.write
  async copySelection() -> bool
```

In `modules/snip/windows/lib.rs`, replace the two sample pixels with
the selection. Pass rows from top to bottom without padding. Each pixel
has four bytes in red, green, blue, alpha order. Leave the color channels
unmultiplied by alpha.

```rust
use super::api::{write_rgba, Context, CopySelectionArgs, Operations};

#[derive(Default)]
pub struct Provider;

impl Operations for Provider {
    fn copy_selection(&mut self, context: &Context, _: CopySelectionArgs) -> Result<bool, String> {
        let pixels = [255, 0, 0, 255, 0, 0, 255, 128];
        write_rgba(context, 2, 1, &pixels)?;
        Ok(true)
    }
}
```

Call `copySelection` from a button and keep the window active until
the call returns. The host puts a PNG with transparency and a bitmap
on white on the clipboard. It writes no file. The width and height must
give 1 to 64 million pixels. A buffer of any length other than
`width × height × 4` bytes fails with an `RGBA length` error.

```contract
use copySelection from "local/snip"

component App:
  mutation copied as shape bool
  action copy:
    send copied = copySelection()
  view:
    button "Copy selection" press=copy
```

To wait for the copy, send `writeImage` to a `unit` mutation. Its `then`
action runs only after the host writes the picture. For example, a Windows
overlay with `host.windows.window.keepRunning` set to `true` can stay open
for another try if the file is invalid, focus changes or a newer copy wins.

```contract
use writeImage from "@exact/clipboard"

component App:
  mutation copied as shape unit then finish
  action copy:
    send copied = writeImage(source="assets/sample.png")
  action finish:
    hideWindow()
  view:
    button (failed(copied) ? "Retry" : "Copy") press=copy
```

On Windows, call `writeImage` from a Contract action. On iOS, macOS,
Android, Linux and the web, you can also call it from `app.ts`. If the host
cannot read or decode the picture or the picture exceeds a limit, the
clipboard stays unchanged. Use the error's `code` to suggest what to try
next. Other failures can have no code.

```ts
import { writeImage } from "@exact/clipboard";

export const grants = `clipboard.write`;

export async function copyPicture(source: string): Promise<string> {
  try {
    await writeImage({ source });
    return "Copied";
  } catch (error) {
    const code = (error as { code?: string }).code;
    if (code === "UNREADABLE_SOURCE") return "Check the file location";
    if (code === "INVALID_IMAGE") return "Choose another picture";
    if (code === "PAYLOAD_TOO_LARGE") return "Choose a smaller picture";
    return "Could not copy the picture";
  }
}
```

| Code | Reason |
|---|---|
| `UNREADABLE_SOURCE` | The app holds no such picture, or the page cannot fetch it |
| `INVALID_IMAGE` | The host cannot decode the file, or it is damaged |
| `PAYLOAD_TOO_LARGE` | The picture is over a limit |

In a test, answer it with `answer call "writeImage" with null`.

#### Copy HTML or an address

`writeHtml` sanitizes the HTML, writes it and returns the sanitized HTML. A
plain-text field gets `text`, or the text of the HTML when you leave `text`
out. The HTML keeps `ruby`, `rt` and `rp` without their attributes. Its text
omits the contents of `rt` and `rp`, so `<ruby>日<rt>ひ</rt></ruby>` pastes
as `日`.

On Windows, the sanitized HTML must fit in 64 MiB. The plain alternative
must fit in 8,388,608 UTF-16 code units,
including both characters of each Windows line break and the final zero.
A longer copy fails with `PAYLOAD_TOO_LARGE`. An embedded zero fails with
`INVALID_TEXT`. Either failure leaves the previous copy in place.

`writeUrl` writes an absolute address, such as `https://example.org/a` or
`mailto:ada@example.org`. A plain-text field gets the address. With a
`title`, formatted text on Android, Linux, Windows and the web gets a link that shows the
title, for `http`, `https` and `mailto` addresses. Android also uses the title
as the clip label and offers the address as `text/uri-list`. On iOS, macOS, Linux and Windows,
apps that take addresses, such as browsers, also get it as one. On iOS and
macOS the title goes with that address, as its `public.url-name`. The call
fails for an address without a scheme, or with a space in it. The code is
`invalidArgument` on iOS and macOS, and `INVALID_URL` on Android, Linux, Windows and the web.

On Linux and the web, the writes of a Contract action run in order, and the
last successful one stays on the clipboard. For example, `writeHtml` then
`writeText` leaves only plain text. On the web this includes the built-in
`copyText`, but a `send` to a `queue` mutation that is still busy copies
when its turn comes. In a `copy` or `cut` action, `copyText` fills the
event at once, so another copy in that action replaces it. Calls to
`@exact/clipboard` from one `app.ts` function run in order too. On the web
they are not ordered with the copies of the action that called it. On other
hosts, make one copy per press.

```contract
use writeHtml, writeUrl from "@exact/clipboard"

component App:
  mutation copied as shape string
  action message:
    send copied = writeHtml(html="<b>Tea</b> at four", text="*Tea* at four")
  action address:
    writeUrl(url="https://example.org/tea", title="Tea")
  view:
    column:
      button "Copy the message" press=message
      button "Copy the link" press=address
```

On iOS and macOS, `writeHtml`, `writeUrl` and `writeText` with options need
the app in front unless a press made the call. The view must still be in a
window.

#### Keep a copy short or private

A sensitive mark advises the system to conceal a copy. On the web, Linux
and Windows, a host without that mark still copies. Use `expiresIn` or
`localOnly=true` only where the system can honor it. An unsupported
request fails before writing to the clipboard.

| Option | iOS | macOS | Android | Linux, Windows and the web |
|---|---|---|---|---|
| `expiresIn: number?` | The system removes the copy after this many milliseconds | Refused | Refused | Refused |
| `localOnly: boolean?` | The copy stays off the person's other devices | The same | Local by default | Refused |
| `sensitive: boolean?` | The copy stays on this device | Marks the copy as concealed for clipboard managers | The system hides the content in its preview | No effect |

`exact check` refuses an option where the table says so. Use
[a platform condition](#call-a-package-on-some-platforms-only) in an app for
several hosts:

```contract
use writeText from "@exact/clipboard"
type Page = { platform: string }

component App:
  resource page = exactPage() as shape Page
  action copy:
    if page.platform == "ios":
      writeText(text="314159", expiresIn=60000, sensitive=true)
    else:
      writeText(text="314159", sensitive=true, localOnly=true)
  view:
    button "Copy the code" press=copy
```

macOS, Linux and the web have no expiry, and Android offers no way to set
one. Starting with Android 13 the system clears the clipboard automatically
after about an hour. An app that clears the clipboard with a timer could
remove what the person copied since.

`localOnly` keeps a copy out of
[Universal Clipboard](https://support.apple.com/en-us/102430). Android,
Linux and the web have no such setting, and a keyboard or clipboard manager
there may still copy the text elsewhere.

Pass `sensitive=true` when a person copies a password or code.
On iOS this turns on `localOnly` even if the call sets it to false.
On macOS it adds `org.nspasteboard.ConcealedType` to the item. Clipboard
managers can ignore this hint. Also set `localOnly=true` to keep the
copy on this Mac. Android 13 and later
[hide the content in the copy preview](https://developer.android.com/develop/ui/views/touch-and-input/copy-paste#SensitiveContent).
Earlier versions have no system preview. Other apps can still paste
a sensitive copy and a keyboard may keep it.

Android limits the text, HTML and link title together to 1,000,000 bytes per copy. On
Android 10 each UTF-16 unit costs two bytes. Later versions can fit more
ASCII text. If the copy is too large, the previous clip stays in place.
A failed `writeHtml` reports `TooLarge` through `failure(copied)?.code`.
In `app.ts`, catch the error from `await writeHtml(...)` or `await writeUrl(...)`
and read its `code`. The Contract statements `writeText` and `writeUrl` have no reply.

#### Show Paste only when it can paste

On iOS and macOS, `hasProbableWebURL` says whether the clipboard probably
holds a web address. It returns no text, needs no press, and the system shows
the person nothing. Ask when a menu opens, to offer a paste only for an
address:

```contract
use hasProbableWebURL, readText, ClipboardText from "@exact/clipboard"

component App:
  state open = false
  mutation linked as shape bool
  mutation pasted as shape ClipboardText
  derive offer = open && !pending(linked) && (linked ?? false)
  derive address = match pasted { case some(c) => c.text ?? "", case none => "" }
  action menu:
    if !open:
      send linked = hasProbableWebURL()
    open = !open
  action paste:
    open = false
    send pasted = readText()
  view:
    column:
      button "Import" press=menu
      if offer:
        button "Paste Article" press=paste
      if address != "":
        text (address.startsWith("https://") ? address : "This is not a web address")
```

The answer is true for text that starts with, or contains, an address, also
without `https://`, and for a copied link that has no text. A `mailto:`
address counts too. The clipboard can change before the person chooses to
paste, so check the text that `readText` returns. On the web, always offer to paste.

On iOS, macOS, Android, Linux and Windows, `clipboardKinds` tells an app what the clipboard
holds without reading its contents or asking for permission. Its four flags
are `text`, `url`, `html` and `image`. On Windows, an empty string still sets
`text`, so check the result of `readText` before replacing a selection.
A copied file sets `url` on Linux, Windows, iOS
and macOS. On iOS and macOS its name does not count as text, even beside a picture.

Android checks the clip description when the window gains focus and whenever
the clipboard changes while it has focus. The flags correspond to `text/plain`,
`text/uri-list`, `text/html` and `image/*`, even for a sensitive copy. An
address copied as plain text sets only `text`. The app receives neither the
label nor the contents, and Android shows no paste notice.

The values update when the app becomes active. While it is active, they
follow the clipboard on Linux and Windows, and on iOS they follow what the app itself
copies. macOS does not report a change, so there they also update when a menu
opens. When a copy with `expiresIn` runs out while the app stays in front,
the flags keep their values until the app next becomes active or copies.

The buttons below need `clipboard.write` and `clipboard.read` in `grants`.

```contract
use clipboardKinds, ClipboardKinds, writeUrl, readText, ClipboardText from "@exact/clipboard"

component App:
  resource kinds = clipboardKinds() as shape ClipboardKinds
  mutation pasted as shape ClipboardText
  action link:
    writeUrl(url="https://example.org/tea", title="Tea")
  action paste:
    send pasted = readText()
  view:
    column:
      button "Copy link" press=link
      if kinds.text || kinds.url:
        button "Paste" press=paste
      text (match pasted { case some(c) => c.text ?? "No text", case none => "" })
```

The web refuses it, because a page can learn what the clipboard holds only
by asking to read it. In a test, answer it with
`answer events "kinds" with [at 0 {"text":true,"url":false,"html":false,"image":false}]`.

#### Clipboard limits by host

- On a web page with account sign-in, use `copyText`, `writeText` or
  `writeHtml`. The page cannot read the clipboard or write a URL or picture.
- On iOS, omit Canvas drawers in `data/`. An app with `worlds` cannot
  use `writeText` or `copyText`. Without collections, an app with `surfaces` or
  `worlds` can use `readText`, `readImage`, `hasProbableWebURL`, `writeItems`, `writeHtml`,
  `writeImage`, `writePng`, `writeUrl` and `clipboardKinds` when built
  [from an Exact checkout](../docs/site/pages/platforms/ios.md#link-the-whole-app-from-a-checkout).
- On macOS, omit collections.
- On Linux, omit remote images beside `app.ts` or a device-local collection,
  and network requests other than those that the `app.ts` of an app with
  [`dataActor`](../docs/site/pages/typescript.md#keep-a-client-on-linux)
  sends. An app with an
  [account collection](../docs/site/pages/sign-in.md) sends only the requests
  of its sign-in and its profile, and cannot use `readImage`. With either
  collection, use a press to read the clipboard or call `copyText` or
  `writeText`. The only other package the app can use is
  `@exact/notifications`, and only without an account.
- A Linux app with [reminders](#exactnotifications) can use each of these
  calls, even with a device-local collection or `app.ts`. The
  [limits on copying text](BUILTINS.md#copy-text) apply to `writeText` and
  `copyText`.

#### Test clipboard calls

In [`exact test`](../docs/site/pages/testing.md), `readText` returns what the
app copied with `writeText` or `copyText`, and never the computer's clipboard.
A test does not check for a press, so a timer's call succeeds there too.
To stand for text from another app, use
`answer call "readText" with {"text":"https://example.org"}`. A test that
calls `hasProbableWebURL` must answer it, as in
`answer call "hasProbableWebURL" with true`.

### `@exact/contacts`

Add `"@exact/contacts"` to `packages` in `app.json`. The app receives only
the contacts that the person chooses, so it needs no permission.
`exact check` refuses a contacts grant, `NSContactsUsageDescription` or
`READ_CONTACTS` in `app.json`, unless the app lists a module of its own.
Call `selectContacts` directly from a press.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `selectContacts` | `properties: ("name" \| "email" \| "tel" \| "address")[]`, `multiple?: boolean` | `ContactInfo[]` | none |

The names follow the
[Contact Picker API](https://developer.mozilla.org/en-US/docs/Web/API/ContactsManager/select).
List at least one of the `properties`. `multiple` is `false` by default.
`ContactInfo` is `{ name: string[], email: string[], tel: string[], address:
ContactAddress[] }`. A property is empty if you did not request it or the
contact does not have it.
Closing the picker returns an empty list. Numbers arrive as the person wrote
them, so `555-0100` has no country code.

`ContactAddress` is `{ addressLine: string[], dependentLocality: string, city:
string, region: string, postalCode: string, country: string }`, with the names
of the [Contact Picker API](https://w3c.github.io/contact-picker/#contact-address).
`addressLine` is the street, `dependentLocality` a district of the city and
`region` the state or province. A part that the contact does not have is `""`.
`country` is a code such as `US` where the system knows it, and otherwise what
the person wrote.

| Host | What the person can choose |
|---|---|
| iOS | One or several contacts, each with everything you requested |
| Android 17 or later | One contact, or up to 50, each with everything you requested. If you request only `tel` or only `email`, the person can leave some out |
| Android 10 to 16 | One contact, even with `multiple`: one number if you request `tel`, otherwise one email address if you request `email`, otherwise one postal address if you request `address` |
| Web | One or several contacts, in [browsers with the API](https://developer.mozilla.org/en-US/docs/Web/API/Contact_Picker_API#browser_compatibility), such as Chrome on Android. A browser can lack a property: the call then fails, and the message names it |

If you request `email`, `tel` or `address`, iOS and Android 17 offer only contacts that
have at least one of the requested kinds, also when you request `name`. In
other browsers the call fails, and so does an empty `properties` list on
every host. Offer a text field as well, as here:

```contract
use selectContacts, ContactInfo from "@exact/contacts"
component App:
  state number = ""
  mutation picked as shape ContactInfo[]
  derive friend = match picked { case some(people) => first(people), case none => none }
  derive tel = match friend { case some(f) => (first(f.tel) ?? ""), case none => "" }
  action choose:
    send picked = selectContacts(properties=["name", "tel"])
  view:
    column:
      button "Choose from contacts" press=choose testId="choose"
      text (failed(picked) ? "Type the number below" : tel) testId="chosen"
      input bind=number type="tel" placeholder="Number" aria-label="Number"
```

In `app.test.contract`, supply the reply before the press.

```contract
test "Choose a friend":
  answer call "selectContacts" with [{"name":["Ada"],"email":[],"tel":["555-0100"],"address":[]}]
  tap "choose"
  expect text "chosen" == "555-0100"
```

### `@exact/device`

On iOS, Android, macOS and the web, reads details about the device and
follows its network connection. Add `"@exact/device"` to `packages` in
`app.json`. On Android, an app with `getInfo`, `getNetwork` or
`networkChanges` also needs
`permissions["android.permission.ACCESS_NETWORK_STATE"]`, which Android
grants without asking the person. `exitReasons` works on Android, iOS and macOS.
`requestPinWidget` works on Android only.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `getInfo` | none | `DeviceInfo` | none |
| `getNetwork` | none | `NetworkState` | none |
| `requestPinWidget` | `kind`, optional `configuration` | `bool` | none |

The [`networkChanges` stream](#send-again-after-a-reconnect) follows
`NetworkState`, and the [`exitReasons` stream](#read-how-the-app-ended-before)
gives `ExitReason[16]`. Neither needs a grant.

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
`answer events`. Times are milliseconds from the start of the
subscription.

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

#### Read how the app ended before

On Android 11 and later, `exitReasons()` gives the system's records of how the
app's earlier processes ended: at most 16, newest first. They are ready at
launch. The list is empty on Android 10 or if the activity manager is
unavailable. A missing record proves nothing about how a process ended.
The call sends nothing anywhere and needs no permission.

The system keeps a record for several launches, so remember which ones the app
has handled. This app counts the crashes since the person last pressed Done:

```contract
use exitReasons, ExitReason from "@exact/device"

component App:
  resource exits = exitReasons() as shape ExitReason[] else empty()
  state seen = 0 persist
  derive crashes = exits.slice(0, 16).filter(e => e.at > seen && (e.reason == "crash" || e.reason == "native-crash"))
  action done:
    seen = match crashes.at(0) { case some(x) => x.at, case none => seen }
  view:
    scroll width="100%" height="100%":
      text `New crashes: ${crashes.length}` testId="crashes"
      button "Done" press=done disabled=(crashes.length == 0) testId="done"
      for exit, i in exits.slice(0, 16) key=i:
        text `${exit.reason}, ${exit.detail}, version ${exit.version == "" ? "unknown" : exit.version}`
```

| Field | Value |
|---|---|
| `at` | Milliseconds since 1970 at process exit on Android or at the end of the report interval on Apple platforms |
| `reason` | One of the reasons below |
| `foreground` | Whether the app was in the foreground, or none if the system does not say |
| `version` | The app's version name, or `""` if it is not known. Android does not record it, so a process that ended before the installed version was installed has none. Before Android 14, a process with the reason `"user"` has none. |
| `detail` | A system code, such as `"REASON_ANR"`, or the signal that ended the process, such as `"SIGABRT"`. It never holds a stack or a path. |

| `reason` | What the system recorded |
|---|---|
| `"crash"` | Kotlin or Java code threw an exception that nothing caught |
| `"native-crash"` | Native code crashed |
| `"not-responding"` | Android ended an unresponsive process or MetricKit reported a hang |
| `"memory"` | The device ran out of memory, or the app used too much |
| `"system"` | Android changed a permission, stopped the user account running the app (`REASON_USER_STOPPED`) or ended the process for another system reason |
| `"user"` | Android recorded `REASON_USER_REQUESTED`, for example when a swipe removed the task or a force stop ended the app. Before Android 14, an update or a component state change can also count here. |
| `"other"` | The app ended itself, or the reason is unknown |

The [Android reason codes](https://developer.android.com/reference/android/app/ApplicationExitInfo#REASON_USER_REQUESTED)
cannot distinguish a force stop in Settings from `am force-stop`. A swipe
that leaves the process running produces no exit record. Some devices
cannot report a lack of memory. They give `"system"` with the detail `"SIGKILL"`.

On iOS and macOS, `exitReasons()` reads past
[MetricKit reports](https://developer.apple.com/documentation/metrickit/mxdiagnosticpayload)
and refreshes as the system delivers more. It keeps the newest 16 diagnostics,
newest first. A crash gives `"native-crash"` with a signal such as `"SIGABRT"`
when available. A hang gives `"not-responding"` with `"MXHangDiagnostic"`.
The app may have recovered from a hang. Both have `foreground == none`.

A report can arrive a day later. Several diagnostics can share its end
time, so use a row index as the key. The example above counts new reports
by that time and can miss late arrivals from an older interval. MetricKit
counts memory kills by day on iOS without identifying individual exits.
A missing record proves nothing about a swipe, a memory kill or a crash.

[Limit the component](#call-a-package-on-some-platforms-only) to Android,
iOS and macOS. A browser, Linux and Windows keep no such record for an app.

In `app.test.contract`, use `answer events` to deliver a report after launch.

```contract
test "A crash is new until it is read":
  answer events "exits" with [at 0 [], at 100 [{"at":2000,"reason":"native-crash","foreground":null,"version":"1.2.0","detail":"SIGABRT"}]]
  clock +50
  expect text "crashes" == "New crashes: 0"
  clock +100
  expect text "crashes" == "New crashes: 1"
  tap "done"
  expect text "crashes" == "New crashes: 0"
```

#### Offer a widget of the app

On Android 12 and later, `requestPinWidget` asks the launcher to offer a
[widget of the app](../contract/reference/APP-JSON.md#android-widgets), so a
person adds it without leaving the app. Pass the `kind` of an entry of
`widgets` that has a family for a home screen. Call it from an action that a
person starts. The launcher shows the widget above the app, and the person
adds or refuses it.

In this app, "Add Oslo" adds the widget for Oslo:

```contract
use requestPinWidget, WidgetChoice from "@exact/device"

type Row = { id: string, title: string }
type City = { id: string, name: string, degrees: number }
type ForecastProps = { cities: City[] }
type ForecastEntry = { date: number, props: ForecastProps }
type Page = { platform: string }
type Choices = { city: string? }

component App:
  resource page = exactPage() as shape Page
  mutation offer as shape bool
  derive cities = [City(id="oslo", name="Oslo", degrees=2), City(id="rome", name="Rome", degrees=14)]
  derive cityRows = cities.map(c => Row(id=c.id, title=c.name))
  derive forecasts = [ForecastEntry(date=0, props=ForecastProps(cities=cities))]
  action add(id: string):
    send offer = requestPinWidget(kind="forecast", configuration=[WidgetChoice(name="city", value=id)])
  view:
    column gap=16 padding=24:
      if page.platform == "android":
        for city in cities key=city.id:
          button `Add ${city.name}` press=add(city.id)
      if offer == some(false):
        text "Hold the home screen to add the widget" role="status"
      if failed(offer) && failure(offer)?.code != some("Cancelled"):
        text "The widget was not added" role="status"

component Forecast:
  inject:
    snapshot_configuration: Choices
  props:
    cities: City[]
  derive chosen = match snapshot_configuration.city { case some(id) => cities.find(c => c.id == id), case none => cities.at(0) }
  view:
    column gap=4 background-color="light-dark(#ffffff, #101828)":
      match chosen:
        some(city):
          text city.name color="light-dark(#111111, #ffffff)" font-weight=600
          text `${city.degrees}°` color="light-dark(#111111, #ffffff)" font-size=28
        none:
          text "Open the app" color="light-dark(#111111, #ffffff)"
```

```json app.json
{
  "app": { "id": "dev.exact.forecast", "name": "Forecast" },
  "packages": ["@exact/device"],
  "intents": {
    "entities": { "city": { "title": "City", "rows": "cityRows" } }
  },
  "widgets": [
    {
      "kind": "forecast",
      "title": "Forecast",
      "description": "The weather in one city",
      "families": ["systemSmall", "systemMedium"],
      "component": "Forecast",
      "props": "ForecastProps",
      "refresh": "forecasts",
      "preview": {
        "cities": [{ "id": "oslo", "name": "Oslo", "degrees": 2 }]
      },
      "configuration": {
        "title": "Forecast",
        "parameters": [
          { "name": "city", "type": "entity", "title": "City", "entity": "city" }
        ]
      }
    }
  ]
}
```

| Answer | Meaning |
|---|---|
| `true` | The person added the widget |
| `false` | This launcher cannot add one, or the device has Android 11 or older |
| The call fails with `Cancelled` | The person closed the offer. The answer comes up to a second after the app is back |
| The call fails with `InvalidArgument` | The `name` or `value` of a choice contains a NUL character |

For a widget with a [`configuration`](../contract/reference/APP-JSON.md#choices-in-edit-widget),
`configuration` takes one `WidgetChoice(name=…, value=…)` for each choice. `name`
is the `name` of a parameter. `value` is one of its values, or the `id` of a
row of the app. The launcher does not open the screen with the choices here. A
parameter that the call leaves out has its default, or none if it offers rows.
The person can change every choice later.

`kind` is always written as text, and `exact check` refuses one that `app.json`
does not have. It also refuses an unknown `name` or menu `value` that is written
as text in the call, and any `configuration` for a widget that has none in
`app.json`. The widget ignores an unknown choice that the app computed.

No other platform lets an app offer its widget. `exact check` refuses the call
there unless [only Android reaches it](#call-a-package-on-some-platforms-only).

### `@exact/dictionary`

Look a word up in the system dictionary on iOS and macOS. Use a standalone
app without collections. On iOS, leave out Canvas drawers in `data/` too.
Add `"packages": ["@exact/dictionary"]` in `app.json`.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `hasDefinition` | `term: string` | `bool` | none |
| `lookUp` | `term: string`, `element?: string` | `bool` | none |

```contract
use hasDefinition, lookUp from "@exact/dictionary"

component App:
  state word = "tide"
  resource known = hasDefinition(term=word) as shape bool
  mutation shown as shape bool
  action turn(next: string):
    word = next
  action define:
    send shown = lookUp(term=word, element="headword")
  view:
    column:
      text word id="headword"
      button "Next word" press=turn("ephemeral")
      if current(known) && known:
        button "Look up" press=define
```

`hasDefinition` searches the dictionaries that the person has installed.
Read it as a resource. It searches again whenever the word changes, and
`current(known)` is false until the answer for the new word arrives.

Call `lookUp` from a press. On iPhone and iPad it opens the system's
dictionary over the screen, also for a word without a definition, because the
person can install more dictionaries there. It answers `true` when the person
closes the dictionary. If the screen that asked goes away, the dictionary goes
with it.

On macOS the definition opens beside the word, and `lookUp` answers `true` at
once. `element` is the `id` of the element that shows the word, which can be
one word or a whole sentence. Without it, the definition opens at the element
that was pressed. Nothing opens and `lookUp` answers `false` if the word is
scrolled out of sight, if no element has the `id`, or if several elements on
the open screen have it. An element on a covered screen of a navigation stack
or in an `inert` part of the view does not count, so it can use the same `id`.

### `@exact/in-app-browser`

Add `"@exact/in-app-browser"` to `packages` in `app.json`. Call
`openBrowser` directly from a press with an absolute `http` or `https`
URL of up to 4096 UTF-8 bytes. Use `send` to receive the result.

On iOS, macOS and Android, use a standalone app without collections.
On iOS and macOS, use a toolchain that includes the package's Swift
provider. On iOS, omit Canvas drawers in `data/`.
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

Web only. Removes focus from a text field in the app. Contract's
`blur()` removes focus on every host and needs no package.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `dismiss` | none | none | none |

### `@exact/language-model`

Add `"packages": ["@exact/language-model"]` to `app.json` in a standalone
iOS, macOS or Android app without collections. On iOS, also omit Canvas drawers
in `data/`. The package sends prompts only to the on-device model. Each prompt
starts a new conversation. Neither a status read nor a prompt starts a download
or falls back to a network model.

| Operation | Arguments | Result | Grant |
|---|---|---|---|
| `availability` | None | `LanguageModelAvailability` | None |
| `downloadModel` | None | `bool` (Android only) | None |

Read `status.availability` before offering to generate. It is `available`
when the model is ready. Otherwise show `status.reason`. Apple devices can
report `os` before iOS or macOS 26, `device-not-eligible`, `not-enabled` or
`model-not-ready`. An unknown reason is `not-supported`. The result's
`leavesDevice` is always false.

The Android build uses Gradle to link ML Kit. AICore can report
`downloadable` or `downloading`, both with reason `model-not-ready`.
If the feature is unavailable, `device-not-eligible` can also mean
the device has yet to receive its configuration. Check again later.

On Android, offer `downloadModel()` from a button when the model is
`downloadable`. It requires a foreground gesture. It returns true if the
model was already available or the download completed. Otherwise it
returns false. Refresh availability after either result and if the host
rejects the call. Offer a retry while the model is still downloadable.

While the call is pending, Android rejects other presentation requests,
including pickers and a second download. Leaving the screen ends the call.
AICore can continue downloading, so check availability when you return.
On iOS and macOS the system manages installation.

```contract
use availability, LanguageModelAvailability, downloadModel from "@exact/language-model"

component App:
  resource status = availability() as shape LanguageModelAvailability
  mutation downloaded as shape bool then recheck
    on failed(e):
      refresh status
  action install:
    send downloaded = downloadModel()
  action recheck:
    refresh status
  view:
    column:
      text status.availability
      if pending(downloaded):
        text "Downloading"
      elif status.availability == "downloadable":
        button "Download model" press=install
```

On models without a separate system instruction, the instructions precede
the prompt as plain text.

```contract
use availability, LanguageModelAvailability, promptStreaming, LanguageModelResponse from "@exact/language-model"

component App:
  state asking = false
  resource status = availability() as shape LanguageModelAvailability
  resource answer = promptStreaming(instructions="Answer briefly.", prompt="What is an eclipse?") when asking as shape LanguageModelResponse else empty()
  action ask:
    asking = true
  action cancel:
    asking = false
  view:
    column:
      text status.availability testId="status"
      match status.reason:
        some(reason):
          text reason testId="reason"
        none:
          button "Ask" press=ask
      if asking:
        text answer.text
        text answer.state
        button "Stop" press=cancel
```

`promptStreaming` is a foreground stream. Each `generating` sample replaces
the previous text. Only `complete` means the answer is finished. The model
may have become `unavailable` since the check. A generation error or an empty
answer ends the stream with `failed`. Leaving the foreground ends it with `aborted`.
Stop closes the resource's `when` condition and cancels the request.
On a routed page, include the page's visibility in that condition too.

### `@exact/local-auth`

Ask the person at the device for Face ID, a fingerprint or the device
passcode on iOS, Android and macOS. The web, Linux and Windows refuse the
package.

Add `"@exact/local-auth"` to `packages` and `"local-auth"` to `grants` in
`app.json`. Explain the request for each phone platform you ship. macOS needs
no explanation there.

```json
{
  "app": { "id": "com.example.wallet", "name": "Wallet" },
  "packages": ["@exact/local-auth"],
  "grants": ["local-auth"],
  "apple": { "permissions": { "NSFaceIDUsageDescription": "Shows your recovery phrase." } },
  "permissions": { "android.permission.USE_BIOMETRIC": "Shows your recovery phrase." }
}
```

| Operation | Options | Result | Grants |
|---|---|---|---|
| `canAuthenticate` | none | `LocalAuthCapabilities` | `local-auth` |
| `authenticate` | `reason: string`, `secret?: string`, `hold?: "foreground"` | `LocalAuthResult` | `local-auth` |

Call `authenticate` from a press. The system shows `reason`, which can take up
to 256 bytes. If the person cannot use biometry, the system offers the device
passcode.

```contract
use authenticate, LocalAuthResult from "@exact/local-auth"
component App:
  mutation result as shape LocalAuthResult
  derive status = match result { case some(r) => r.status, case none => "locked" }
  action unlock:
    send result = authenticate(reason="Show your recovery phrase")
  view:
    column:
      button "Show recovery phrase" press=unlock
      if status == "authenticated":
        text "correct horse battery staple"
      elif status == "unavailable":
        text "Set a passcode on this device first."
```

`LocalAuthResult` is `{ status: string, method?: string }`. Every way the
prompt can end is an answer, not an error.

| `status` | Meaning |
|---|---|
| `"authenticated"` | The person passed. |
| `"cancelled"` | The person or the system closed the prompt. |
| `"locked-out"` | Too many attempts failed. The person must wait or unlock the device with its passcode. |
| `"unavailable"` | The device has no passcode, or cannot ask now. |
| `"failed"` | The attempt ended for another reason. |

`method` is `"biometry"` or `"passcode"` on Android 11 and later. Other
systems do not say which one the person used, so it is absent there. A call
fails if the reason is blank, no press started it or a prompt is already open.
On iOS and Android, a prompt closes when the screen with the pressed button
goes away. The call then has no answer, so nothing unlocks.

In a standalone iOS app without an account collection, pass `secret` to
unlock a protected name declared in `app.ts`, such as
`secret.keep vault.key biometry-current-set`. The prompt follows that policy.
For example, `biometry-current-set` requires enrolled biometry and
does not accept the passcode. A successful prompt allows one `read`, `write`
or `remove` on that name in the same session within 10 seconds. Another
prompt for the name or the end of the module session cancels an unused unlock.
Android and macOS refuse `secret`, as does iOS for an unprotected name.

When the name's grant ends with `hold=`, as
`secret.keep totp.entries user-presence apple.accessible=whenUnlockedThisDeviceOnly hold=5m`,
pass `hold="foreground"` as well. The unlock then serves every `read` of the
name until that time passes, its screen goes to the background or the device
locks. A screen that is only inactive, as under Control Center, keeps it. A
`write` or `remove` still needs its own prompt, which leaves the hold in
place. iOS refuses `hold` for a name without `hold=`, before any prompt.
When a screen with a live hold goes to the background, iOS covers it until it
is active again, so the app switcher's picture shows no value that the hold
read.

The mutation's `then` action also runs after cancellation. Check the status
before sending the operation that uses the unlock.

```contract
use authenticate, LocalAuthResult from "@exact/local-auth"
component App:
  mutation unlocked as shape LocalAuthResult then save
  mutation saved as shape string
  derive status = match unlocked { case some(r) => r.status, case none => "locked" }
  action unlock:
    send unlocked = authenticate(reason="Save the vault key", secret="vault.key")
  action save:
    if status == "authenticated":
      send saved = saveVaultKey()
  view:
    button "Save" press=unlock
```

`LocalAuthCapabilities` is
`{ available: bool, biometry: string, biometryType?: string }`.
`available` is false on a device without a passcode. `biometry` is `"none"`,
`"weak-class2"` or `"strong-class3"` and describes what the person has set up
and lets this app use. Apple devices report `"strong-class3"`. On Android,
`"weak-class2"` includes face unlock that Android does not trust with keys,
and Android 10 reports it for all biometry. From Android 11, the prompt asks a
person with only weak biometry for the passcode. Reading the capabilities
shows nothing and needs no press.

`biometryType` is `"face"`, `"fingerprint"` or `"iris"` on Android when the
prompt asks for biometry and the device has one kind of sensor. It is absent
otherwise. Android does not say which sensor the person set up, so a device
with several has no answer. iOS and macOS do not report it. Give the button a
label that is right without it.

A pass shows that someone could unlock this device just now. It does not tell
a server who they are, so keep your [sign-in](../docs/site/pages/sign-in.md).
It does not encrypt anything either: code that skips the check can still read
what the app stored. To protect a key, keep it in the Keychain or the Android
Keystore under a rule that asks for the person on every read, from an
[app-owned module](AUTHORING.md).

#### Lock again when the person leaves

Write `none` to the mutation when the page becomes hidden. The content goes,
and the next prompt waits for a press. The label is read again at each return,
because the person can change the device's settings while they are away.

```contract
use authenticate, canAuthenticate, LocalAuthCapabilities, LocalAuthResult from "@exact/local-auth"
type Page = { visibilityState: string }
component App:
  resource page = exactPage() as shape Page
  mutation ability as shape LocalAuthCapabilities
  mutation result as shape LocalAuthResult
  derive type = ability?.biometryType ?? ""
  derive open = match result { case some(r) => r.status == "authenticated", case none => false }
  action read:
    send ability = canAuthenticate()
  action unlock:
    send result = authenticate(reason="Show your recovery phrase")
  action lock:
    if !pending(result):
      result = none
  task reading when page.visibilityState == "visible" key=page.visibilityState:
    change(read)
  task locking when page.visibilityState == "hidden" key=page.visibilityState:
    change(lock)
  view:
    column:
      if open:
        text "correct horse battery staple"
      else:
        button (type == "face" ? "Unlock with your face" : type == "fingerprint" ? "Unlock with your fingerprint" : "Unlock") press=unlock disabled=pending(result)
```

`lock` leaves an open prompt alone, because a passcode screen of the system can
hide the app while the person types. [Page fields](BUILTINS.md#page-fields) says when
each host reports `"hidden"`, and how to cover content in the iOS app switcher.

### `@exact/login-item`

Run `exact module install login-item` to add `"@exact/login-item"` to
`packages` in `app.json`. On macOS 13 and later, `loginItem()` reports
the app's registration at launch, after a change and whenever the app
becomes active. On Windows it reports the current user's registration when
the stream opens and after a change in the app. On Linux it follows the
[autostart entry](../docs/site/pages/platforms/linux.md#open-at-login) of the
app, also when the person changes it in the desktop's settings. Other hosts
refuse the import.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `setLoginItem` | `enabled: bool` | `LoginItem` | none |
| `openLoginItemSettings` | none | `bool` | none |

The [Mac example](../docs/site/pages/platforms/macos.md#add-commands-to-the-menu-bar)
uses two actions that need a press. `setLoginItem(enabled=true)` registers
the main app and `setLoginItem(enabled=false)` unregisters it. Both return
a fresh `LoginItem`. A failed request sets the mutation's error.
`openLoginItemSettings()` opens Login Items in System Settings, Startup apps on Windows or the startup apps of a Linux desktop.

- `status` is `"enabled"`, `"notRegistered"`, `"requiresApproval"` or `"notFound"`.
- `enabled` is true only for `"enabled"`. A request can succeed and still need approval.
- `launchedAtLogin` tells whether the system opened this app at login. Changing the setting leaves this value alone.

On Windows and Linux, an app with a status item starts at login without its
window, and the item opens it. On Linux the window
[opens by itself](../docs/site/pages/platforms/linux.md#open-at-login) if no
panel shows the item.

### `@exact/local-network`

On iOS, macOS, Android and Linux, finds the devices that announce a service on the
local network, such as a speaker or a sensor. This is the search that Apple
calls Bonjour and Android calls network service discovery
([RFC 6763](https://www.rfc-editor.org/rfc/rfc6763.html)). Other hosts refuse
the package.

Name each service type that the app looks for in `grants`, with `net.dns-sd`
before it. Explain the search for each platform you ship.

```json
{
  "app": { "id": "com.example.speakers", "name": "Speakers" },
  "packages": ["@exact/local-network"],
  "grants": ["net.dns-sd _speaker._tcp"],
  "apple": { "permissions": { "NSLocalNetworkUsageDescription": "Finds the speakers in your home." } },
  "permissions": { "android.permission.CHANGE_WIFI_MULTICAST_STATE": "Finds the speakers in your home." }
}
```

The build adds the types to
[`NSBonjourServices`](https://developer.apple.com/documentation/bundleresources/information-property-list/nsbonjourservices),
without which iOS finds nothing. `exact check` refuses a type that `grants` does
not name, so write the type as text in the call. A new type needs a new build.

`nearbyServices(type)` is a stream. It follows the services while its component
is mounted, and it rests while an Android app is in the background.

```contract
use nearbyServices, NearbyServices from "@exact/local-network"

component App:
  resource nearby = nearbyServices(type="_speaker._tcp") as shape NearbyServices
  view:
    column:
      if nearby.status == "denied":
        text "Allow the local network in Settings to find your speakers."
      if nearby.status == "unavailable":
        text "Connect to the Wi-Fi of your speakers."
      for speaker in nearby.services key=speaker.name:
        text `${speaker.name} at ${speaker.host}:${speaker.port}`
```

`NearbyServices` is `{ status, services }`.

| `status` | Meaning |
|---|---|
| `"searching"` | The search runs. An empty list means that nothing has answered yet. |
| `"denied"` | The app may not use the local network. While iOS or macOS asks the person, the answer is this or `"searching"` with an empty list. |
| `"unavailable"` | The device has neither Wi-Fi nor a wired network, and nothing is found. On Linux, also when Avahi does not run. |

Each entry of `services` has these fields. The list is sorted by name.

| Field | Value |
|---|---|
| `name` | The name that the device announces, unique for the type |
| `host` | Its address, as a URL writes it: `192.0.2.20`, or `[fd00::2]` for IPv6. On iOS and macOS, the name of the device, which ends in `.local` |
| `port` | The port of the service |
| `txt` | The text that it announces beside, a list of `{ key, value }` sorted by key. A value that is not UTF-8 is left out. |

A service enters the list when its address is known. If a device goes away
without a word, it stays until the system stops waiting for it. Android 10 to 13
report no change, so the package asks for each address and its text every ten
seconds there.

iOS and macOS ask the person when the search starts. Android asks nothing. On
Android 17 a person can take the access away in Settings.

On Linux the search uses [Avahi](https://avahi.org/), which most desktops
install, and it asks nothing. The Debian package recommends `avahi-daemon`. The
status is `"unavailable"` while Avahi does not run, and `"denied"` where the
system's policy keeps the app from it. An app that posts local reminders on
Linux cannot search too.

To talk to a device that you found, call a function in `app.ts` that requests
`http://${host}:${port}`, with the grant `net.fetch local-network`. See [Talk to
a device on the local
network](../docs/site/pages/typescript.md#talk-to-a-device-on-the-local-network).
A device that speaks something other than HTTP needs an [app-owned
module](AUTHORING.md). On Linux, `app.ts` can use `exact:http` beside a package
only in an app with
[`dataActor`](../docs/site/pages/typescript.md#keep-a-client-on-linux). Without
it, every device needs an app-owned module there.

In `app.test.contract`, send the services with `answer events`.

```contract
test "A speaker":
  answer events "nearby" with [at 0 {"status":"searching","services":[{"name":"Kitchen","host":"192.0.2.20","port":8080,"txt":[]}]}]
  expect text "Kitchen at 192.0.2.20:8080"
```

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

Works on iOS, Android and the web. `exact check` refuses the package for
macOS, Linux and Windows with `contract-module-target-unsupported`. For the position
on a Mac, write [a module of your own](AUTHORING.md).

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
| `"prompt"` | Android could not open the permission dialog, or interrupted it without an answer. Call again from a button. |
| `"denied"` | The person or a device setting refused. |
| `"unavailable"` | The device cannot find its position, or the Android app is no longer on the screen. |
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
Simulator. Changing a label in Contract reuses the linked executable.
The app can also use HTTP data sources, `app.ts` and associated domains.

For `share_target` or background audio, use a CLI installed from an Exact
checkout. `exact dev ios` then
[links the whole app](../docs/site/pages/platforms/ios.md#link-the-whole-app-from-a-checkout).
If the app uses `dataActor` or sets `frame_health.mode` to `"core"`,
`exact dev ios` stops with `dev.refused` in the checkout. Run
`exact build ios --sdk simulator` without `--host-pack` to
[build the app from source](../docs/site/pages/platforms/ios.md#build-the-app).
The [simulator build plan](AUTHORING.md#build-for-a-phone) lists other features
that the module SDK cannot link.

On Android and the web, [MapLibre](https://maplibre.org) draws the map from a
[style](https://maplibre.org/maplibre-style-spec/) and tile sources that you
serve. Name the style in `app.json`:

```json
{ "config": { "@exact/maps": { "styleUrl": "https://example.com/style.json" } } }
```

On the web, run `npm install maplibre-gl@5.24.2` in the app. The address can
also start at your site, as `/style.json` does. The browser needs WebGL 2 and
permission to run blob workers.

On Android, build a standalone app. The build links MapLibre Native with
Gradle. It adds about 11 MB to the app and asks for no device permission.
Start the address with `https://`, or write the path of a file such as
`assets/style.json` and list that file under `assets` in `app.json`.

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
prop or set it to zero to keep only the safe insets, which the web map
does not have. See the
[places example](packages/maps/tests/places/app.contract).

After a pan, pinch or camera update settles, `onregionchange` receives
the visible `center` and `bounds` along with `zoom`. The bounds have `north`,
`south`, `east` and `west` in degrees. When the map crosses the
antimeridian, `east` is less than `west`.

Filtering places or changing the padding preserves a pan. The bounds
describe the area above the card. To recenter, bind both values to state, update
them from each settled region, then set them to the starting values.

Keep each `id` unique within its kind. Keep it stable to edit a child in
place. An `if`, a `for` or a `match` on an optional value can hold map
children. In a loop, the `key` supplies a missing `id` for a marker, line or
polygon.

```contract
for shop in shops key=shop.id:
  map-marker coordinate=shop.at label=shop.name image=(shop.id == chosen ? "assets/shop-on.png" : "assets/shop.png") anchor="bottom"
```

A list that is already in state can also be bound to `polylines`, `polygons`
or `markers` as `MapPolyline`, `MapPolygon` or `MapMarker` records.

A marker with an `image` is that picture in place of the pin and its text.
Write the path of a PNG, JPEG or WebP file under `assets/`, or on iOS and
macOS an SF Symbol such as `"symbol:sf/cup.and.saucer.fill"`. One pixel of
the file is one logical pixel. With `@2x` or `@3x` at the end of its name it
is a half or a third of one. The center of the picture is on the coordinate.
With `anchor="bottom"` it is the middle of the bottom edge. Assistive
technology reads the `title`, or the `label` when there is none.

`offsetX` and `offsetY` move a marker right and down in logical pixels, at
every zoom. When markers can cover each other, give the less important ones a
`collisionPriority` from 0 to 999. The map hides a marker while one with a
higher priority, or with none, covers it. A hidden marker takes no tap, and
assistive technology skips it, except on iOS, where MapKit lists every marker
to VoiceOver. It returns when the map has room for it. In this example the
station name gives way to the price:

```contract
map-marker id="station" coordinate=station label="Central Station" offsetY=28 collisionPriority=1
map-marker id="flat" coordinate=flat label="$249"
```

On iOS and macOS, `mapType` sets the look of the map: `"standard"`,
`"muted"` for a quiet map behind your own markers, `"satellite"` or
`"hybrid"`. On Android and the web the style file does this.

Use two distinct points for a line and three for a polygon. The map closes
the polygon. Use positive widths in logical pixels and `#rrggbb` or
`#rrggbbaa` colors. Higher `zIndex` draws later. Ties follow list order,
polygons first. Markers sit above both and send their ID to `markerpress`.
Invalid data on first use prevents the map from opening. Once the map is
open, an invalid center or child sends a message to `unavailable` and
leaves the last valid map in place. On Android, `unavailable` also says once
that the style did not load, and the map appears by itself when the network
returns. On a device without OpenGL ES 3 it says so, and no map appears.

On iOS, macOS, Android and the web, `map-user` draws a dot at the position
your app supplies. The map never requests location access. If your app reads
a position with `@exact/location`, pass its latitude and longitude as a
`MapCenter`. Leave out the child until you have a position.

Set `accuracy` to a nonnegative radius in meters to add a circle. Zero
draws just the dot. Set `heading` to an angle from 0 to 360 degrees clockwise
from true north to add a cone. Omit either value when it is unknown.

Changing `here` moves the dot. To let the person pan freely and return to
their position with a button, save the center and zoom after each move.
Only the button copies `here` into the camera state.

```contract
use Map, MapCenter, MapRegion from "@exact/maps"

component App:
  state center = MapCenter(latitude=37.78, longitude=-122.42)
  state zoom = 12
  state here = MapCenter(latitude=37.78, longitude=-122.40)
  action moved(region: MapRegion):
    center = region.center
    zoom = region.zoom
  action recenter:
    center = here
  view:
    column:
      map center=center zoom=zoom width="100%" height=320 onregionchange=moved:
        map-user center=here accuracy=12 heading=80
      button "Recenter" press=recenter
```

#### Many places from one file

Each marker is a view of its own, so cap a list of markers at about 200. For a
directory of thousands of places, put them into one
[GeoJSON](https://datatracker.ietf.org/doc/html/rfc7946) file. Use `map-points` with
`cluster` to group nearby places on iOS, macOS, Android and the web:

```contract
use Map, MapCenter, MapFilter from "@exact/maps"

component App:
  state kinds: string[] = []
  state selected = ""
  action open(id: string):
    selected = id
  action cafes:
    kinds = ["cafe"]
  view:
    column:
      map center=MapCenter(latitude=47, longitude=8) zoom=5 width="100%" height=480 pointpress=open:
        map-points src="assets/places.geojson" cluster color="AccentColor" filter=(kinds.length == 0 ? none : some(MapFilter(property="kind", values=kinds)))
      button "Cafés" press=cafes
      text selected
```

- `src` is a file under `assets/` or an `https://` address. On Android, list
  the file under `assets` in `app.json`. On the web, another origin has to
  allow the request with
  [CORS](https://developer.mozilla.org/en-US/docs/Web/HTTP/Guides/CORS).
  Use `/` between path segments and omit empty segments, `.` and `..`.
  For `src=("assets/" + (east ? "east.geojson" : "west.geojson"))`, the
  Android build checks both files even if the map starts in the east.
  When the build cannot tell which files the map can use, the map reports
  a missing file through `unavailable`.
- The file is a `FeatureCollection` of `Point` features. Each has its own
  `id` beside its `geometry`, a text or a whole number. `exact check` reads a
  file of the app and refuses another shape or a missing ID. The map reports
  such a file from a server, or one that does not arrive, through
  `unavailable`. On iOS, macOS and the web, when you change `src`, the previous points
  stay on the map until the replacement file passes these checks. A late
  response from a file you no longer want cannot replace them.
- `cluster` draws near points as one circle with their number. Pressing it
  zooms in to separate the places. The map sends `onregionchange` when
  the camera settles. At zoom 22 on iOS and macOS, only places at the same
  map position stay grouped. Use a list to let people choose among them.
- `pointpress` receives the ID of a pressed point. With more than one
  `map-points`, use IDs that differ between the files.
- `color` is `AccentColor`, which is the default, `#rrggbb`, `#rrggbbaa` or a
  `light-dark()` of two of these. The points follow dark mode, and on the web
  the page does so once the app uses a color with a dark side elsewhere. On
  Android, the points follow the `color-scheme` on the map or around it.
  `AccentColor` there is the nearest `accent-color` on an element around the
  map, or else the device's accent. An `AccentColor` token in the app's Forma
  design does not reach the points on Android, so write that color here.
- `filter` shows the points whose text property has one of the values. An
  empty list shows no point, and `none` shows all. A change sends only the name
  of the property and the values to the map, and leaves the camera alone.

On iOS and macOS, VoiceOver reads the number of places in a cluster and
the ID of an individual point. On Android and the web, the points are part of
the picture. Show the places in a list beside the map too, and let a row open
the same card.

### `@exact/media`

Records audio from the microphone, takes photos with the camera and
records video with sound. The web does all three.
Standalone iOS, Android and macOS apps can record audio or video
[where packages run](#where-packages-run). iOS and Android apps can also
take photos. All four hosts support the
[`audioLevel` stream](#show-a-live-recording-level). On all four hosts,
[`playbackLevel`](#show-the-level-of-a-playing-sound) follows a
playing `audio`.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `startAudioRecording` | none | none | `media.microphone` |
| `stopAudioRecording` | none | `RecordingOutput` | `media.microphone` |
| `startVideoRecording` | `facingMode`, `width`, `height`, `frameRate`, `maxDuration` | none | `media.camera`, `media.microphone` |
| `setVideoRecordingMuted` | `muted: bool` | none | `media.camera`, `media.microphone` |
| `stopVideoRecording` | none | `RecordingOutput` | `media.camera`, `media.microphone` |
| `takePhoto` | none | `string` | `media.camera` |
| `takeStillPhoto` | on Android: none | `string` | `media.camera` |

On iOS and macOS, add both `NSCameraUsageDescription` and `NSMicrophoneUsageDescription`
under `apple.permissions` for video. Call `startVideoRecording()` from a button
press to record the camera and microphone together.

On a Mac, use the
recording calls without a `Viewfinder`. If no camera faces the requested
direction, the recorder uses the default camera. For example,
`startVideoRecording(width=640, height=480, frameRate=30, maxDuration=30000)`
records for up to 30 seconds.

The recording clock starts when the first picture and sound are both
available. On iOS 16, video follows the app window’s orientation at the
start of the take and defaults to portrait when the orientation is unknown.
Use `setVideoRecordingMuted(muted=true)` for silence and `muted=false` to
restore sound. After capture ends, a mute request fails and the file
remains available. Finish with `send stopped = stopVideoRecording()`, where
`stopped` is a mutation of shape `RecordingOutput`. The result points to one
MP4 with H.264 video and AAC audio. The web [can differ](#record-video-on-the-web).

To show why recording did not start, declare `mutation started as shape unit`.
In the button's action, use `send started = startAudioRecording()` or
`send started = startVideoRecording()`. On iOS, macOS, Android and the web, a refused
request for the camera or microphone gives `PermissionDenied` in
`failure(started)?.code`. After a successful start, `started` matches `Ok(_)`.
Video asks for the camera first. If the Apple recorder fails to start after
access is granted, the code is `error`.

On every host, [choose the camera, size and frame rate](#record-video-on-android).
Keep the app in the foreground. If either input disconnects or capture is
interrupted after both tracks start, call `stopVideoRecording()` to collect
the part recorded so far. If either input stops before both tracks start,
or the Apple capture clock fails, start again.

`RecordingOutput` is `{ durationMs: number, fragmentedMp4: bool, path: string?,
width: number?, height: number?, frameRate: number?, size: number? }`. All
four hosts report the last four fields for video. They are `none` for sound.
Each finished video has its own `app:/tmp/` file. So does each voice note
on iOS, macOS and the web. Match `result.path` and pass the string in
`some(path)` to a `local/` provider. Cancelling before the microphone opens
yields no file.

Declare `requires fs.read` in the provider's `module.contract` and add
`"fs.read app:/tmp"` to the app's `grants`. Each read returns a fresh copy.
You can retry with the same path. The session deletes its clips when it
ends. On iOS, Android and the web, you can discard a clip sooner with
`requires fs.write` and the `"fs.write app:/tmp"` grant.

- On iOS and macOS, add `apple.permissions.NSMicrophoneUsageDescription`
  to `app.json` and start recording from a foreground user action.
  In the Swift provider, read the bytes with
  `try await self.context.readFile(path, for: call)`. Pass the operation's
  `CallContext` as `call`. On iOS, you can discard the clip with
  `try await self.context.removeFile(path, for: call)`.
- On iOS and macOS, capture stops after ten minutes. Call
  `stopAudioRecording()` to finish early or collect the finished clip
  before starting another. Its duration comes from the audio frames. If
  the encoder fails or the file has no frames, the call fails. iOS can
  also interrupt a recording and leave a shorter clip.
- On Android, explain the microphone use in
  `permissions["android.permission.RECORD_AUDIO"]` of `app.json`. If the
  person refuses the microphone, `startAudioRecording` fails with
  `PermissionDenied`. Any other failure to start has no such code.
- On the web, `startAudioRecording` fails with `PermissionDenied` when the
  person or the browser refuses the microphone, and with `Unavailable` when
  there is none or it does not open. Read a clip with
  `await storage.fs.readFile(path)` and discard it with
  `await storage.fs.rm(path)` in `implementation({storage})`.

#### Take a photo on iOS, Android and the web

Use `Viewfinder` to put a frame or a countdown over the live picture.
Give the view a tag with `as`. The [camera example](packages/media/tests/still/app.contract)
shows the photo in the same view until the person takes another or discards it.

```contract
use Viewfinder as camera-view, takePhoto from "@exact/media"

component Scan:
  state running = false
  state photo = ""
  state reason = ""
  mutation shot as shape string then review
  action start:
    reason = ""
    running = true
  action snap:
    send shot = takePhoto()
  action review:
    photo = shot ?? ""
  action retake:
    photo = ""
  action refused(code: string):
    running = false
    reason = code
  view:
    column gap=12:
      box position="relative" width="100%" height=320:
        camera-view active=running src=photo facingMode="environment" unavailable=refused width="100%" height="100%" aria-label="Camera"
        if running:
          box position="absolute" inset="20% 10%" border="2px solid white" border-radius=16
      if !running:
        if reason == "denied":
          text "Allow camera access in settings, then try again." role="alert"
        elif reason != "":
          text "No picture available. Try again." role="alert"
        button "Start camera" press=start
      elif photo == "":
        button "Take photo" disabled=pending(shot) press=snap
      else:
        button "Retake" press=retake
```

List `@exact/media` in `packages` and grant `media.camera` in `app.json`.
Explain `NSCameraUsageDescription` under `apple.permissions` on iOS and
`android.permission.CAMERA` under `permissions` on Android. On the web,
serve the page over HTTPS or on localhost. A page that opens with the view
waits for a press or a photo before it asks for permission.

The view runs while visible and active. Both `active` and the back camera
are on by default. Set `facingMode="user"` for the front camera or
`facingMode="environment"` for the back. The front camera appears as a
mirror. The photo keeps the original direction. Content after the view
can take presses above the picture and stays out of the photo.

Wait for a live picture, then call `takePhoto()`. Pass the returned string
to the same view's `src` to review the picture. The camera stops during
review and in the background. Setting `active=false` and `src` together
also works. Stopping the preview without selecting the picture, clearing
`src` after review or removing the view discards the picture. Clear `src`
while active to resume the preview. No file goes to the photo library and
the app needs no microphone access.

`takePhoto()` copies the preview, so the picture has the preview's size. For
a photo to edit or keep on Android, call `takeStillPhoto()` instead. It asks
the camera for the largest JPEG of at most 12,582,912 pixels with neither
side over 4096, turns it upright and returns its path under `app:/tmp/`.
Review it with `src` as above, and save an edited copy before you clear
`src`, because that deletes the file. While a video recording uses the
camera, the call fails with `CameraUnavailable` and the recording goes on.
Other hosts refuse the call.

The `unavailable` event reports `"denied"` for a refused permission,
`"missing"` for a missing camera, `"busy"` for a camera in use,
`"failed"` if capture fails, or `"expired"` for an invalid picture.
A second preview waits for the first to stop or fail. Turn `active` off and
back on to retry. A refused permission gives the mutation `PermissionDenied`.
For other failures, read the view's event. Android and the web report
`CameraUnavailable` on the mutation. iOS keeps the provider’s custom code private.

On the web, the result is a `blob:` URL. With no view mounted, `takePhoto()`
opens a camera for one photo and releases it. A page that only does this
loads no preview code. On iOS and Android the call needs a `Viewfinder`.

Two framing properties work on the web only.

| Property | What it does |
|---|---|
| `object-fit` | `"cover"` fills the view and crops the picture to fit. This is the default. `"contain"` shows the whole picture. |
| `zoom` | Magnify the preview and the photo around the center, from 1 (the default) to 20. |

The web camera stops when another route covers the view, it scrolls off
screen, has no area, inherits `visibility: hidden`, or the page is hidden.
A shutter press after a refusal retries the camera.

On iOS, Android and the web, set `frameRate` to the preview rate you prefer
in frames per second. Omit it for the camera default. On iOS the camera
keeps the preview size and uses the closest rate its formats support at
that size. Android chooses the nearest upper limit available at the
preview size and prefers the highest minimum on a tie. The web asks the
browser for an ideal rate. You can change the rate while the preview runs.
During recording, the recorder chooses the rate. The latest preview
request takes effect when it stops.

`settingschange` reports the picture size and nominal rate when the camera
opens, when you switch lenses and when the rate changes. On iOS and the
web it also reports changes in picture size. Resizing the view alone
crops or scales the same picture.

```contract
use Viewfinder as camera-view, CameraReport, CameraFormat from "@exact/media"

component App:
  state formats: CameraFormat[] = []
  state rate = 60
  state front = false
  state status = "Waiting for camera"
  action turn:
    front = !front
  action changeRate:
    rate = rate == 60 ? 24 : 60
  action describe(info: CameraReport):
    formats = info.capabilities.formats
    status = `${info.settings.width} × ${info.settings.height}, ${info.settings.frameRate ?? 0} fps, maximum ${info.capabilities.frameRate?.max ?? 0} fps`
  view:
    scroll width="100%" height="100%":
      camera-view facingMode=(front ? "user" : "environment") frameRate=rate settingschange=describe width=320 height=240
      text status
      button "Switch between 24 and 60 fps" press=changeRate
      button "Turn" press=turn
      for mode, i in formats.slice(0, 512).filter(f => f.width == 1280 && f.height == 720) key=i:
        text `1280 × 720 at ${mode.frameRate.min}–${mode.frameRate.max} fps`
```

The example shows zero for an unknown rate. On iOS, `settings.frameRate`
comes from the active camera’s minimum frame duration. The list shows
the size and rate ranges available for video output. For example, a
15–60 range at 1280 × 720 includes 24 fps. On Android,
`settings.frameRate` is the upper limit of the current exposure range,
or `none` if the camera gives no range. `settings.facingMode` is the
direction the camera reports. A browser may omit it even when the app
requested a particular camera. On the web, `capabilities.frameRate` comes
from the track when it supplies both limits. Browsers give separate
limits for size and rate, so `capabilities.formats` is empty.

On Android, each entry in `info.capabilities.formats` has `width`,
`height` and a `frameRate` range with `min` and `max`. Look for a range
ending at 60 at the size you want to record. The camera must offer the
range and an H.264 encoder must accept the size at that rate. The maximum
across all sizes need not be available at the preview size. For the rate
actually saved in a movie, read `RecordingOutput.frameRate`.

#### Record video on Android

The calls and the preview work on iOS too. On macOS, omit the `Viewfinder`
import and the preview box. Set the two Apple usage descriptions
[above](#exactmedia) on both platforms.

Explain both permissions in `app.json`. The app asks for the camera first
and then for the microphone. Opening the preview needs only camera access.

```json
{
  "app": {"name": "Coach", "id": "com.example.coach"},
  "packages": ["@exact/media"],
  "grants": ["media.camera", "media.microphone"],
  "permissions": {
    "android.permission.CAMERA": "Records your exercise.",
    "android.permission.RECORD_AUDIO": "Records the sound of your exercise."
  }
}
```

```contract
use Viewfinder as camera-view, startVideoRecording, stopVideoRecording, RecordingOutput from "@exact/media"

component App:
  mutation started as shape unit
  mutation clip as shape RecordingOutput
  action begin:
    send started = startVideoRecording(width=1280, height=720, frameRate=60, maxDuration=5000)
  action finish:
    send clip = stopVideoRecording()
  view:
    column:
      box position="relative" width="100%" height=260:
        camera-view facingMode="environment" width="100%" height=260
        box position="absolute" inset="20% 10%" border="4px solid light-dark(white, silver)" border-radius=16
      button "Record" press=begin
      button "Stop" press=finish
      if failure(started)?.code == some("PermissionDenied"):
        text "Allow camera and microphone access to record."
      match clip:
        case some(take):
          text `${take.width ?? 0} × ${take.height ?? 0}, ${take.frameRate ?? 0} fps, ${take.size ?? 0} B`
        case none:
          text "No clip yet"
```

The `Viewfinder` active after both permission prompts chooses the camera,
even if the call asks for another one. On Android, if the preview is opening
or restarting, Record waits up to five seconds for a live picture. If none
arrives, the call fails. A frame or countdown over the view stays out of
the MP4. The file holds the full camera image, so the view's crop and
front camera mirror apply only on screen. Closing the preview or changing its lens
ends the take. Stopping the recording leaves the preview live.

Without a preview the call chooses the camera. The other options apply
with or without a preview.

| Option | Default | Meaning |
|---|---|---|
| `facingMode` | `"user"` | The front camera. `"environment"` is the back camera. |
| `width`, `height` | 640 and 480 | Size in pixels with the device on its side. |
| `frameRate` | 30 | Pictures in a second. |
| `maxDuration` | 600000 | Milliseconds until the recording ends by itself, at most ten minutes. |

A device without the requested camera, size or rate uses the nearest it
has. On iOS and macOS, the recorder prefers sizes that support the requested
rate. If the camera changes the selected format or shifts the rate by more
than 1% during startup, the recording fails to start. On Android, size and
rate count together. A phone that cannot record 1920 × 1080 at 60 can give
that size at 30. The camera gets the steadiest range that ends at the rate,
but it can
still drop pictures. The result says what the file holds: `width` and
`height` of the upright picture, the measured `frameRate`, and `size` in
bytes. A clip that ends after its first picture has no `frameRate`. The file
is an MP4 with H.264 video and AAC sound that plays upright for the way the
app was turned at the start.

After `maxDuration` the recording ends, and `stopVideoRecording()` returns the
finished file. The same holds when the app leaves the screen, a call takes
the microphone or another app takes the camera. What was recorded until then
is kept. If the system's recorder itself fails, there is no file and
`stopVideoRecording()` fails.

Check `failure(started)?.code` as soon as the start fails. If there is
no recording to stop, `failure(clip)?.code` reports only `error`.

Only one recording can run at a time, with or without pictures. A second start
fails, and the first recording goes on.

To mute a take on Android, import `setVideoRecordingMuted` from
`@exact/media` and add these actions to the component above.

```contract
  action mute:
    setVideoRecordingMuted(muted=true)
  action unmute:
    setVideoRecordingMuted(muted=false)
```

Bind them with `button "Mute" press=mute` and `button "Unmute" press=unmute`.
To start quietly on Android, call `setVideoRecordingMuted(muted=true)`
immediately after `startVideoRecording()` in the same action. Android remembers
the setting while the camera opens. A mute request after capture ends fails
with `NotRecording`. You can still collect the file with `stopVideoRecording()`.

The MP4 keeps one AAC track. To keep earlier sound from bleeding into a mute,
the recorder can silence about a tenth of a second before the tap.
After a mute, packets without a reliable capture time stay silent until
Android supplies timestamps again. Android keeps capturing while the recorder
writes silence, so the microphone privacy indicator stays on where available.
Muting a take leaves other apps, system microphone settings and audio focus
alone. Apps without a mute call keep using Android’s `MediaRecorder`.

**Analyze frames during a recording on Android**

A Kotlin module can attach one analyzer before the countdown ends.
Copy the [counter module](packages/media/tests/counter) into
`modules/counter`, add `"local/counter"` to the packages in `app.json`,
and import its calls alongside the media calls above.

```contract
use countFrames, endCount from "local/counter"
```

Add these declarations to `App`. Wire an Arm button to `arm` and a Detach
button to `detach`. Press Arm before Record. Detach returns the number of
images delivered so far and leaves the recording running.

```contract
  mutation count as shape number
  action arm:
    countFrames()
  action detach:
    send count = endCount()
```

The module uses the session's `ExactModuleContext` to subscribe.

```kotlin
import exact.modules.exact_media.attachVideoAnalyzer

val frames = java.util.concurrent.atomic.AtomicInteger()
val subscription = attachVideoAnalyzer(context) { frames.incrementAndGet() }
```

The callback borrows an Android `Image` in `YUV_420_888` format on a worker
thread. Read its planes before returning. The camera closes the image and
skips analysis frames while the callback is busy. Use the finished MP4 for
the recorded frame rate. Call `subscription.close()` to detach. A callback
already running can finish. A new attachment takes effect on the next take.

The Android build requires both `Viewfinder` and `startVideoRecording` when
a package uses `attachVideoAnalyzer`. Keep the viewfinder active or the take
fails with `CameraUnavailable`. A second attachment fails with `AnalyzerBusy`.
If the callback throws, Android detaches it and keeps recording.

Android tries smaller analysis images and then a smaller recording if the
camera refuses the three outputs together. If `failure(started)?.code` is
`some("UnsupportedVideoAnalysis")`, no recording started. Detach and try
Record again.

#### Record video on the web

The calls, the options and the `Viewfinder` are those [above](#record-video-on-android).
A web app needs both grants and no permission text. This one shows the clip
when it is finished.

```contract
use Viewfinder as camera-view, startVideoRecording, stopVideoRecording, RecordingOutput from "@exact/media"

component App:
  mutation started as shape unit
  mutation clip as shape RecordingOutput
  action begin:
    send started = startVideoRecording(width=1280, height=720, maxDuration=5000)
  action finish:
    send clip = stopVideoRecording()
  view:
    column:
      box position="relative" width="100%" height=260:
        camera-view facingMode="environment" width="100%" height=260
        box position="absolute" inset="20% 10%" border="4px solid white" border-radius=16
      button "Record" press=begin
      button "Stop" press=finish
      if failure(started)?.code == some("PermissionDenied"):
        text "Allow camera and microphone access to record."
      match clip:
        case some(take):
          video take.path ?? "" controls=true width="100%" height=260
        case none:
          text "No clip yet"
```

- The file is an MP4 with H.264 and AAC where the browser can encode them.
  Other browsers, such as Firefox, write WebM. Convert it on your server if it
  has to play everywhere.
- While it records, the preview has the size and rate of the recording. A
  browser that cannot change a running camera keeps its size.
- `width`, `height` and `durationMs` are measured during the recording.
  `frameRate` counts the pictures of the camera where the browser does, and
  is the camera's own rate elsewhere.
- Some browsers write no length into the file. The player then shows none
  until it has played to the end, so show `durationMs`.
- The recording also ends when the page is hidden, or when the view closes,
  scrolls off screen or turns to another camera. `stopVideoRecording()`
  returns what was recorded until then.
- The `path` of a voice note or a video plays in an `audio` or `video` of the
  page until the page closes.
- A page that records no video loads no code for it.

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

#### Show the level of a playing sound

On the web and in a standalone iOS, macOS or Android app without collections,
`playbackLevel(id="…")` reads how loud an `audio` is at the moment that is
heard, about every 60 ms. Silence is 0 and full scale is 1. On iOS, the app must
also omit Canvas drawers and `worlds`. Add `@exact/media` to
`packages`. It needs no microphone and no grant.

```contract
use playbackLevel from "@exact/media"

component App:
  resource level = playbackLevel(id="note") as shape number
  state paused = true
  action toggle:
    paused = !paused
  action halted:
    paused = true
  view:
    column gap=20:
      audio "assets/note.m4a" id="note" paused=paused pause=halted ended=halted
      button (paused ? "Play" : "Pause") press=toggle
      row width=200 height=12:
        row width=(200 * level) height=12 background-color="AccentColor"
```

The level includes the element's `volume` and `muted`, but not the volume
of the device. It is 0 at a pause, at the end and while the sound waits for
its file. A slow view gets the latest value. In a list, give the `audio` of
each row its own `id`, such as `id=note.id`.

On iOS and macOS, the player measures each sound as it decodes it. For an HLS
playlist, use a URL ending in `.m3u8` and build with the iOS or macOS 27 SDK
or later. A playlist without an audio track reads 0. On earlier systems the
resource fails and the sound plays on.

When a sound starts to play, a web page or an Android app also reads its file
for the level. Until it has that part of the file, the level is 0. The resource
fails, and the sound plays on, if

- the sound is longer than 10 minutes,
- it is a live stream, or
- on the web, the file comes from another site that does not allow the page to
  read it with [CORS](https://developer.mozilla.org/en-US/docs/Web/HTTP/Guides/CORS).

On Android and the web the failure has the code `Unavailable`. On Android its
`message` tells a file that cannot be read from a sound that does not end within
10 minutes. On the web the failure clears when the `audio` gets another `src`. To
read the same file again, and after any failure on Android, run `retry level` in
an action. Other hosts refuse `playbackLevel`.

### `@exact/notifications`

The web supports local reminders and Web Push. On macOS, use `scheduleLocal`
and `cancelLocal` with or without a local collection. For a collection row,
pass `tapUrl=path("room", room.id)` to open its route. Leave out the root
events `notificationclick` and `notificationshow` in an app with a collection.
Standalone Android apps without collections support both calls and
[push through Firebase](#push-on-android). Linux also supports device-local
collections and an optional `app.ts` worker. A Linux app without either can use
[live Rust queries](../docs/site/pages/rust-data.md#live-queries) through
`rust.module.package`, and its data crate can
[keep a secret](../docs/site/pages/rust-data.md#keep-a-secret). Other Linux apps
with reminders omit `rust.module.package`, and keep secrets only in the
`app.ts` of an app with
[`dataActor`](../docs/site/pages/typescript.md#keep-a-client-on-linux).

Every Linux app with reminders omits `app.ibc`, `host.linux.updates`,
`host.linux.drawing` and live activity calls such as `startActivity`.
Linux reminder windows also exclude remote images, native views,
network requests other than those from an `app.ts` with `dataActor` and, with a
collection, `exactPage` and `openWindow`. The
only other native modules they can use are the [clipboard](#exactclipboard)
and [`@exact/login-item`](#exactlogin-item). They can also use
[`decorations`](../docs/site/pages/contract-grammar.md#decorations), pointer
events and controls such as `select` and checkboxes.

Standalone iOS apps without collections or Canvas drawers in `data/` support
`scheduleLocal`, `cancelLocal`, `notificationSettings` and registration with
Apple Push Notification service (APNs).
On Windows and Linux, call `scheduleLocal` and `cancelLocal` from Contract or
`app.ts`. For example, with the `notifications.deliver` grant, a Notes app
can post or dismiss the reminder for one draft.

```ts
import { scheduleLocal, cancelLocal } from "@exact/notifications";

export async function review(id: string, show: boolean): Promise<string> {
  if (show) {
    await scheduleLocal({ id, title: "Review " + id });
  } else {
    await cancelLocal({ id });
  }
  return id;
}
```

See
[Show a reminder](../docs/site/pages/platforms/windows.md#show-a-reminder) for
what Windows needs and what a click does after the app ends.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `scheduleLocal` | `id: string`, `title: string`, optional `body: string`, `requestPermission: bool`, `at: number` or `daily: string` (not on the web), `actions: ReminderAction[]` (iOS, macOS, Linux, Windows and Android from app code), `tapUrl: string`, and `channelId: string`, `group: string` and `groupSummary: bool` (Android) | none | `notifications.deliver` |
| `cancelLocal` | `id: string` (iOS, macOS, Android, Linux and Windows) | none | `notifications.deliver` |
| `notificationStatus` | none | `NotificationStatus` | `notifications.deliver` |
| `requestNotificationPermission` | none | `NotificationStatus` | `notifications.deliver` |
| `pushSubscription` | none (iOS, Android and web) | `PushSubscription?` | `notifications.push` |
| `subscribePush` | none | `PushSubscription` | `notifications.push` |
| `unsubscribePush` | none | none | `notifications.push` |
| `notificationSettings` | none (iOS, macOS and Android) | `NotificationSettings` | `notifications.deliver` |
| `setAppBadge` | `count: int` (iOS, macOS, Linux, Windows and the web) | none | `notifications.deliver` |
| `clearAppBadge` | none (iOS, macOS, Linux, Windows and the web) | none | `notifications.deliver` |

Read `notificationStatus()` without a prompt. Its `state` is `"prompt"` before a
decision, `"granted"` when the app may notify and `"denied"` when it may not.
Hide the control when `available` is false, for example in a browser without
the Notifications API or on a Linux desktop that shows no notifications.

Windows and Linux have no prompt, so `state` is never `"prompt"` there and
`requestNotificationPermission()` returns the current choice:

- **Windows.** `state` is `"denied"` when the person, a policy or the manifest
  turned the app's notifications off, as
  [`ToastNotifier.Setting`](https://learn.microsoft.com/en-us/uwp/api/windows.ui.notifications.toastnotifier.setting)
  reports it. An app that has never shown a reminder reads `"granted"`.
- **Linux.** `available` is false when the session has no
  [notification portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Notification.html)
  or no notification server. On GNOME, `state` is `"denied"` when an installed
  app is turned off in **Settings → Notifications**. Other desktops do not tell
  the app about such a choice, so it reads `"granted"` there.

The [status example](packages/notifications/tests/status/app.contract) checks
again on return from Settings, on all six hosts. In a Linux app with a
collection, which excludes `exactPage`, call `refresh permission` from a button
instead. Only a press asks for permission. It posts nothing. On Android, explain `android.permission.POST_NOTIFICATIONS` in
`permissions` for the request.

```contract
use notificationStatus, NotificationStatus, requestNotificationPermission from "@exact/notifications"
type Page = { hasFocus: bool }
component App:
  resource page = exactPage() as shape Page
  resource permission = notificationStatus() as shape NotificationStatus
  mutation answer as shape NotificationStatus refreshes permission
  action ask:
    send answer = requestNotificationPermission()
  action checkAgain:
    refresh permission
  task returned when page.hasFocus key=page.hasFocus:
    change(checkAgain)
  view:
    column:
      if permission.available:
        text permission.state
        if permission.state == "prompt":
          button "Allow" press=ask
```

In `exact test`, answer the read and the request separately. If you set
`answer call "notificationStatus" with {"available":true,"state":"prompt"}`,
refreshing the resource still returns `"prompt"` after a successful request.
To test the screen after approval, answer `notificationStatus` with
`{"available":true,"state":"granted"}` in a separate test.

Permission alone cannot guarantee a banner. Provisional permission on iOS
counts as granted, and Android can silence an individual channel.
To tell the person that a reminder will not appear, read `notificationSettings()` on
iOS, macOS and Android, and again when they return from Settings. Each call reads the
current choices without asking for permission, scheduling a reminder or changing the
icon. Before the first decision,
`authorizationStatus` is `"undetermined"`. The other values are `"authorized"`,
`"denied"`, `"provisional"` and `"ephemeral"` (iOS only). Check `alertSetting` and
`badgeSetting` separately. Each can be `"enabled"`, `"disabled"` or
`"notSupported"`. A system value the provider does not recognize returns
`"unknown"` for that field.

```contract
use NotificationSettings, notificationSettings from "@exact/notifications"
component App:
  mutation settings as shape NotificationSettings
  action refresh:
    send settings = notificationSettings()
  view:
    column:
      button "Refresh" press=refresh
      text settings?.authorizationStatus ?? "waiting"
      text settings?.alertSetting ?? "waiting"
      text settings?.badgeSetting ?? "waiting"
```

`PushSubscription` is `{ token: string, apnsEnvironment: string?, provider: string? }`.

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
Omit both `at` and `daily` to post immediately. Pass the app's data as
arguments of a declared route. This call opens `/imports/42` for id `"42"`,
even if the tap starts the app. The destination component receives `id`.

```contract
  action remind(id: string):
    scheduleLocal(id=id, title="Cards ready", tapUrl=path("batch", id))
```

On iOS, macOS, Android, installed Linux apps, built Windows apps and the web,
a reminder with a path belongs to the app and survives the session. Keep
secrets out of paths. Use a distinct id for each outstanding reminder. On
the web the browser needs service worker notifications over HTTPS. A tap
focuses a window at the destination or opens it under the publication root.
Serve the app at that path too. These reminders have no page `notificationshow`
event and the web has no `cancelLocal`.

#### Remind at a set time

On iOS, macOS, Android, Linux and Windows, pass `at` to show a reminder once, as epoch
milliseconds, or `daily` to show it every day at a local time.

```contract
use scheduleLocal, cancelLocal from "@exact/notifications"
component App:
  resource time = exactTime()
  action start:
    scheduleLocal(id="end", title="Fast complete", at=time.epochAtZero + performanceNow() + 16 * 3600000, requestPermission=true)
  action everyMorning:
    scheduleLocal(id="morning", title="Time to start your fast", daily="08:30", requestPermission=true)
  action stop:
    cancelLocal(id="end")
  view:
    column:
      button "Start a fast" press=start
      button "Remind me every morning" press=everyMorning
      button "End early" press=stop
```

A reminder with a time stays set after the window closes and after the app ends.
On Linux [the app must run](../docs/site/pages/platforms/linux.md#show-a-reminder)
to show it. On the other hosts the system shows it. It waits until it shows, or
until any window or a later run of the app calls `cancelLocal` with its id or
`scheduleLocal` with the same id. A reminder also shows while the app is in front.

- A time in `at` that has passed shows the reminder at once.
- `daily` takes hours and minutes from `"00:00"` to `"23:59"`, as an `input`
  with `type="time"` gives them. It follows the device's clock, so the
  reminder stays at 08:30 when the time zone or daylight saving time changes.
- iOS keeps [the 64 reminders](https://developer.apple.com/documentation/uikit/uilocalnotification)
  of an app that are due first. One with `daily` counts once.
- Android 12 and later can show a reminder
  [up to an hour late](https://developer.android.com/develop/background-work/services/alarms#inexact),
  or later while the phone saves battery. No reminder shows early. An alarm clock,
  timer or calendar app can have them on time. Add
  [`android.permission.USE_EXACT_ALARM`](https://developer.android.com/develop/background-work/services/alarms#exact-permission-declare)
  to `permissions` in `app.json`, with a sentence that says why. Android 13 and later
  grant it at install, and Google Play accepts it only for such apps. For Android 12,
  also add `android.permission.SCHEDULE_EXACT_ALARM`.
- A reminder that came due while an Android phone was off shows when the phone
  starts. For this the build adds the permission `RECEIVE_BOOT_COMPLETED`, which
  shows no request. After a person force-stops the app in Settings, its
  reminders wait until the app next calls `scheduleLocal` or `cancelLocal`.
- On Linux, a reminder that came due while the app was closed shows at the next start.
  One with `daily` shows once, however many days have passed. To show reminders
  after a restart of the computer, let the person
  [open the app at login](../docs/site/pages/platforms/linux.md#open-at-login).
- Windows holds the next 30 days of a reminder with `daily`, and a run of the app
  adds the days after them. If the computer was off when a reminder came due, it shows at
  the next start of the app. [Show a reminder](../docs/site/pages/platforms/windows.md#remind-at-a-set-time)
  says what a click does.
- An app on Linux or Windows can have 128 reminders that wait. Another one fails with
  `Unavailable`.

`exact check` refuses `at` and `daily` for the web, where a
reminder shows when the call runs. An app that also ships for the web
makes the call under `if page.platform != "web":`,
as [Call a package on some platforms only](#call-a-package-on-some-platforms-only)
shows.

For `scheduleLocal` on Android, explain `android.permission.POST_NOTIFICATIONS`
under `permissions` in `app.json`. Android 13 and later show the
[system request](https://developer.android.com/develop/ui/compose/notifications/notification-permission)
after a press that passes `requestPermission=true`. Earlier versions allow
notifications from installation. The call fails while notifications are
off for the app or for the channel. Without `at` or `daily`, a reminder shows
at once. Reuse an id to replace a reminder.

A reminder shows on an Android channel with the app's name. To give some
reminders their own importance and sound, declare a channel in `app.json`
and pass its id, as in `channelId="urgencies"`:

```json
{
  "host": {
    "android": {
      "notificationChannels": [
        { "id": "urgencies", "name": "Urgencies", "importance": "high", "sound": "assets/urgency.wav" }
      ]
    }
  }
}
```

`importance` is `min`, `low`, `default` or `high`, and defaults to
`default`. The last two make a sound: the one that `sound` names, or the
phone's own. The compiler refuses a literal id that `app.json` does not
declare, and a computed one fails the call.

Android [keeps a channel's importance and sound](https://developer.android.com/develop/ui/views/notifications/channels#UpdateChannel)
once the app has posted a reminder, and the person can change them in
Settings. To change them in an update, declare a channel with a new id.
You can replace the contents of the sound file. To change the channel with
the app's name, declare one with the id `default`. Other hosts ignore
`channelId`.

A reminder shows a bell beside its title. To show your own icon, set
`host.android.notificationIcon` to a file such as `assets/notification.png`.
[Use a white shape on a transparent background](../contract/reference/APP-JSON.md#identity-and-install),
because Android draws the opaque parts in one color.

On iOS, macOS, Android, Linux and Windows, pass
`tapUrl=path("note", note.id)` to open a declared route when the person taps
the reminder. The path can end in a section of the page, as in
`tapUrl="/notes/1#tasks"`. Without `tapUrl`, a tap opens the app and can
[run an action](#hear-a-reminder-tap).

The path reaches the running app as an external navigation, or starts the app
there. Starting the app after exit needs the installed Debian package on Linux
and a built app on Windows. If the installed version no longer has the route,
the app starts at its start page.

On iOS and macOS the [Imports example](packages/notifications/tests/route/app.contract)
uses `tapUrl=path("batch", id)` to open the same page on launch and while
the app is running. A path identifies a page. It grants no access to its
data. Look up the import under the current account and show an unavailable
state if the account cannot read it. Cancel outstanding reminders on sign-out
with `cancelLocal(id=id)`. Use `notificationclick` to hear a button press.
The prebuilt iOS hosts cannot open a reminder's page. With a CLI installed
from an Exact checkout on a Mac with Xcode, `exact dev ios`
[links the whole app](../docs/site/pages/platforms/ios.md#link-the-whole-app-from-a-checkout),
and `exact build ios --sdk simulator` (or `--sdk device --unsigned` to sign
separately) [links it from source](../docs/site/pages/platforms/ios.md#build-the-app)
when you leave out `--host-pack` and `--profile app-drop`.

Android 16 shows two or more reminders of an app as one bundle, and a tap on
the closed bundle also opens only the app. To open a route from the closed
bundle, give its reminders one `group` and post a summary for them:

```contract
use scheduleLocal, cancelLocal from "@exact/notifications"
routes nav:
  home "/" Home:
    trip "/trip" Trip
component App:
  view:
    main width="100%" height="100%":
      outlet
component Home:
  action specimen(id: string, title: string, count: number):
    scheduleLocal(id=id, title=title, group="field-trip", requestPermission=true)
    scheduleLocal(id="trip", title="Field trip", body=`Specimens: ${count}`, tapUrl=path("trip"), group="field-trip", groupSummary=true)
  action finish:
    cancelLocal(id="trip")
  view:
    column:
      button "Add a fern" press=specimen("fern", "Fern", 1)
      button "End the trip" press=finish
component Trip:
  view:
    text "Field trip"
```

The summary is a reminder with its own id, text and `tapUrl`. Post it again
when the group changes. It makes no sound beside a new reminder. The closed
bundle lists the titles of its reminders, and the summary's own text shows
when no other reminder is left. Removing or tapping the summary removes
[its whole group](https://developer.android.com/develop/ui/views/notifications/group).
Removing the last other reminder leaves the summary, so call `cancelLocal`
for both. Calls made while the permission request is open wait for its answer,
so pass `requestPermission=true` in the first call of a press.

Other hosts ignore `group` and `groupSummary`, so a summary is one more
reminder there. In an app that also ships for iOS, macOS or the web, post it
under `if page.platform == "android":`. A Linux app with a
collection cannot call `exactPage` beside `scheduleLocal`, so leave the summary
out there.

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
1.20 or later. Each click target works once and expires after seven days
or when the desktop clears the user runtime directory. The installed app
keeps up to 128 of the newest targets across exits. If an upgrade removed the
destination, the app launches at its start page. Without `tapUrl`, a click
[runs an action](#hear-a-reminder-tap) under the same rules. On exit, the app
withdraws reminders whose click does neither and all reminders from
uninstalled builds.

To dismiss a reminder on iOS, macOS, Android, Linux or Windows, import `cancelLocal`
from the same package and call `cancelLocal(id="review")`. It uses the same
grant and removes a reminder that waits or shows. On Android and Windows it also removes a
reminder that an earlier run of the app posted. On iOS and macOS it removes
a reminder from an earlier run if the reminder had a time or a path. Other
reminders belong to the window that posted them. On Linux it removes any reminder
that waits, and of those that show only the current session's.
An unknown or already withdrawn id has no effect. The app can reuse the id to
post again.

In `exact test`, put `prefer permission.notifications granted` or
`prefer permission.notifications denied` before the step that calls
`scheduleLocal`, `setAppBadge` or `clearAppBadge`. Put the preference above the
first test to set a default for the file. The `denied` preference fails
`scheduleLocal` and `setAppBadge` with `PermissionDenied`, while
`clearAppBadge` succeeds. You can also supply a reply with
`answer call "scheduleLocal" with null` or
`fail call "scheduleLocal" as unavailable times 1`. Without a preference
or a reply, the test fails when the app makes one of these calls.

#### NotificationEvent

Both handlers receive the same record. All six fields are strings.
`id`, `title` and `body` come from the reminder. An omitted body is empty.
For local reminders, `data` is the JSON string `"{}"`. Only a button sets
`action`, and only a text reply sets `reply`. Both are empty on display
and on an ordinary tap.

| Root attribute | Host | When the handler runs |
|---|---|---|
| [`notificationshow`](#hear-that-a-reminder-appeared) | Standalone iOS, macOS, web and `exact test` | A local reminder appears while the page is visible |
| [`notificationclick`](#hear-a-reminder-tap) | Standalone iOS, macOS, Android, Linux, Windows and web | The person activates a local reminder without a destination |
| [`pushmessage`](#register-for-push) | Standalone iOS with one window | A silent push or a push button reply arrives, even before a window opens |

#### Hear a reminder tap

On iOS, macOS, Android, Linux, Windows and the web, import `notificationclick` and [`NotificationEvent`](#notificationevent)
alongside `scheduleLocal`. Write `column notificationclick=receive` on the
root component's outermost node. The [clicks example](packages/notifications/tests/clicks/app.contract)
reads all six fields in `action receive(e: NotificationEvent)`.
A reminder with `tapUrl` opens that destination instead, and a tap on a push
does not run the action.

The app must call `scheduleLocal` and have the `notifications.deliver` grant.
On the web the page must still be open. The prebuilt iOS hosts cannot run
the action. A built Windows app hears clicks on its last 128 toasts.
A click brings a hidden window forward or starts the app after exit.
Development builds need the app to be running.

On Android a reminder with a handler stays available after the activity
finishes. A tap starts the app if needed and runs the action once the root
is ready. It counts as a user action. For the example above, tapping Visitor
gives `e.id` of `"gate"`, `e.title` of `"Visitor"` and `e.data` of `"{}"`.
The body defaults to an empty string, as do `action` and `reply` on Android.

On Linux a click presents the window, even a hidden one, and gives the
handler the same values. It counts as a user action, so the handler can
call `copyText`. The copy needs the focus. The handler waits up to one
second for the desktop to give it, then runs without copying. Install the Debian
package, with xdg-desktop-portal 1.20 or later, for a click to start the app
after exit. The action runs once the first page is up. A second click on
the same reminder, or one after seven days, runs nothing and logs one line.

In iOS, macOS, Linux and Windows apps, import `ReminderAction` from
`@exact/notifications` to add up to four buttons with distinct action IDs.
Write the list and its fields as literals so the system stores a bounded
set of button definitions.
The [reply example](packages/notifications/tests/replies/app.contract)
asks where a visitor found an item. The reply field has the label Reply and
the button beside it says Send on Windows.

```contract
action post:
  scheduleLocal(id="gate", title="Visitor", requestPermission=true, actions=[ReminderAction(action="reply", title="Reply", placeholder=some("Where did you find it?"), textInputButtonTitle=some("Send"))])
```

Read `e.action` and `e.reply` in the root handler. On iOS and macOS, and in
a built Windows app, a reply can open the app after it ends. Use
`textInputButtonTitle=none` to repeat the action title. For a button without a
field, write `placeholder=none` and `textInputButtonTitle=none`. A submit
title needs a field and cannot be blank. Omit `at`, `daily` and `tapUrl` when adding buttons.
`actions=none`, `actions=[]` and `actions=some([])` leave the reminder without buttons.

In `app.ts` and compiled code on iOS and Android, a scheduled reminder
can have both a destination and buttons. Bind `notificationclick` on the
root component to receive the action ID. The [Rust example](packages/notifications/tests/compiled/app.rs)
sets a daily reminder. Android buttons open the activity with an immutable
intent, so open a page to collect text. The web provider cannot receive
button responses or guarantee an alarm after the page closes.

A button on Linux has no text field, so `exact check` refuses a
`placeholder` there. Open a page with a field from the button instead.
A click on a button follows the rules of a click on the reminder: it
presents the window, starts an installed app after exit, and works once. The
[Linux guide](../docs/site/pages/platforms/linux.md#show-a-reminder) has an app
whose button sets the reminder again for an hour later.

#### Hear that a reminder appeared

On iOS, macOS and the web, an app can update itself when a reminder appears while
the person has the page in view. Import `notificationshow` and
[`NotificationEvent`](#notificationevent), and name an action of the root component on its outermost
node:

```contract
use scheduleLocal, notificationshow, NotificationEvent from "@exact/notifications"
component App:
  state latest = "No reminder yet"
  action remind:
    scheduleLocal(id="review", title="Read", body="Chapter 3", requestPermission=true)
  action arrived(e: NotificationEvent):
    latest = `${e.title}: ${e.body}`
  view:
    column notificationshow=arrived:
      text latest testId="latest"
      button "Notify" press=remind testId="remind"
```

`e.id`, `e.title` and `e.body` are what the app gave to `scheduleLocal`. The
body is empty if the app gave none. The other three strings are `e.action`
and `e.reply`, both empty on show, and `e.data`, the reminder’s data as JSON
or `"{}"` if it has none. On iOS and macOS, build a standalone app. The
action runs when the notification center chooses to present the reminder
in front. The system can still silence a banner. We verified a live banner on
the iOS simulator. On macOS we tested the adapter with a substitute notification
center because the test app lacked permission to show a banner.

On the web the action runs when the browser
[shows the notification](https://developer.mozilla.org/en-US/docs/Web/API/Notification/show_event)
and the page is visible. It does not run for a reminder that appears while the
page is hidden, for one that another page or an earlier load of this page
posted, or for a push, which [`pushEvents`](#web-push) reports. The person did not
press anything, so the action cannot do what a browser
[allows only after a press](https://developer.mozilla.org/en-US/docs/Web/Security/User_activation),
such as asking for permission.

`exact check` refuses `notificationshow` for Android, Linux and Windows.
There, to open a page when the person taps the reminder, pass
`tapUrl` to `scheduleLocal`.

`exact test` without a target also accepts `at`, and shows the reminder when
`clock` reaches that time:

```contract
test "a reminder in view":
  prefer permission.notifications granted
  tap "remind"
  clock +5000
  expect text "latest" == "Read: Chapter 3"
```

Put `prefer visibility-state hidden` before the `clock` step to test that a
hidden page stays as it was. A reminder without `at` appears at once. One with
`daily` does not appear in a test.

#### Show a number on the app's icon

`setAppBadge` puts a number on the app's icon, and `clearAppBadge` or a count
of zero takes it away. The two calls need the `notifications.deliver` grant and
no push setup.

```contract
use setAppBadge, clearAppBadge from "@exact/notifications"
component App:
  state due = 3
  action review:
    let left = due - 1
    due = left
    setAppBadge(count=left)
  action skip:
    due = 0
    clearAppBadge()
  view:
    column:
      button "Review" press=review disabled=(due == 0)
      button "Skip the rest" press=skip
```

| Host | What happens |
|---|---|
| iOS | The first call with a count above zero asks for permission to notify, so make it after a press. The system asks once for alerts, sounds and badges together. The number stays when the app ends. |
| macOS | The Dock shows the number while the app runs. No permission is needed. |
| Linux | A Contract action sets the number while the app runs, and no permission is needed. An [icon in the panel](../docs/site/pages/platforms/linux.md#put-an-icon-in-the-panel) asks for attention, carries a digit or, from 10, a dot, and adds the number to its title. The task bar of KDE Plasma and the docks that read the [launcher API](https://wiki.ubuntu.com/Unity/LauncherAPI), such as that of Ubuntu, show the number on an app that is installed with its desktop file. Elsewhere the call succeeds and nothing shows. |
| Windows | A Contract action sets the number on the taskbar button while the app runs. Above 99 the button shows `99+` and the screen reader description keeps the full count. Windows hides [overlays](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-itaskbarlist3-setoverlayicon) on small taskbar buttons. |
| Web | An installed app shows the number where the browser has the [Badging API](https://developer.mozilla.org/en-US/docs/Web/API/Navigator/setAppBadge#browser_compatibility): Chrome and Edge on macOS and Windows, and Safari on macOS and iOS. Safari on iOS needs permission to notify. Elsewhere, as in Firefox, a call from Contract does nothing, and one from `app.ts` fails with `Unavailable`. |

`exact check` refuses both calls on Android, where a launcher shows a
[badge for active notifications](https://developer.android.com/develop/ui/views/notifications/badges). An app that also ships there
makes them [on the other platforms only](#call-a-package-on-some-platforms-only).

A Linux app that makes either call has the
[limits of Linux reminders](#exactnotifications). For example, it cannot use
native views or network requests. To keep those, leave Linux out in the same way.

A refused permission fails the call with `PermissionDenied`. `app.ts` can catch
it and tell the page:

```ts
import { setAppBadge } from "@exact/notifications";

export async function showDue(count: number): Promise<{ shown: boolean }> {
  try {
    await setAppBadge({ count });
    return { shown: true };
  } catch {
    return { shown: false };
  }
}
```

A push can carry a number too, in `aps.badge`. The last one to arrive or to be
set is the one that shows, so after a push correct it with `setAppBadge` when
the app opens. `scheduleLocal` leaves the number as it is.

#### Register for push

With the same grant and configuration as `subscribePush()`, read
`pushSubscription()` at launch and refresh it when the app regains focus,
as in the permission example. A read never asks for permission. A missing
subscription yields `null`. If a read fails, retry before removing a token
from your server.

```contract
use pushSubscription, PushSubscription from "@exact/notifications"
component App:
  resource current = pushSubscription() as shape PushSubscription?
  view:
    text current?.provider ?? "No native provider"
```

On iOS the app asks APNs for a fresh token only if the system reports an
existing registration. On Android, reading a Firebase token can create one,
so the app records a successful `subscribePush()` and clears that record on
unsubscribe. Installations that predate this record need to subscribe once.
On the web the read checks the existing worker's subscription. It creates
neither a worker nor a subscription.

Add `notifications.push` to `grants`. On iOS, enable push on the app identifier
and use a matching provisioning profile. On Android, add Firebase, and on the
web, set the public key, as described below. Request registration from a button
press.

Each `subscribePush()` call answers once. To receive replacement tokens and
registration failures during the session, a [local iOS module](AUTHORING.md#ask-for-access)
can declare `requires notifications.push`.

In a standalone iOS app that calls `subscribePush`, a visible push requests a
banner, list entry, sound and badge even while the app is open. The system
applies the person's notification settings. To open a conversation on a tap,
send its app path beside `aps` in the APNs payload.

```json
{ "aps": { "alert": "New message" }, "navigate": "/conversations/c1" }
```

The host also reads `body.navigate`. A tap uses the same routes as an outside
link, including on a cold start. Without a path, a tap brings the app forward.

If the open conversation already displays incoming messages, set
`"quiet_push_when_shown": true` at the top level of `app.json`. The push stays
quiet only when the active window that receives the tap shows the same path
and query, including in a routed sheet or modal. A window with several
sessions or an unrelated controller over the route keeps the alert. Query
field order and the fragment make no difference. A trailing slash matters
because the router matches path segments. Use a path of at most 2048 bytes
without dot segments, even when percent encoded.

Enabling this setting requires routes and a call to `subscribePush()`.
For a [push on Android](#push-on-android), a repeated query
key always keeps the alert. On iOS the values of a repeated key must
match in order.
Leave it off or set it to `false` on other hosts. macOS refuses `true` because
this package does not register for push there.

```contract
use PushSubscription, subscribePush, unsubscribePush from "@exact/notifications"

source saveToken(token: string, provider: string, environment: string) -> bool:
  url "https://api.example.com/phones"
  method "POST"
  body json

component Alerts:
  state on = false persist
  mutation registered as shape PushSubscription then report
  mutation saved as shape bool
  action enable:
    on = true
    send registered = subscribePush()
  action disable:
    on = false
    unsubscribePush()
  action renew:
    if on:
      send registered = subscribePush()
  action report:
    match registered:
      case some(phone):
        send saved = saveToken(phone.token, phone.provider ?? "", phone.apnsEnvironment ?? "")
      case none:
        on = false
  task launch mount:
    after(1, renew)
  view:
    column:
      button "Enable alerts" press=enable
      button "Stop alerts" press=disable
      if (failure(registered)?.code ?? "") == "PermissionDenied":
        text "Notifications are off. Allow them in Settings."
```

A refused permission fails `subscribePush` with `PermissionDenied` on iOS,
Android and the web, whether the person refuses now or did so earlier. In
`exact test`, use
`fail call "subscribePush" as error "PermissionDenied" times 1` for that case.

Add the origin of your service to `grants`. A token can change, so this app
registers again at each launch while alerts are on. `provider` is `"apns"` on
iOS and `"fcm"` on Android, so your service knows which of them takes the
token.

On iOS, `token` is a hex string. The development build answers `sandbox` in
`apnsEnvironment` and a distribution build `production`.
Unregistering applies to the app on this device. Remove the token
from your server when the user opts out. The OS delivers visible alerts.
See [Registering your app with APNs](https://developer.apple.com/documentation/usernotifications/registering-your-app-with-apns).

For [background updates on iOS](https://developer.apple.com/documentation/usernotifications/pushing-background-updates-to-your-app),
add the grant and mode to `app.json` and rebuild the app.

```json
{
  "grants": ["notifications.push"],
  "host": {"ios": {"backgroundModes": ["remote-notification"]}}
}
```

A Swift module using `CKSyncEngine` needs only these entries alongside its
CloudKit settings. To run a Contract action in a standalone iOS app with a
single window, bind `pushmessage` on the outermost node of the root component.
A local collection can wake for [incoming calls](#keep-a-local-call-history)
through the Swift transport. It cannot run `pushmessage` because the
collection host cannot track the action’s HTTP requests before a window opens.

```contract
use pushmessage, PushMessage from "@exact/notifications"

component App:
  state seen = ""
  action receive(e: PushMessage):
    seen = seen + e.data
  view:
    column pushmessage=receive:
      text seen
```

Register with `subscribePush()` as above. Send a background push to the
device token with `apns-push-type: background` and `apns-priority: 5`.
Omit the alert, badge and sound.

```json
{"aps":{"content-available":1},"data":{"visitor":"arrived"}}
```

`e.data` is the JSON text of `data`, here `{"visitor":"arrived"}`. A missing
value gives the text `null`. For a silent push, `e.action` is empty. The action
runs without user activation. If iOS starts the app in the background,
the first window takes over the same session and shows the updated state.

Use a declared HTTP source to send a request before the window opens. The
[example app](packages/notifications/tests/wake/app.contract) queues a POST
to a local server for each delivery. Exact waits up to 25 seconds for the
push action's sends, including time in the queue and any sends that start
in `then` or `on failed`. All share the original deadline. At the deadline
Exact reports failure to iOS and keeps changes already made. A late reply
can still update the session. Keep sends to `app.ts` in a window action
because the worker starts with the window.
Delivery is best effort, so refresh when the app opens too.

#### Exchange a native token for an Expo push token

For [Expo Push Service](https://github.com/expo/expo/blob/main/packages/expo-notifications/src/getExpoPushTokenAsync.ts),
configure the project's push credentials. In `app.ts`, pass the subscription's
`provider`, `token` and `apnsEnvironment ?? ""`, a stable installation UUID,
the built app's bundle ID or Android package name and the EAS project UUID.
Use the returned token with your server. Repeat the exchange after a native
token change and retry transient failures when connected. Web Push uses a
different subscription.

```ts
import { fetch } from "exact:http"

export const grants = "net.fetch https://exp.host\ncrypto.random"

export function installation(): string {
  return crypto.randomUUID()
}

export function exchange(provider: string, token: string, environment: string,
                         deviceId: string, appId: string, projectId: string): string {
  if ((provider !== "apns" && provider !== "fcm") || !token || !deviceId) {
    throw new Error("A native subscription and an installation ID are required")
  }
  const reply = fetch("https://exp.host/--/api/v2/push/getExpoPushToken", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({
      type: provider, deviceToken: token, deviceId: deviceId.toLowerCase(),
      development: provider === "apns" && environment === "sandbox", appId, projectId
    })
  })
  if (reply.status < 200 || reply.status >= 300) throw new Error("Registration failed")
  const value = JSON.parse(new TextDecoder().decode(new Uint8Array(reply.body))).data?.expoPushToken
  if (typeof value !== "string" || !value) throw new Error("Missing push token")
  return value
}
```

Create the UUID once per installation. In the root component, run `create`
before the first exchange and wait for `deviceId` to be set. Keep it across
token changes.

```contract
  state deviceId = "" persist
  mutation created as shape string then remember
  action remember:
    deviceId = created ?? ""
  action create:
    if deviceId == "":
      send created = installation()
```

#### Answer a push from its buttons

On iOS and Android a push can carry buttons, such as Accept and Refuse, that
answer without opening the app. A press sends one POST from native code, also
with the app closed. Declare the address, login and buttons in `app.json`.

```json
"notification_actions": {
  "swap": {
    "url": "https://api.example.com/swaps/answer",
    "headers": [{ "name": "authorization", "value": "Bearer {secret:session}" }],
    "buttons": [
      { "id": "accept", "title": "Accept" },
      { "id": "refuse", "title": "Refuse" }
    ],
    "unconfirmed": "Your answer is not confirmed. Open the request to check."
  }
}
```

`{secret:session}` stands for the text that `app.ts`
[keeps with `exact:secrets`](../docs/site/pages/typescript.md#keep-a-secret)
under that name. Write the token alone at sign-in and remove it at sign-out.
The build refuses a name without a plain `secret.keep` grant. The app needs
routes and a call of `subscribePush()`.

The web cannot load `exact:secrets`, so an app that shares `app.ts` with a web build
sends no login. Leave `headers` out, and let `answer` be a token that your service
made for this person and this request, works once and expires soon.

The push names the row in `category`. `answer` is text of at most a few hundred
bytes that tells your service what the person answers, such as the ID of a
request. On iOS:

```json
{
  "aps": {
    "alert": { "title": "Swap request", "body": "Friday 15 January, night" },
    "category": "swap", "badge": 3
  },
  "navigate": "/requests/17",
  "answer": "17"
}
```

On Android, send a message that carries only `data`. With a `notification`
part, Android shows the message itself, without buttons, unless the app is open.
`priority` wakes a sleeping phone, and `tag` names the request:

```json
{
  "message": {
    "token": "<token>",
    "data": {
      "title": "Swap request", "body": "Friday 15 January, night", "tag": "swap-17",
      "category": "swap", "navigate": "/requests/17", "answer": "17"
    },
    "android": { "priority": "high" }
  }
}
```

A press on Accept sends `{"action": "accept", "answer": "17"}` as JSON to `url`.
A push cannot change the address. The request has no cookies, follows no
redirect and ends after 8 seconds, or 6 on Android. A locked phone must be
unlocked first. Before Android 12, a press on a locked phone sends nothing. It
asks for the unlock and opens `navigate`, and the buttons stay on the
notification.

| The service answers | The person sees |
| --- | --- |
| A status from 200 to 299 or 400 to 499 with `{"title": "Accepted", "body": "Friday night is yours."}` | A notification with that text. Without `title` it keeps the title of the push. |
| 204 | Nothing more. |
| Anything else, or nothing in time | `unconfirmed`, without buttons. |

`unconfirmed` also shows when no login is stored, and then nothing is sent. After a lost
reply the service may have stored the answer, so do not write that it was not
sent. The host does not try again. A tap on either notification opens `navigate`.

In a standalone iOS app with one window, you can also update the app
before the window opens. Use the [background push settings](#register-for-push)
and add the following binding to the root of the
[two-button example](packages/notifications/tests/push-answer/app.contract).

```contract
use pushmessage, PushMessage, PushSubscription, subscribePush from "@exact/notifications"

component App:
  state lastAnswer = ""
  action receive(e: PushMessage):
    lastAnswer = e.action + e.data
  view:
    main pushmessage=receive width="100%" height="100%":
      text lastAnswer
      outlet
```

For Accept, `e.action` is `accept`. Send the reply as UTF-8 JSON. The field
`e.data` holds the reply, including any extra fields such as the request ID, or the text
`null` for 204. A refusal with a message also reaches the action. Use the
reply to decide what changed. When the notice says `unconfirmed`, no
action runs. The 25 seconds start at the press and include the native POST.
If iOS ends the background task sooner, Exact stops waiting and keeps
changes already made. Rebuild apps that used the data-only `PushMessage`
before publishing an update that requires `action`.

Your service has four things to do:

- Check that the signed-in person may give this action on this request. Another
  person can have signed in on the phone since the push arrived.
- Treat the same answer sent again as the first one, and give the same reply.
- Refuse a different answer to a request that is already answered, with a text
  that says so.
- Tell the person's other devices. Send them a push with the same
  [`apns-collapse-id`](https://developer.apple.com/documentation/usernotifications/sending-notification-requests-to-apns),
  the new `badge`, `"interruption-level": "passive"`, and no `sound` or `category`. It
  replaces the request with a quiet notice. On Android, send `data` with the same `tag`,
  no `category`, and a `channelId` whose `importance` is `low`. Neither service promises
  delivery, so the app also needs to show the current state when it opens.

Apple and Google can read a push, so keep private details out of `answer`. On Android,
[`pushEvents`](#push-on-android) leaves `answer` out of the `data` that app code reads.
Other hosts show no buttons, and `exact check` warns for them. Send `category` and
`answer` only to iOS and Android. Titles are fixed text and do not follow the app's
translations.

#### Push on Android

Messages arrive through [Firebase Cloud Messaging](https://firebase.google.com/docs/cloud-messaging),
on phones with Google Play services. Add the app to a Firebase project under
its package name, which is `host.android.applicationId` or `app.id`. Save the
`google-services.json` that Firebase gives you beside `app.json`, and explain
`android.permission.POST_NOTIFICATIONS` under `permissions`. The build needs
Gradle on `PATH` and downloads Firebase once. It links Firebase only if the
app calls `subscribePush` or `unsubscribePush`, reads `pushSubscription` or listens to `pushEvents`.

`subscribePush()` asks for permission if needed and returns the registration
token of this phone. Firebase can
[replace it](https://firebase.google.com/docs/cloud-messaging/manage-tokens),
and the next call returns the new one. `unsubscribePush()` deletes it. If Firebase
reports a failure while fetching or deleting a token, the call fails with
`Unavailable`. For a known error, the message suggests what to do, such as
trying again later or checking `google-services.json`. The `ExactPush` log
shows the exception types and any recognized error code. It omits Firebase
messages because they can contain credentials.

Send messages with the [HTTP v1 API](https://firebase.google.com/docs/cloud-messaging/send/v1-api):

```json
{
  "message": {
    "token": "<token>",
    "notification": { "title": "Fire", "body": "House 12" },
    "data": { "navigate": "/alarms/12" },
    "android": { "priority": "high", "notification": { "channel_id": "urgencies", "tag": "house-12" } }
  }
}
```

By default the message shows whether the app is open, in the background or closed.
With `"quiet_push_when_shown": true` in `app.json`, the example stays quiet
when the focused launcher activity shows `/alarms/12`. The path and query in
`data.navigate` must match the displayed route. A routed sheet shows its
own route. A dialog, a popover or a sheet without a route keeps the alert
for the page underneath.

Android reads `+` as a space in the query, treats `?flag` as `?flag=` and
skips empty pairs. A repeated key, an invalid escape or invalid UTF-8 keeps
the alert. So does a different alarm, a `notfound` page or a window that
cannot confirm the route within one second.

The setting also covers a message that carries its `title` and `body` in
`data`. It has no effect on a message with a `notification` that arrives while
the app is in the background or closed: Android shows that one itself, and the
app never sees it. `pushEvents` still gives an event for a message that the
setting keeps quiet.

`channel_id` names a channel that `app.json` declares. Without one, or with one
that `app.json` lacks, the message shows on the channel `default`. A tap opens
the route in `navigate`, as `tapUrl` does for a reminder. A message replaces an
earlier one with the same `tag`. Its small icon is
`host.android.notificationIcon`. Without that setting it is your app icon, drawn
in one color, or a bell while the app is open. Android delivers nothing to an app that the
person stopped in Settings, until they open it.

A message without `notification` can also show: put `title`, `body`,
`channelId`, `tag` and `navigate` in `data`. Without a title and a body it
shows nothing.

An open app hears of each message through `pushEvents`, so it can read the new
data at once:

```contract
use PushEvent, pushEvents from "@exact/notifications"

type Alarm = { id: string, house: string }

source openAlarms() -> Alarm[]:
  url "https://api.example.com/alarms"

component Alarms:
  resource alarms = openAlarms() as shape Alarm[] else empty()
  resource arrived = pushEvents() as shape PushEvent
  task heard when current(arrived) key=arrived.data:
    after(1, reload)
  action reload:
    refresh alarms
  view:
    scroll width="100%" height="100%":
      column:
        for alarm in alarms key=alarm.id:
          text alarm.house
```

The event has the fields that [Web Push](#web-push) lists. `kind` is always
`push`, `navigate` is a path, and `data` is the message's `data` as JSON text.
The task runs when `data` changes, so give each message something of its own
there, such as an id or the time. A message that shows nothing also gives an
event. A tap gives none: it opens its route. Android shows a message with a
`notification` by itself while the app is in the background and tells the app
nothing, so also read the new data when `page.visibilityState` becomes
`"visible"`.

#### Web Push

Set `config["@exact/notifications"]["web.vapidPublicKey"]` in `app.json`
to your sender's public VAPID key, an uncompressed 65-byte P-256 point
encoded as base64url without padding. Keep the private key on the server.

Serve the app over HTTPS. If you set a Content Security Policy, allow
`worker-src 'self'`. Push registration and reminders with a path use
`exact-pkg/notifications/push-worker.js`. The worker's scope is that
directory, leaving the page's own worker in place.

`subscribePush()` requests permission if needed. A refusal gives
`PermissionDenied` and a browser without Web Push gives `Unavailable`.
Send `token` to your server over HTTPS. It holds the browser's
[subscription](https://developer.mozilla.org/en-US/docs/Web/API/PushManager/subscribe)
as JSON with an endpoint and keys. The web leaves `apnsEnvironment` and
`provider` empty.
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

### `@exact/passkeys`

Create a passkey for an account on your server, and sign in with it.
Standalone iOS, macOS and Android apps and the web can create and use passkeys.
[Apple Watch](#apple-watch) can check device security and passkey support.

For iOS and macOS, set `passkeys.rpId` to the domain that the passkeys belong
to. WebAuthn calls it the relying party ID. Android and the web need no
setting.

```json
{
  "app": { "id": "com.example.notes", "name": "Notes" },
  "packages": ["@exact/passkeys"],
  "grants": ["passkeys"],
  "config": { "@exact/passkeys": { "passkeys.rpId": "example.com" } }
}
```

| Operation | Options | Result | Grants |
|---|---|---|---|
| `create` | `options: string` | `PasskeyResult` | `passkeys` |
| `get` | `options: string`, `preferImmediatelyAvailableCredentials?: bool` | `PasskeyResult` | `passkeys` |
| `isSupported` | none | `bool` | `passkeys` |
| `getClientCapabilities` | `options?: string` | `PasskeyCapabilities` | `passkeys` |
| `signalCurrentUserDetails` | `rpId: string`, `userId: string`, `name: string`, `displayName?: string` | `PasskeyUpdate` | `passkeys` |

Call `getClientCapabilities()` without a press. Each absent field means
unknown. Keep sign-in available when a fact is unknown.

- On the web, `userVerifyingPlatformAuthenticator` says whether a built-in
  authenticator can verify the user.
- On Android, `deviceSecure` reports a secure screen lock. On iOS and
  macOS it reports whether the system can authenticate the device owner.
  Neither tells you whether the account has a passkey.
- Pass the server's request options to let Android 14 or later prepare a
  request without a sheet. In the [account example](packages/passkeys/tests/account/app.contract),
  `send capabilities = getClientCapabilities(options=known.options)`
  does this. Android does not report whether a provider is configured, so
  `providerConfigured` stays unknown. `preparationError` carries the recognized
  error type, such as `android.credentials.GetCredentialException.TYPE_NO_CREDENTIAL`.

After a signed-in user changes their login on your server, call
`signalCurrentUserDetails` from Contract or TypeScript. Use the same
`rpId` and base64url `userId` as at registration. On Android 14 and later
and on the web, include both names as in the
[account update example](packages/passkeys/tests/details/app.contract).
On iOS and macOS 26 and later, omit `displayName`. The system accepts only
the login name. `exact check <host>` refuses a call whose source shows the
wrong names: a `displayName` written as text on iOS and macOS, or one left
out or written as `none` (`undefined` in TypeScript) on Android and the web.
It accepts a variable or a spread, and the host then answers `"unknown"` if
it cannot send those names.

`status` is `"submitted"` when the system accepted the signal. Each password
manager decides whether to apply it. A blank `rpId` or a malformed `userId`
answers `"refused"` in an app. An unavailable API answers `"unknown"`. When
the system or browser rejects an update, Android answers `"unknown"` and the
others answer `"refused"`. On Android this call links the Play services
provider through Gradle.

A WebAuthn library on your server makes the `options` and checks the
answer. Both travel as the JSON text that
[WebAuthn defines](https://www.w3.org/TR/webauthn-3/#sctn-parseCreationOptionsFromJSON),
so the library needs no changes for Exact. Pass its creation options to
`create` and its request options to `get`. The challenge in them must come
from the server, which accepts it once. A challenge made in the app proves
nothing.

For a first attempt that skips discovery on other devices, use
`get(options=known.options, preferImmediatelyAvailableCredentials=true)`.
The system can still show a sheet. Omit the preference to offer all options.
Immediate sign-in needs iOS 16, macOS 13, Android 14 or a browser reporting
`immediateGet` (Chrome 149). It answers `"unsupported"` where unavailable.
A page asks the browser for `immediateGet` when it opens, and a press before
the browser has replied also answers `"unsupported"`.
On the web, leave `allowCredentials` empty. Chrome declines immediate
requests with an allowlist or in a private window. On Android, the build
uses Gradle to link AndroidX Credentials for this option.

`PasskeyResult` is `{ status, credential?, prf?, failure?, message? }`. Send
`credential` to the server when `status` is `"completed"`.

| `status` | Meaning |
|---|---|
| `"completed"` | `credential` holds the response for the server. |
| `"cancelled"` | The person closed the sheet. Apple's systems and browsers also answer this when the device has no passkey for the account. |
| `"missing"` | Android found no credential for this request. A later attempt can offer one from another device. |
| `"interrupted"` | Android interrupted the request. Offer to try again with fresh options. |
| `"unknown"` | The platform gave no more specific outcome that the app can act on. |
| `"exists"` | A passkey in `excludeCredentials` is already on this device. Before iOS 17.4 the system does not check this list. |
| `"unsupported"` | This app or device cannot make a passkey that fits the options. |
| `"refused"` | The system refused the app, most often because the domain does not name it, or the browser refused the page's domain. |

For diagnostics, read `failure.code` when present. It is a string on all
hosts. Android supplies an exception type such as
`android.credentials.GetCredentialException.TYPE_INTERRUPTED`, Apple
supplies a decimal code such as `"1001"` and the browser supplies a name
such as `"NotAllowedError"`. A cancellation code alone cannot tell you
whether the person dismissed a sheet. The [account example](packages/passkeys/tests/account/app.contract)
reads both fields. The package drops unrecognized exception names and
leaves `message` empty because provider text can identify the account.

These outcomes are replies, so the mutation succeeds. Options that the
package cannot read fail the call. In Contract, the code is
`invalidArgument` on iOS, macOS and the web, and `error` on Android.

`create` and `get` need a press and can show the system's sheet. Load the
options before the press, so that the button can pass them on. Load new ones
after each attempt.

```contract
use get, PasskeyResult from "@exact/passkeys"

type Challenge = { options: string }

type Session = { name: string }

source signInOptions() -> Challenge:
  url "https://example.com/passkeys/options"

source signIn(credential: string) -> Session:
  url "https://example.com/session"
  method "POST"
  body json

component App:
  resource challenge = signInOptions() as shape Challenge else empty()
  mutation signed as shape PasskeyResult then finish
  mutation session as shape Session
  derive credential = match signed { case some(s) => s.credential ?? "", case none => "" }
  action enter:
    send signed = get(options=challenge.options)
  action finish:
    refresh challenge
    if credential != "":
      send session = signIn(credential)
  view:
    column:
      button "Sign in with a passkey" press=enter disabled=(challenge.options == "")
      if failed(signed) || failed(session):
        text "Could not sign in. Try again." role="status"
      text (match session { case some(s) => `Hello, ${s.name}`, case none => "" })
```

Here the server answers `{"options": "…"}` with the library's options as
JSON text in the string. It receives `{"credential": "…"}` and parses that
string before it calls the library.

To run TypeScript on both sides of the press, see the
[signing example](packages/passkeys/tests/signing/app.contract) and its
[app.ts](packages/passkeys/tests/signing/app.ts).

1. Load a fresh challenge from the server. A resource calls `prepare` in
   TypeScript to build the request options. Enable the button when the
   options are ready.
2. Call `get` directly in the button's Contract action. For registration,
   use `create` with creation options. A TypeScript callback cannot carry
   the press into either operation.
3. In the mutation's `then` action, check for `completed` and pass
   `credential` to TypeScript. The example reads the credential ID and
   sends the original response to the server for verification. Keep
   `prf` on the device.
4. For another assertion, prepare the next challenge and wait for another
   press. If signing, reading the assertion or verification fails, the
   example requests a fresh challenge. Signing stays disabled until a
   different challenge is ready.

In an app, options need `rp.id` for `create` and `rpId` for `get`, because an
app has no page address to take them from. Apple's passkeys use ES256 (`-7`).
The package does not use security keys on iOS and macOS, so `create` answers
`"unsupported"` for `authenticatorAttachment: "cross-platform"` or when
`pubKeyCredParams` leaves out ES256. On Android and the web, the password
manager or the browser decides which authenticators it offers.

#### Derive a secret from a passkey

Add the WebAuthn
[`prf` extension](https://www.w3.org/TR/webauthn-3/#prf-extension) to the
options to derive 32 bytes that only this passkey can produce, such as a key
that encrypts the person's notes. This needs iOS 18, macOS 15, or a browser
or Android password manager that [supports `prf`](https://developer.mozilla.org/en-US/docs/Web/API/Web_Authentication_API/WebAuthn_extensions#browser_compatibility).

```json
{ "extensions": { "prf": { "eval": { "first": "bm90ZXMta2V5LXYx" } } } }
```

`result.prf` is `{ enabled, first?, second? }`. `enabled` is false when the
system, browser, password manager or passkey cannot derive values. `first` and
`second` are base64url. They stand beside `credential` and not inside it, because
`credential` goes to your server and the derived values must not
([WebAuthn 10.1.4](https://www.w3.org/TR/webauthn-3/#prf-extension)). Some
devices derive values only in `get`, so call it if `create` answers `enabled`
without `first`. `evalByCredential` works in `get`, for credentials that
`allowCredentials` names. Do not log the values or keep them outside
[`secret.keep`](../contract/reference/APP-JSON.md#grant-lines).

#### Connect your domain

The web needs no file. Serve the app over HTTPS from the domain in `rp.id`, or
from a subdomain of it, so that a passkey made in the iOS app also works on
the site. For development, open the page at `localhost` and use `localhost` as
the ID, because an IP address cannot own passkeys. `isSupported` answers false
before Chrome 129, Firefox 119 and Safari 18.4, and on any other page without
HTTPS.

For iOS and macOS, serve this file at
`https://example.com/.well-known/apple-app-site-association` with your team
and app ID.

```json
{ "webcredentials": { "apps": ["A1B2C3D4E5.com.example.notes"] } }
```

Enable
[Associated Domains](https://developer.apple.com/documentation/xcode/supporting-associated-domains)
for the app ID. The iOS and macOS builds write `webcredentials:example.com`
into the app's entitlements. Changing `passkeys.rpId` needs a new build.

Try `create` and `get` in an app signed by your team. The file names an app
by its team, which a Simulator build does not have, so the Simulator answers
`"refused"`.

A Mac app needs a provisioning profile that allows its app ID and Associated
Domains. For a direct release, the profile must also include the certificate
that `--sign-identity` names. Exact checks the profile, embeds it and signs the
app:

```sh
exact build macos --release --profile direct \
  --sign-identity "Developer ID Application: Example (TEAMID)" \
  --provisioning-profile Notes.provisionprofile
```

To sign externally, run `exact build macos --unsigned`, embed the profile and
sign with the entitlements file that the build writes beside the app. Without
the entitlement, as in `exact dev macos`, `isSupported` answers false and
`create` and `get` answer `"unsupported"`.

For Android, serve this file at
`https://example.com/.well-known/assetlinks.json` with your app ID and the
[SHA-256 fingerprint](https://developer.android.com/training/app-links/configure-assetlinks#declare-website)
of the certificate that signs the app. For an app from Google Play, that is
the app signing key in the Play Console. Add the fingerprint of your debug
key to try a development build. If Android cannot match the app with this
file, the answer is `"refused"` and `message` says that the request cannot be
validated.

```json
[{
  "relation": ["delegate_permission/common.get_login_creds"],
  "target": {
    "namespace": "android_app",
    "package_name": "com.example.notes",
    "sha256_cert_fingerprints": ["14:6D:E9:…:44:E5"]
  }
}]
```

An answer from Android names the app and not your site as its origin. Let the
server also accept `android:apk-key-hash:` followed by
[the 32 bytes of the same fingerprint in base64url, without padding](https://developer.android.com/identity/passkeys/create-passkeys#verify).

Android needs version 14 or later and a password manager that keeps passkeys.
Before Android 14, `isSupported` answers false and `create` and `get` answer
`"unsupported"`. `create` also answers that without a password manager.

### `@exact/pencil`

Use a standalone iOS app without collections or Canvas drawers in `data/`.
Add `"@exact/pencil"` to `packages` in `app.json`.
Place one `pencil-interaction` beside the drawing surface on the active
screen. UIKit delivers gestures while the view is visible. The Pencil
doesn't have to touch that view. Keep tool buttons available for people
without a compatible Pencil.

```contract
use pencil-interaction, PencilGesture from "@exact/pencil"

component App:
  state tool = "pen"
  action choose(gesture: PencilGesture):
    if gesture.phase == "ended" && gesture.preferredAction == "switchEraser":
      tool = tool == "pen" ? "eraser" : "pen"
  view:
    column:
      pencil-interaction doubleTap=choose squeeze=choose width=1 height=1
      text tool
```

A double tap reports `ended`. Apple Pencil Pro squeeze requires iPadOS
17.5 or later. It can report `began`, `changed`, `ended` and `cancelled`,
or just `ended` for a discrete squeeze. Act on `ended` to switch tools once.

`preferredAction` reads the current [UIKit preference](https://developer.apple.com/documentation/uikit/uipencilinteraction)
for that gesture. Handle `switchEraser`, `switchPrevious`, `showColorPalette`,
`showInkAttributes` or `showContextualPalette` as appropriate for your tools.
A contextual palette can offer undo and redo. Leave `ignore` and
`runSystemShortcut` to the system.

### `@exact/photos`

Use `pickMedia` on the web or in a standalone iOS, macOS or Android app
without collections. Add `"@exact/photos"` to `packages` in `app.json`. The app
receives only the files a person selects. To find a photo before the person
chooses one, a standalone iOS or Android app can
[search the library](#find-a-photo-by-its-capture-time). `exact check` refuses
that on the web and macOS, and every call on the other native targets.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `pickMedia` | none | `PhotoAsset[64]` | none |
| `queryLibrary` | `takenAfter?: number, takenBefore?: number, limit?: number` | `PhotoLibrary` | `photos.library` |
| `openPhoto` | `id: string` | `PhotoAsset` | `photos.library` |

`PhotoAsset` is `{ id: string, kind: string, path: string? }`, where `kind` is `"image"`
or `"video"`. `pickMedia` opens the system picker and needs no grant. Call
it from an action that a person starts. Closing the picker without choosing
a file fails the call with `Cancelled`.

On iOS and Android, the [picker example](packages/photos/tests/choose)
displays a selected image with `image(picked.id)`. The ID names a
temporary copy under `app:/tmp/` for this session. Copy the file before the
session ends if the app needs to keep it. A selection can contain up to 16
items of up to 50 MiB each. `image(...)` displays files up to 16 MiB.
If Android has no system photo picker, a gallery can return a single
MediaStore item. Without either, the call fails with `Unavailable`.

On iOS and macOS, photos come back in selection order even when the
first photo finishes downloading last. Each `path` names a copy under
`app:/tmp/picked/` until the session ends or the app releases the file.
On Android and the web, `path` is `none`. The web adapter supplies an
`objectUrl` for the file.

#### Find a photo by its capture time

`queryLibrary` lists photos of the person's library, newest first, without
reading their files. The app compares the times and opens only the photo it
wants. An app that only calls `pickMedia` asks for none of this.

```json
{
  "app": { "id": "com.example.readings", "name": "Readings" },
  "packages": ["@exact/photos"],
  "grants": ["photos.library"],
  "apple": { "permissions": { "NSPhotoLibraryUsageDescription": "Finds the photo you took with a reading." } },
  "permissions": { "android.permission.READ_MEDIA_IMAGES": "Finds the photo you took with a reading." }
}
```

`takenAfter` and `takenBefore` are epoch milliseconds. A photo taken exactly
at `takenAfter` matches, and one taken exactly at `takenBefore` does not.
`limit` is from 1 to 500, and 50 without it.

`PhotoLibrary` has a `status` and a list `photos: LibraryPhoto[500]`.
Each photo is `{ id, takenAt? }`.
`takenAt` is the capture time in epoch milliseconds, or `none` if the library
has no time for the photo. With either bound, photos without a time do not
match. Without bounds, Android lists them last.

| `status` | Meaning |
|---|---|
| `"granted"` | The app can read every photo. An empty `photos` means that none matches. |
| `"limited"` | The person shared some photos, and `photos` holds only those that match. |
| `"denied"` | The person or a device setting refused. |
| `"prompt"` | Android could not ask. Call again from a button. |

The first call asks for access. iOS can ask when the app opens, and Android
only after a press. Later calls use the person's choice. With `"limited"`,
iOS offers to share more photos once each time the app starts. On Android the
person changes the selection in the system settings.

`openPhoto(id=...)` copies one photo for this session and answers with a
`PhotoAsset`, as `pickMedia` does. Show it with `image(photo.id)`. On iOS the
photo can come from iCloud, so the call can take a while. The copy keeps the
photo's location on iOS. By default, Android
[removes it](https://developer.android.com/training/data-storage/shared/media#media-location-permission).
Use an `id` only on the device that gave it.

`openPhoto` opens JPEG, PNG, WebP, HEIC, HEIF and GIF files of up to 50 MiB,
and `image(...)` displays files up to 16 MiB. The call can fail with these
codes:

| Code | Meaning |
|---|---|
| `NotFound` | The photo was deleted or is no longer shared. |
| `PermissionDenied` | The app has no access. |
| `Unsupported` | The file has another format or is empty. |
| `TooLarge` | The file is larger than 50 MiB. |
| `Unavailable` | iOS could not reach iCloud, or too many reads are waiting on Android. |

```contract
use queryLibrary, openPhoto, PhotoLibrary, PhotoAsset from "@exact/photos"
component App:
  state reading = 1766750400000
  mutation library as shape PhotoLibrary
  mutation photo as shape PhotoAsset
  derive near = match library { case some(l) => l.photos, case none => [] }
  derive access = match library { case some(l) => l.status, case none => "waiting" }
  action find:
    send library = queryLibrary(takenAfter=reading - 300000, takenBefore=reading + 300000, limit=10)
  action open(id: string):
    send photo = openPhoto(id=id)
  view:
    column:
      button "Find photos" press=find disabled=pending(library)
      if access == "denied":
        text "Allow photos for this app in Settings"
      for item in near key=item.id:
        button "Open" press=open(item.id)
      match photo:
        some(file):
          image(file.id, width=168, height=149, object-fit="contain", alt="The photo taken with the reading")
        none:
          text "No photo open"
```

The [complete example](packages/photos/tests/find) has scenario tests for
limited access and a refusal.

**Scan a photographed page on macOS or iOS.** Run `exact module install scanner`.
Add both packages and the grant to `app.json`.

```json
{
  "app": {"name": "Reader", "id": "dev.exact.reader"},
  "packages": ["local/scanner", "@exact/photos"],
  "grants": ["fs.read app:/tmp"]
}
```

Add these lines under `module:` in `modules/scanner/module.contract`.

```contract
  requires fs.read
  async recognizePage(path: string) -> string[]
```

Append this operation to `modules/scanner/apple/Provider.swift`. It reads the
file and passes its bytes to `recognizeText`.

```swift
extension ScannerModule {
  func recognizePage(context call: CallContext, args: LocalScanner_RecognizePageArgs) async throws
    -> [String]
  {
    let bytes = try await context.readFile(args.path, for: call)
    return try await recognizeText(context: call, args: .init(image: Array(bytes)))
  }
}
```

This button opens the picker in the requesting window. A list refresh
leaves it open. Closing the window cancels the call. Choose a photo first
to scan it without exporting it or granting access to the library.

```contract
use pickMedia, PhotoAsset from "@exact/photos"
use recognizePage from "local/scanner"

component App:
  mutation pages as shape PhotoAsset[]
  mutation lines as shape string[]
  action choose:
    send pages = pickMedia()
  action scan(path: string):
    send lines = recognizePage(path=path)
  view:
    column:
      button "Choose a page" press=choose
      match pages:
        some(items):
          for page in items.slice(0, 1) key=page.id:
            if page.kind == "image":
              match page.path:
                some(file):
                  button "Scan" press=scan(file)
                none:
                  text "No local copy"
        none:
          text "Choose a photo"
      match lines:
        some(words):
          text words.slice(0, 500).join(" ")
        none:
          text "No text yet"
```

For early cleanup, see [how to release a picked file](AUTHORING.md#read-a-picked-file-in-place).

On iOS, `accept="image/*"` alone opens the photo picker. If the images are in
Files, add an extension to the list, as in
`input type="file" accept="image/*, .png" multiple change=picked aria-label="Choose images"`.
The document picker passes the selected files to
`action picked(files: Picked[])`. To respond when a person cancels the
picker, add `cancel=stop` to the input and declare `action stop` without
parameters.

### `@exact/sensors`

Add `"@exact/sensors"` to `packages` in `app.json` for a standalone iOS or
Android app without collections. On iOS, omit Canvas drawers in `data/` and
build with Xcode 27.1 or later.

Mount the component that reads `hingeChanges()` while the page is visible.
It gets the current reading and then the latest change each frame. The last
reader to leave stops observation. For a component that stays mounted, use
`when` on the resource to stop reading while the page is hidden. While the
app is in the background, the page keeps its last reading.

```contract
use hingeChanges, HingeState from "@exact/sensors"

component Page:
  resource hinge = hingeChanges() as shape HingeState
  derive degrees = match hinge.angle { case some(a) => a, case none => 0 }
  view:
    text "Page" translate=`${degrees}px 0px`
```

`angle` is in degrees. On iOS 27.1 and later, `status` is the system's
`closed`, `partiallyOpen`, `fullyOpen` or `unknown`. On Android 11 and later,
the sensor reports only the angle. Zero means `closed`, 180 or more means
`fullyOpen` and an angle between them means `partiallyOpen`. When the hinge
is unavailable, including on older systems, `status` is `"none"` and
`angle` is absent.

Use `exactViewport()` and the viewport segments for layout. In a hostless
test, `fold 100` followed by `fold 120` turns the page without changing the
split. Before the first `fold`, the test has no hinge.

### `@exact/shader`

`shader` draws one WGSL fragment shader in a `canvas` on the web, Android
and in standalone iOS and macOS builds without signed updates.
Other targets refuse the package by name. It needs no grant. The
[shader recipe](../contract/reference/docs/recipes/gpu-shader.md) has a complete
app, the uniforms and what each argument accepts.

```contract
use shader, ShaderState from "@exact/shader"

component App:
  resource fx = exactSurface("fog") as shape ShaderState
  view:
    column:
      canvas id="fog" surface=shader(src="assets/fog.wgsl", renderScale=0.5) width="100%" height=240 aria-hidden=true
      text fx.error
```

`ShaderState` is `{ ready: bool, error: string }`. `ready` is true once the canvas
has drawn, and `error` says why it cannot.

### `@exact/sign-in`

Sign in with Apple on iOS, macOS or the web. Sign in with Google on
iOS, macOS, Android or the web. `exact check` refuses each operation on the other
hosts. Both return an identity token for your server.

| Operation | Options | Result | Grants |
|---|---|---|---|
| `signInWithApple` | `nonce: string` | `SignInCredential` | `signin.apple` |
| `getAppleCredentialState` | `userId: string` | `enum<"authorized", "revoked", "not-found", "transferred">` | `signin.apple` |
| `signInWithGoogle` | `nonce: string` | `SignInCredential` | `signin.google` |

`SignInCredential` is `{ provider: string, identityToken: string,
userId: string, authorizationCode?: string, email?: string, fullName?: string }`, where `provider` is `"apple"` or `"google"`. Pass a new
nonce of 16 to 256 bytes to each sign-in. The Apple operations need
`apple.clientId` under `config["@exact/sign-in"]`, and the Google operation
needs `google.serverClientId` in the same object.

Apple and Google receive the lowercase hex SHA-256 digest of the nonce,
and the token's `nonce` claim is that digest. Hash the nonce that your
server issued and compare the two there. A call fails with `NonceMismatch`
if the token has another nonce.

For native Apple sign-in, use a standalone app without collections. Set
`apple.clientId` to the signed app’s bundle identifier.
The build uses `--bundle-id` when supplied, then `host.ios.bundleId`
on iOS, then `app.id`. Enable Sign in with Apple for that App ID
and sign with a profile that allows it. The build adds
`com.apple.developer.applesignin` with the value `["Default"]`.
On macOS use a development or Mac App Store profile.

Start sign-in from a press. Send the token and single-use
`authorizationCode` to your server. Verify the signature, issuer, audience,
expiry and nonce there before trusting the subject. Clear the mutation
after the exchange and keep only the verified account ID. For a token
that must never enter Contract, perform the exchange in an app-owned
module. Apple can supply `fullName` and `email` only on first consent.
Save them then if your app needs them. `getAppleCredentialState` asks the system for
the current state of the returned `userId`.

A dismissed sheet reports `Cancelled`. On iOS and macOS, Apple sign-in
reports `invalidArgument` for a nonce outside the 16 to 256 byte range.
Check the account on the device for `AccountUnavailable` and the signing
profile for `MissingEntitlement`.
When the system gives no specific reason, the call reports `SignInFailed`.

On iOS and macOS, use a standalone app without collections. Keep
`google.serverClientId` and add `google.iosClientId` for an **iOS** OAuth
client registered to the signed app's bundle ID in the same Google Cloud
project. The system opens Google sign-in and the app exchanges the code using
[PKCE](https://developers.google.com/identity/protocols/oauth2/native-app)
and returns the ID token. Your server needs no browser callback. Verify
the iOS client ID as the token audience for this flow. Changing either
Google client ID requires a new build. A sandboxed Mac App Store build
includes outgoing network access for the token exchange.

On Android 14 and later, `signInWithGoogle` uses the system's
[Credential Manager](https://developer.android.com/identity/sign-in/credential-manager-siwg).
By default the app links no sign-in library and the call reports
`Unavailable` on Android 10 through 13.

To offer the same sheet on Android 10 through 13, set
`google.androidLegacy` to `"play-services"` and rebuild the app. This links
AndroidX Credential Manager and its Google Play services provider.
Android 14 and later still use the system API. Keep the same Contract
call and server exchange.

```json
{
  "packages": ["@exact/sign-in"],
  "grants": ["signin.google"],
  "config": {
    "@exact/sign-in": {
      "google.serverClientId": "1234-server.apps.googleusercontent.com",
      "google.androidLegacy": "play-services"
    }
  }
}
```

The device needs up-to-date Google Play services. Create two OAuth clients in one
Google Cloud project.

- A **Web application** client for your server. Set its ID as
  `google.serverClientId`. The token names it as its audience.
- An **Android** client with the app's package name and the SHA-1 digest of
  its signing certificate. Its ID goes nowhere in the app. Add one for each
  certificate you sign with, such as Play App Signing's.

The credential has no `authorizationCode`, `email` or `fullName`. Read the
address from the token on your server. Verify the token there as for Apple,
and clear the mutation after the exchange. `failure(cred)?.code` is one of
these:

| Code | Reason |
|---|---|
| `Cancelled` | The person closed the sheet, or the screen went away |
| `AccountUnavailable` | Android found no eligible account or Google requires an account selection |
| `Unavailable` | The system could not start sign-in, or Android lacks Credential Manager. Offer another way to sign in |
| `NonceMismatch`, `InvalidCredential` | The token does not answer this call |
| `InvalidNonce` | The nonce is shorter than 16 or longer than 256 bytes. On iOS and macOS, the argument check reports `invalidArgument` above 256 bytes |
| `SignInFailed` | Anything else. Check both OAuth clients if every attempt fails |

This app takes a nonce from its server and exchanges the token for the
server's own account ID:

```contract
use signInWithGoogle, SignInCredential from "@exact/sign-in"

type Challenge = { nonce: string }
type Session = { accountId: string }

source issue() -> Challenge:
  url "https://example.org/nonce"

source exchange(identityToken: string) -> Session:
  url "https://example.org/session"
  method "POST"
  body json

component App:
  resource challenge = issue() as shape Challenge else empty()
  mutation google as shape SignInCredential then submit
    on failed(e):
      refresh challenge
  mutation session as shape Session
    on failed(e):
      refresh challenge
  action start:
    send google = signInWithGoogle(nonce=challenge.nonce)
  action submit:
    send session = exchange(match google { case some(g) => g.identityToken, case none => "" })
    google = none
  view:
    column:
      button "Continue with Google" press=start disabled=(pending(google) || pending(challenge) || challenge.nonce == "")
      if failure(google)?.code == some("AccountUnavailable"):
        text "Add a Google account to this device, then try again." role="status"
      text (match session { case some(s) => s.accountId, case none => "" })
```

On the web, load Sign in with Apple JS (`AppleID.auth`) or Google Identity
Services (`google.accounts.id`) before calling the corresponding operation.
The page includes the client ID for each provider the app uses. A sign-in
call fails with `Unavailable` if its SDK is missing, and with `Cancelled`
when the person closes the provider's prompt. Set the mutation to `none` to
cancel a call that is still open, or send it again to begin anew. This closes
Google's prompt; Apple's window stays open until the person closes it. A call
without an answer fails with `Timeout` after five minutes.
`getAppleCredentialState` reports `"authorized"` for a user who signed in
with Apple in this session and `"not-found"` for an unknown user.

### `@exact/translation`

Translate a sentence inline on iOS 26 and macOS 26 or later. Use a
standalone app without collections. On iOS, leave out Canvas drawers in
`data/` too. Add `"packages": ["@exact/translation"]` in `app.json`.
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
      button "Translate" press=checkPair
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
available. Check `translationStatus` again when you show the text.

`translate` uses only installed languages. If a language disappears,
the mutation fails without a prompt. `TranslatedText` contains the
supplied `id` and the translated `text`. The example uses `"tea"` because
it always translates the same sentence. If the text or language pair can
change, clear the previous translation and use a fresh ID for each request.
Display a reply only if its ID matches the current request.

### `@exact/webview`

For a chapter that ships with the app, use the built-in `iframe` on macOS or in a
standalone iOS build. It needs no package import. Put `chapter.html` beside
`app.contract` and write `iframe "/chapter.html" sandbox="" height=300`. To
supply HTML from app state, use `iframe src=chapter sandbox=""` where
`chapter` is a `data:text/html` URL.

With `sandbox=""`, page scripts stay off and the document cannot load network
resources. A frame with a height scrolls on its own. Omit the height to let
the page scroll the whole document. On iOS, set text sizes in the HTML.
Dynamic Type does not resize the document. Use `load=` to hear when the
document opens, including when iOS reclaims its process and the reader opens
it again. A tap on an HTTP or HTTPS link sends its destination to `navigate=`
and leaves the chapter in place.

In a standalone macOS or iOS app, put a button immediately after the reader
and name the frame with `aria-controls`. The button appears only in the text
selection menu. On macOS, select text and Control-click it. The actions
follow Look Up when WebKit offers it. They also appear on selected link text
and in a reader inside a sheet. Several buttons appear in declaration
order and can use `disabled`. On macOS, `aria-checked=true` adds a checkmark.
This placement requires `sandbox=""`. Android, Linux, Windows and the web
do not support it.

```contract
component App:
  state chapter = "data:text/html;charset=utf-8,%3Cp%3EHello%3C/p%3E"
  state marked = ""
  action mark(s: Selection):
    marked = `${s.start}-${s.end}: ${s.text}`
  view:
    column:
      iframe src=chapter id="chapter" sandbox="" width="100%" height=600 title="Chapter"
      button "Mark Read" aria-controls="chapter" -exact-menu="selection" press=mark
      text marked
```

When the person chooses the action, WebKit reads the current selection.
Omit the trailing `Selection` parameter if the action needs only the arguments
you supply. In the record, `text` is plain text as copied. `rects` gives one
rectangle per line in the reader's coordinates, one per column for vertical text.
To locate the passage, count UTF-16 code units in `document.body.textContent`
from zero up to `start` and stop before `end`. Count every text node,
including spaces, line breaks and ruby readings. In
`<ruby>漢字<rt>かんじ</rt></ruby>を読む`, selecting `を読む` gives
`start=5` and `end=8`. Copy can collapse spaces, so the length of `text`
alone cannot tell you where the selection ends. Replacing the chapter
invalidates an open menu action.

In a standalone iOS or macOS app, a reader with `sandbox=""` can ask a Swift provider for the pictures
of a chapter, for example from an archive. Declare an `async` operation in the
`module.contract` of
[a module in the app](AUTHORING.md#implement-the-same-member-on-each-host),
here `modules/library/module.contract`. Its last argument is a required
string, and its answer has exactly these two fields:

```text
type Illustration = { type: string, body: bytes }

module:
  async illustration(volume: string, entry: string) -> Illustration
```

Add `"local/library"` to `packages` in `app.json`. Pass the operation to
`fetch=` without the last argument. WebKit supplies the path, keeping URL
escapes and the query. For example, `images/my map.png` arrives as
`images/my%20map.png`.

```contract
use illustration from "local/library"

component App:
  state book = "a"
  view:
    iframe "/chapter.html" sandbox="" fetch=illustration(book) width="100%" height=600 title="Chapter"
```

Save this as `chapter.html` beside `app.contract`.

```html
<img src="images/map.png" alt="Map">
<img src="images/key.png" alt="Key">
<img src="images/missing.png" alt="Missing">
```

For this example, put a ZIP file named `a.zip` in the app’s Documents
directory. From a directory containing the two PNGs, run
`zip a.zip images/map.png images/key.png`. Leave out the third picture
to see how a missing entry behaves.

Put this package manifest in
`modules/library/apple/SDK/BookKit/Package.swift`.

```swift
// swift-tools-version: 6.0
import PackageDescription

let package = Package(
  name: "BookKit",
  platforms: [.iOS(.v16), .macOS(.v13)],
  products: [.library(name: "BookKit", targets: ["BookKit"])],
  dependencies: [
    .package(url: "https://github.com/weichsel/ZIPFoundation.git", exact: "0.9.21")
  ],
  targets: [.target(name: "BookKit", dependencies: ["ZIPFoundation"])]
)
```

In `BookKit/Sources/BookKit/Book.swift`, read only the requested entry.
Each call opens its own archive so concurrent reads have independent file
positions. The example accepts two book IDs and two picture names. It
never uses a chapter path as a file path on the device.

```swift
import Foundation
import ZIPFoundation

public func picture(volume: String, entry: String) throws -> [UInt8] {
  guard ["a", "b"].contains(volume),
    let name = entry.split(separator: "?", maxSplits: 1).first?.removingPercentEncoding,
    ["images/map.png", "images/key.png"].contains(name)
  else { throw URLError(.fileDoesNotExist) }
  let url = URL.documentsDirectory.appending(path: "\(volume).zip")
  let archive = try Archive(url: url, accessMode: .read)
  let limit = 32 * 1024 * 1024
  guard let file = archive[name], file.type == .file, file.uncompressedSize <= limit
  else { throw URLError(.cannotDecodeContentData) }
  var bytes = [UInt8]()
  let crc = try archive.extract(file) { chunk in
    try Task.checkCancellation()
    guard chunk.count <= limit - bytes.count else { throw URLError(.dataLengthExceedsMaximum) }
    bytes.append(contentsOf: chunk)
  }
  guard crc == file.checksum else { throw URLError(.cannotDecodeContentData) }
  return bytes
}
```

For an app with just this dependency, run `swift package resolve` in
`BookKit` and copy `Package.resolved` to `modules/`. For several packages,
[pin them together](AUTHORING.md#pin-swift-dependencies).

Save the provider in `modules/library/apple/Library.swift`. The build
requires `nonisolated` so the archive read runs off the main thread.

```swift
import BookKit
import ExactAppModules
import ExactModules

final class LibraryModule: ExactModule {
  nonisolated func illustration(context: CallContext, args: LocalLibrary_IllustrationArgs)
    async throws -> Illustration
  {
    let bytes = try picture(volume: args.volume, entry: args.entry)
    return Illustration(type: "image/png", body: bytes)
  }
}
```

Build the standalone app from an Exact checkout with
`exact build ios --sdk simulator` or `exact build macos`. Prebuilt
iOS hosts cannot load the provider. Change `book` to `"b"` to open
`b.zip` with the same chapter. The reader cancels outstanding reads
from `a.zip` and ignores their late replies.

- `type` is `image/png`, `image/jpeg`, `image/gif`, `image/webp`,
  `image/avif` or `image/heic`.
- A picture can take up to 32 MiB. The reader asks for up to six at once.
- A picture that fails, is larger or has another type does not show.
- The reader asks for pictures when the chapter opens. In a frame with a
  height, add `loading="lazy"` to an `<img>` further down to ask for it when
  the person scrolls near it.
- A PNG, JPEG, WebP or GIF embedded as a `data:` address also shows, without
  a call to the provider.
- An SVG shows neither from the provider nor from a `data:` address. Save it
  as a PNG.

Android, Linux, Windows and the web refuse `fetch=` on an `iframe`. In an
app that also runs there, put this `iframe` under
[`if page.platform == "macos" || page.platform == "ios"`](#call-a-package-on-some-platforms-only). On
Linux and Windows, put the pictures into the chapter as `data:` addresses.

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
| `listPartitions` | none | `PartitionSummary[1024]` | `webview.partition.admin`, `webview.partition.attach` |
| `deletePartition` | `partitionId: string` | none | `webview.partition.admin`, `webview.partition.attach` |

`PartitionSummary` is `{ partitionId: string }`. The package's `WebView`
view cannot be imported from Contract.

## Features without a standard package

The Exact 2 docs name packages that are not in this list, such as
`@exact/geolocation`, `@exact/calendar`,
`@exact/health`, `@exact/nfc`, `@exact/payments`,
`@exact/purchases`, `@exact/push`, `@exact/speech-recognition` and
`@exact/widgets`. `exact check` refuses an import from one of them with
`contract-use-standard-unavailable`. To read one foreground position on
iOS, Android or the web, use the [location package](#exactlocation). For
push registration on iOS or Android, or Web Push, use the
[notifications package](#exactnotifications). Check each package's
[native app limits](#where-packages-run).

To put a component in a Home Screen or Lock Screen widget on an iPhone with
iOS 17 or later, declare
[`widgets` in `app.json`](../contract/reference/APP-JSON.md#iphone-widgets)
and build a standalone iOS app from source. This needs no package. The widget
gallery shows the `preview` values. A placed widget shows the values that
`refresh` names, which the app saves for it.

Build an [app-owned module](AUTHORING.md) for the other features.
