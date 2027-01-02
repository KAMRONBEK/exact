# LLP 1279: How compiled app code is built, run and shared

**Type:** RFC
**Status:** Draft
**Systems:** App sources, the TypeScript carrier, grants, host services, platform builders, delivery, the web publisher
**Related:** LLP 1172 (P1, P3, P9, P11, P12, P15, P17, P18), LLP 1172.005 (E19, E20), LLP 1172.008.003 (D3), LLP 1172.010 (E11), LLP 1172.014 (E7), LLP 1172.026 (§3.2, §8), LLP 1177.010, LLP 1198.001 (D2), LLP 1208 (D1, D6), LLP 1208.001, LLP 1229 (D1, D2), LLP 1279.000, LLP 1279.001
**Scope:** The foundations for app code in languages other than TypeScript: how it is compiled and run, how it exchanges data with Exact and TypeScript, and what an edit costs in time and disk. LLP 1279.000 says what such code can do. Implementer: the app-code lane. First consumer: `apps/caltrain`. Games and per-frame drawing stay as they are.
**Governs:** `apps/chat-rust/`, `app-library/`, `services/authority/`, `services/http/`, `services/sockets/`, `services/timers/`, `services/secrets/`, `services/files/`, `apple/tool/src/build/app_code.rs`, `apple/tool/src/build/watch.rs`, `apple/watch/WatchApp.swift`, `apple/watch/WatchDriver.swift`, `apple/src/mac_calls/library.rs`, `apple/src/library_http.rs`, `apple/src/library_sockets.rs`, `apple/src/library_services.rs`, `apple/native-views/LibraryHttp.swift`, `apple/native-views/LibraryHttpTransfers.swift`, `apple/native-views/LibrarySockets.swift`, `apple/native-views/LibraryServices.swift`, `apple/background/BackgroundHost.swift`, `apple/background/BackgroundIbex.swift`, `android/tool/src/app_code.rs`, `android/hybrid/src/app_library.rs`, `android/hybrid/src/library_http.rs`, `android/hybrid/src/library_services.rs`, `android/hybrid/src/jni/app_library_http.rs`, `android/hybrid/src/jni/app_library_sockets.rs`, `android/hybrid/app/src/main/java/exact/android/appcode/`, `host/linux/src/app_code.rs`, `host/linux/src/app_code_services/`, `host/linux/src/providers/compiled.rs`, `host/linux/src/library_http.rs`, `host/linux/src/library_http/`, `host/windows/app/`, `cli/src/ops/release/service_probes.rs`, `web/src/app_data_code.rs`, `js/api/src/direct.rs`, `js/ts-build/src/direct.rs`, `js/ibex/src/capsec_direct.rs`

## Properties

| Id | Statement | Check | Status |
|---|---|---|---|
| `1279/native-in-a-release` | A release for a native host runs app code as machine code from its own compiler, except Kotlin on Android, and adds no WebAssembly interpreter (D2). | `cd apps/chat-rust && exact build macos --release && exact build ios --sdk simulator --release && exact build android --abis arm64-v8a --release` | unmeasured |
| `1279/a-call-is-cheap` | On a phone, a direct call from TypeScript to a compiled function costs at most 1 µs more than the function itself (D1). | `cargo run --release -p exact-library-carrier --example cost` | unmeasured |
| `1279/reads-in-place` | Native code reads a table or bytes that Exact holds at the address where they lie, and a row that TypeScript does not read makes no JavaScript object (D4). | `cargo test -p exact-library-carrier --test library read_range_slices_in_place_on_native && cargo test -p exact-js-ibex --lib --features direct capsec_direct::tests` | holds |
| `1279/edit-in-two-seconds` | Where D2 allows an edit without an install, an edit to one file of app code is on screen within 2 s of the save (D2, D5). | `EXACT_BIN="$PWD/target/debug/exact" bun test web/tests/app-code-browser.test.mjs -t 'exact dev web reloads on app.rs edit'` | fails |
| `1279/bounded-disk` | The build outputs for app code stay under one limit per person, whatever the number of apps and checkouts (D5). | `du -sk apps/chat-rust/.exact app-library/chat-bench/.exact` | unmeasured |
| `1279/one-suite` | A supported language passes the suite of LLP 1279.000 in a release on every native host and on the web, and every other difference between languages is in one table (D6). | `cargo test -p exact-cli --test all -- --ignored app_code_suite::unified_suite_runs_every_works_cell_and_verifies_every_gap_still_fails` | fails |

## Summary

- **App code is native,** at full speed, on iOS, Android, macOS, Windows and Linux. That is why an author
  chooses a compiled language (D2).
- **There is one small C interface,** and every language uses it. A source that waits takes events and
  returns work. A calculation is a plain function call (D1).
- **Tables and bytes are shared without copying.** They live in Exact, outside every language, and TypeScript and
  native code read them in place. Seven languages read one Ibex table this way in a trial (D4).
- **An edit restarts the app** at the same place with a new library. WebAssembly is for the web, and for an edit on an
  iPhone (D2).
- **Native code is not held to its grants.** Exact says so and does not try to prevent it (D3).
- **An author compiles their own code and no part of Exact,** and disk use has a limit (D5).
- **Nine languages are planned beside TypeScript,** and Go and C# when someone asks for them. Each has a way onto every native host (D6).

## Problem

Exact has two interfaces for Rust, with different abilities (LLP 1279.000). Adding abilities to
either would leave four questions open:

- **Trust.** `app.ts` cannot open a socket without a grant. Rust linked into the app can.
- **Iteration.** Seeing an edit to Rust on a phone takes a native build and an install.
- **Data.** Ibex can share tables and bytes with native code without copying. Exact has the format of those tables, in
  `app-library/slab/src/lib.rs`, `js/value/src/slab.rs`, and, for the web's collections, `store/collection-host/typed-slab.js`. On macOS, iOS, Android, and the web, `app.rs` reads those tables directly in direct calls and through `EXACT_CALL` views.
- **Languages.** Each language could get its own binding, and each binding its own faults.

## Design

### D1. Sources are called in turns, and functions directly

