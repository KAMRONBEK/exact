<!-- Published on exact.expo.dev. Keep contributor notes, LLPs, and checklists in README.md or issues/. -->

# Built-in features

Contract reads some device and app facts and runs some platform commands
without a package. Read a fact with a resource. Run a command as a
statement in an action. For other device features, use a [standard
package](PACKAGES.md) or [build an app-owned module](AUTHORING.md).

## Where built-ins run

`exact check` with a target reports each built-in that the target does not
support. "Accepted" means that `exact check` passes, but the target does
nothing.

| Built-in | Web | iOS | Android | macOS | Linux | Windows |
|---|---|---|---|---|---|---|
| `exactTime`, `exactViewport`, `exactPage` | Yes | Yes | Yes | Yes | Yes | Yes |
| `exactDelivery` | Build fields | Yes | Build fields | Build fields | Yes | No |
| `openURL` | Yes | Yes | Standalone only | Yes | No | Yes |
| `share` | Yes | Yes | Standalone only | Yes | No | No |
| `copyText` | Yes | Yes | Yes | Yes | Yes | Yes |
| `openWindow` | Yes | Yes | Yes | Yes | Yes | No |
| `saveFile` | With an app module | No | No | Text only | No | Text only |
| `setScheme` | Yes | Yes | Yes | Yes | Yes | Yes |
| [`setLocale`](../contract/reference/docs/contract-grammar.md#formatting-by-locale) | Live standalone pages | No | No | Yes | No | No |
| `haptic` | Yes | Yes | Yes | Accepted | Accepted | No |
| `wakelock` attribute | No | Yes | Yes | Yes | No | No |
| `orientationlock` attribute | No | Yes | No | No | No | No |
| `video` element | Yes | Yes | Yes | Yes | No | No |
| `audio` element | Yes | Standalone only | Yes | No | No | No |
| Live activities | No | Accepted | Accepted | Accepted | Yes | Accepted, but `exactActivities` is refused |
| Account sign-in | Yes | Yes | Yes | One window (unverified) | Yes | No |

## Read the time, the screen and the page

Declare a resource with a shape that names the fields you read.

```contract
type Clock = {
  epochAtZero: number,
  timeZone: string,
}

type Viewport = {
  width: number,
  prefersColorScheme: string,
}

component App:
  resource clock = exactTime() as shape Clock
  resource viewport = exactViewport() as shape Viewport
  view:
    column:
      text clock.timeZone
      text viewport.prefersColorScheme
```

- `exactTime()` gives the clock, the UTC offset, the language and the
  time zone.
- `exactViewport()` gives the size of the app's window, the color scheme
  and display preferences.
- `exactPage()` gives the platform and whether the page is visible or has
  focus. On the web, it also tells you whether the browser is online.
  In a view, `if page.platform == "web":` keeps its content out of the
  other hosts' builds.

`exact check` accepts every field below on iOS, Android, macOS, Linux and
Windows, but a host returns a fixed value for a field it does not measure.
The tables name the hosts that measure each field. The web refuses a field
it does not provide. For browser behavior, see [Read the browser clock and
color scheme](../web/AUTHORING.md#read-the-browser-clock-and-color-scheme).

### Clock fields

Every host accepts all seven fields of `exactTime()`.

| Field | Type | Value |
|---|---|---|
| `epochAtZero` | `number` | Unix time in milliseconds when `performanceNow()` was 0 |
| `utcOffset` | `number` | Minutes east of UTC |
| `locale` | `string` | Language, such as `"en-US"` |
| `formatLocale` | `string` | Locale for dates and numbers |
| `resolvedLocale` | `string` | Locale of the strings table that `t` reads. Without a table, the device's or browser's `locale` on every host |
| `timeZone` | `string` | Time zone, such as `"Europe/Paris"` |
| `seed` | `number` | Random whole number for each launch on the web, Linux and Windows. Always 0 on iOS, Android and macOS |

### Viewport fields

| Field | Type | Measured on | Value elsewhere |
|---|---|---|---|
| `width`, `height` | `number` | All | |
| `safeAreaTop`, `safeAreaRight`, `safeAreaBottom`, `safeAreaLeft` | `number` | Web, iOS, Android, macOS | 0 |
| `keyboardHeight` | `number` | Web, iOS, Android | 0 |
| `prefersColorScheme` | `string` | Web, iOS, macOS | `"light"` |
| `prefersReducedMotion` | `bool` | Web, iOS, Android | `false` |
| `prefersReducedTransparency` | `bool` | Web, iOS | `false` |
| `prefersContrast` | `string` | Web, iOS | `"no-preference"` |
| `screenReader` | `string` | iOS and macOS (`"on"` or `"off"`) | `"unknown"` |
| `accessibilityTextSize` | `bool` | iOS | `false` |
| `arrangementAvailable` | `bool` | iOS 27.1 or later | `false` |
| `devicePosture` | `string` | Web, iOS, Android | `"continuous"` |
| `horizontalViewportSegments`, `verticalViewportSegments` | `number` | Web, iOS, Android | 1 |
| `segments` | list of `x`, `y`, `width` and `height` | Web, iOS, Android | Empty |
| `devicePixelRatio` | `number?` | Web | `none` |
| `displayMode` | `string` | Web | `"standalone"` on iOS, `"browser"` on Android, macOS, Linux and Windows |
| `pointer` | `string` | Web | `"fine"` |
| `hover` | `string` | None | `"hover"`. The web refuses it |
| `update` | `string` | None | `"fast"`. The web refuses it |
| `colorGamut` | `string` | None | `"srgb"`. The web refuses it |
| `dynamicRange` | `string` | None | `"standard"`. The web refuses it |
| `gpuTier` | `string` | None | `"unknown"`. The web refuses it |

### Page fields

| Field | Type | Measured on | Value elsewhere |
|---|---|---|---|
| `platform` | `string` | All | |
| `visibilityState` | `string` | Web, Android, macOS, Windows | `"visible"` |
| `hasFocus` | `bool` | Web, Android, macOS, Linux, Windows | `true` |
| `canShare` | `bool` | Web | `true` on iOS, on macOS and in an Android app that calls `share`. `false` elsewhere |
| `canSharePictures` | `bool` | None | `true` on iOS and macOS, `false` elsewhere |
| [`pictureInPictureEnabled`](../web/INTERACTIONS.md#float-a-video) | `bool` | Web | `false` |
| `onLine` | `bool` | Web | `true` |
| `navigationType` | `string` | Web | `""` |
| `name` | `string` | macOS (the window's name), Web (the tab's `window.name`) | `""` |
| `persisted` | `bool` | macOS, Windows (with [`keepRunning`](../docs/site/pages/platforms/windows.md#keep-running-without-a-window) or [an icon in the notification area](../docs/site/pages/platforms/windows.md#put-an-icon-in-the-notification-area)) | `false`. The web refuses it |
| `restores` | `number` | macOS, Windows (with [`keepRunning`](../docs/site/pages/platforms/windows.md#keep-running-without-a-window) or [an icon in the notification area](../docs/site/pages/platforms/windows.md#put-an-icon-in-the-notification-area)) | 0. The web refuses it |
| `frozen`, `canShareFiles`, `canOpenFiles`, `iframePartition` | `bool` | None | `false`. The web refuses them |

Because `onLine` is always `true` in a native app, handle a failed request
instead of reading it. Standalone iOS, macOS and Android apps without
collections can also follow the network with `networkChanges()` from
[`@exact/device`](PACKAGES.md#exactdevice) and [ask the server again after a
reconnect](PACKAGES.md#send-again-after-a-reconnect). On iOS, the app must
also omit Canvas drawers and `worlds`.

On macOS, `visibilityState` is `"hidden"` and `hasFocus` is `false` in these
cases:

- The app is hidden. This applies to all its windows.
- The window is minimized.
- The window has appeared on screen and is now completely covered.
- The main window is closed, or hidden with `hideWindow()`, and the app keeps
  running.

A window that only loses focus stays `"visible"`. In a Mac app that declares
an origin collection, `visibilityState` stays `"visible"` and `hasFocus`
stays `true`.

On Windows, `visibilityState` is `"hidden"` and `hasFocus` is `false` while the
window is minimized, or while the app [keeps running without
it](../docs/site/pages/platforms/windows.md#keep-running-without-a-window). A
window that other windows cover stays `"visible"`.

To pause work while nobody can see the window, read `visibilityState` in a
task's `when`:

```contract
type Page = { visibilityState: string }

component App:
  state seconds = 0
  resource page = exactPage() as shape Page
  action advance:
    seconds = seconds + 1
  task tick when page.visibilityState == "visible":
    every(1000, advance)
  view:
    text `Seconds in view: ${seconds}`
```

## Read the app's release

On the web, iOS, Android and macOS, read `version` and `buildNumber` as strings.

```contract
type Build = { version: string, buildNumber: string }
component About:
  resource release = exactDelivery() as shape Build
  view:
    text `${release.version} (${release.buildNumber})`
```

Android reads the installed package’s `versionName` and decimal version code.
Web publications take `app.version` and `app.buildNumber` from `app.json`,
defaulting to `"1.0.0"` and `"1"`. The optional `production: bool` field is
false for a development publication and true for a release. Use a fixed
resource without refresh. The web host refuses installed update fields
such as `seq` and `staged`.

Standalone iOS and macOS sessions read the version and build number
from the installed app bundle. Updating its Contract code leaves both
values unchanged.

On Linux, `exactDelivery()` gives the installed `version` and
`buildNumber`. If you read `buildNumber`, set `host.linux.buildNumber`
or `app.buildNumber` in `app.json` to a numeric string, or pass
`--build-number` on a release build.

With [live updates](../docs/site/pages/platforms/linux.md#signed-updates)
enabled, `deliveryCheck()` checks for an update. When a compatible
update is ready, `staged` turns `true` and `deliveryActivate()` switches
to it. Standalone Linux apps and `"nextLaunch"` builds refuse both
commands.

On iOS, include `production: bool` in the shape you read from
`exactDelivery()`. A release build returns `true`. A development build,
including a preview installed on a phone, returns `false`. The flag works
without `delivery.json` and stays the same across updates. Android, macOS
and Linux refuse a shape that names `production`.

On iOS, add a signed [`delivery.json`](../toolchain/guides/app.md) beside
`app.contract` to use `deliveryCheck()` or read `checkStatus`. The app
checks automatically after its first frame. Check Now uses the same
origin and joins any check in progress. A verified update runs on the
next launch.

```contract
type Update = { checkStatus: string, staged: bool, seq: number }

component App:
  resource release = exactDelivery() as shape Update
  action check:
    deliveryCheck()
  view:
    column:
      button "Check Now" press=check
      text release.checkStatus
      if release.staged:
        text "Update ready on next launch"
```

`checkStatus` starts at `"idle"`, becomes `"checking"`, then reports
`"current"` for no change, `"selected"` for a verified update selected
for next launch, or `"failed"` for a network or verification failure.
A missing metadata file (HTTP 404) counts as no change. A failed check
leaves any earlier selection in place. `staged` tells you whether a
different release is selected. `seq` identifies the running release,
with zero for the embedded app.

Android and macOS refuse `deliveryCheck()`. On Android, macOS and iOS, `deliveryActivate()` has no effect. The following example uses Linux live updates.

```contract
type Delivery = {
  version: string,
  buildNumber: string,
  staged: bool,
}

component App:
  resource delivery = exactDelivery() as shape Delivery
  action update:
    deliveryActivate()
  view:
    column:
      text delivery.version + " (" + delivery.buildNumber + ")"
      if delivery.staged:
        button "Update" press=update
```

See [stage a signed mobile update](../toolchain/guides/app.md) for how a
release reaches the app.

### Release fields

"Refused" means that `exact check` rejects a shape that names the field.

| Field | Type | Value | Refused on |
|---|---|---|---|
| `version`, `buildNumber` | `string` | The installed app or web publication | |
| `production` | `bool` | Whether this is a release build | Android, macOS, Linux |
| `checkStatus` | `string` | Progress of `deliveryCheck()` on iOS, `"idle"` on Linux. Built Android and macOS apps refuse it at launch even though `exact check` accepts it | Web, and iOS without `delivery.json` |
| `staged` | `bool` | Whether another release is ready, on iOS and Linux. `false` on Android and macOS | Web |
| `seq` | `number` | Running release on iOS and Linux. 0 for the embedded app and on Android and macOS | Web |
| `stream` | `string` | `"<channel>/<target>"` with Linux live updates. `"embedded"` otherwise | Web |
| `embeddedSeq` | `number` | Always 0 | Web |
| `sunset` | `string` | Always `""` | Web |
| `interpreted` | `string[]` | Always empty | Web |
| `compatibilityId` | `string` | Always `""` | Web, Linux |

## Open a link and share

To let a reader return to the same screen after reading a source, call
[`openBrowser(url=link)`](PACKAGES.md#exactin-app-browser) from
`@exact/in-app-browser`. It presents Safari on iOS, a Custom Tab on
Android or a new tab on the web. The result tells you when the reader
closes it. On macOS, the default browser opens and the app gets
`dismissed: false` immediately.

`openURL(url)` asks the system to open a link. On the web, it opens
only `http` and `https` links, from an action that a person starts.

On Android, `openURL` and `share` need a standalone hybrid app.
`exact check android` refuses both if the app declares an origin
collection, uses a `canvas` element or has a nonempty `worlds` object in
`app.json`. Use `openURL` with one argument. `openURL("app-settings:")`
opens the app's settings.

`share(title=, text=, html=, url=, files=)` opens the system share sheet. Use
`text=` for a message or `url=` for a link. On iOS and macOS, you can
also share a picture of a visible element. Give it `id="card"` and pass
`files=["#card"]`. The web and Android cannot share a picture. To share a
text there from the same action, test the page's `canSharePictures` field:

```contract
type Page = { canSharePictures: bool }
component App:
  resource page = exactPage() as shape Page
  action send:
    if page.canSharePictures:
      share(files=["#card"])
    else:
      share(text="12 reviewed")
  view:
    column:
      text "12 reviewed" id="card"
      button "Share" press=send
```

The web and Android accept `files=` only in a branch that cannot run there:
`if page.canSharePictures`, or a comparison of `page.platform` with a literal
name.

To keep the links and emphasis of a text, pass an HTML version of it beside
`text=`, as in `share(text="Read this", html="Read <b>this</b>")`. On iOS and
macOS, both are one item: Mail and Notes can take the HTML, and a plain text
field takes `text=`. The web and Android share `text=` only. Exact puts
`<meta charset="utf-8">` in front of your HTML and removes nothing from it.
Escape any text that you did not write, such as a reader's name.

On Android, the message and the link go to the other app as one text,
with a space between them. Write a whole URL, such as
`https://example.com`. Android refuses a `file` URL.

On iOS and macOS, `exactPage().canShareFiles` is false even with an
`fs.read` grant. The host check rejects a literal `app:/` path in
`files=`. If a computed value produces a path at run time, the host
refuses the whole request, including any text or pictures.

This example runs on the web, iOS, Android and macOS.

```contract
component App:
  action open:
    openURL("https://exact.expo.dev")
  action send:
    share(title="Exact", url="https://exact.expo.dev")
  view:
    column:
      button "Open" press=open
      button "Share" press=send
```

## Copy text

`copyText(text)` writes plain text to the clipboard after the action
completes. Add the `clipboard.write` grant to `app.json`. The app does not
need to list `@exact/clipboard`.

```json
{
  "app": { "id": "com.example.notes", "name": "Notes" },
  "grants": ["clipboard.write"]
}
```

```contract
component App:
  state code = "EXACT-42"
  action copy:
    copyText(code)
  view:
    button "Copy code" press=copy
```

## Read the HTML of a paste

On macOS, a `paste=` handler can read the HTML that the reader copied beside
its text, such as the address of a link. `e.html` is `none` for a copy
without HTML, for one over 1 MiB, and for Paste and Match Style. The field
still inserts plain text.

```contract
component App:
  state fragment = ""
  action pasted(e: ClipboardEvent):
    fragment = match e.html { case some(html) => html, case none => "" }
  view:
    textarea aria-label="Article" paste=pasted
```

Any app can put any HTML on the clipboard. Parse the string as data. Do not
load it as a page or run it.

## Open a window

`openWindow(location)` opens a route in its own window. Declare `routes`
and build the location with `path`. Pass `reuse=true` to bring forward a
window that already shows that location, or `reuse=false` to open a new
one on each press.

```contract
routes nav:
  home "/"
  notes "/notes"

component App:
  action open:
    openWindow(path("notes"), reuse=true)
  view:
    main width="100%" height="100%":
      if top(nav).name == "home":
        button "Open notes" press=open
      else:
        text "Notes"
```

- On the web, call `openWindow` directly from a press so the browser can
  open a tab or window.
- On Android, it opens as a separate task. macOS and Linux open a window.
- On iOS, an iPad app built with the standalone `core` host opens a second
  scene. Any other iOS app opens the route in the current window. See
  [Build the app](../docs/site/pages/platforms/ios.md#build-the-app).

## Save a file

`saveFile` has two forms.

- **Text.** `saveFile("export", text=draft, suggestedName="Note.md")` shows
  a save sheet in a standalone macOS app, or a save dialog on Windows. Both
  need the `"fs.write doc:/"` grant. See [Export a text
  file](../docs/site/pages/platforms/macos.md#export-a-text-file).
- **An existing file.** On the web, enable [trusted browser
  sources](../web/DATA.md#trusted-browser-sources). For a file input or
  drop target, provide `pickFiles` and `saveFile` in the app module.
  Pass the path from `pickFiles` to `saveFile("files", path, name)`.
  Exact calls the module's `saveFile(path, name)`.

On iOS and macOS, [export a prepared file with an app-owned
module](../docs/site/pages/platforms/ios.md#export-a-prepared-file).

## Change the color scheme

`setScheme("light")` and `setScheme("dark")` override the system's color
scheme for the app. `setScheme("system")` follows the system again. On the
web, set `app.id` in `app.json`. See [Light and
dark](../docs/site/pages/forma.md#light-and-dark).

```contract
component App:
  action dark:
    setScheme("dark")
  action system:
    setScheme("system")
  view:
    row gap=8:
      button "Dark" press=dark
      button "Use system" press=system
```

## Play a haptic

`haptic(kind)` requests haptic feedback after the action commits. `kind` is
`"selection"`, `"impact"` (same as `"impact-medium"`), `"impact-light"`,
`"impact-medium"`, `"impact-heavy"`, `"impact-soft"`, `"impact-rigid"`,
`"success"`, `"warning"` or `"error"`.

On the web, the command calls `navigator.vibrate` if the browser has it.
Selection and impacts request one pulse, success and warning request two,
and error requests three. The browser and device decide whether to
vibrate.

On Android, the command plays the closest system effect. It needs no
permission and follows the phone's touch feedback setting.

On iOS, you can [bind a cue to your own Core Haptics
pattern](../docs/site/pages/ios-haptics.md) in `app.json`.

```contract
component App:
  action done:
    haptic("success")
  view:
    button "Done" press=done
```

## Keep the screen on

Set `wakelock="screen"` on an element to keep the screen awake while the
element is displayed on a visible route. Scrolling it out of view leaves
the request in place if the element stays mounted. Set `wakelock="none"`
to withdraw that element's request.

```contract
component App:
  view:
    column wakelock="screen":
      text "Recipe step 3"
```

On macOS, a visible window can keep the display awake even when another
app has focus. Hiding, fully covering or minimizing the window withdraws
its request.

On iOS and macOS, `exact check` refuses `wakelock` if the app declares an
origin collection or has a nonempty `worlds` object in `app.json`. On iOS,
it also refuses `wakelock` if the app has both a `canvas` element and a
`data/Cargo.toml` file.

## Lock the screen orientation

In a standalone iOS app, set `orientationlock` on an element to request
an orientation while the element is displayed on a visible route. iOS
can decline to rotate.

```contract
component App:
  view:
    column orientationlock="portrait":
      text "Scan the code"
```

`"portrait"` and `"landscape"` each allow both rotations. Add `-primary`
or `-secondary` to pick one. `"natural"` requests upright portrait.
`"current"` keeps the orientation the screen has when the request begins.
If iOS hasn't reported one yet, Exact waits for the first reading.
`"any"` adds no restriction. Hiding the element, removing it or setting
`"none"` withdraws the request.

Requests can only narrow the orientations the app and device allow.
On iPhone, `orientation` in `app.json` limits that set. On iPad, the app
allows all four orientations by default. If no allowed orientation
satisfies every visible request, the app ignores the requests until
the conflict clears.

If `app.json` sets `orientation` to `"landscape"`, `exact check` rejects
the portrait example above with `orientationlock-outside-manifest`.

Put the request on the screen content. If you write `orientationlock`
inside a `dialog` or popover in the same component, `exact check` reports
`orientationlock-in-top-layer`. If a child component makes the request
there, Exact ignores it.

`exact check ios` also refuses `orientationlock` in the same apps where
it refuses [`wakelock`](#keep-the-screen-on).

## Play video and audio

Add `controls=true` to a `video` element to show playback controls on the
web, iOS, Android and macOS. If the app declares an origin collection,
`exact check macos` requires you to omit `controls` or set it to the
literal `false`. On iOS, macOS and Android, remote videos use `http` or
`https` URLs, and bundled video files must be `.mp4` or `.m4v`. A video
can also play a file that native code in the app put in its
`app:/data/`, `app:/cache/` or `app:/tmp/` folder, such as
`app:/data/movie.mp4`. On iOS and Android, `audio` can too. Save the
file before you set `src`, because saving it later does not start the
player.

```contract
component App:
  view:
    video src="https://example.com/movie.mp4" controls=true
```

`volume` goes from 0 to 1. `playbackRate` is the speed, and iOS, macOS
and Android keep it between 0.25 and 4. `currentTime` is a position in
seconds. The player jumps there each time the value changes.

On the web and in a standalone iOS app, a `video` reports `play`, `pause`,
`ended`, `error`, `timeupdate` and `durationchange`. They also fire when
the viewer uses the playback controls:

```contract
component App:
  state paused = true
  state seconds = 0
  action ran:
    paused = false
  action halted:
    paused = true
  action tick(t: number):
    seconds = floor(t)
  view:
    column:
      video src="https://example.com/movie.mp4" controls=true paused=paused play=ran pause=halted ended=halted timeupdate=tick
      text `${seconds} s`
```

The web also accepts `poster`, `preload`, `crossorigin`, `controlslist`,
`disableremoteplayback`, `disablepictureinpicture`, `preservesPitch` and
`playbackVisibilityThreshold` on `video`. `exact check` refuses them for
iOS, macOS and Android, except that iOS and macOS accept the literal
`disablepictureinpicture=true`.

The `audio` element plays sound on the web, in standalone iOS apps and on
Android. On iOS, bind `src`, `paused`, `autoplay`, `loop`, `muted`,
`volume`, `playbackRate` and `currentTime`, and handle `play`, `pause`,
`ended`, `error`, `timeupdate` and `durationchange`. On iOS and Android,
either omit `controls` or set it to the literal `false`.

iOS pauses the player when headphones come off, during a call and when
another app takes over the sound. `pause` then fires, as it does after
your own `paused=true`. Handle it so that the button shows Play:

```contract
component App:
  state paused = true
  action toggle:
    paused = !paused
  action halted:
    paused = true
  view:
    column:
      audio "assets/chapter.mp3" paused=paused pause=halted ended=halted
      button (paused ? "Play" : "Pause") press=toggle
```

To resume in the app, change `paused` from `true` to `false`. Returning to
the app, changing the speed or setting a new `src` leaves the sound paused.
Without a `pause` handler, the listener presses Pause and then Play.
When leaving the app itself pauses playback, `pause` does not fire.
Playback resumes on return.

To follow the sound, take the position from `timeupdate`. It fires about
four times a second while the sound plays, and once after a move and at a
pause. `durationchange` gives the length. Both are in seconds. On the
web and in a standalone iOS app, `fastSeek` moves an `audio` or a `video`
each time it runs and leaves a paused one paused. A standalone Mac app
moves a `video` with it:

```contract
component App:
  state paused = true
  state start = 75
  state playhead = 75
  action tick(t: number):
    playhead = t
  action halted:
    paused = true
  action back:
    let next = max(0, playhead - 15)
    playhead = next
    fastSeek("chapter", next)
  action toggle:
    paused = !paused
  view:
    column:
      audio "assets/chapter.mp3" id="chapter" paused=paused currentTime=start timeupdate=tick pause=halted ended=halted
      button "Back 15 seconds" press=back
      button (paused ? "Play" : "Pause") press=toggle
```

`currentTime` is where to go: the player moves there when the value
changes and when a new `src` is ready. Keep it apart from the state that
`timeupdate` writes. With one state for both, every report moves the
player.

On Android, bind `src`, `paused`, `autoplay`, `loop`, `muted`, `volume`,
`playbackRate` and `metadata`. `exact check` refuses `currentTime` and event
handlers there. Playback pauses while another page covers the element. A
modal sheet leaves it playing, and an `audio` in a `dialog` plays only while
the dialog is open.
A bundled file must be `.mp3`, `.m4a`, `.aac`, `.wav`, `.flac` or `.ogg`.

### Keep listening in the background

By default, leaving the app pauses playback. For a standalone app on
iOS and Android, set `audio_session` to `playback` in `app.json`. iOS
also needs the `audio` background mode.

```json
{
  "audio_session": "playback",
  "host": { "ios": { "backgroundModes": ["audio"] } }
}
```

These settings cover every `audio` element. Set
`audiovisualBackgroundPlaybackPolicy` on each `video` that should keep
playing. This button lets the listener choose.

```contract
component App:
  state background = true
  action toggleBackground:
    background = !background
  view:
    column gap=12:
      video "assets/clip.mp4" controls=true paused=false
        audiovisualBackgroundPlaybackPolicy=(background ? "continuesIfPossible" : "pauses")
        metadata=MediaMetadata(title="Chapter one", artist="Story reader", album="Stories", artwork="assets/cover.png")
      button (background ? "Pause on Home" : "Keep playing on Home") press=toggleBackground
```

Only `continuesIfPossible` requests background playback. Muted and
zero-volume players pause. Both `automatic` and `pauses` keep the default.
With `playback`, the last audible background player to start takes
Now Playing and the system Play and Pause buttons. This works with or
without video controls. On iOS, setting `paused=true` on that audio or
video keeps system Play available.

Set `metadata` for what the system's controls show. Without a title, they
show the app name, or the page title on the web. `artwork` is one picture:
an `https` address or a PNG, JPEG or WebP file of the app, such as
`assets/cover.png`. A square picture of about 1,000 pixels fits every
device. It loads when its player takes the controls, and until then they
show the words alone.

Android adds a media playback service only when an `audio` or a `video` can
continue. There, only the player with the system buttons goes on after Home.
A video takes them when it starts. An `audio` takes them when no other
player uses them, so a short sound leaves them to the music. The other
sounds pause and come back with the app. The system Pause button silences
every sound. Playback starts in the foreground. Pause keeps the
notification controls for five minutes. When a call or another app takes
the audio focus, playback stops until you play it again.
For an iOS-only app, choose `playback-mix` to mix with other apps
and leave them the system buttons. Omit the policy and `metadata` on
desktop hosts.

On the web, a hidden page, such as one behind another tab, pauses its
players. With `audio_session` set to `playback` or `playback-mix`, every
audible `audio` plays on there. An audible `video` plays on with
`continuesIfPossible`, whatever the session. Muted and zero-volume players
always pause, and the browser can stop any player. `metadata` becomes the
[`metadata` of the Media Session API](https://www.w3.org/TR/mediasession/),
which names the last audible player to start.

## Show a live activity

A live activity shows the state of a task, such as the next train, outside
the app. Declare each kind under `live_activities` in `app.json`, with the
component that draws it and the shape of its state. Start, update and end
an activity with `startActivity`, `updateActivity` and `endActivity`, and
read the running activities with `exactActivities()`. Linux shows each
local (non-push) activity in a desktop window. The [Caltrain
example](../apps/caltrain/app.contract) uses all four.

## Read a game world

On a website that mounts a game, `exactSurface("world")` reads the HUD
that the game publishes, and `exactCanvasPerformance("world")` reads the
pixel size of its canvas. The argument is the world's name under `worlds`
in `app.json`. See [mount a built
game](../web/AUTHORING.md#mount-a-built-game).

## Sign in to an account

`exactAccount()` reads the signed-in account, and `exactSignIn()` and
`exactSignOut()` sign the person in and out.

- On the web, add a `web` entry to the `auth` block in `app.json`. Use a
  public OAuth client on a static site, or a cookie session with a backend
  that holds the tokens. See [Sign in on the
  web](../docs/site/pages/sign-in.md#sign-in-on-the-web).
- On Android, the app needs an `auth` block with `userInfoEndpoint` and a
  private scheme callback. Sign-in lasts for the current activity. The app
  can show who is signed in, but it cannot open account collections or
  send the access token. See [Sign in on
  Android](../docs/site/pages/sign-in.md#sign-in-on-android).
- On iOS, macOS and Linux, the app needs an `auth` block with
  `"kind": "oauth2-pkce"` and an account-partitioned origin collection.
  A macOS account app has one window, and its sign-in is [unverified for
  distribution](../docs/site/pages/sign-in.md#try-sign-in-on-macos). See
  the [Notes example](../docs/site/pages/notes.md).

## Not available

`exact check` refuses `exactMIDI()` and `exactTransport()` on every
target. On standalone iOS, Android and web, install
[the audio module](AUTHORING.md#schedule-short-sounds) for short timed
sequences and [the MIDI module](AUTHORING.md#read-notes-from-a-midi-keyboard)
for the notes of a keyboard.
