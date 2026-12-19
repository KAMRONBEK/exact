# Observe

Sends Expo Observe's performance metrics, custom events and crashes from an Exact app, under Observe's metric names. It works on iOS, macOS, Android, Linux and the web.

## Turning it on

Add these fields to `app.json`:

```json
"launch": ["observe"],
"moduleConfig": { "observe": { "projectId": "<Expo project id>" } }
```

These settings are optional:

- `endpoint` (default `https://o.expo.dev`);
- `sampleRate` (0–1, decided per install). An install outside the sample sends only feedback;
- `dispatchingEnabled`;
- `dispatchInDebug`. A development build sends nothing unless this is true.
- `redact` (default `false`) limits what Observe records automatically. See [Redaction](#redaction).

On Apple, the launch part installs the crash handlers (below), starts a network-path monitor and enables battery monitoring on iOS. Its deferred service loads after startup; a direct native query can load it on demand.

Android reports its OS version, device model, and the APK's `versionName` and `versionCode` as the app version and build number. Linux and the web report `app.json`'s `version` and no build number. Android's launch-module interface does not expose battery or connectivity facts, so those attributes are omitted.

## Redaction

Set `"redact": true` inside `moduleConfig.observe` when a URL, view label or error can identify a record in your app.

- Observe keeps timings, declared route patterns such as `/entry/:id` and fixed categories. An unmatched route becomes `(not found)`. It omits URLs, route parameter values, boot labels and the TTI trace, changes and item names. Web requests omit the referrer and credentials.
- Errors keep a standard error type or become `Error`. Native reports keep numeric signal and exception information. Android exceptions become `NativeCrash`. Apple records a panic as an abort without writing a panic note. MetricKit frames keep only a binary UUID and a nonnegative offset. Observe omits exception text, source locations, symbols and Android stack strings.
- **The app still chooses what to send.** Event names, custom attributes (including `observeAttributes`) and feedback IDs pass through. Keep personal data out of them. App, build, device, installation and session metadata still identify reports.
- Observe omits log bodies and display names. Feedback needs a rating and keeps its scale, ID and any attributes.

Observe applies these rules before writing a shared queue or pending crash file. A later diagnostic respects the crashed session's setting. A sender with redaction enabled skips rows from writers that did not mark them as protected. Changing this setting does not erase older local history or protect data another build collects with redaction off.

## Metrics

| Metric | From | To |
|---|---|---|
| `expo.app_startup.cold_launch_time` / `warm_launch_time` | process start | launch end: didFinishLaunching on Apple, the display opening on Linux, the host starting on Android |
| `expo.app_startup.ttr` | launch end (page activation on the web) | the first frame on screen |
| `expo.app_startup.tti` | launch end | the first frame where nothing on screen is loading (below) |
| `expo.navigation.cold_ttr` / `warm_ttr` / `tti` | the input (or commit) that changed the route | the same marks for the new screen; `tti` only with `cold_ttr` (a screen shown before, as on a back or a tab seen before, has none) |
| `expo.updates.download_time` (Apple) | the first file requested | the update staged |

## Time to interactive

TTI is the first frame where nothing on screen is loading. Loading means any of these:

- a resource showing its placeholder (its `else`), until its answer lands;
- a stream, until its first message;
- an `after(ms)` task with `ms` ≤ 1000, until it runs;
- the host still drawing: images, canvas, SVG;
- an element marked `aria-busy="true"`.

These don't hold TTI:

- **A background refresh.** This is a request for a resource already showing an answer (kept from the last launch, baked, or settled).
- **A mutation the app sends.**

`aria-busy` is how an app marks anything else as still loading, for example `column aria-busy=(not ready)`. TTI waits until no element is busy. It can delay TTI, never advance it.

Work that starts when a frame is presented, such as a task on `page.presented` that runs a splash's `after(ms)`, holds TTI on Apple, Android and Linux. On the web, TTI can settle before the page learns it was presented, so that work may not hold it.

With the default `redact: false`, the TTI metric carries `exact.tti.trace`, which lists what was outstanding over time, in ms from process start.

## Custom events

```
observe("checkout.completed", Checkout(items=n, total=t), "info")
observeAttributes(Tier(tier="pro"))   // merged into every later event
observeError("cart unavailable", "CartError")
```

The message and custom type in the `observeError` example require the default `redact: false`. Construct the attribute shape in place. Observe applies these rules.

- an event name is 1–256 characters and doesn't start with `expo.`;
- keys starting with `expo.` and the keys `session.id` and `event.name` are dropped;
- at most 128 attributes are kept.

A service sends the rows it queues 5 seconds after the first of them, and at once when the app leaves the foreground: when the page hides on the web and Android, on `willResignActive` and `didEnterBackground` on iOS, and when the app hides on macOS. iOS holds a background task until that send ends, but it can still suspend the app first; what was not sent goes when the app runs again.

On Apple, the local `recent` query reports `sent: true` only for rows acknowledged by the server. Rows skipped by configuration or sampling, or rejected without a retry, advance processing without reporting delivery.

The web exporter drops queued rows when configuration, sampling or development mode prevents dispatch. It retains metadata only for the current session and sessions with queued rows.

Tabs share an IndexedDB queue per app. The first write imports pending rows from `localStorage`. A Web Lock lets one tab send at a time. It commits each removal before the next sender reads the queue. Other tabs can append while a request is in flight. If the sender closes before recording a reply, the next sender retries those rows. A request the server accepted just before the tab closed can therefore arrive again. Without IndexedDB, the exporter falls back to `localStorage`. Duplicate sends are possible when either IndexedDB or Web Locks is unavailable.

On Linux and Android, the processes of an app share one queue file; each changes it under a file lock, and one process at a time sends it. Android keeps the queue, install ID and pending crash records under its app cache directory; Linux uses `XDG_STATE_HOME`, defaulting to `~/.local/state`. Startup has a 30-second deadline; a pending activation or resource reports a timeout without a TTI value. Android's render and interactive marks wait for the reader's frame-presentation acknowledgements. Its APK's SHA-256 identifies the build for cold and warm launches. The exporter subscribes after startup and replays the journal's retained events. Headless runs keep the bounded in-memory journal but do not start the exporter or emit startup metrics. Refused dispatches drop these hosts' pending rows; Apple retains rows with `sent: false`.

## Crashes

A crash is stored at the next launch as a fatal `native.exception` log (`expo.error.source` `nativeCrash`), for the session and build that crashed, and sent with the other rows. A session sends at most one crash; a later record of the same crash adds nothing.

The crash text and full stacks described below require the default `redact: false`.

| Host | Captures | `exception.type` | `exception.message` | `exception.stacktrace` |
|---|---|---|---|---|
| iOS and macOS | a fatal signal or a Rust panic, then MetricKit's crash diagnostic | `panic`, the signal (`SIGSEGV`), an Objective-C exception's name, or `NativeCrash` when a diagnostic names neither | the panic's message, else the termination reason and the exception's message, else `fatal signal <n>` | MetricKit's frames as `<binary> + <offset>`, with `expo.crash.binary_uuids` |
| iOS simulator, tvOS | a fatal signal or a Rust panic | `panic` or the signal | the panic's message or `fatal signal <n>` | `at <file>:<line>` after a panic |
| Android | a Rust panic, a Kotlin or Java exception, and on Android 11+ a fatal native signal | `panic`, the exception's class, the signal, or `NativeCrash` when Android names none | the panic's message, `Throwable.toString()` with up to 5 `Caused by:` lines, `fatal signal <n>`, or `NativeCrash` | `at <file>:<line>`, or up to 50 `StackTraceElement` lines |
| Linux | a Rust panic | `panic` | the panic's message | `at <file>:<line>` |

The web sends no crashes.

On Apple, the signal record is written at the crash, in the app's Application Support directory, and the signal then goes to the handler installed before Observe's. MetricKit gives the diagnostic at a later launch, often within a day, and it fills in the stack of a row not yet sent; a row sent first keeps no stack. A panic keeps its type and message, so one bug groups the same whatever the timing; a signal's row takes an Objective-C exception's name and the termination reason only when the diagnostic comes before the send. The device names frames in system libraries; frames in the app and its frameworks need the build's dSYMs. Upload the zip of `<name>.dSYM` and `<name>.dSYMs/` (see [the reference](../../docs/reference.md)) from the error page's **Upload debug symbols**, or from the project's Observe, Debug symbols page.

On Android, the exception handler chains to the one installed before it, normally Android's, which shows the crash dialog. A native signal comes from `ApplicationExitInfo` at the next launch, matched to its session by process ID and name. A native crash before the first frame is not reported, and a process with only widgets records nothing. Release frames name R8's map ID, `(r8-map-id-<id>:<line>)`. The build's `mapping.txt` is in `outputs/mapping/release/` under the app's Android build directory, `target/android/app/` in the app's directory (`host/android/app/build/<app>/` of the Exact checkout for an app under its `apps/`), and the next build replaces it, so keep it with the release to map these frames back.

## Feedback

Sending a message requires the default `redact: false`. With redaction on, only the two rated examples send feedback, and both omit the message.

```
observeFeedback("checkout", message)                      // a message only
observeFeedback("checkout", message, 8)                   // a rating on 0 to 10
observeFeedback("checkout", message, stars, 1, 5, Context(screen=s))
```

`observeFeedback(id, message[, rating[, min, max]][, Shape(key=value)])` sends what expo-observe's `Observe.reportFeedback` sends: an `expo.feedback` log, info severity, whose body is the message. The id says where in the app the feedback was collected; Observe groups reports by it. The app draws the form.

- the id must not be blank, and a report needs a message or a rating; a blank message is none;
- a rating is a whole number within its scale, and the scale's ends are whole numbers with 0 ≤ min < max ≤ 10 (0 to 10 when left out); a rating that is not a finite number is none;
- the message is cut to 4096 characters, and the attributes follow the rules above;
- `expo.feedback.id`, `expo.feedback.rating`, `expo.feedback.scale.min` and `expo.feedback.scale.max` are added after the app's attributes, so none can replace them.

A report that breaks a rule is dropped with a line on stderr (the console on the web). Feedback is sent outside the `sampleRate` sample too, as expo-observe sends it; `dispatchingEnabled: false` and a development build without `dispatchInDebug` drop it. The text can hold personal data: declare it in the iOS privacy manifest (`NSPrivacyCollectedDataTypeOtherUserContent`), the App Store privacy label and the Google Play Data safety form.

## Tests

`modules/observe/tests/wire.json` is one fixture that all three encoders must produce:
`bun test ./modules/observe/tests/wire.test.mjs` checks Swift and JS. `bun test ./modules/observe/tests/tabs.test.mjs` runs the web service in two tabs of one Chromium profile. `cargo test -p exact-painted --test observe` checks Rust, including dispatch, retry, sampling and panic recovery.