| | A source | A function |
|---|---|---|
| Use | Requests, sign-in, files, sockets, state | A calculation on its arguments |
| Can wait, ask Exact for work, or use the app's state | Yes | No |
| Called from | Contract and `app.ts`, which waits for the answer | `app.ts`, which gets the answer at once |
| Runs on | A thread that Exact keeps for the library | The thread of its caller |
| Crosses as | A record in a batch | A typed C call that the build generates |

**A source is called in turns.** A turn gives the library a batch of events. The library runs until nothing in it
can go on, and returns a batch of work for Exact to do (LLP 1279.000 D3). The library exports one function, `exact_library_<name>`, which takes an `exact_platform` and returns this table:

```c
typedef struct { const uint8_t *data; size_t length; } exact_bytes;
typedef struct { uint64_t handle; exact_bytes bytes; } exact_view;

typedef struct {
    exact_bytes records;
    const exact_view *views;
    size_t view_count;
} exact_batch;

typedef struct {
    uint64_t opening; /* never used twice in a session */
    void *context;    /* valid until the process ends */
    void (*wake)(void *context, uint64_t opening); /* any thread, at any time */
} exact_host;

typedef struct {
    uint32_t version;   /* of this interface */
    uint32_t size;      /* of this struct */
    exact_bytes exports; /* what it offers. Constant, as this table is */
    const void *const *functions; /* the direct ones, in the order of exports */
    size_t function_count;
    void *(*open)(const exact_host *host);
    int32_t (*turn)(void *app, const exact_batch *events, exact_batch *work);
    void (*release)(void *app);
    void (*close)(void *app);
    void (*drop_view)(uint64_t handle); /* any thread, also after close. May be NULL */
} exact_library;

typedef struct {
    void *java_vm;      /* on Android. Null elsewhere */
    void *class_loader; /* the app's own, on Android. Null elsewhere */
} exact_platform; /* valid until the process ends */
```

- **`records` is the batch,** in the plan's encoding. A record names a table or bytes by its place in `views`.
- **What lives how long.** `open` copies `host`, and returns `NULL` if it cannot start. The events are valid until `turn` returns. The work is valid until `release`, which Exact calls once after
  each turn that returned 0, also when it refuses the work. A turn that returned anything else leaves nothing to release. A view in work with a nonzero `handle` is library-owned memory that Exact borrows past `release` until it calls `drop_view(handle)` once, from any thread, including after `close`; the library's code is never unloaded, so that memory outlives the opening. Handle 0 in work is copied by Exact before `release`.
- **One thread.** Exact makes all of these calls on one thread, which it keeps for this library in this session. It is not the main one, so slow app code never holds a frame.
- **`close` waits for the threads that the app's code started** before it returns. Exact frees what the library kept only after that. A thread that never ends keeps its library from closing, and so from opening again, but it does not hold the session.
- **`wake` takes the number of the opening,** and Exact ignores one that names a closed library. So a thread that a library left behind can call it at any time. The turn that follows sees what the thread wrote before its call. The `context` leads to the session, so that Exact needs no table of
  all sessions (P12). It is a few words that stay allocated until the process ends, once for each library in a session. Exact also drops a reply that was meant for a closed library.
- **An app can link several libraries.** The build hides every symbol except the one function, as it does for Rust modules
  on Apple systems. Without this, two libraries that each contain a language's own runtime do not link. On Windows each library is a DLL. Each source belongs to one library (LLP 1172.026 §3.2), and the build refuses a name that two of them answer.
- **On Android a library gets the Java virtual machine and the class loader.** The thread that Exact keeps for a library has no Java frame, so Java's own lookup finds none of the app's classes on it.
  A direct function has no session and needs its class too, so both come with the first call and not with `open`.
- **`exports` lists what the library offers:** each source and function, with its kind, its name and the SHA-256 of its types, written out in full
  with the names of their fields in order.
- **The plan names one owner for each source.** Exact refuses a library of another version, or one that does not offer something that the plan or `app.ts` takes from it, with the same types. A library can offer more than is taken.
  Exact does not open one from which nothing is taken.

