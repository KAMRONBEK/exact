# Write app logic in Kotlin

Write Kotlin `suspend` methods and synchronous direct functions in `app.kt`. Contract calls them by name. Exact compiles Kotlin to Android DEX, WebAssembly in the browser, and native code on iOS, watchOS, macOS, Linux and Windows (x64). A native app without `app.ts` ships no JavaScript engine.

Use it when you want Kotlin's coroutines, Android SDK APIs, or JVM/Android Maven libraries. An app can combine `app.kt` with `app.ts` and other [compiled languages](compiled-app-code.md). On Windows, Kotlin/Native uses MinGW. To combine Kotlin with Rust there, install the matching Rust target with `rustup target add x86_64-pc-windows-gnu` in the Exact checkout. Kotlin cannot be in one Windows app with Swift or Blood. Each source or direct function belongs to one file.

`app.kt` changes only with a new release of the app. If a function has to change in an [update over the air](../../@main/toolchain/guides/app.md#opt-a-build-into-signed-updates), write that function in `app.ts`.

## Share a Kotlin module

An app and any of its modules can each have an `app.kt`. Put the module's file beside its `module.contract`, for example in `modules/deck`. List `"local/deck"` in the app's `packages`. Put the module's compiler settings under `code` in `module.json`.

Leave out the Kotlin package declaration in `app.kt`. Use the same imports as in the app. Exact gives each module its own package. If both `local/deck` and `local/hand` declare `deal`, use `use deal as firstCard from "local/deck"` and `use deal as nextCard from "local/hand"` in the same Contract file. Both Kotlin files export `"deal"`.

## Write a function

In this example, one resource lists trips, a second one summarizes them over a zero-copy table, and a button adds a trip.

Create `app.json`, `app.contract`, and `app.kt` in a new folder called `trips`.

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

```kotlin app.kt
import exact.app.*
import exact.types.*

class App {
    private val added = ArrayList<Trip>()

    fun trips(): Table<Trip> {
        val builder = TableBuilder(Trip, 2 + added.size)
        builder.push(Trip(name = "Harbor", km = 4.0, minutes = 14.0))
        builder.push(Trip(name = "Forest", km = 18.0, minutes = 52.0))
        for (trip in added) {
            builder.push(trip)
        }
        return builder.finish()
    }

    fun summarize(trips: Table<Trip>, least: Double): Summary {
        var count = 0.0
        var km = 0.0
        var fastest = "none"
        var best = 0.0
        for (trip in trips) {
            if (trip.km < least) continue
            count += 1.0
            km += trip.km
            val speed = trip.km / trip.minutes
            if (speed > best) {
                best = speed
                fastest = trip.name
            }
        }
        return Summary(count = count, km = km, fastest = fastest)
    }

    fun addTrip(name: String, km: Double): Saved {
        val trimmed = name.trim()
        if (trimmed.isEmpty()) {
            throw ExactError.code("E_EMPTY", "A name is required")
        }
        added.add(Trip(name = trimmed, km = km, minutes = 30.0))
        return Saved(name = trimmed)
    }
}

val exactApp = exactExport(::App, "trips", "summarize", "addTrip")
```

For this Android example, install a JDK, Kotlin and the Android SDK as described under [Where it runs](#where-it-runs). After [building the CLI](start.md), run:

```sh
target/debug/exact dev android ../trips
```

The screen shows **Trips: 2, 22 km, fastest: Forest**. Select **Only long trips** to see **Trips: 1, 18 km**. Select **Add 12 km** with an empty field to see **Not saved: E_EMPTY**. When you save an edit of `app.kt`, Exact compiles only your changed Kotlin sources in a warm compiler worker to a new DEX file, restarts the app, and stays on the same screen.

To test the app, add `app.test.contract` and run `target/debug/exact test ../trips` (hostless) or `target/debug/exact test web ../trips` (WebAssembly in Chrome):

```contract-test app.test.contract
test "Adds a trip and refuses an empty name":
  expect text "summary" == "Trips: 2, 22 km, fastest: Forest"
  tap "save"
  expect text "save-code" == "Not saved: E_EMPTY"
  type "draft" "Coast"
  tap "save"
  expect text "summary" == "Trips: 3, 34 km, fastest: Coast"
```

- `app.kt` has no `package` declaration.
- The `val exactApp = exactExport(...)` line starts in column 1, once in the file, and names the class constructor (`::App`) and each source as Contract spells it.
- Methods can be ordinary functions or `suspend` functions.
- `exact.types.*` holds a Kotlin type for every record, string enum, and tagged enum in your Contract, generated from the same shared IR used by Rust, C, C++, Zig, Laser S, Blood, and Swift.
- `exact check` compiles `app.kt` too (pass `exact check android` to check against `android.jar` and Android Maven dependencies).

## Match the types

| Contract | Kotlin |
| --- | --- |
| `string` | `String` |
| `number` | `Double` |
| `bool` | `Boolean` |
| `unit` | `Unit` |
| `T?` | `T?` |
| `type Trip = { .. }` | `class Trip(...)` with `copy`, `equals`, `hashCode`, destructuring, and zero-copy lazy slab getters |
| `enum Size = "small" \| "large"` | `enum class Size` |
| `enum Draft = Clean \| Editing(text: string)` | `sealed class Draft` with `data object Clean` and `data class Editing(val text: String)` |
| `T[]` | `Table<T>` (implements `List<T>, RandomAccess`) if `T` is a flat record of numbers, booleans, and strings, otherwise `List<T>` |

On Android and in hostless `exact test`, both `Table<T>` and `Rows<T>` implement `List<T>` and `RandomAccess` over Exact's memory in a direct read-only `ByteBuffer` without copying rows up front. Standard `kotlin.collections` chains work directly on the table:

```kotlin
val longTrips = trips.filter { it.km > 5.0 }.sortedBy { it.name }
```

Each element reads only the columns you access, caches decoded strings on first read so sorting decodes each surviving string once, supports `copy(...)`, destructuring, `equals`, and `hashCode`, and retains the table's backing slab hold until `table.close()` or session close. `trips.rows()` retains the same slab hold, so rows stay valid even after the temporary `Table<T>` reference drops, and each buffer read fences the hold with `Reference.reachabilityFence` until the read finishes. Call `row.toOwned()` or `trips.toList()` to detach owned copies, `TableBuilder(Trip, capacity)` + `finish()` or `Table.fromList(Trip, list)` to build a table (copying untouched strings directly between slabs without decoding), or `val editor = trips.edit(); editor.set(0, trip); editor.finish()` to edit one.

A `Rows<T>` passed to a synchronous direct function is valid only while that direct call runs; reading it or a row from it after the call returns throws `IllegalStateException`. Copy with `toList()` or `Row.toOwned()` to keep values after the call returns.

Passing a received `Table<T>` straight back returns its handle without copying bytes. On Android, a table can be up to 2 GiB (JVM `ByteBuffer` limit); on the web, each turn batch is capped at 16 MiB and 256 MiB kept per opening.

## Keep values between calls

Your `App` class lives as long as the app runs, or until the person signs out of an account that Exact manages. Store state in ordinary properties of the class. All turns run on Exact's single turn thread and interleave only at suspension points, so instance properties need no lock.

Do not store app state in `object` singletons or top-level `var`s, because they outlive a sign-out. Implement `ClosableApp` if you need a `close()` hook to stop background work when Exact closes the opening.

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

```kotlin app.kt
import exact.app.*
import exact.types.*

private const val NOTES = "http://127.0.0.1:4801/notes"

class App {
    suspend fun notes(): Table<Note> =
        Http.get(NOTES).send().json(Note.tableCodec)

    suspend fun addNote(title: String): Note {
        val reply = Http.post(NOTES).json(title).send()
        if (reply.status != 201) {
            throw ExactError.code("E_NOTE", "The server said ${reply.status}")
        }
        return reply.json(Note)
    }
}

val exactApp = exactExport(::App, "notes", "addNote")
```

- `Http.get`, `Http.post`, `Http.put`, `Http.patch`, and `Http.delete` start a request, and `Http.request(method, url)` takes any method. Chain `.header(name, value)`, `.bearer(token)`, `.body(...)`, `.json(codec, value)`, `.timeout(milliseconds)`, or `.noTimeout()`.
- `reply.json(Note)` and `reply.json(Note.tableCodec)` decode strict RFC 8259 JSON without reflection or `kotlinx.serialization`, applying Contract defaults, skipping unknown fields, and throwing `E_JSON` with RFC 6901 paths on mismatch.
- Requests outside `grants` fail with `E_NETWORK`. Plain HTTP, local-network, timeout, and browser CORS rules follow [`app.rs`](rust.md#send-a-request).

### Stream replies, uploads, files, and background transfers

Call `.open()` instead of `.send()` to inspect status and headers as soon as they arrive and pull chunks on demand with slow-reader backpressure. Use `Http.bodyChannel()` with `.bodyStream(...)` to stream request bodies, `.onProgress { ... }` for foreground byte counts, `.bodyFile(...)` / `.bodyFileRange(...)` and `.saveToFile(...)` to transfer files without copying bytes through Kotlin, and `Http.backgroundDownload(...)` / `Http.backgroundUpload(...)` with `Http.transferEvents()` for `JobScheduler` background transfers on Android that resume across suspension and relaunch (refused on the web):

```kotlin
// Pull response chunks lazily with backpressure
Http.get(feedUrl).open().use { stream ->
    while (true) {
        val chunk = stream.chunk() ?: break
        process(chunk)
    }
}

// Stream a request body with foreground progress
val (sender, body) = Http.bodyChannel()
spawn {
    sender.use {
        it.send("part-1-")
        it.send("part-2")
    }
}
val reply = Http.post(uploadUrl)
    .bodyStream(body)
    .onProgress { p -> lastBytes = p.bytesDone }
    .send()

// Direct file upload, byte-range upload, and staged download
Http.put(fileUrl).bodyFile("draft.bin").send()
Http.put(rangeUrl).bodyFileRange("draft.bin", 0L, 4096L).send()
val saved = Http.get(archiveUrl).saveToFile("archive.bin")

// Background transfer persisting across suspension and relaunch (Android)
Http.transferEvents().use { events ->
    Http.backgroundDownload(archiveUrl, "offline.bin")
        .id("offline-pack")
        .start()
    while (true) {
        val ev = events.next() ?: break
        if (ev is Http.TransferEvent.Completed && ev.id == "offline-pack") break
    }
}
```

When `kotlinx.coroutines` is linked on Android, `stream.asFlow()` and `events.asFlow()` adapt streaming replies and transfer events directly to `Flow`.

### WebSockets and raw sockets

Declare `"net.websocket wss://chat.example.com"` in `grants` to open library-owned WebSockets backed by Exact's non-blocking `Selector` + `SSLEngine` transport on Android and `WebSocketStream` / `WebSocket` on the web. Sockets outlive the call that opened them until closed or the library closes, support custom handshake headers (native), subprotocols, text/binary/ping/pong frames, receive backpressure, and `split()` into independent send and receive handles:

```kotlin
val sock = Socket.connect("wss://chat.example.com/live")
    .protocol("chat.v1")
    .open()
val (tx, rx) = sock.split()
tx.sendText("hello")
val msg = rx.recv()
val closed = tx.close(4001, "done")
```

When `kotlinx.coroutines` is linked on Android, `sock.asFlow()` and `rx.asFlow()` expose incoming messages as a cold `Flow<Socket.Message>`. For raw TCP and UDP sockets on Android, use `java.net.ServerSocket`, `java.net.Socket`, and `java.net.DatagramSocket` directly inside `blocking { ... }` under the host OS sandbox (refused on the web).

### Do several things at once

On **Android and hostless `exact test`**, `app.kt` works directly with **`kotlinx.coroutines`** without name conflicts against `import exact.app.*`. Importing `kotlinx.coroutines.*` automatically links the bundled `kotlinx-coroutines-core-jvm` (or pin a specific version under `code.kotlin.dependencies` in `app.json`). Exact runs every `suspend` source on `ExactDispatcher`, so `coroutineScope`, `async`, `awaitAll`, and `withContext(Dispatchers.IO)` work natively and resume back on Exact's turn thread when off-thread work finishes:

```kotlin
import exact.app.*
import kotlinx.coroutines.*

class App {
    suspend fun load(url: String): String {
        val computed = withContext(Dispatchers.IO) {
            heavyDiskOrCryptoWork()
        }
        // Back on Exact's turn thread: safe to access App state and call Http.get(...)
        val reply = Http.get(url).send()
        return "$computed:${reply.status}"
    }
}
```

When an app does not use `kotlinx.coroutines`, Exact omits the coroutine bridge (`exact-coroutines.jar`), adding zero bytes to the APK.

For **WebAssembly** (and zero-dependency Android apps), `exact.app` provides lightweight stdlib concurrency helpers (`taskScope`, `fork`, `Task`, `awaitAll`, `yieldTurn`, and session-owned `spawn`):

```kotlin
val replies = taskScope {
    ids.map { id -> async { Http.get("$api/items/$id").send() } }.awaitAll()
}

spawn {
    try {
        Http.post(logUrl).body("opened").send()
    } catch (_: ExactError) {}
}
```

## Report a failure

Throw `ExactError.code("E_EMPTY", "A name is required")`. Contract reads both parts with `failure(..)`. Any other uncaught `Throwable` fails the turn and closes the library so the next call opens a fresh `App`, where `afterFailure()` returns `true`.

If a call had already sent a write before a library failure, Exact reports `E_UNKNOWN` and never resends the write automatically.

## Android SDK, sibling files, and Maven packages

On Android, `app.kt` is an ordinary Android Kotlin file:

- **Android SDK:** `import android.*` (for example `android.os.Build`, `android.util.Base64`, `android.net.Uri`, `android.graphics.Color`, `android.location.Location`) resolves automatically against the installed Android platform `android.jar` in `exact check android`, `exact dev android`, and `exact build android`. Call `androidContext<android.content.Context>()` (or `androidContextOrNull()`) for the app's `Application` `Context`, and use `Platform.mainThread { handles -> ... }` to reach the active `Activity` on the main thread.
- **Sibling `.kt` files:** Place helper `.kt` files beside `app.kt`; Exact discovers and compiles them automatically, or list explicit relative paths under `code.kotlin.sources` in `app.json`.
- **Maven and Android AAR packages without Gradle:** Declare Maven coordinates and optional repositories under `code.kotlin` in `app.json`:

```json app.json
{
  "name": "Sync",
  "app": { "id": "com.example.sync", "name": "Sync" },
  "code": {
    "kotlin": {
      "dependencies": [
        "com.squareup.okhttp3:okhttp:5.5.1",
        "androidx.room:room-runtime:2.8.5"
      ],
      "repositories": [
        "https://repo1.maven.org/maven2",
        "https://dl.google.com/dl/android/maven2"
      ],
      "plugins": ["allopen"],
      "manifestPlaceholders": {
        "mapsApiKey": { "env": "MAPS_API_KEY" },
        "authScheme": "com.example.sync"
      }
    }
  }
}
```

Exact resolves transitive dependencies using Gradle `.module` variant metadata (`android-runtime-elements` / `android-api-elements` / `jvm-runtime`) and Maven POMs (`<parent>`, `<properties>`, `<dependencyManagement>` BOMs, version ranges, Maven version ordering, and `<exclusions>`, dropping dependencies of versions that lose conflict resolution), merges full `.aar` packages (`AndroidManifest.xml`, `res/` compiled with `aapt2` and per-package `R.java`, `assets/`, `classes.jar`, `libs/*.jar`, consumer ProGuard rules, and `jni/<abi>/*.so`, deduplicating classes when a dependency overlaps Exact's own Android libraries), and writes SHA-256 checksums to `kotlin.lock.json` in the app directory. Run `exact dev android` to generate or update the lock file and commit it. Release builds refuse to run if it is missing or out of sync.

Google Play bundles keep the resources in each package's `res/` directory. Strings, drawables and themes use the same IDs as the compiled `R` classes, even when an Android module also supplies resources.

For distribution, replace `com.example.sync` in `app.id` with your registered application ID. Run the worker from a source checkout of Exact to prepare the input for [signing and exporting the bundle](../../@main/toolchain/guides/store.md#export-for-play).

```sh
python3 -B toolchain/mobile_worker.py android /path/to/sync \
  --version 1.0 --build-number 1 --icon /path/to/icon.png --out "$HOME/sync-module"
```

To try the example ID locally, add `--rehearsal`. You cannot submit a rehearsal to Google Play.

The Play bundle also carries library assets, JNI libraries and service descriptors. For example, set `code.kotlin.dependencies` to this list in `app.json` and run the rehearsal above after `exact check android` updates the lock file.

```json
[
  "com.jakewharton.threetenabp:threetenabp:1.4.8",
  "pl.droidsonroids.gif:android-gif-drawable:1.2.29",
  "org.slf4j:slf4j-simple:2.0.16"
]
```

In `base.zip`, look for `assets/org/threeten/bp/TZDB.dat`, `lib/arm64-v8a/libpl_droidsonroids_gif.so` and `root/META-INF/services/org.slf4j.spi.SLF4JServiceProvider`. Two libraries can supply the same asset or native library only if the names match exactly, including case, and the bytes match. A service provider registered by both a module and a Kotlin dependency appears once.

Play builds accept JNI libraries from Kotlin dependencies only for `arm64-v8a`. If a dependency ships native code, keep the default `host.android.abis` value of `["arm64-v8a"]`.

An AAR can have a `classes.jar` with no classes. Exact combines service providers from `classes.jar` and every JAR under `libs/`. For example, if two JARs register `demo.First` and `demo.Second` in `META-INF/services/demo.Spi`, use the interface’s class loader to find both providers from `app.kt`. The calling thread’s default loader may lack access to the APK.

```kotlin
java.util.ServiceLoader.load(demo.Spi::class.java, demo.Spi::class.java.classLoader)
    .map { it.name() }.sorted()
```

Here `demo.Spi` declares a `String name()` method. Exact limits a dependency’s `-keep class **` to its own classes. A rule that names your callback, its annotation or its library interface can still keep the callback in `app.kt`. If a dependency disables obfuscation, optimisation or shrinking for the app, the Android build reports the dependency, rule file and line. Choose a version that uses a scoped keep rule instead.

- **Manifest merging and your own `AndroidManifest.xml`:** Place an `AndroidManifest.xml` in the app directory, alongside `app.contract`, whenever an SDK needs a `<meta-data>` key, extra permissions, `<queries>`, `<application>` attributes (such as `android:networkSecurityConfig` or `android:largeHeap`), components, or Android manifest merger `tools:` rules (`tools:node="remove"`, `tools:node="replace"`, `tools:node="merge"`, `tools:replace`, `tools:remove`). Android merges the root manifest and packages the declared libraries even when the app has no `app.kt` or calls no Kotlin export. Their resources and consumer rules stay with the APK. The root manifest works with or without Maven dependencies, merges last with higher priority than AAR manifests and Exact's base manifest, and expands `${applicationId}` plus any values in `code.kotlin.manifestPlaceholders` (or `code.kotlin.android.manifestPlaceholders`), where values are literal strings or `{"env": "VAR"}` build-time environment lookups. AAR manifest merging is order-independent, merges standard root elements and `<application>` attributes, enforces `<uses-sdk android:maxSdkVersion>`, compares components against Exact's base manifest and modules so none is declared twice, keeps `activity-alias` targets across R8, and refuses unknown root elements, unresolved `${placeholder}` references, or conflicting attributes naming the packages.
- **Compiler plugins:** `code.kotlin.plugins` accepts bundled zero-cost compiler plugins shipped with `kotlinc` (`serialization`, `parcelize`, `allopen`, `noarg`, `sam-with-receiver`, `atomicfu`, `power-assert`). KSP is not included because it requires a separate annotation-processing compiler pass and runtime toolchain.

## Timers, clock, and randomness

Any number of timers can run at once on Android (`timerfd_create(CLOCK_MONOTONIC)`) and on the web without a coarse shared tick, and follow `clock +N` in `exact test` and `exact test web`:

```kotlin
import exact.app.*
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds

val start = ExactInstant.now()
sleep(50.milliseconds)
val elapsed = start.elapsed()

val ticks = interval(250.milliseconds)
ticks.next()

val value = withTimeout(5.seconds) { loadData() }
val timestampMs = nowMs()
val token = randomBytes(32)
```

## Follow the app's life

Read `Life.state()` or consume `Life.events()` (or `Life.eventsFlow()` when `kotlinx.coroutines` is linked) to observe `LifeEvent.Foreground`, `LifeEvent.Background`, `LifeEvent.MemoryWarning`, and `LifeEvent.TaskExpiring`:

```kotlin
spawn {
    Life.events().use { events ->
        while (true) {
            when (events.next() ?: break) {
                LifeEvent.Background -> flushState()
                LifeEvent.Foreground -> refresh()
                LifeEvent.MemoryWarning -> clearCaches()
                is LifeEvent.TaskExpiring -> stopWork()
            }
        }
    }
}
```

On Android 12+ and the web, `Life.beginBackgroundTask` is refused with `E_UNSUPPORTED`; use `Background` (`JobScheduler`) for deferred work.

## Keep secrets and hardware keys

Declare each secret or key name under `grants` in `app.json` (`"secret.keep api.token"`). Native stores enforce no 64 KiB cap (and are refused at build time on the web):

```kotlin
val opts = Secrets.Options(
    accessible = Secrets.Accessible.WHEN_PASSCODE_SET_THIS_DEVICE_ONLY,
    unlock = Secrets.UnlockPolicy.USER_PRESENCE,
    prompt = "Confirm your identity to read your token",
)
Secrets.write("api.token", "opaque".encodeToByteArray(), opts)
val token = Secrets.read("api.token", opts)
Secrets.delete("api.token", opts)

val keyOpts = Secrets.Keys.KeyOptions(accessible = Secrets.Accessible.WHEN_UNLOCKED_THIS_DEVICE_ONLY)
val key = Secrets.Keys.make("device_key", keyOpts)
val sig = Secrets.Keys.sign("device_key", payload, keyOpts)
val shared = Secrets.Keys.agree("device_key", peerPub, keyOpts)
```

On Android, secrets are sealed in Android Keystore AES-256-GCM (with RSA-OAEP + `BiometricPrompt` for biometric unlock policies), and `Secrets.Keys` backs P-256 keys in StrongBox with TEE fallback (`agree` requires Android 12 / API 31+; `decrypt` returns `E_UNSUPPORTED` on Android, where you use `agree` + AES-GCM).

## Read and write files

On Android, use `java.io.File` / `java.nio` directly inside `blocking { ... }` so slow I/O runs on the per-opening worker pool off Exact's turn thread, and ask `Files` for app folders, bundled assets, SAF picked files, `inotify` watches, and cross-platform private files:

```kotlin
val dirs = Files.dirs()
val welcome = Files.assetString("welcome.txt")
val bytes = blocking { java.io.File(dirs.data, "cache.bin").readBytes() }

Files.watch(dirs.data, recursive = false).use { watcher ->
    val change = watcher.next()
}

Files.Private.write("draft.txt", "hello")
val draft = Files.Private.readString("draft.txt")
```

`Files.pick` and `Files.openPicked` open user-chosen files via Storage Access Framework (`takePersistableUriPermission` + detached POSIX file descriptor). `Files.Private` also works on the web over Origin Private File System (OPFS).

## Run work in the background

Declare `"background.sync"` in `grants` and list each zero-argument Contract source under `background_tasks` in `app.json` (returning `unit`, `bool`, or `string`):

```kotlin
val avail = Background.availability()
Background.register(
    "sync",
    Background.TaskSpec.refresh("syncNow", earliestMs = 15L * 60L * 1000L, requiresNetwork = true),
)
Background.request("sync", Background.RequestSpec(earliestMs = 60_000L))
```

On Android, Exact schedules tasks through `JobScheduler` (`LibraryBackgroundService`, honoring Android's 15-minute recurring minimum) and wakes `app.kt` headlessly without opening an activity or JavaScript engine.

## Call device packages

Declare packages under `packages` in `app.json` (and any grants they require), then import from `exact.packages`. Exact generates typed Kotlin bindings only for the packages your app uses. The same imports work on Kotlin/Native, Android and the web.

```kotlin
import exact.app.*
import exact.packages.Device

val info = Device.getInfo()
Device.networkChanges().use { events ->
    val first = events.next()
}
```

When `kotlinx.coroutines` is linked on Android, `Device.networkChanges().asFlow()` exposes package events as a `Flow` that unsubscribes automatically on cancellation.

## Reach native UI on the main thread

On Android, run a synchronous closure on the UI thread (`Looper.getMainLooper()`) with `Platform.mainThread`. Its `PlatformHandles` parameter (`handles.activity`, `handles.application`, `handles.classLoader`) is borrowed strictly for the closure and must not be stored past return (refused on the web):

```kotlin
val density = Platform.mainThread { handles ->
    handles.activity?.resources?.displayMetrics?.density ?: 1.0f
}
```

With Kotlin/Native, import `exact.app.*` to use the same closure with `windowScene`, `window` and `viewController` on iOS, `application` and `device` on watchOS, `window` on macOS, `gtkWindow` on Linux or `hwnd` on Windows. Each handle is nullable. Use it only while the closure runs.

## Stream values to a screen and wake resources

To push live updates to a Contract resource without polling, take a trailing `Stream<T>` (latest-value, coalesced to the display frame rate) or `EveryStream<T>` (every-value, lossless with bounded backpressure) parameter. Both handles are thread-safe (`push` / `trySend` / `send` / `sendBlocking`), transfer `Table<R>` without copying, and transfer `Bytes` by borrowed handle into a `string` resource. Because JVM and Wasm garbage collection is non-deterministic, Exact closes a stream cleanly when its source method returns unless you call `out.keepOpen()` and hold the handle on your app instance.

Call `refresh("sourceName")`, `refreshMany(...)`, `refreshAll()`, or keep a thread-safe `Refresher` from `refresher()` to wake one or all Contract resources owned by this library from any thread:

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

```kotlin app.kt
import exact.app.*
import exact.types.*

class LiveFeedApp {
    private var priceFeed: Stream<Price>? = null
    private var count = 1

    suspend fun livePrice(out: Stream<Price>) {
        out.send(Price(amount = 10.0, currency = "USD"))
        out.send(Price(amount = 25.0, currency = "USD"))
        priceFeed = out.keepOpen()
    }

    suspend fun countTicks(out: EveryStream<Double>) {
        for (n in 1..3) {
            out.send(n.toDouble())
        }
        out.close()
    }

    suspend fun rawChunk(out: Stream<Bytes>) {
        out.send(Bytes("ok"))
        out.close()
    }

    fun readStatus(): String = "v$count"

    suspend fun bumpStatus(): String {
        count += 1
        refresh("readStatus")
        return "v$count"
    }
}

val exactApp = exactExport(
    ::LiveFeedApp,
    "livePrice",
    "countTicks",
    "rawChunk",
    "readStatus",
    "bumpStatus",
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

## Call Kotlin from TypeScript

`app.ts` can call a synchronous top-level Kotlin function directly over zero-copy tables on Android, iOS, macOS, Linux, Windows, the web and in hostless `exact test`. List the function in `direct = listOf(...)`:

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

```kotlin app.kt
import exact.app.*
import exact.types.*

fun total(orders: Rows<Order>, least: Double): Total {
    var amount = 0.0
    var count = 0.0
    for (order in orders) {
        if (order.price >= least) {
            amount += order.price * order.quantity
            count += 1.0
        }
    }
    return Total(amount = amount, orders = count)
}

val exactApp = exactExport(direct = listOf("total"))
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

To export both sources and direct functions from one file, write `val exactApp = exactExport(::App, "trips", "addTrip", direct = listOf("total"))`. Direct functions take numbers, booleans, strings, `Rows<T>`, or `Table<T>`, and return a number, boolean, `String`, `Unit`, flat record, or `Table<T>`.

A `Rows<T>` parameter passed to a direct function (and any row read from it) is valid only for the duration of that call; accessing it after the call returns throws `IllegalStateException`. Copy what needs to outlive the call with `orders.toList()` or `order.toOwned()`, or take `Table<T>` instead.

## Where it runs

Set `EXACT_JAVA_HOME` or `JAVA_HOME` to a JDK 17 or later. The examples use JDK 21. For Android and the browser, unpack `kotlin-compiler-2.5.0.zip` from [Kotlin 2.5.0](https://github.com/JetBrains/kotlin/releases/tag/v2.5.0) and set `EXACT_KOTLIN_HOME` to the `kotlinc` folder. Android also needs the Android SDK under `ANDROID_HOME`.

**Android and the browser.** Android runs DEX on ART with access to Android APIs, Maven libraries and compiler plugins. The browser runs Kotlin/Wasm with garbage collection. Its import check allows the Kotlin runtime and Exact imports. A page has no JVM, native UI handles, raw TCP or UDP sockets, system secret store or closed-tab background work. Use HTTP and WebSockets while the tab is open. Static pages have no Contract collections. Keep each WebAssembly turn within 16 MiB.

**Web pages rendered at build time.** For `render=build` and `web.url_states`, Exact runs Kotlin on the build machine as it does for `exact test`. Use only answers determined by the arguments. The [checks for changing answers](rust.md#answers-fixed-at-build-time) catch common clock reads such as `Clock.System.now()` but can miss a read inside a dependency. Use `render=client` to read the visitor’s clock in WebAssembly.

**Native toolchain.** From the same release download the Kotlin/Native 2.5.0 archive for the build machine. Check the archive against the release checksum and point `EXACT_KOTLIN_NATIVE_HOME` to the unpacked folder containing `bin/konanc`. Kotlin/Native keeps target dependencies under `KONAN_DATA_DIR` or its default cache. Populate that cache before building offline.

| Build machine | Archive |
| --- | --- |
| Apple silicon | `kotlin-native-prebuilt-macos-aarch64-2.5.0.tar.gz` |
| Linux x64 | `kotlin-native-prebuilt-linux-x86_64-2.5.0.tar.gz` |
| Windows x64 | `kotlin-native-prebuilt-windows-x86_64-2.5.0.zip` |

**Native dependencies.** Put a prebuilt library for the target in its own section, for example `"macos": {"libraries": ["libs/calc.klib"]}` inside `code.kotlin`. To bind C, use `cinterop`. The following entry generates `demo.calc` bindings for iOS and compiles the implementation with the app. It also accepts a Kotlin/Native definition file. Keep Android Maven dependencies under `code.kotlin.android`. Their JVM bytecode needs a JVM or ART. Use platform imports such as `platform.UIKit` in sources for that target.

```json
{
  "code": {
    "kotlin": {
      "ios": {
        "cinterop": [{
          "name": "Calc",
          "package": "demo.calc",
          "headers": ["clib/calc.h"],
          "headerFilter": ["clib/*"],
          "sources": ["clib/calc.c"]
        }]
      }
    }
  }
}
```

**Mac and iPhone.** Install Xcode for the platform SDKs. A one-source release produced a 0.84 MB stripped Mac library and a 2.39 MB iOS Simulator archive before the app's final link. A development session keeps the compiler JVM alive between saves. The first build compiles the kit and generated types. After that, editing one line took 2.27 s on Mac and 1.65 s for the Simulator. Kotlin/Native still generates machine code and links each changed library.

**Linux.** Use the x64 toolchain on Linux. The release has no Linux ARM64 build compiler. Cross-compile `linux_arm64` on a supported build machine using Kotlin/Native's LLVM tools and target sysroot. The ARM64 release library with tables and direct functions took 1.45 MB. An edit cross-compiled on a Mac took 29.07 s.

**Windows.** Kotlin/Native targets Windows x64 only (not Windows Arm). Use the x64 toolchain and its MinGW dependencies. The same release library took 1.55 MB. A warm edit took 29.79 s. The desktop compiler starts a fresh JVM per build even when the library caches are warm. Kotlin/Native links with the C runtime of MinGW, so on Windows `app.kt` cannot share an app with `app.swift` or `app.blood`, which use Microsoft's. Windows has no Contract collections.

**iPhone widgets.** Set a widget’s `refresh` to a source exported by `app.kt`. For a source called `nextTrains`, implement `suspend fun nextTrains(now: Double): List<SnapshotTimelineEntry>`. Import the generated timeline entry and props from `exact.types`. Grant `net.fetch` for any origin the refresh reads.

**Apple Watch.** A Watch Contract can call the sources in `app.kt`. Inside `Platform.mainThread`, the handles give you the current `WKApplication` and `WKInterfaceDevice`. Exact links the [Kotlin/Native targets](https://kotlinlang.org/docs/native-target-support.html) with 64-bit pointers, `watchosSimulatorArm64` (tier 2) and `watchosDeviceArm64` (tier 3). The tier 2 `watchosArm64` target uses 32-bit pointers and cannot link to the 64-bit host.

**Testing.** `exact test` uses a JVM on Mac and Linux and Kotlin/Native on Windows. A JVM cannot load code that imports UIKit or another native SDK. Exercise those calls on the target. `exact test web` uses the browser. For `render=build` and `web.url_states`, the build calls pure sources through the same local library as `exact test`. Keep time, mutable state and device calls on client routes.

Sizes are decimal MB, excluding the host. Times are the median of three one-line development rebuilds with warm caches, excluding launch. See the [capability table](../../@main/app-library/CAPABILITIES.md) and [compiled-code limits](rust.md#platform-and-packaging-limits).
