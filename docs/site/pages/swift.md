# Write app logic in Swift

Write Swift `async` methods and synchronous direct functions in `app.swift`. Contract calls them by name. Exact compiles Swift to native code on Apple platforms, Android, Linux and Windows, and to WebAssembly in a browser. A native app without `app.ts` ships no JavaScript engine.

Use it when you want Swift's concurrency, Swift packages, or Apple system frameworks such as `CryptoKit`, `Accelerate`, `CoreML`, `HealthKit`, or `UIKit`. An app can combine `app.swift` with `app.ts` and other [compiled languages](compiled-app-code.md). On Windows, Swift and Kotlin cannot be in one app. Each source or direct function belongs to one file.

`app.swift` changes only with a new release of the app. If a function has to change in an [update over the air](../../@main/toolchain/guides/app.md#opt-a-build-into-signed-updates), write that function in `app.ts`.

## Write a function

In this example, one resource lists trips, a second one summarizes them over a zero-copy table, and a button adds a trip.

Create `app.json`, `app.contract`, and `app.swift` in a new folder called `trips`.

```json app.json
{
  "name": "Trips",
  "app": { "id": "com.example.trips", "name": "Trips" }
}
```

```contract app.contract
type Trip = {
  name: string,
  km: number,
  minutes: number,
}

type Summary = {
  count: number,
  km: number,
  fastest: string,
}

type Saved = {
  name: string,
}

component App:
  state least = 0
  state draft = ""
  resource trips = trips() as shape Trip[] else empty()
  resource summary = summarize(trips, least) as shape Summary
  mutation saved as shape Saved refreshes trips
  derive saveCode = match failure(saved) { case some(f) => f.code, case none => "" }
  action edit(v: string):
    draft = v
  action save:
    send saved = addTrip(draft, 12)
  action onlyLong:
    least = 10
  view:
    column gap=8 padding=16:
      text `Trips: ${summary.count}, ${summary.km} km, fastest: ${summary.fastest}` testId="summary"
      button "Only long trips" press=onlyLong testId="long"
      input value=draft input=edit aria-label="Name" placeholder="Name" testId="draft"
      button "Add 12 km" press=save testId="save"
      if saveCode != "":
        text `Not saved: ${saveCode}` role="status" testId="save-code"
```

```swift app.swift
import ExactApp
import ExactTypes

final class App {
  var added: [Trip] = []

  func trips() throws -> Table<Trip> {
    var builder = TableBuilder<Trip>(capacity: 2 + added.count)
    try builder.push(Trip(name: "Harbor", km: 4.0, minutes: 14.0))
    try builder.push(Trip(name: "Forest", km: 18.0, minutes: 52.0))
    for trip in added {
      try builder.push(trip)
    }
    return builder.finish()
  }

  func summarize(_ trips: Table<Trip>, _ least: Double) -> Summary {
    var count = 0.0
    var km = 0.0
    var fastest = "none"
    var best = 0.0
    for trip in trips {
      if trip.km < least { continue }
      count += 1.0
      km += trip.km
      let speed = trip.km / trip.minutes
      if speed > best {
        best = speed
        fastest = trip.name
      }
    }
    return Summary(count: count, km: km, fastest: fastest)
  }

  func addTrip(_ name: String, _ km: Double) throws -> Saved {
    let trimmed = String(
      name.drop(while: { $0.isWhitespace }).reversed().drop(while: { $0.isWhitespace }).reversed()
    )
    if trimmed.isEmpty {
      throw ExactError.code("E_EMPTY", "A name is required")
    }
    added.append(Trip(name: trimmed, km: km, minutes: 30.0))
    return Saved(name: trimmed)
  }
}

let exactApp = exactExport(App.self, "trips", "summarize", "addTrip")
```

For this Mac example, use Xcode with Swift 6 and a clone of the Exact repository. For other hosts, see [Where it runs](#where-it-runs). After [building the CLI](start.md), run this from the clone with the path of your folder:

```sh
target/debug/exact dev macos ../trips
```

The window shows **Trips: 2, 22 km, fastest: Forest**. Select **Only long trips** to see **Trips: 1, 18 km**. Select **Add 12 km** with an empty field to see **Not saved: E_EMPTY**. When you save an edit of `app.swift`, the app restarts with the new code and stays on the same screen.

To test the app, add this file and run `target/debug/exact test ../trips`:

```contract-test app.test.contract
test "Adds a trip and refuses an empty name":
  expect text "summary" == "Trips: 2, 22 km, fastest: Forest"
  tap "save"
  expect text "save-code" == "Not saved: E_EMPTY"
  type "draft" "Coast"
  tap "save"
  expect text "summary" == "Trips: 3, 34 km, fastest: Coast"
```

A test answers the requests of `app.swift` as it does those of `app.ts`. See [Answer a request from compiled app code](testing.md#answer-a-request-from-compiled-app-code).

- The `let exactApp = exactExport(...)` line starts in column 1, once in the file, and names the class and each source as Contract spells it.
- Methods can be synchronous or `async`, throwing or non-throwing.
- `ExactTypes` holds a Swift type for every record, string enum, and tagged enum in your Contract. Exact generates this module on every build from the same shared IR used by Rust, C, C++, Zig, Laser S, Blood, and Kotlin.
- `exact check` compiles `app.swift` too (pass `exact check ios` to type-check against the iOS SDK). If a signature differs from Contract, the compiler error points at your method.

## Match the types

| Contract | Swift |
| --- | --- |
| `string` | `String` |
| `number` | `Double` |
| `bool` | `Bool` |
| `unit` | `Void` |
| `T?` | `T?` |
| `type Trip = { .. }` | `struct Trip` with fields in Contract's order |
| `enum Size = "small" \| "large"` | `enum Size: String` |
| `enum Draft = Clean \| Editing(text: string)` | `enum Draft { case clean; case editing(text: String) }` |
| `T[]` | `Table<T>` if `T` is a flat record of numbers, booleans, and strings, otherwise `[T]` |

A `Table<T>` and `Rows<T>` both conform to `RandomAccessCollection` and share rows with Exact without a copy. Iterate with `for row in trips`, index with `trips[0]`, chain standard collection methods such as `trips.filter { $0.km > 5 }.sorted { $0.name < $1.name }`, or materialize owned copies with `trips.toArray()`. Both `table.rows` and every element returned from a `Table<T>` retain the backing slab so escaped views and rows stay valid even after the temporary `Table<T>` drops, and `table.edit()` copies on write whenever any copy, `Rows<T>` view, or row reference shares the slab (or mutates in place when uniquely owned). Build a table on any thread with `TableBuilder<T>(capacity:)` or `try Table(rows)`.

A `Rows<T>` passed to a synchronous direct function is valid only while that direct call runs; copy with `toArray()` or `Row.toOwned()` to keep values after it returns.

You can keep a `Table<T>` across an `await`, in a property of your `App` class, or read it on another thread. Passing a received `Table<T>` straight back returns its handle without copying any bytes. A table holds up to 4 GiB, limited only by IBSL v1's 32-bit offsets and device memory.

## Keep values between calls

Your `App` class lives as long as the app runs, or until the person signs out of an account that Exact manages. Store state in ordinary properties of the class. All turns run on Exact's single turn thread and interleave only at `await` points, so instance properties need no lock.

Do not store app state in `static` properties or file-level globals, because they outlive a sign-out. Conform your class to `ClosableApp` if you need a `close()` hook to stop background threads when Exact closes the opening.

To keep data between launches, send it to your server, or use a [collection](data.md) where your host supports it.

## Send a request

List each server under `grants` in `app.json`. This app reads notes and adds one:

```json app.json
{
  "name": "Notes",
  "app": { "id": "com.example.notes", "name": "Notes" },
  "grants": ["net.fetch http://127.0.0.1:4801"]
}
```

```contract app.contract
type Note = {
  id: string,
  title: string,
  stars: number = 0,
  tag: string?,
}

component App:
  state draft = ""
  resource notes = notes() as shape Note[] else empty()
  mutation added as shape Note refreshes notes
  derive problem = match failure(added) { case some(f) => f.message, case none => "" }
  action edit(v: string):
    draft = v
  action add:
    send added = addNote(draft)
  view:
    scroll width="100%" height="100%":
      column gap=8 padding=16:
        for note in notes key=note.id:
          text note.title
        input value=draft input=edit aria-label="Title" placeholder="Title"
        button "Add" press=add
        if problem != "":
          text problem role="status"
```

```swift app.swift
import ExactApp
import ExactTypes

private let notesURL = "http://127.0.0.1:4801/notes"

final class App {
  func notes() async throws -> Table<Note> {
    try await HTTP.get(notesURL).send().json()
  }

  func addNote(_ title: String) async throws -> Note {
    let reply = try await HTTP.post(notesURL).json(title).send()
    if reply.status != 201 {
      throw ExactError.code("E_NOTE", "The server said \(reply.status)")
    }
    return try reply.json()
  }
}

let exactApp = exactExport(App.self, "notes", "addNote")
```

- `HTTP.get`, `HTTP.post`, `HTTP.put`, `HTTP.patch`, and `HTTP.delete` start a request, and `HTTP.request(method, url)` takes any method. Chain `.header(name, value)`, `.bearer(token)`, `.body(...)`, `.json(value)`, `.timeout(milliseconds:)`, or `.noTimeout()`.
- A `HTTP.Reply` has `status`, `headers`, `header(name)`, `body`, `text()`, and `json()`. Status codes such as 404 are replies, not errors.
- `reply.json()` and `request.json(value)` encode and decode generated `ExactTypes` and `Table<T>` without `Codable` or Foundation. Unknown fields are skipped, Contract defaults apply, and mismatches throw `E_JSON` with an RFC 6901 pointer path (such as `/items/1/title`).
- Requests outside `grants` fail with `E_NETWORK`. Plain HTTP rules, local-network grants, and idle timeouts follow the same rules as [`app.rs`](rust.md#send-a-request).

### Stream replies, uploads, files, and background transfers

Call `.open()` instead of `.send()` to inspect status and headers as soon as they arrive and pull chunks on demand with slow-reader backpressure. Use `HTTP.bodyChannel()` with `.bodyStream(_:)` to stream request bodies (full-duplex on HTTP/2 and supporting HTTP/1.1 servers), `.onProgress(_:)` for foreground byte counts, `.bodyFile(_:)` / `.bodyFileRange(_:start:length:)` and `.saveToFile(_:)` to move file payloads on the host without copying bytes through Swift, and `HTTP.backgroundDownload(_:to:)` / `HTTP.backgroundUpload(_:from:)` with `HTTP.transferEvents()` for `URLSession` background transfers that survive app suspension and relaunch:

```swift
// Pull response chunks lazily with backpressure
let stream = try await HTTP.get(feedURL).open()
for try await chunk in stream {
  process(chunk)
}

// Stream a request body with foreground progress
let (sender, body) = HTTP.bodyChannel()
try ExactApp.spawn {
  try? await sender.send("part-1-")
  try? await sender.send("part-2")
  sender.close()
}
let reply = try await HTTP.post(uploadURL)
  .bodyStream(body)
  .onProgress { p in lastBytes = p.bytesDone }
  .send()

// Direct file upload, byte-range upload, and staged download
_ = try await HTTP.put(fileURL).bodyFile("draft.bin").send()
_ = try await HTTP.put(rangeURL).bodyFileRange("draft.bin", start: 0, length: 4096).send()
let saved = try await HTTP.get(archiveURL).saveToFile("archive.bin")

// Background transfer persisting across suspension and relaunch
let events = try HTTP.transferEvents()
_ = try await HTTP.backgroundDownload(archiveURL, to: "offline.bin")
  .id("offline-pack")
  .start()
for await ev in events {
  if case .completed(id: "offline-pack", let status, _, _, _) = ev {
    break
  }
}
```

### WebSockets and raw sockets

Declare `"net.websocket wss://chat.example.com"` in `grants` to open library-owned WebSockets backed by `Network.framework` (`NWConnection` + RFC 6455 framing). Sockets outlive the call that opened them until closed or the library closes, support custom handshake headers, subprotocols, text/binary/ping/pong frames, pull-based receive backpressure, and `split()` into independent send and receive handles:

```swift
let sock = try await Socket.connect("wss://chat.example.com/live")
  .header("X-Client", "exact")
  .protocol("chat.v1")
  .open()
let (tx, rx) = sock.split()
try await tx.sendText("hello")
for try await msg in rx {
  if case .text(let text) = msg {
    handle(text)
    break
  }
}
let closed = try await tx.close(code: 4001, reason: "done")
```

For raw TCP and UDP sockets, use `Network.framework` or POSIX (`Darwin`) sockets directly inside `ExactApp.blocking { ... }` under the host OS sandbox.

### Do several things at once

While one method awaits a reply, other calls proceed without waiting. Use Swift structured concurrency (`async let` or `withThrowingTaskGroup`) to run any number of requests in flight at once, and `ExactApp.spawn` for session-owned background work that outlives the calling source and ends when the library closes:

```swift
let replies: [HTTP.Reply] = try await withThrowingTaskGroup(of: (Int, HTTP.Reply).self) { group in
  for (index, id) in ids.enumerated() {
    group.addTask {
      (index, try await HTTP.get("\(api)/items/\(id)").send())
    }
  }
  var ordered = Array<HTTP.Reply?>(repeating: nil, count: ids.count)
  for try await (index, reply) in group {
    ordered[index] = reply
  }
  return ordered.compactMap { $0 }
}

try ExactApp.spawn {
  _ = try? await HTTP.post(logURL).body("opened").send()
}
```

## Report a failure

Throw `ExactError.code("E_EMPTY", "A name is required")`. Contract reads both parts with `failure(..)`. Any other `Error` thrown by a source fails that turn and closes the library so the next call opens a fresh `App`, where `ExactApp.afterFailure()` returns `true`.

A Swift trap (failed precondition, force-unwrap of `nil`, out-of-bounds index, arithmetic overflow) terminates the process and cannot be caught across the C interface. Check bounds and optionals explicitly and throw `ExactError` for recoverable errors.

If a call had already sent a write before a library failure, Exact reports `E_UNKNOWN` and never resends the write automatically.

## Sibling files, Swift packages, and system frameworks

Place helper `.swift` files beside `app.swift`; Exact compiles them into the same module automatically (excluding `Package.swift`), or list explicit relative paths under `code.swift.sources` in `app.json`.

To use Swift packages, add either a standard `Package.swift` beside `app.swift` or a `code.swift.packages` list in `app.json`:

```json app.json
{
  "name": "Analyzer",
  "app": { "id": "com.example.analyzer", "name": "Analyzer" },
  "code": {
    "swift": {
      "packages": [
        { "path": "../MyKit", "products": ["MyKit"] },
        { "url": "https://github.com/apple/swift-numerics", "from": "1.0.0", "products": ["Numerics"] }
      ],
      "frameworks": ["Accelerate", "CryptoKit"],
      "ios": {
        "frameworks": ["CoreML", "HealthKit"],
        "infoPlist": {
          "NSHealthShareUsageDescription": "Read workout distance to summarize trips.",
          "MapsAPIKey": { "env": "MAPS_API_KEY" }
        },
        "entitlements": {
          "com.apple.developer.healthkit": true
        }
      },
      "watchos": {
        "infoPlist": {
          "NSHealthShareUsageDescription": "Read heart rate during workouts."
        },
        "entitlements": {
          "com.apple.developer.healthkit": true
        }
      },
      "macos": {
        "entitlements": {
          "com.apple.security.network.client": true
        }
      }
    }
  }
}
```

- For remote packages, `exact check` and `exact dev` write `Package.resolved` beside `app.swift`. Commit that file so a release can use the same revisions.
- Local SwiftPM packages are inspected via `swift package dump-package`, so edits inside custom target `path:` directories, resources, headers, or binary artifacts trigger rebuilds.
- On Apple hosts, SwiftPM packages with resources (`Bundle.module` `.bundle`s), multi-slice dynamic or static `.xcframework` binary targets, C/C++ targets, and Swift macro compiler plugins are built, embedded, signed, and linked automatically. `-lc++` is linked only when a package contains C++ sources.
- Select dependencies for one target under `code.swift.ios`, `macos`, `watchos`, `android`, `web`, `linux` or `windows`. A package for Android, web, Linux or Windows must provide a library product that builds for that SDK. An Apple binary framework cannot link on those systems. Hostless `exact test` uses the build machine’s SDK.
- `code.swift.infoPlist` and `code.swift.entitlements` (top-level or under `ios`, `macos`, and `watchos`) merge into the app's `Info.plist` and code-signing entitlements on device and Simulator builds without duplicate keys: array keys (`UIBackgroundModes`, `LSApplicationQueriesSchemes`, `BGTaskSchedulerPermittedIdentifiers`, `UIAppFonts`, `com.apple.security.application-groups`, `keychain-access-groups`, `com.apple.developer.associated-domains`) union with Exact's entries, and scalar or dictionary keys override Exact's default. Any string value can read a build-time environment variable with `{"env": "VAR"}` so API keys stay out of `app.json`; an unset variable fails the build.
- On supported Apple hosts, you can `import UIKit`, `import SwiftUI`, `import CoreML`, `import HealthKit`, `import CryptoKit`, `import Accelerate`, or any other Apple SDK framework directly in `app.swift`, and access active window and view-controller handles on the main thread through `Platform.mainThread`.

## Timers, clock, and randomness

Any number of timers can run at once on Apple `kqueue` (`EVFILT_TIMER`, `NOTE_NSECONDS | NOTE_CRITICAL`) without rounding or a coarse tick, and follow `clock +N` in `exact test`:

```swift
import ExactApp

let t0 = ExactInstant.now()
try await sleep(for: .milliseconds(50))
let elapsed = t0.elapsed()

for try await _ in interval(.milliseconds(250)) {
  break
}

let value = try await withTimeout(.seconds(5)) {
  try await loadData()
}
let timestampMs = nowMs()
let token = randomBytes(32)
```

## Follow the app's life

Read `Life.state()` or iterate `Life.events()` (`AsyncSequence` of `LifeEvent`: `.foreground`, `.background`, `.memoryWarning`, `.taskExpiring(UInt64)`), and request brief background finish time with `Life.beginBackgroundTask(name:)`:

```swift
try ExactApp.spawn {
  guard let stream = try? Life.events() else { return }
  for await event in stream {
    switch event {
    case .background: await flushState()
    case .foreground: await refresh()
    case .memoryWarning: clearCaches()
    case .taskExpiring: stopWork()
    }
  }
}

let task = try await Life.beginBackgroundTask(name: "flush")
defer { task.end() }
```

On iOS this calls `UIApplication.beginBackgroundTask`; on macOS it calls `ProcessInfo.beginActivity`.

## Keep secrets and hardware keys

Declare each secret or key name under `grants` in `app.json` (`"secret.keep api.token"`). Native stores enforce no 64 KiB cap:

```swift
let opts = Secrets.Options(
  accessible: .whenPasscodeSetThisDeviceOnly,
  unlock: .userPresence,
  prompt: "Confirm your identity to read your token"
)
try await Secrets.write("api.token", bytes: Array("opaque".utf8), options: opts)
let token = try await Secrets.read("api.token", options: opts)
try await Secrets.delete("api.token", options: opts)

let keyOpts = Secrets.Keys.KeyOptions(accessible: .whenUnlockedThisDeviceOnly)
let key = try await Secrets.Keys.make("device_key", options: keyOpts)
let sig = try await Secrets.Keys.sign("device_key", data: payload, options: keyOpts)
let shared = try await Secrets.Keys.agree("device_key", peerPublicKey: peerPub, options: keyOpts)
```

Biometric unlock policies on iOS require `apple.permissions.NSFaceIDUsageDescription` in `app.json`, and `.accessGroup` requires `host.ios.keychainGroups`; `exact check` reports missing grants or keys before a build starts. `Secrets.Keys` backs P-256 keys (`make`, `publicKey`, `sign`, `decrypt` ECIES, `agree` ECDH, `delete`) in Apple Secure Enclave (or Keychain P-256 on Simulators).

## Read and write files

Use Foundation or Darwin file I/O directly inside `ExactApp.blocking { ... }` so slow I/O never stalls Exact's turn thread, and ask `Files` for app folders, bundled assets, user-picked files, OS watches, and private storage:

```swift
let dirs = try await Files.dirs()
let welcome = try await Files.assetString("welcome.txt")
let path = dirs.data + "/cache.bin"
let bytes: [UInt8] = try await ExactApp.blocking {
  Array(try Data(contentsOf: URL(fileURLWithPath: path)))
}

let watcher = try await Files.watch(dirs.data, recursive: false)
for await change in watcher {
  handleChange(change)
}

try await Files.Private.write("draft.txt", string: "hello")
let draft = try await Files.Private.readString("draft.txt")
```

`Files.pick` and `Files.openPicked` open user-chosen files or folders through security-scoped URL bookmarks. App Group `dirs.shared` requires `host.ios.appGroups` or `host.macos.appGroups`.

## Run work in the background

Declare `"background.sync"` in `grants` and list each zero-argument Contract source under `background_tasks` in `app.json` (returning `unit`, `bool`, or `string`):

```swift
let avail = try await Background.availability()
try await Background.register(
  "sync",
  spec: .refresh("syncNow", earliestMs: 15 * 60 * 1000, requiresNetwork: true)
)
try await Background.request("sync", spec: Background.RequestSpec(earliestMs: 60_000))
```

On iOS, Exact registers `BGTaskScheduler` slots at launch and wakes `app.swift` headlessly without opening a screen or JavaScript engine.

## Call device packages

Declare packages under `packages` in `app.json` (and any grants they require), then `import ExactPackages`. Exact generates typed Swift bindings only for the packages your app actually uses, so unused packages add zero code or size:

```swift
import ExactApp
import ExactPackages

let info = try await ExactPackages.Device.getInfo()
for try await net in try ExactPackages.Device.networkChanges() {
  if net.connection == .wifi { break }
}
```

Package event streams conform to `AsyncSequence` and unsubscribe automatically when the loop exits or the call is cancelled.

## Reach native UI on the main thread

Run a `@MainActor` closure on the host's main thread with `Platform.mainThread`. Its `PlatformHandles` parameter is non-copyable (`~Copyable`) and borrowed strictly for the closure so a dismissed screen cannot dangle:

```swift
let scale: Double = try await Platform.mainThread { handles in
  #if os(iOS)
    return Double(handles.window?.screen.scale ?? 1.0)
  #elseif os(macOS)
    return Double(handles.macosWindow?.backingScaleFactor ?? 1.0)
  #else
    return 1.0
  #endif
}
```

On iOS, `handles.windowScene`, `handles.window`, and `handles.viewController` provide the active `UIWindowScene`, `UIWindow`, and root `UIViewController`; on macOS, `handles.macosWindow` provides the active `NSWindow`.

On Android, use `rawJavaVM`, `rawClassLoader`, `rawAndroidApplication` and `rawAndroidActivity` with JNI. On Linux use `rawLinuxGtkWindow`, and on Windows use `rawWindowsHWND`. A handle can be absent when no window is showing. Keep all access inside the closure.

## Stream values to a screen and wake resources

To push live updates to a Contract resource without polling, take a trailing `Stream<T>` (write `ExactApp.Stream<T>` in files that also `import Foundation` to disambiguate from `Foundation.Stream`) or `EveryStream<T>` (every-value, lossless with bounded backpressure) parameter. Both handles are `Sendable` and can emit from any thread (`push` / `trySend` / `send` / `sendBlocking`), transfer `Table<R>` without copying, and transfer `Bytes` by borrowed handle into a `string` resource. Keep a `Stream` handle on `self` to leave the feed open after the method returns; dropping the last reference closes the stream cleanly.

Call `refresh("sourceName")`, `refreshMany([...])`, `refreshAll()`, or keep a `Sendable` `Refresher` from `try refresher()` to wake one or all Contract resources owned by this library from any thread:

```json app.json
{
  "name": "LiveFeed",
  "app": { "id": "com.example.livefeed", "name": "LiveFeed" }
}
```

```contract app.contract
type Price = {
  amount: number,
  currency: string,
}

component App:
  resource price = livePrice() as shape Price
  resource ticks = countTicks() as shape number
  resource raw = rawChunk() as shape string else empty()
  resource status = readStatus() as shape string else empty()
  mutation bumped as shape string
  action bump:
    send bumped = bumpStatus()
  view:
    column padding=16:
      text `${price.amount}:${price.currency}` testId="price"
      text `${ticks}` testId="ticks"
      text raw testId="raw"
      text status testId="status"
      button "Bump" press=bump testId="bump"
```

```swift app.swift
import ExactApp
import ExactTypes

final class LiveFeedApp {
  private var priceFeed: Stream<Price>?
  private var count = 1

  func livePrice(_ out: Stream<Price>) async throws {
    try await out.send(Price(amount: 10.0, currency: "USD"))
    try await out.send(Price(amount: 25.0, currency: "USD"))
    priceFeed = out
  }

  func countTicks(_ out: EveryStream<Double>) async throws {
    for n in 1...3 {
      try await out.send(Double(n))
    }
    out.close()
  }

  func rawChunk(_ out: Stream<Bytes>) async throws {
    try await out.send(Bytes("ok"))
    out.close()
  }

  func readStatus() -> String {
    "v\(count)"
  }

  func bumpStatus() throws -> String {
    count += 1
    try refresh("readStatus")
    return "v\(count)"
  }
}

let exactApp = exactExport(
  LiveFeedApp.self,
  "livePrice",
  "countTicks",
  "rawChunk",
  "readStatus",
  "bumpStatus"
)
```

```contract-test app.test.contract
test "Streams values and refreshes owned resources":
  clock +50
  expect text "price" == "25:USD"
  expect text "ticks" == "3"
  expect text "raw" == "b2s="
  expect text "status" == "v1"
  tap "bump"
  expect text "status" == "v2"
```

## Use threads and the system

On a native host, `app.swift` is ordinary Swift code. It can call Apple frameworks, open sockets, or run CPU work on background threads (`DispatchQueue.global()` or `Thread`), calling `try ExactApp.waker().wake()` to notify Exact when off-thread work completes. `grants` cover requests sent through Exact (`HTTP.get`, etc.) and do not confine native code directly.

## Call Swift from TypeScript

`app.ts` can call a synchronous top-level Swift function directly with zero-copy tables. List the function after `direct:` in `exactExport`:

```json app.json
{
  "name": "Orders",
  "app": { "id": "com.example.orders", "name": "Orders" }
}
```

```contract app.contract
type Order = {
  price: number,
  quantity: number,
}

type Total = {
  amount: number,
  orders: number,
}

component App:
  resource report = report(5) as shape string
  view:
    column padding=16:
      text report testId="report"
```

```swift app.swift
import ExactApp
import ExactTypes

func total(_ orders: Rows<Order>, _ least: Double) -> Total {
  var amount = 0.0
  var count = 0.0
  for order in orders {
    if order.price >= least {
      amount += order.price * order.quantity
      count += 1.0
    }
  }
  return Total(amount: amount, orders: count)
}

let exactApp = exactExport(direct: "total")
```

```ts app.ts
import { total } from "exact:app";
import { table } from "exact:table";

const orders = table.Order([
  { price: 4, quantity: 10 },
  { price: 12.5, quantity: 2 },
  { price: 30, quantity: 1 },
]);

export function report(least: number): string {
  const { amount, orders: count } = total(orders, least);
  return `${count} orders, ${amount}`;
}
```

To export both sources and direct functions from one file, write `let exactApp = exactExport(App.self, "trips", "addTrip", direct: "total")`. Direct functions take numbers, booleans, strings, `Rows<T>`, or `Table<T>`, and return a number, boolean, `String`, nothing, a flat record of numbers and booleans, or `Table<T>`. Throw `DirectError(code)` to report a non-zero error code to TypeScript.

A `Rows<T>` parameter passed to a direct function (and any `RowRef` read from it) is valid only for the duration of that call; accessing it after the call returns traps. Copy what needs to outlive the call with `orders.toArray()` or `order.toOwned()`, or take `Table<T>` instead.

## Localize a language picker

A language picker can use the device's locale data directly from bundled `app.ts` on iOS, macOS, Android and Windows. It needs no `app.swift` or bundled list of names. On the web the browser supplies the same calls.

Windows loads [system ICU](https://learn.microsoft.com/windows/win32/intl/international-components-for-unicode--icu-) on first use. On Windows versions before Windows 10 version 1903, the first call throws `TypeError` if `icu.dll` is missing. On Linux, `exact check` refuses both constructors. The Linux package requires no ICU installation, and distributions can ship only versioned library and symbol names.

Use `maximize()` to fill in likely subtags. For example, `ja` expands to `ja-Jpan-JP`, `zh-Hant` gets the region `TW`, and `en-GB` keeps its explicit region. Use `minimize()` to remove likely subtags. The native `Intl.Locale` constructor takes a tag or another locale. An invalid tag throws `RangeError`. Pass the region in the tag because a second argument other than `undefined` throws `TypeError`.

Create these files in a new folder. The picker names JPY explicitly because a language tag alone cannot tell you which currency to show.

```json app.json
{
  "name": "Picker",
  "app": { "id": "com.example.picker", "name": "Picker" }
}
```

```contract app.contract
type Labels = {
  language: string,
  region: string,
  currency: string,
}

component App:
  state lang = "en"
  resource ja = labels("ja", lang) as shape Labels
  action german:
    lang = "de"
  view:
    column padding=20 gap=10:
      text `${ja.language} / ${ja.region} / ${ja.currency}` testId="japan"
      button "Deutsch" press=german testId="de"
```

```ts app.ts
export function labels(tag: string, displayLanguage: string) {
  const locale = new Intl.Locale(tag).maximize()
  const names = (type: 'language' | 'region' | 'currency', code: string) =>
    new Intl.DisplayNames([displayLanguage, 'en'], {type}).of(code) ?? code
  return {
    language: names('language', locale.language),
    region: locale.region ? names('region', locale.region) : '',
    currency: names('currency', 'JPY'),
  }
}
```

The first row reads `Japanese / Japan / Japanese Yen`. Press **Deutsch** to see `Japanisch / Japan / Japanischer Yen`.

`Intl.DisplayNames` chooses one available display locale in the order given. If none matches, it uses the system default. `resolvedOptions().locale` gives the choice. To name a script, use `new Intl.DisplayNames("en", {type: "script"}).of("Latn")`. A missing name returns the code by default. Set `fallback: "none"` to get `undefined` instead. A malformed code still throws `RangeError`.

The system supplies the wording. Android and Windows request ICU's short names for `short` and `narrow`. Foundation supplies one width and one local form for a language tag. On Windows and Apple devices, English can show “United States” for `US` even with `short` or `narrow`, and “English (United Kingdom)” for `en-GB` even with `languageDisplay: "dialect"`.

For a comparison with Chrome 159, the picker maximized and minimized 46 tags and named each language, region, script and JPY in English, German, Arabic and French. All minimized tags and currency names agreed. The iOS simulator and macOS 27.3.1 agreed on all 1,104 values. The table lists where Foundation and Android 9 ICU differed from Chrome. Wording can change with the OS version.

| Input | System result | Chrome result |
| --- | --- | --- |
| `Hant` in `zh-Hant`, `zh-HK` and `yue`, Foundation and Android | Traditional Han, Traditionelles Chinesisch, الهان التقليدية, sinogrammes traditionnels | Traditional, Traditionell, التقليدية, traditionnel |
| `Hans` in `zh-CN`, Foundation and Android | Simplified Han, Vereinfachtes Chinesisch, الهان المبسطة, sinogrammes simplifiés | Simplified, Vereinfacht, المبسطة, simplifié |
| `ur` in Foundation | `ur-Aran-PK` with Nastaliq, Nastaliq, نستعليق, nastaliq | `ur-Arab-PK` with Arabic, Arabisch, العربية, arabe |
| `CN` in Foundation | China mainland, “China, Festland”, بر الصين الرئيسي, Chine continentale | China, China, الصين, Chine |
| `yue` and `HK` in Arabic in Foundation | الكانتونية and هونج كونج | الكَنْتُونية and هونغ كونغ |
| `TR` in English on Android | Turkey | Türkiye |
| `nb` in German and Arabic on Android | Norwegisch Bokmål and بوكمول النرويجية | Norwegisch (Bokmål) and النرويجية بوكمال |
| `Deva` and `VN` in French on Android | dévanâgarî and Vietnam | dévanagari and Viêt Nam |

## Minimum system versions

`app.swift` requires **macOS 14.0+**, **iOS 16.0+**, or **watchOS 26.0+**.

- On **macOS 15+ and iOS 18+**, Exact runs every call on a custom `TaskExecutor` pinned to Exact's turn thread, so structured child tasks stay on the turn thread without touching the global pool.
- On **macOS 14 and iOS 16–17**, `TaskExecutor` does not exist in the OS Swift runtime, so Exact automatically falls back to a `SerialExecutor`-backed `TurnActor` using `assumeIsolated` (introduced in Swift 5.9 / macOS 14 / iOS 17 and back-deployed through the Xcode Swift runtime to iOS 16).
- Lowering below macOS 14 / iOS 16 is not supported because the custom `SerialExecutor` enqueue hooks (`UnownedJob` / `ExecutorJob`) required for deterministic turn draining were added in Swift 5.9.

## Where it runs

Use Xcode with Swift 6 for Apple apps and widgets. For Android, web, Linux and Windows install [Swift 6.4.4](https://www.swift.org/download/) and set `EXACT_SWIFT_TOOLCHAIN` to its toolchain directory. The Android and WebAssembly SDKs need the matching swift.org compiler. Xcode's compiler uses a different SDK layout. Run the command for the target you need with the swift.org toolchain on your path.

```sh
swift sdk install https://download.swift.org/swift-6.4.4-release/android-sdk/swift-6.4.4-RELEASE/swift-6.4.4-RELEASE_android.artifactbundle.tar.gz --checksum 02cbb6152920de71709c135d21e4b6797ee136825f834ed68396246f4a20f770
swift sdk install https://download.swift.org/swift-6.4.4-release/wasm-sdk/swift-6.4.4-RELEASE/swift-6.4.4-RELEASE_wasm.artifactbundle.tar.gz --checksum 01e9c7af493f398d545050d5279901fff0fd9f3d0bd2fb345fd5ea862063a734
```

For an unpacked SDK set `EXACT_SWIFT_ANDROID_SDK` or `EXACT_SWIFT_WASM_SDK` to its `.artifactbundle`. Keep Apple frameworks under `code.swift.ios` or `code.swift.macos`. A SwiftPM package must compile for the target SDK. Guard system imports with `#if canImport(...)`. Commit `Package.resolved` before a release with remote dependencies.

**Android.** Install the Android SDK and NDK 27 or later under `ANDROID_HOME`. The ARM64 measurements used API 29 and NDK 29.0.14206865. Exact links Swift statically into `libexact_app_code.so` for each ABI and discards unused sections. The APK stores the aligned library uncompressed so Android can load it directly. A source returning a string added 6.63 MB stripped. Reading a Foundation date cost another 4 KB. Asking `Locale` for a localized language name pulled in ICU and brought the total to 54.63 MB. For a compressed download, the small library deflated to 2.48 MB and the localized one to 21.28 MB. Check the final library size in the build output. A warm edit took 0.49 s.

**Web.** The SDK builds a `wasm32-unknown-wasip1` module. The adapter supplies the browser imports. The same source added 4.13 MB of Wasm, 1.47 MB gzipped, and a warm edit took 0.47 s. Localized language names brought the module to 46.82 MB, 18.37 MB gzipped. `print` writes to the browser console. Swift keeps its stack across an `await` whose answer is ready, so a loop over thousands of ready answers, such as the results of a task group, can use up the 1 MB stack. Call `await Task.yield()` in such a loop. Use HTTP or WebSockets in a tab. The browser cannot open raw TCP or UDP sockets, lend a native window, access the system secret store, or resume background work after the tab closes. Static pages have no Contract collections. A WebAssembly turn holds at most 16 MiB.

**Web pages rendered at build time.** For `render=build` and `web.url_states`, Exact runs Swift on the build machine as it does for `exact test`. Use only answers determined by the arguments. The [checks for changing answers](rust.md#answers-fixed-at-build-time) catch common clock reads such as `Date()` but can miss a read inside a dependency. Use `render=client` to read the visitor’s clock in WebAssembly.

**Linux.** Install the native Swift toolchain, a C linker and `readelf`. Keep the runtime libraries beside the app library. On ARM64 a release with tables and direct calls used 0.80 MB for the library and 11.80 MB for its dependencies, or 79.52 MB of dependencies with Foundation and ICU. A warm edit took 0.55 s.

**Windows.** Install the Swift toolchain, Windows SDK and Visual Studio C++ Build Tools. If the Swift platform SDK is outside the installation, point `SDKROOT` to `Windows.sdk`. Leave out `--out` or name a folder, and distribute that folder or the zip that `--release` writes. A single executable cannot carry the adjacent runtime DLLs. On x64 the library used 1.74 MB and its DLLs 7.59 MB, or 54.89 MB of DLLs with Foundation and ICU. A warm edit took 1.52 s.

Sizes are decimal MB of release code, excluding the host. Compressed sizes use level 9. Times are the median of three one-line development rebuilds with the kit cached, excluding launch. Run `exact test` on Mac, Linux or Windows to exercise the same sources without opening a window. Run `exact test web` to check browser behavior. See the [capability table](../../@main/app-library/CAPABILITIES.md) for host restrictions.