**A function is called directly.** The build generates its C declaration and a typed import for `app.ts`. It takes records and
views. It returns a value of fixed size, a borrowed `exact_view` for a `Table<T>` (released once through `drop_view` when the JavaScript handle is collected), or writes into memory that its caller gives it. It has no session and no way to call Exact, so it cannot enter the TypeScript that waits for it.
Its time does not count towards the two seconds after which Ibex stops an endless loop of `app.ts`.
Two threads can call it at once, so it keeps nothing between calls. A number other than 0 as its result code becomes an exception in TypeScript.
On macOS, iOS, Android, Linux, Windows, the web, and hostless `exact test`, direct functions come from `app.rs`, `app.c`, `app.cpp`, `app.zig`, `app.lsr` (refused on Windows), `app.blood` (refused on Android), `app.swift`, and `app.kt`: record types are declared once in `app.contract` (or a file it `use`s), `app.rs` exports direct functions through `exact_app::export!(App: ...; fn_name)` (or `exact_app::export!(direct: fn_name)`) taking `Rows<'_, R>` (borrowed for the call) or owned `Table<R>` (reusing the reference count in O(1) when passed back from the same library) and returning scalars, fixed-size records, or `Table<R>`, `app.c` exports them through `EXACT_EXPORT_DIRECT(fn_name)`, `app.cpp` exports them through `EXACT_EXPORT_DIRECT(fn_name)` (catching uncaught C++ exceptions before C), `app.zig` exports them through `pub const exact_direct = .{"fn_name"};`, `app.lsr` exports them through `const EXACT_DIRECT = "fn_name"` (catching runtime stops before C), `app.blood` exports them through `pub const EXACT_DIRECT: str = "fn_name"` (reporting runtime traps through Blood's framed export trap status), `app.swift` exports them through `let exactApp = exactExport(direct: "fn_name")` (or `let exactApp = exactExport(App.self, "src", direct: "fn_name")`), `app.kt` exports them through `val exactApp = exactExport(direct = listOf("fn_name"))` (or `val exactApp = exactExport(::App, "src", direct = listOf("fn_name"))`), and `app.ts` imports them from `"exact:app"` alongside `"exact:table"` (re-entering the same table constructor from a row getter on native hosts throws an error). Import a module’s direct functions from `exact:app/<package>`, such as `exact:app/local/deck`. The package qualifies the name in the bytecode and the library, so two modules can each export `score`. Direct entry validates the IBSL v1 header, schema hash, stride, and length in O(1) while encoders enforce finiteness, bounds, and UTF-8; Rust panics, C++ exceptions, Laser S stops, Blood traps, and Kotlin exceptions are caught before C (and on the web traps reopen the Wasm instance on the next call, refusing handles from before the trap); and the SHA-256 digest of each function's canonical types is checked at build time and again when the library opens.
The limit of 1 µs holds for a native library that is called without JNI. On the web the build puts the function in the worker of `app.ts`. A trusted browser source runs in
the page, so it calls a source instead. LLP 1172.026 §3.2 refuses direct calls between languages, and this is an exception to it.

**Readings on a busy Mac,** with one library in Rust and one in C (`app-library/`, three runs of its example `cost`). With a table of one row, a direct call from TypeScript cost 0.01 µs more than the function alone. A source answered in 7 to 8 µs, or
20 µs at the 95th percentile, from the call to the answer on another thread. With 1,000 calls at once it was 0.3 to 0.6 µs for each.

**On a Pixel 10 Pro XL,** the same example as a program in the shell, three runs. A direct call from TypeScript cost 0.08 to 0.23 µs more than the function alone. A source answered in 26 to 283 µs, or
130 to 670 µs at the 95th percentile, because the phone lets a waiting core sleep. With 1,000 calls at once it was 1.6 to 4.0 µs for each.

**On an iPhone 18 Pro Max,** the same example as a release app, three runs. A direct call from TypeScript cost at most 0.03 µs more than the function alone. A source answered in 2.0 to 3.3 µs, or
3.1 to 4.3 µs at the 95th percentile. With 1,000 calls at once it was 0.2 to 0.4 µs for each.

**In an ordinary app,** a release in which `app.ts` calls a function of `app.rs` with a table. The times include the loop that measures. On a Pixel 10 Pro XL, at the lowest of five rounds in each of two runs, a call with one row took 0.14 µs,
an empty call 0.11 µs, a function that read 4,096 rows 2.1 µs, and making that table from JavaScript objects 0.17 ms. On an iPad Pro with an M1, over five rounds, they took 0.20 to 0.24 µs, 0.14 to 0.15 µs, 4.1 to 5.3 µs and 0.78 to 0.88 ms.

**Swift, Kotlin and a browser,** on the same Mac with the same example. A source answered in 7.8 µs in Swift, and in 17 to 24 µs in Kotlin through JNI. A direct function in Kotlin cost 0.14 to 0.44 µs more than the function alone.
In Chrome, a source in Rust or C answered in 3.2 to 3.6 µs and a direct function returned in 0.3 µs.

**Kotlin on the Pixel 10 Pro XL,** run by Android's own runtime, three runs. A direct function cost 0.3 to 0.6 µs more than the function alone. A source answered in 48 to 55 µs, or 170 to 410 µs at the 95th percentile.

*Settled by:* step 1, which still reads this on the oldest phones that Exact supports and then sets the limit for a turn.

A compiled module exports its operations under its package name. Only
the package may answer them. The declaration fixes types, grants and stream
policy. On the web the page owns the carrier and host services. A library
using `blocking` with no direct exports runs its turns in a dedicated worker.
Transfer batches and copy borrowed views before transfer. If the instance
can restart without losing state and its only call was cancelled, a new
call can start in a fresh worker.

A picture decoder uses a direct function with a fixed signature. Invoke
`decodeImage` with a borrowed byte span and two binary64 target dimensions.
The returned byte span is empty for an unknown format. A zero first word
precedes a UTF-8 error. Otherwise four little-endian unsigned 32-bit words
give the original and raster dimensions, width before height, followed by
upright straight-alpha sRGB RGBA bytes. The host checks the dimensions
and byte count before accepting pixels. The image thread needs no turn.

### D2. Native, and a restart for an edit

| Build | How the code runs |
|---|---|
| Release, on every native host | The language's compiler makes a library, which is linked into the app. Kotlin on Android runs on the platform's runtime |
| Development on macOS, Windows, Linux, Android and the iOS simulator | The same compiler makes a library with a new file name. After an edit, the app's process restarts, loads it and opens the same URL with the state of its screens |
| Development on an iPhone or iPad | The native library when the app is installed. After an edit, an interpreter runs a WebAssembly file until the next install |
| Web | The browser runs a WebAssembly file, as today |

- **No library is replaced in a running process.** LLP 1229 D1 refuses that, and several languages could not do it: the runtimes of
  Go and C# cannot be unloaded. A restart needs neither.
- **The screens keep their state,** as after an edit to a Swift module (LLP 1172.010 E2). The library starts again. A build that fails leaves the
  running app as it is.
- **`exact dev` starts the new process,** except on an iPhone.
- **On macOS the new process runs the same program file.** The system checks a program that it has not run yet for about half a second, and a library of this size for much less.
  So the development host contains no app code. It loads `AppCode.dylib` from its bundle as it starts, and an edit to `app.rs`, `app.c` or `app.swift` replaces only that file while reusing the compiled language package. A release links the code and loads nothing.
- **An edit on a Mac takes 0.7 to 1.7 s,** from the save of the app's file to a request from the new process, through `exact dev` (20 edits each: `app.rs` 0.80 s median, 0.83 s at the 95th percentile; `app.c` 0.71 s median, 0.96 s at the 95th percentile; `app.swift` 1.41 s median, 1.67 s at the 95th percentile). With a new program file for each edit `app.rs` was 1.9 and 2.1 s.
- **On the iOS Simulator an edit takes 1.0 s,** by the same measure and in the same way: the installed app gets a new `AppCode.dylib` and starts again at its page (20 edits on iOS 26.5: 0.99 s at the median, 1.13 s at the 95th percentile).
  On iOS 27.0 it took 1.7 s, and 1.9 s at the 95th percentile, with other builds running (`app.swift` on iOS 27.0: 0.93 s median, 1.36 s at the 95th percentile across 20 edits under load). An app that links QuickLook or PhotosUI took 1.4 s longer there, because the system then loads about 1,000 more libraries before the first line of the app.
  So Exact opens these two when the app first shows a file or picks a photo.
  The first edit of compiled app code after an edit of a screen installs the whole app and takes about 4 s.
- **On Android** `exact dev` writes the new file into the app's private storage with `run-as`, which only a debuggable app allows, so no other app can put code there. The app starts again and opens the page that it kept.
  On an emulator of Android 16 an edit to `app.rs` took 1.1 s at the median of 20 and 1.3 s at the 95th percentile. With several builds running beside it, it took 1.8 and 2.8 s.
  On a Pixel 10 Pro XL an edit takes 1.74 s at the median of 20, and none took more than 1.92 s. This adds two parts, because the phone was connected to another machine: 0.46 s from the save to the finished library on a Mac, and
  1.28 s from there to the request of the new process, beside the phone.
  An edit to `app.kt` compiles only `app.kt` and its generated entry class to a desugared DEX file in a session-owned warm compiler worker reusing `exact-app.jar`, and loads the edited DEX child-first while delegating the rest to the APK's class loader (20 edits on an Android 36.1 emulator under load: 1.42 s median, 2.04 s at the 95th percentile).
  The new file is marked read-only before it is loaded, which
  [Android 17 requires](https://developer.android.com/about/versions/17/behavior-changes-17). Kotlin is loaded as a DEX file, which has had the same rule
  [since Android 14](https://developer.android.com/about/versions/14/behavior-changes-14). A release build with `app.kt` adds keep rules so R8 does not rename or strip the JNI bridge (`exact.app.JniBridge`, `exact.app.JniSession`) or the generated `ExactAppEntry` class. `exact dev android` runs both from a source checkout and from an installed Exact toolchain (`EXACT_TOOLCHAIN_ROOT`), using the packed `host-dev` Android kit and staged `app-library/` SDK to build the app and reload edited compiled code without a checkout.
- **On Linux and Windows** the prebuilt presenter or runner loads `libexact_app_code.so` or `exact_app_code.dll` beside `app.exact` after verifying the SHA-256 digest sealed in `app.exact` (on Windows via `LoadLibraryExW` with `LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR` and `LOAD_LIBRARY_SEARCH_SYSTEM32`, which find its own libraries beside it and in the system folder, against a statically linked MSVC CRT). `exact dev` rebuilds only the shared library and `app.exact`, restarts the prebuilt presenter or runner, and restores `persist` state and routed navigation snapshots. On Windows, 10 edits of `app.rs` through `exact dev windows` took 0.71 s median and 0.73 s at the 95th percentile from save to a request from the new process; on a heavily loaded shared Linux host (load 56–72 on 24 cores), 10 edits of `app.rs` through `exact dev linux` took 4.00 s median (1.93 s minimum, 24.80 s p95 under shared load).
- **On an iPhone** an app cannot load new machine code in the ordinary way. LLP 1229 D2 allows only a WebAssembly file here.
  An iPhone app cannot restart itself either, so it opens a new session in the same process, and the installed native library stays unused. The interpreter
  is part of the development app and never of a release. It has limits on memory and on instructions. `exact dev` builds the WebAssembly form when it installs the app, so that code
  which only compiles for 64 bits is refused then and not at the first edit.
- **A test answers the stream.** In hostless and browser tests, `answer events` supplies events to the named resource and to a loop over an imported stream of that name. The loop computes its own result. Without a schedule both read the library. Another resource on the same call still runs the library.
- **Each Swift library has its own kit.** Swift includes the module name in a type's runtime identity. After the first library, give `ExactApp`, `ExactTypes` and `ExactPackages` names suffixed by the library symbol. Swift module aliases preserve the imports in source.
- **Update identity comes from source.** Pin exported signatures, the selected entry and adjacent sources and headers, configured code, package and lock files, and literal dependencies reached from source. Include whole local packages transitively, by the files that Git tracks, so that every clone of a commit has one identity. Outside a repository every file counts except build trees. An incomplete clone is an error. A package around an app leaves out the app's folder, and a package in an app's folder counts by its manifest, build script and sources, because screens update without them. Use checkout-relative names so a publisher needs no prior build. `code.inputs` names additional files or directories relative to the owning manifest, including inputs a compiler cannot report. Only for apps taking signed updates, check compiler reports against that set in `exact check` and release builds. Exempt Exact and installed dependencies outside the repository.
- **Compiled code changes with a release.** An update can change the screens and `app.ts`. Each signed update envelope records a canonical SHA-256 digest of the installed compiled app code (`app-code#<sha256>` in `linked_capabilities`, hashing the language, compiled source files' exact text, their helper files, headers, local packages, lock files and settings, exported source and direct signatures, and network grants under LLP 1172.014 E7): updates that change only Contract screens or `app.ts` keep the same digest and install cleanly while the installed library stays in place, whereas any edit to compiled source (even a comment, since changed source may behave differently) changes the digest and is refused until a new binary ships; updates for an installed version are published from the commit that version was built from. An update can also name `app.ts` as the new owner of a source,
  and an `app.ts` can replace a function that it imported with its own. The library's is then not called. This is how an author changes what compiled code does without a release. The TypeScript can use only the grants and host services that the installed app has. It cannot read the
  library's state. In a release it keeps none between calls, except as a trusted source on the web. So a source that shares state with others is harder to move. Undoing the update gives the source back to the library.
- **An app without TypeScript ships no JavaScript engine,** so an update cannot bring `app.ts` to it, and its code changes only with a release. That is the default, because it saves the
  bytes. An author who wants the option names the engine in the app's update envelope (LLP 1172.014 E7).
- **No release contains an interpreter for WebAssembly.** LLP 1172.014 E7 also lets an update contain Rust that is
  interpreted, and app code does not use that. An interpreter in every release would cost bytes in apps that never use it (P9), run a
  calculation up to 55 times slower, and need the approval of each store.
- **`"native-only": true`** in `app.json` is for code that needs threads, an operating system library or more than
  4 GiB. It has no web build, and an edit on an iPhone needs an install. The build says so.

These readings say what interpreting costs. An iPhone 18 Pro Max ran the work below in an interpreter (`wasmi` 2.0.5) and natively, with the same
answers. Each value is the median of 7 samples.

| Work | Interpreted, against native |
|---|---|
| Five of the queries of `apps/caltrain/data` | 9 to 16 times. The slowest took 0.07 ms |
| Hash of 4 MB | 2 times |
| Sort, image blur, words, orbits of five bodies | 9 to 11 times |
| Matrix product, `f32` | 55 times: 49 ms against 0.9 ms |

**On the web a library is a WebAssembly file of one of two kinds:**

- **Plain:** one 32-bit memory, and nothing that needs the browser's garbage collector. The interpreter on an iPhone runs this kind.
  - It exports the calls of D1, with offsets in its memory for pointers, and one more that reserves a place for Exact to write the events. Exact checks every
    offset that it gets back.
  - A view has no address. The library calls one import, which copies a range of a view into its memory.
  - The other imports are a fixed list of [WASI](https://wasi.dev/) functions: the time, random bytes, the console, yielding, leaving, and an empty set of arguments, variables and files. Exact
    implements them, and the publisher refuses any other. A small Go library asked for ten functions of this list, and a Zig library for none.
  - Some runtimes ask for the time and random bytes as they start. Without the grant they get fixed values, and app code gets the real ones only with a turn.
    Leaving ends the library.
- **Browser:** the kind that Kotlin produces, which uses the browser's collector, JS string builtins, standardized exception handling and a script that its compiler writes. It runs only in a browser, through `app-library/kotlin/web/adapter.mjs` over the same `carrier.mjs` and per-opening `WebAssembly.Memory` as plain WebAssembly, accepting only the imports Exact and the Kotlin standard library need (author `js(...)` and `@WasmImport` declarations are refused). The page pins all `.wasm` and `.mjs` files by their contents, as for any other.

### D3. Native code is trusted

Machine code that is linked into an app can open a socket or read the memory of the process, whatever its
grants say. A manifest cannot prevent it, and Exact does not slow the code down to try.

| Code | What holds it to its grants | What Exact claims |
|---|---|---|
| `app.ts`, except a trusted browser source | The engine offers nothing without a grant | The grants list everything that it can reach |
| Compiled, native | Nothing | Exact checks what the code asks Exact to do. `exact check` says that the app contains native code |
| Compiled, plain WebAssembly | It can reach only the imports of D2 | The same as for `app.ts` |
| Compiled, browser WebAssembly | Nothing. Its script can use whatever its worker can | The same as for native code |

- **What the code asks of Exact is still checked,** by the policy in `grants/` through the engine-free crates `services/{authority,http,sockets,timers,secrets,files}/` (LLP 1279.000 D4).
- **No per-request loopback relay for compiled code.** Untrusted `app.ts` routes each hop through a loopback or SOCKS5 relay pinned to a resolved IP so a hostile script cannot reach a private or link-local address by DNS rebinding between check and connect; that relay costs a fresh client and a fresh TCP and TLS handshake on every hop. Native compiled code is trusted and can open any socket directly, so Exact omits the relay and sends compiled code's whole, streaming, file-backed, and background HTTP requests and WebSockets through one pooled platform client per opened library (`URLSession` for HTTP and `Network.framework` `NWConnection` + RFC 6455 framing for WebSockets on Apple; `android.net.http.HttpEngine` on Android API 34+ or API 31–33 with S-extension 7+, pooled `HttpURLConnection` on API 29–30 and HTTP/1.1 high-concurrency workloads, and non-blocking `Selector` + `SSLEngine` WebSockets on Android; dynamically loaded `libsoup-3.0` on Linux; asynchronous WinHTTP with HTTP/2 on Windows; non-blocking `poll`/`WSAPoll` + `rustls` WebSockets on Linux and Windows). Grants (`net.fetch`, `net.websocket`), manual redirects (platform clients never follow redirects except Apple background `URLSession` transfers handled inside `nsurlsessiond` while suspended), cross-origin credential stripping, non-local plain-HTTP refusal, and literal private, loopback, and cloud-metadata IP refusal still run in `services/http` and `services/sockets` on every hop without giving up connection pooling or HTTP/2. Pinned-IP DNS-rebinding defense stays on `app.ts`'s blocking sender and is omitted where a host would otherwise lose connection reuse.
- **A library is one caller.** Its crates share its grants. TypeScript packages can differ, because the compiler
  binds a capability to each one, and a native library has no such step.
- **Exact copies a batch of work before it checks it,** and treats every length, id and handle in it as
  untrusted.
- **A memory fault in native code ends the app, and a trap in Swift does too.** Swift traps (failed preconditions, force-unwraps, arithmetic overflow) terminate the process and cannot be caught across the C interface. A Rust panic ends only the library, because the build lets it unwind and stops it at the interface, as it does for
  modules today. A WebAssembly fault ends only that library. A worker has no deadline while its caller still wants the answer. A dropped call can end a worker that the author marked restartable. Native code that never returns leaves its library unable to answer until the app restarts.

### D4. Exact owns the data, and each language gets a view

No language holds a pointer into another's memory. Ibex moves its objects, WebAssembly has memory of
its own, and a browser page shares none with its workers unless its server
[isolates it](https://developer.mozilla.org/en-US/docs/Web/API/Window/crossOriginIsolated). Exact holds
shared data outside all of them.

| Data | TypeScript | Native code | WebAssembly |
|---|---|---|---|
| Arguments and small records | Objects, by position (LLP 1198.001 D2) | Copied in the batch | Copied in the batch |
| Tables of rows | A handle. Reading a row makes one object | Read in place | A copy of the range it asks for |
| Images, files and long replies | A handle, or a read-only array | Read in place | A copy of the range it asks for |

- **Zero-copy handoff on native hosts.** A native library fills rows in its own memory on any thread, seals the buffer into a reference-counted immutable table, and returns it with a nonzero `view.handle` (`EXACT_ANSWER_VIEW` for a source answer, or `exact_view` from a direct function). Exact borrows that memory directly without copying until it calls `drop_view(handle)` once from any thread, including after `close`. A view with `handle` 0 is copied once by Exact before `release`. On the web, the bytes are copied out of WebAssembly memory once. A library that received an Exact-owned table handle can pass it straight back through `EXACT_ANSWER_HANDLE` without a copy.
- **Viewing.** A view holds the handle, the address and the length. The address is good until the turn or the direct call ends.
- **Keeping.** Code that needs the data for longer asks to keep it in the work of a turn. The next turn says whether Exact did. From then until the release, the
  address that the view had is good in native code on any thread of the library. Exact keeps a handle once, however often a turn asks, and one release ends it, so a language's package counts its own holders. Closing the library releases everything it kept.
- **Limits.** On native hosts Exact adds no size limit of its own on batches, tables, or kept bytes: a table is bounded only by IBSL v1's 32-bit offsets (4 GiB) and host memory (JVM `ByteBuffer` caps a single direct view at 2 GiB). On the web, WebAssembly linear memory caps one batch at 16 MiB and 4,096 records and total kept bytes per open library at 256 MiB, failing with a `WebAssembly memory limit` error.
- **The format** is version 1 of Ibex's table, as in `app-library/slab/`. A row has at most 64 fields: numbers, booleans and strings, any of which can be empty.
  A list or a record inside a row needs a second table, and bytes need a handle of their own.
- **Ordinary JavaScript objects and strings are not shared.** Ibex moves them, so they are converted. Put large data
  in a table or in bytes.
- **Screen lists.** A call carries its arguments in the plan's bytes, and the library session (and its web carrier) turns a flat-record list parameter straight into an IBSL v1 table in one pass before handing the call to compiled code, leaving `app.ts` calls untouched. When a source answers a Contract resource with a table (`EXACT_ANSWER_VIEW` or `EXACT_ANSWER_HANDLE`), the engine decodes the IBSL v1 table directly into `exact_plan::Value` in one pass without intermediate plan encoding or a second conformance walk. Non-finite numbers or malformed tables fail that call through the same error reply as any other library failure.

**A trial shows that native code in each language can read a table in place.** Ibex held 4,096 rows. TypeScript passed the table in a direct
call to the same function in seven languages, each built by its own compiler. The function added price times quantity over the active rows. The test
checked that each language received the original address and gave the right sum. The time is the median of 200 calls, as the
range over four runs on a busy Mac:

| Reader, called from TypeScript | Time |
|---|---|
| Rust, C++ | 1.7 to 2.2 µs |
| C | 2.0 to 2.9 µs |
| Swift | 3.9 to 4.3 µs |
| Laser S | 3.9 to 8.7 µs |
| Blood | 3.9 to 5.7 µs |
| TypeScript, making one object for each row and reading it | 141 to 160 µs |
| TypeScript, reading the table's bytes | 334 to 389 µs |

The call itself took 0.2 µs. A call for each batch is therefore cheap, and one for each row is not. The trial did not cover turns, strings,
phones or WebAssembly.

The other languages read the same rows when called from C, on the same Mac and without Ibex. C took 1.6 µs, and Go, Zig and C# between 2.6 and 3.1 µs.
Kotlin was in neither trial. In Ibex's own measurements on a Pixel, handing over
a finished table of 4,096 messages and reading 15 took 12.9 µs with Kotlin and 11.5 µs with Rust.

**D4 readings on a Mac** (`--release`, 5-field `Message` record, 125 B/row in IBSL v1, `uptime` load 16.70; median of 7 runs at 4,096 rows, 3 at 1,000,000, 1 at 10,000,000, `capsec_direct::tests::bench_d4_tables_vs_plan_vs_arc`):

| Size | Path | Build | Handoff + read 15 | Total | Bytes copied | JS objects made |
|---|---|---|---|---|---|---|
| 4,096 rows (512 KiB) | IBSL v1 `Table<Message>` → TS 15 rows | 0.327 ms | 3.92 µs | 0.331 ms | 0 B (+915 B 15-row strings) | 15 (2,504 B JS heap) |
| 4,096 rows | Plain Rust `Arc<[Message]>` across threads | 0.333 ms | 6.50 µs | 0.340 ms | 0 B | — |
| 4,096 rows | Plan encoding → JS array → TS 15 rows | 0.483 ms | 0.335 ms dec + 0.888 ms JS | 1.706 ms | 377 KB wire | 4,096 (849 KB JS heap) |
| 1,000,000 rows (125 MB) | IBSL v1 `Table<Message>` → TS 15 rows | 79.02 ms | 22.96 µs | 79.04 ms | 0 B (+915 B 15-row strings) | 15 (2,504 B JS heap) |
| 1,000,000 rows | Plain Rust `Arc<[Message]>` across threads | 88.25 ms | 15.67 µs | 88.27 ms | 0 B | — |
| 1,000,000 rows | Plan encoding → JS array → TS 15 rows | 130.49 ms | 90.59 ms dec + 288.52 ms JS | 509.60 ms | 92.0 MB wire | 1,000,000 (228.8 MB JS heap) |
| 10,000,000 rows (1.25 GB) | IBSL v1 `Table<Message>` → TS 15 rows | 973.43 ms | 34.83 µs | 973.47 ms | 0 B (+915 B 15-row strings) | 15 (2,870 B JS heap) |
| 10,000,000 rows | Plain Rust `Arc<[Message]>` across threads | 929.25 ms | 22.46 µs | 929.27 ms | 0 B | — |

**D4 readings on phones** (the same record in a release app; median of 7 runs, 3 at 1,000,000 rows). The total builds the table in Rust, hands it to TypeScript and reads 15 rows. The handoff also reads 15 rows:

| Phone | Size | Table: total | Its handoff | Rust `Arc<[Message]>`: total | Its handoff | Plan encoding, in Rust alone |
|---|---|---|---|---|---|---|
| iPhone SE (3rd generation) | 4,096 rows | 0.64 ms | 7 µs | 0.81 ms | 7 µs | 0.78 ms |
| | 100,000 rows | 14.8 ms | 7 µs | 14.0 ms | 10 µs | 17.8 ms |
| | 1,000,000 rows | 135 ms | 7 µs | 146 ms | 15 µs | 168 ms |
| Galaxy Note 9 | 4,096 rows | 1.4 to 1.8 ms | 26 to 35 µs | 1.9 to 4.2 ms | 68 to 84 µs | 2.1 to 3.8 ms |
| | 100,000 rows | 33.4 ms | 25 µs | 46.0 ms | 56 µs | 45.5 ms |
| | 1,000,000 rows | 322 ms | 37 µs | 479 ms | 55 µs | 488 ms |

**Resource answer decode and 15-of-100,000 screen cost** (same Mac, `--release`, load 16.70, `table_decode::tests::bench_goal4_decode_and_100k_screen`): one-pass IBSL decoding into `exact_plan::Value` takes 0.181 ms for 4,096 rows (against 0.286 ms for `Value::from_bytes` + `conforms`, and 0.573 ms with intermediate plan encoding) and 4.456 ms for 100,000 rows (against 6.770 ms and 14.190 ms). Delivering a 100,000-row table to a virtualized Contract screen showing 15 rows takes 11.26 ms total (3.93 ms decode, 7.27 ms keying and `SizeIndex`, 0.06 ms frame) for ordered numeric keys and 13.81 ms total for shuffled keys, without adding a second list representation to `exact_plan::Value`.

*Settled by:* the readings above. A handoff takes the same time at every size, and no total is more than 6 % above plain Rust. On the Mac, plan encoding is 5.2× to 6.5× slower and allocates up to 91,000× more JS heap than IBSL v1 tables, so IBSL v1 stays.

### D5. An edit compiles the app's code, and disk use has a limit

- **Exact comes compiled** (P18). An author's build contains their code, its dependencies and a small SDK.
  The SDK depends on no crate of the engine.
- **Development compiles only for the host in use.** WebAssembly is built when the web or an edit on an iPhone needs it.
- **Each checkout has its own build folder.** Two checkouts that share a live one can run each other's
  code. The outputs of dependencies come from the shared store of LLP 1172.010 E11, copied without
  using space where the file system can.
- **One limit covers everything:** the shared store, the build folders and the libraries that restarts leave behind. It is 10 GB
  at first. `caltrain` in Rust uses 0.4 to 0.6 GB for each target, so the limit holds about 20 such folders. Before a build, Exact reserves the room that it needs, by removing what was used
  longest ago. It never removes a folder in use, and says so when those alone pass the limit.
- **App code is compiled with line numbers and without other debug information.**

An incremental edit to `caltrain` on a Mac compiled to a native library in 0.9 to 1.0 s, and to an optimized WebAssembly file in 0.75 to 0.85 s. For a library of a few lines, a Mac took 0.27 s from the save to the first answer of a new process that loads it, and 0.43 s in the
slowest of 15 edits. The 2 s of the property also contain the copy to the phone, the restart and the first frame, which step 1 measures.

### D6. Languages

TypeScript has no private way into Exact, and neither has Rust. **A language is supported when** a release in it passes the suite
of LLP 1279.000 on every native host and on the web. Until then `exact new` and the guide call it experimental, and the build
refuses a host that the language cannot reach.

For each language Exact generates the types and records from the app's plan, with one generator and a small template. A package
outside the engine makes it pleasant to use. The engine contains nothing about any language.

| Language | Built here as a native library | Web | An edit on an iPhone |
|---|---|---|---|
| Rust, C | macOS, iPhone, Apple Watch, widgets, Android, Linux, Windows | Plain | Interpreted |
| C++ | macOS, iPhone, Apple Watch, widgets, Android, Linux, Windows | Plain | Interpreted |
| Zig 0.15.2 | macOS, iPhone, Apple Watch, widgets, Android, Linux, Windows | Plain | Interpreted |
| [Blood](https://github.com/anomalyco/blood) 0.0.28 | macOS, iPhone, Apple Watch, widgets, Linux, Windows (`app.blood`; Android refused because Blood 0.0.28 has no Android target) | Plain (`wasm32-unknown-unknown`) | Interpreted, not tried |
| Laser S (`ccbb448`) | macOS, iPhone, Apple Watch, widgets, Android, Linux (`app.lsr`; Windows refused because Laser S `ccbb448` requires POSIX Python) | Plain | Interpreted, not tried |
| [Swift](../docs/site/pages/swift.md) | macOS 14+, iOS 16+, watchOS 26+, widgets, Android, Linux, Windows (`app.swift`). Swift 6.4.4 outside Apple platforms | WebAssembly SDK 6.4.4 with the Swift runtime | An install |
| Go 1.26 | macOS, iPhone, Android | Plain, 1.8 MB for an empty library | Interpreted, not tried |
| C# (.NET 10 Native AOT) | macOS, iPhone, Android, which [its maker calls experimental](https://learn.microsoft.com/en-us/dotnet/core/deploying/native-aot/) | Not tried | An install |
| [Kotlin](../docs/site/pages/kotlin.md) | Android on ART. Kotlin/Native 2.5.0 on macOS, iOS, watchOS 26+, Linux and Windows (`app.kt`) | [Kotlin/Wasm](https://kotlinlang.org/docs/wasm-faq.html) with garbage collection | An install |

- **Go and C# wait until someone wants to write an app in them.** Each needs a package, the suite on every host and upkeep, and brings a large runtime.
- **Swift and Kotlin are for every host,** and not only for their own.
- **On Android, Kotlin runs on the platform's runtime,** and Exact calls it through JNI once for each turn. Kotlin's
  [own compiler for Android is deprecated](https://kotlinlang.org/docs/native-target-support.html).
- **Each Kotlin module has a package of its own.** The compiler puts the entry, default-package helpers and generated
  bindings under that package. Two libraries may choose the same class names. Android packages the SDK once and opens
  each entry by its qualified name. Native links keep each library's entry symbol. Each web library has its own Wasm instance.
- **Young languages change.** Name one version of the compiler of Blood, Laser S and Zig for each Exact release, and refuse others.

A calculation can also be written in `.ibx.ts`, which stays with LLP 1208.001 and waits for an app that needs it.

## How to check the properties

The chat in `apps/chat-rust` builds and runs in release mode on macOS,
the iOS Simulator, an Android emulator and the web. Check the Apple link
map for the Rust entry points and the APK for `libexact_app_code.so`.
This covers one language and a subset of native hosts. For the phone
comparison use `app-library/chat-bench`. D1 measures a different cost.
Run the one-row direct call against the same function on the phone,
as in D1. The cost example on a development machine is a local check.

A library can return one table several times in a batch. Each view holds one
reference, and the carrier calls `drop_view` once for each of them.

The edit target fails under load. From saving a string in the chat's
`app.rs` to the second Simulator relaunch reported by `exact dev ios` took
5.50 s on a Mac with a one-minute load average of 187. The first frame
must wait for that relaunch. The browser test checks the changed text,
including recovery from an invalid edit. For a timing, start at the
file write and stop when the changed text is visible.

A disk sample of two apps gives a lower bound. D5 also covers shared
dependencies, older libraries and other checkouts. The language suite
fails its browser cleanup check when Chromium needs forced termination.
The suite covers hostless and browser cells. Each native release still
needs its own run.

## Steps

This list covers both documents. Each step lands by itself, and its new pieces follow LLP 1177.010.

**The platform is the limit of native code.** In every step, compiled code on a native host can do what the system lets an app do. What `app.ts` can do is the least it gets (LLP 1279.000 D1).

- **Exact adds no limit of its own,** such as a number of requests, a size or a time, unless something would be wrong without it. The document names that reason beside the limit. An example is that a write is never sent twice.
- **Exact's service is as fast as the platform's own.** Each step measures it against a program that calls the platform directly. The aim is within 10 %.
- **An author can always go around Exact.** Native code can call the system or use a library of its language, and Exact gives it the handles that this needs.
- **On the web the browser is the limit,** and the grants hold for plain WebAssembly (D3).

1. **Prove the risky parts first,** in Rust and C, linked into one app: a source that sends a write and waits for the reply, and a function that reads a table and returns
   records, on macOS, an iPhone, an Android phone and the web.
   - Measure the three calls of D1, and p50 and p95 from a save to the frame on each host, with the oldest phones that Exact supports.
   - Close a library while its thread reads kept data and calls `wake`. Run two sessions at once. End a library between a write and its reply.
   - Then do the same in Swift, and in Kotlin with JNI and the browser kind of WebAssembly, beside the engine's own handling of faults.
   - *Continue if* the direct call and the edit meet their properties and nothing loses or repeats a write. If one language does not fit, change the interface now.
2. **Rust for sources and actions.** The table and suite of LLP 1279.000 D1 for these rows, first for `app.ts` and then for Rust, on every host that runs `app.ts`. HTTP leaves
   `js/ibex/`.
   - Any number of requests run at once, from one call or many. They share the platform's connections, and HTTP/2 where the platform has it.
   - The author sets the time limit of a request, or none. A reply can be as large as memory allows, and step 5 brings it in parts.
   - Work can run side by side in one call, and work that belongs to the session can outlive the call that started it.
   - *Continue if* the slow-server test passes, 200 requests are in flight at once, and the app links no JavaScript engine.
3. **Tables:** the test of D4, inside Exact. Native code builds and changes tables in its own memory, on any thread, and seals one to share it. It takes, keeps and returns tables as large as memory allows, because a table crosses as a handle and not inside a batch.
4. **Move `apps/caltrain`,** with its watch app (LLP 1126.002), its widget, and its answers fixed at build time. The watch app and the widget get every service that their system allows there, requests included. Its drawing stays as it is. Delete each old path after its replacement passes the tests that the old one had.
5. **The rest of the table,** each row as far as the platform goes:
   - **Secrets:** the system's own store, with its choices of when a secret can be read, whether the person must unlock it, and which of the author's apps share it. Keys that never leave secure hardware, to sign and decrypt, where the device has it.
   - **Files:** every file and folder that the system lets the app open, also one that a person picked. Reads and writes at any position, in parts, of any size, and mapped into memory. Changes to a file or folder arrive as events.
   - **Timers:** any number, as exact as the system's. Work in the background, at the times that the system grants an app.
   - **Sockets:** WebSockets with the author's own headers, subprotocols, binary messages and pings. TCP and UDP, also as a server, through the language's own library. Exact tells the code when the app goes to the background and returns, so that it can close and open them.
   - **Replies in parts:** a reply or a request body of any size, in parts, both ways at once where the system's client allows it, and straight to or from a file if the author asks. A transfer that goes on while the app is suspended, where the system offers it.
   - **Packages:** every call of a device package, several at once, with its events. For what no package has, native code gets what the system's own calls need: the application and the current activity on Android, the window or view controller elsewhere, and a way to run code on the main thread. Such a handle is good only while that code runs.
   - **Streams:** values for a screen as often as the code has them. Exact shows the newest at each frame and holds the source back only if the author asks for every value. A table or bytes go as a handle, without a copy.

   Build the chat acceptance app in Rust and measure it on a phone, beside the same work done through the platform directly.
6. **The other languages,** each on its own. First those that need only the C header: C, C++, Zig, Blood and Laser S. Then Swift and
   Kotlin. Go and C# follow when someone asks for them. Each gets every row that Rust has, with typed sources, tables and direct functions, and its own way to run work side by side. Swift and Kotlin use the system's frameworks as any Swift or Kotlin app does.
7. **Modules** move to the interface once it has everything that they use (LLP 1279.000 D8). A module in native code can do what the app's own native code can.

A provider puts its compiled entry beside `module.contract`. The declaration
supplies the source signatures. Each module answers its own operations.
A matching export in a different library cannot satisfy the declaration.
The app and its selected modules each have their own library and session state. The host and the build enumerate them
in manifest order. The web publisher emits one artifact per library
(LLP 1172.008.003 D3). LLP 1229 D1 governs loading at process start.

## Alternatives

- **Ship WebAssembly in a release, translated to C.** The grants would then hold for all app code. The queries took 0.9 to 1.6
  times as long as native code on an iPhone and 0.5 to 1.0 times on a Pixel 10 Pro XL, and a matrix product 7.5 and 4.5 times. People choose
  a compiled language for speed. Reconsider it for code that an app's author does not trust.
- **Only turns, and no direct call.** One kind of call is simpler. A calculation inside a TypeScript app would then wait for a turn on another thread.
- **Pass functions of the host to the library,** such as `http_send`. This is the usual form of a C
  interface. It needs a rule for which thread may call what, and a second path for replies.
- **The [WebAssembly component model](https://component-model.bytecodealliance.org/).** It describes
  interfaces for many languages. It would add its own type
  language and adapters, and browsers need a translation step.
- **A process for each library.** Its isolation is stronger. An iOS app cannot start a process of its own.

## Decision for the owner

**When is a language supported?** The recommendation is D6: when a release in it passes the whole suite on every host and on the web.
