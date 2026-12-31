<!-- Generated from app-library/tables/capabilities.toml (P15). Edit the table, never this file. -->

# App code capabilities

What app code beside `app.contract` can do across languages and hosts. TypeScript (`app.ts`) sets the floor for compiled code and never its limit: native compiled code can do what the host permits, and places where ordinary `app.ts` lacks a capability are recorded as gaps.

## Capabilities

| Capability | What it does | Grant | Limits |
| --- | --- | --- | --- |
| Answer a resource | Answer a declared Contract resource from app code. | `none` | **WebAssembly batch limits:** Native hosts have no batch size or record-count limit of Exact's own; WebAssembly caps each turn batch at 4,096 records and 16 MiB because batches copy across linear memory. |
| Answer an action | Answer a Contract mutation sent by an action from app code. | `none` | **WebAssembly batch limits:** Native hosts have no batch size or record-count limit of Exact's own; WebAssembly caps each turn batch at 4,096 records and 16 MiB because batches copy across linear memory. |
| Several calls waiting | Keep one or more calls waiting for replies without delaying other calls of the same app. | `none` | **One turn thread per library:** App state is single-threaded so turns never race; calls interleave at await points. |
| Send HTTP | Send HTTP requests from a resource or action through Exact under declared net.fetch grants. | `net.fetch <origin>` | **Concurrent requests:** On native hosts no artificial connection cap of Exact's own; Apple, Android, Linux and Windows allow hundreds of open streaming HTTP/1.1 requests alongside multiplexed HTTP/2 connections, and the web uses the browser's connection pool. **Streamed replies on the web:** Replies of any length stream across WebAssembly linear memory in chunks under the 16 MiB turn-batch cap, so web replies have no 16 MiB ceiling. **No redirects on the web:** Browsers follow redirects before page code can check the destination against net.fetch grants. **No net.fetch local-network on the web:** A web page cannot resolve addresses to identify hosts on the local network. |
| Direct functions | Call a synchronous compiled function from app.ts over typed records and tables without a turn. | `none` | **At most 8 parameters:** Direct C trampolines pass a fixed stack array of DirectArg slots. **No session state or host I/O:** Direct functions run on the caller's thread without a turn so they cannot re-enter TypeScript or hold a session. |
| Tables | Build, edit, share without a copy, return, and keep flat-record IBSL v1 tables across turns and threads. | `none` | **At most 64 columns per row:** IBSL v1 encodes column nullability in a 64-bit mask per row. **4 GiB per table:** IBSL v1 stores section and string offsets as 32-bit unsigned integers; native hosts add no limit of Exact's own beyond host memory. **16 MiB per table and 256 MiB kept on the web:** WebAssembly linear memory is 32-bit and browser tabs cap memory; web copies tables across linear memory once. |
| Keep a table past a turn | Keep a received IBSL v1 table alive across later turns and release it cleanly on close. | `none` | **256 MiB kept on the web:** Native hosts keep whatever memory allows; WebAssembly caps total kept bytes per open library at 256 MiB. |
| Tables larger than 16 MiB | Send and return IBSL v1 tables larger than 16 MiB without any Exact size limit on native hosts. | `none` | **4 GiB per table on native hosts:** IBSL v1 stores section and string offsets as 32-bit unsigned integers; native hosts add no cap of Exact's own beyond host memory. **16 MiB per WebAssembly batch:** WebAssembly linear memory is 32-bit and shared with the library; batches exceeding 16 MiB fail with a WebAssembly memory limit error. |
| Timers, clock, and random | Await sleep, intervals, and timeouts following the host or test clock, read now and Instant, and draw system random bytes. | `none` | **Native timer precision:** Native hosts schedule timers directly on OS kernel timers (kqueue NOTE_CRITICAL on macOS, iOS, and watchOS; timerfd on Linux and Android; CREATE_WAITABLE_TIMER_HIGH_RESOLUTION waitable timers on Windows) with no shared slow tick; browsers clamp nested web timers to at least 4 ms. **Deterministic test clock:** Under exact test, timers, now, Instant, and random bytes follow the test clock and advance only with clock +N. |
| App life | Receive foreground, background, and memory-warning events, and ask the OS for brief background finish time where supported. | `none` | **Background execution window:** iOS grants roughly 30 s via UIApplication.beginBackgroundTask and delivers TaskExpiring shortly before termination; watchOS uses WKApplicationDelegate and ProcessInfo.performExpiringActivity; macOS uses ProcessInfo.beginActivity; Linux listens to window state and logind PrepareForSleep with an Inhibit delay lock; Windows listens to window state and HWND_MESSAGE power/session events with PowerCreateRequest; Android 12+ has no silent equivalent (use JobScheduler or a foreground service); web delivers visibilitychange/pagehide and refuses begin_background_task. |
| Secrets and hardware keys | Read, write, and delete secrets under secret.keep grants with full store accessibility, unlock prompts, access groups, and hardware-backed keys. | `secret.keep <key>` | **Native secret size:** Native stores accept arbitrary sizes bounded only by the system store and host memory (no 64 KiB cap like app.ts and no Exact batch cap). **Hardware key backing:** Apple (macOS, iOS, watchOS) uses Secure Enclave (P-256 ECDSA, ECIES, ECDH); Android uses Keystore with StrongBox where present and TEE fallback (P-256 ECDSA and ECDH on API 31+; biometry-only ECDH requires API 36.1+); Linux uses org.freedesktop.secrets via libsecret-1 (never writing secrets to plain files) and TPM 2.0 via tss2 where accessible (else E_UNSUPPORTED with reason); Windows uses Credential Manager (up to 2,560 B) + DPAPI (any size) and Platform Crypto Provider TPM 2.0 (P-256 ECDSA, ECDH, ECIES) with Windows Hello user-presence checks. Call platform APIs directly for other key types. **No web secret store:** Browsers have no hardware-backed system secret store, so secrets are refused on the web. |
| App folders, picked files, assets, and watch | Discover app folders, open user-picked files across launches, read bundled assets, run blocking I/O off the turn thread, watch paths for changes, and use OPFS private storage on the web. | `none` | **Standard language file I/O:** Compiled native code reads and writes directly with std::fs, fopen, FileManager, or java.io.File inside the returned app folders (Apple app containers, Android app dirs, Linux XDG folders, Windows Known Folders) and opened picked handles (security-scoped bookmarks on macOS/iOS, SAF on Android, xdg-desktop-portal persistent document grants on Linux, persistent picker bookmarks on Windows; watchOS returns E_UNSUPPORTED for file pickers and uses Darwin kqueue for watching). **Web uses OPFS:** Web provides files::private backed by the Origin Private File System and files::asset over bundled files; native folders, picked handles, and OS watchers are refused on the web. **Isolated test folder:** exact test assigns each test a fresh temporary directory that persists across reload and is deleted when the test finishes. |
| Background work | Schedule refresh and long processing tasks that open the library without a screen and run one declared source. | `background.sync` | **System scheduling:** iOS (BGTaskScheduler), watchOS (WKApplicationRefreshBackgroundTask), Android (JobScheduler, 15-minute minimum recurring floor), Linux (systemd user timers invoking the app headlessly with --background), and Windows (Task Scheduler under \Exact\<app_id>\<task_id> invoking the app headlessly with --background) run closed-app headless background wakes; macOS uses NSBackgroundActivityScheduler while running. **No web background wake:** Browsers cannot wake closed tabs to run headless app code, so background work is refused on the web. |
| HTTP replies in parts | Read HTTP status and headers as they arrive and pull response bodies chunk by chunk with slow-reader backpressure. | `net.fetch <origin>` | **Pull-based backpressure:** Each host pauses reading from the socket until the library asks for the next chunk, keeping memory bounded when the reader is slower than the sender. **WebAssembly chunk size:** Each streamed chunk crossing WebAssembly linear memory stays under the 16 MiB batch limit, lifting the 16 MiB cap on web replies. |
| HTTP request bodies in parts and file transfers | Stream request bodies incrementally (known or unknown length, full-duplex where supported) and upload/download straight from and to files without copying bytes through the library. | `net.fetch <origin>` | **Half-duplex streaming uploads on the web:** Browser fetch requires `duplex: "half"` and HTTP/2 or HTTP/3 for streaming request bodies, and waits for the request body to finish before returning the response. **HTTP/1.1 full-duplex on native hosts:** Native hosts support full-duplex request and response streaming on HTTP/2 and HTTP/1.1 servers that answer while reading; HTTP/1.1 streaming uploads with unknown length use chunked transfer encoding. **OPFS paths on the web:** File uploads and downloads on the web read and write OPFS private files directly rather than native filesystem paths. |
| Background HTTP transfers | Start file downloads and uploads that survive suspension, find them again on a new launch, watch progress, and cancel or finish them. | `net.fetch <origin>` | **System background transfer daemons:** Apple uses URLSession background configurations (nsurlsessiond), where the system follows HTTP redirects itself while the app is suspended; Android uses JobScheduler/JobService (with Range/If-Range download resume across job stops, manual hop-by-hop redirects with grant checks, and optional API 34+ user-initiated data transfer jobs with a notification); Linux and Windows persist transfer records and resume downloads when the app runs again. **Transfer retention, uniqueness, and upload replies:** Starting a transfer with an id that is already queued or running fails with E_ALREADY_RUNNING; non-2xx downloads fail without touching the destination file; upload replies (status, headers, and body up to 4 MiB) persist across launches to bound on-disk manifest storage; finished records can be removed with forget and are pruned automatically after 7 days or beyond 256 finished records; a record marked running without a live system task becomes failed. **Background uploads are at-least-once:** If the process or device stops after the server received a background upload and before the host records the reply, the system daemon or journal may send the upload again; attach an Idempotency-Key header to make background uploads safe to retry. **Refused on the web:** Browsers terminate page fetch transfers when a tab closes; background transfers are refused on the web. |
| WebSockets | Open library-owned WebSockets under net.websocket grants with custom headers, subprotocols, text and binary messages, pings, close codes and reasons, and slow-reader backpressure. | `net.websocket <origin>` | **Unlimited simultaneous sockets:** Compiled app libraries impose no fixed socket count cap; sockets belong to the library opening and outlive the call that opened them until closed or the library closes. **Browser WebSocket limits on the web:** Browser WebSocket refuses custom handshake headers, handles ping/pong frames internally without exposing application pings, and provides TCP receive backpressure only where the browser exposes WebSocketStream. **No net.websocket local-network on the web:** A web page cannot resolve addresses to identify hosts on the local network. |
| TCP and UDP sockets | Use standard-library TCP and UDP clients and servers (and author-chosen async runtimes such as tokio) from compiled app code alongside blocking, channels, wake, and life events. | `none` | **OS sandbox:** Raw TCP and UDP sockets run directly through the language standard library under the host OS sandbox rather than Exact's HTTP carrier. **Refused on the web:** Browsers do not expose raw TCP or UDP sockets to web pages. |
| Collections beside app code | Declare Contract collections beside app code, reading rows and writing updates through the engine. | `none` | **Static web, Windows, and watchOS:** Static web, Windows, and Apple Watch entries do not offer Contract collections for any app language. |
| Canvas and drawings | Combine app code with 2D/3D canvases, Rust worlds, surfaces, shaders, and host drawings. | `none` | **Host drawing models:** macOS uses worlds and surfaces rather than 2D export_draw!; Linux uses surfaces and host.linux.drawing rather than prebuilt game worlds; watchOS has no custom canvas surfaces. |
| Signed updates | Ship signed over-the-air updates for Contract and app.ts while pinning installed compiled app code by digest. | `none` | **Compiled code stays pinned by digest:** Updates cannot replace native machine code (LLP 1172.014 E7); any update that changes compiled code, its exported types, or its network grants is refused by its digest until a new binary ships. **Windows, watchOS, and hostless:** Windows, Apple Watch entries, and hostless exact test do not use delivery.json signed updates. |
| Background tasks and live activities | Run declared background_tasks and live activity press handlers in compiled app code without linking a JavaScript engine. | `none` | **iOS BGTaskScheduler:** Declared background_tasks and Live Activity press handlers use iOS BGTaskScheduler and ActivityKit; other hosts do not declare background_tasks. |
| Modules and Rust query crates | Combine app code with native modules, rust.module.package query crates, host.macos.store, and web modules app-sources. | `none` | **Single owner per source:** Each Contract source is answered by exactly one owner (compiled app code, app.ts, a Rust query crate, or host.macos.store); overlapping source names are refused. |
| Data actor beside app code | Run a TypeScript dataActor in app.ts beside compiled app code, including direct exact:app calls and session-reset cleanup. | `none` | **Host support for dataActor:** dataActor is supported on hostless exact test, macOS, iOS, and the web; Linux offers it without compiled app code beside it; Android, Windows, and watchOS do not offer it. |
| Build-time web rendering | Evaluate pure compiled app code sources natively for render=build and web.url_states pages while keeping impure sources live on render=client routes. | `none` | **Purity on build-time routes:** Build-time HTML rendering requires deterministic pure sources with no HTTP, clock, or cross-call state; impure sources run on render=client routes. |
| Device packages and package events | Call every shipped device package operation and receive package events, several at once, through generated typed bindings. | `package grants declared in app.json` | **Browser user activation on the web:** Each package operation runs through the same host provider, permission checks, and target refusals as app.ts; native hosts run activation-declared operations whenever compiled code calls them, while the web requires browser transient user activation inside a press-started action. |
| Platform handles on the main thread | Run a closure on the host main thread with borrowed OS handles (Activity/Application/JavaVM on Android, UIWindowScene/UIWindow/UIViewController on iOS, NSWindow on macOS, HWND on Windows, GtkWindow on Linux). | `none` | **Closure-scoped lifetime:** Handles are borrowed strictly for the duration of the main-thread closure (enforced by Rust lifetimes and Swift ~Copyable, and documented for C) so a closed screen or destroyed Activity cannot dangle. **Native hosts only:** Web pages have no native UI handles and refuse exact_app::platform::main_thread at runtime with E_UNSUPPORTED. |
| Streams to a screen | Answer a Contract resource as a latest-value or every-value stream from any thread, delivering tables without copying and bytes by borrowed handle into base64 string resources. | `none` | **Frame coalescing and backpressure:** Latest-value streams overwrite pending values without holding the producer back and commit on each host's display frame source while visible (with a coalesced fallback when hidden or windowless); every-value streams deliver immediately and hold the producer back at the bounded credit window until the screen drains each value. |
| Wake and refresh owned resources | Request the host to re-run one or all Contract resources owned by the library, from any thread, on every host and the web. | `none` | **Owned sources only:** A library can refresh only resources whose source it exports, preventing cross-library interference. |

## WebAssembly memory limits

Native hosts impose no batch size, record count, or kept-table limit of Exact's own; tables are limited only by IBSL v1's 32-bit offsets (4 GiB) and host memory.

| Limit | Value | Reason |
| --- | --- | --- |
| `EXACT_WASM_RECORDS` | 4096 | WebAssembly copies a batch across linear memory; splitting bursts with EXACT_AGAIN keeps WebAssembly scratch allocations bounded. |
| `EXACT_WASM_BYTES` | 16777216 | WebAssembly linear memory is 32-bit and shared with the library; capping one batch bounds copies through exact_reserve. |
| `EXACT_WASM_KEPT_BYTES` | 268435456 | Browser tabs cap heap and WebAssembly memory; bounding kept tables stops a page from exhausting browser memory. |

## Hosts and languages

### Answer a resource

| Language | exact test | macOS | iOS | watchOS | Android | Web | Linux | Windows |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| TypeScript (`app.ts`) | Works | Works | Works | Refused | Works | Works | Works | Works |
| Rust (`app.rs`) | Works | Works | Works | Works | Works | Works | Works | Works |
| C (`app.c`) | Works | Works | Works | Works | Works | Works | Works | Works |
| C++ (`app.cpp`) | Works | Works | Works | Works | Works | Works | Works | Works |
| Zig (`app.zig`) | Works | Works | Works | Works | Works | Works | Works | Works |
| Laser S (`app.lsr`) | Works | Works | Works | Works | Works | Works | Works | Refused |
| Blood (`app.blood`) | Works | Works | Works | Works | Refused | Works | Works | Works |
| Swift (`app.swift`) | Works | Works | Works | Works | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) |
| Kotlin (`app.kt`) | Works | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Works | Works | Gap (2026-12-31) | Gap (2026-12-31) |
| Alien (`app.aln`) | Works | Works | Works | Gap (2026-12-31) | Works | Works | Works | Gap (2026-12-31) |

**Gaps**

- `app.swift` on Android (2026-12-31): Android cannot build app.swift yet: the official Swift 6.4.4 Android SDK requires a separate open-source swift.org toolchain (incompatible with Xcode swiftc) and adds 8.31 MB stripped / 2.81 MB APK-deflated per ABI for the minimum Swift + Concurrency runtime alone (62.48 MB stripped / 22.89 MB deflated with Foundation and ICU). Use app.kt, app.rs, app.c, app.cpp, app.zig, app.lsr, or app.ts on Android.
- `app.swift` on Web (2026-12-31): The web cannot build app.swift yet: the official Swift 6.4.4 WebAssembly SDK requires a separate open-source swift.org toolchain (incompatible with Xcode swiftc), standard wasm32-unknown-wasip1 links 11 MB libswiftCore.a plus 1.1 MB libswift_Concurrency.a and 3.9 MB libc/libc++, and Embedded Swift forbids untyped throws and existential protocols used by ExactApp. Use app.kt, app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on the web.
- `app.swift` on Linux (2026-12-31): Linux cannot build app.swift yet: Linux ships no system Swift runtime, so standalone releases must bundle Swift runtime libraries (~8.3 MB stripped core, ~62 MB with Foundation and ICU), and no Swift toolchain is installed on the Linux build host. Use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on Linux.
- `app.swift` on Windows (2026-12-31): Windows cannot build app.swift yet: Windows ships no system Swift runtime, so standalone releases must bundle Swift runtime DLLs (~8.3 MB stripped core, ~62 MB with Foundation and ICU), and no Swift toolchain is installed on the Windows build host. Use app.rs, app.c, app.cpp, app.zig, app.blood, or app.ts on Windows.
- `app.kt` on macOS (2026-12-31): macOS cannot build app.kt yet: Kotlin/Native 2.5.0 compiled a 1-source library to 550 KB stripped with 3.9–4.2 ms warm dlopen and 0.16 ms first turn, but took 11.4 s unoptimized and 15.6 s optimized per single-file edit (exceeding the 2 s edit budget), requires a ~1.0 GB konanc + LLVM distribution separate from kotlinc, and lacks JVM/Android APIs. Use app.swift, app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on macOS.
- `app.kt` on iOS (2026-12-31): iOS cannot build app.kt yet: Kotlin/Native 2.5.0 produced a 1.30 MB static archive for ios_simulator_arm64, but took 12.3–15.6 s per single-file edit (exceeding the 2 s edit budget), requires a ~1.0 GB konanc + LLVM distribution separate from kotlinc, and lacks JVM/Android APIs. Use app.swift, app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on iOS.
- `app.kt` on watchOS (2026-12-31): watchOS cannot build app.kt yet: Kotlin/Native 2.5.0 takes 11–16 s per single-file edit, requires a ~1.0 GB konanc + LLVM distribution separate from kotlinc, and adds a second GC runtime. Use app.swift, app.rs, app.c, app.cpp, app.zig, app.lsr, or app.blood on watchOS.
- `app.kt` on Linux (2026-12-31): Linux cannot build app.kt yet: Kotlin/Native 2.5.0 takes 11–16 s per single-file edit, requires a ~1.0 GB konanc + LLVM + Linux sysroot distribution separate from kotlinc, and no Kotlin/Native toolchain is installed on the Linux build host. Use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on Linux.
- `app.kt` on Windows (2026-12-31): Windows cannot build app.kt yet: Kotlin/Native 2.5.0 takes 11–16 s per single-file edit, requires a ~1.0 GB konanc + LLVM + MinGW sysroot distribution separate from kotlinc, and no Kotlin/Native toolchain is installed on the Windows build host. Use app.rs, app.c, app.cpp, app.zig, app.blood, or app.ts on Windows.
- `app.aln` on watchOS (2026-12-31): Alien 0.1.1 has no watchOS target; remove app.aln or use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.swift on watchOS.
- `app.aln` on Windows (2026-12-31): Alien 0.1.1 publishes no Windows host compiler binary (its unreleased cross-built alien.exe rejects --lib); remove app.aln on Windows or use another language.

### Answer an action

| Language | exact test | macOS | iOS | watchOS | Android | Web | Linux | Windows |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| TypeScript (`app.ts`) | Works | Works | Works | Refused | Works | Works | Works | Works |
| Rust (`app.rs`) | Works | Works | Works | Works | Works | Works | Works | Works |
| C (`app.c`) | Works | Works | Works | Works | Works | Works | Works | Works |
| C++ (`app.cpp`) | Works | Works | Works | Works | Works | Works | Works | Works |
| Zig (`app.zig`) | Works | Works | Works | Works | Works | Works | Works | Works |
| Laser S (`app.lsr`) | Works | Works | Works | Works | Works | Works | Works | Refused |
| Blood (`app.blood`) | Works | Works | Works | Works | Refused | Works | Works | Works |
| Swift (`app.swift`) | Works | Works | Works | Works | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) |
| Kotlin (`app.kt`) | Works | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Works | Works | Gap (2026-12-31) | Gap (2026-12-31) |
| Alien (`app.aln`) | Works | Works | Works | Gap (2026-12-31) | Works | Works | Works | Gap (2026-12-31) |

**Gaps**

- `app.swift` on Android (2026-12-31): Android cannot build app.swift yet: the official Swift 6.4.4 Android SDK requires a separate open-source swift.org toolchain (incompatible with Xcode swiftc) and adds 8.31 MB stripped / 2.81 MB APK-deflated per ABI for the minimum Swift + Concurrency runtime alone (62.48 MB stripped / 22.89 MB deflated with Foundation and ICU). Use app.kt, app.rs, app.c, app.cpp, app.zig, app.lsr, or app.ts on Android.
- `app.swift` on Web (2026-12-31): The web cannot build app.swift yet: the official Swift 6.4.4 WebAssembly SDK requires a separate open-source swift.org toolchain (incompatible with Xcode swiftc), standard wasm32-unknown-wasip1 links 11 MB libswiftCore.a plus 1.1 MB libswift_Concurrency.a and 3.9 MB libc/libc++, and Embedded Swift forbids untyped throws and existential protocols used by ExactApp. Use app.kt, app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on the web.
- `app.swift` on Linux (2026-12-31): Linux cannot build app.swift yet: Linux ships no system Swift runtime, so standalone releases must bundle Swift runtime libraries (~8.3 MB stripped core, ~62 MB with Foundation and ICU), and no Swift toolchain is installed on the Linux build host. Use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on Linux.
- `app.swift` on Windows (2026-12-31): Windows cannot build app.swift yet: Windows ships no system Swift runtime, so standalone releases must bundle Swift runtime DLLs (~8.3 MB stripped core, ~62 MB with Foundation and ICU), and no Swift toolchain is installed on the Windows build host. Use app.rs, app.c, app.cpp, app.zig, app.blood, or app.ts on Windows.
- `app.kt` on macOS (2026-12-31): macOS cannot build app.kt yet: Kotlin/Native 2.5.0 compiled a 1-source library to 550 KB stripped with 3.9–4.2 ms warm dlopen and 0.16 ms first turn, but took 11.4 s unoptimized and 15.6 s optimized per single-file edit (exceeding the 2 s edit budget), requires a ~1.0 GB konanc + LLVM distribution separate from kotlinc, and lacks JVM/Android APIs. Use app.swift, app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on macOS.
- `app.kt` on iOS (2026-12-31): iOS cannot build app.kt yet: Kotlin/Native 2.5.0 produced a 1.30 MB static archive for ios_simulator_arm64, but took 12.3–15.6 s per single-file edit (exceeding the 2 s edit budget), requires a ~1.0 GB konanc + LLVM distribution separate from kotlinc, and lacks JVM/Android APIs. Use app.swift, app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on iOS.
- `app.kt` on watchOS (2026-12-31): watchOS cannot build app.kt yet: Kotlin/Native 2.5.0 takes 11–16 s per single-file edit, requires a ~1.0 GB konanc + LLVM distribution separate from kotlinc, and adds a second GC runtime. Use app.swift, app.rs, app.c, app.cpp, app.zig, app.lsr, or app.blood on watchOS.
- `app.kt` on Linux (2026-12-31): Linux cannot build app.kt yet: Kotlin/Native 2.5.0 takes 11–16 s per single-file edit, requires a ~1.0 GB konanc + LLVM + Linux sysroot distribution separate from kotlinc, and no Kotlin/Native toolchain is installed on the Linux build host. Use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on Linux.
- `app.kt` on Windows (2026-12-31): Windows cannot build app.kt yet: Kotlin/Native 2.5.0 takes 11–16 s per single-file edit, requires a ~1.0 GB konanc + LLVM + MinGW sysroot distribution separate from kotlinc, and no Kotlin/Native toolchain is installed on the Windows build host. Use app.rs, app.c, app.cpp, app.zig, app.blood, or app.ts on Windows.
- `app.aln` on watchOS (2026-12-31): Alien 0.1.1 has no watchOS target; remove app.aln or use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.swift on watchOS.
- `app.aln` on Windows (2026-12-31): Alien 0.1.1 publishes no Windows host compiler binary (its unreleased cross-built alien.exe rejects --lib); remove app.aln on Windows or use another language.

### Several calls waiting

| Language | exact test | macOS | iOS | watchOS | Android | Web | Linux | Windows |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| TypeScript (`app.ts`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) |
| Rust (`app.rs`) | Works | Works | Works | Works | Works | Works | Works | Works |
| C (`app.c`) | Works | Works | Works | Works | Works | Works | Works | Works |
| C++ (`app.cpp`) | Works | Works | Works | Works | Works | Works | Works | Works |
| Zig (`app.zig`) | Works | Works | Works | Works | Works | Works | Works | Works |
| Laser S (`app.lsr`) | Works | Works | Works | Works | Works | Works | Works | Refused |
| Blood (`app.blood`) | Works | Works | Works | Works | Refused | Works | Works | Works |
| Swift (`app.swift`) | Works | Works | Works | Works | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) |
| Kotlin (`app.kt`) | Works | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Works | Works | Gap (2026-12-31) | Gap (2026-12-31) |
| Alien (`app.aln`) | Works | Works | Works | Gap (2026-12-31) | Works | Works | Works | Gap (2026-12-31) |

**Gaps**

- `app.ts` on exact test (2026-12-30): Ordinary app.ts runs one function at a time outside dataActor; a call waiting in fetch holds later calls.
- `app.ts` on macOS (2026-12-30): Ordinary app.ts runs one call at a time on macOS outside dataActor or module awaits.
- `app.ts` on iOS (2026-12-30): Ordinary app.ts runs one call at a time on iOS outside dataActor or module awaits.
- `app.ts` on Android (2026-12-30): Android runs app.ts HTTP calls on one sequential worker thread.
- `app.ts` on Web (2026-12-30): Ordinary app.ts on the web cannot call fetch without modules app-sources or dataActor.
- `app.ts` on Linux (2026-12-30): Linux runs app.ts calls one at a time on one worker thread.
- `app.ts` on Windows (2026-12-30): Windows runs app.ts calls one at a time on one worker thread.
- `app.swift` on Android (2026-12-31): Android cannot build app.swift yet: the official Swift 6.4.4 Android SDK requires a separate open-source swift.org toolchain (incompatible with Xcode swiftc) and adds 8.31 MB stripped / 2.81 MB APK-deflated per ABI for the minimum Swift + Concurrency runtime alone (62.48 MB stripped / 22.89 MB deflated with Foundation and ICU). Use app.kt, app.rs, app.c, app.cpp, app.zig, app.lsr, or app.ts on Android.
- `app.swift` on Web (2026-12-31): The web cannot build app.swift yet: the official Swift 6.4.4 WebAssembly SDK requires a separate open-source swift.org toolchain (incompatible with Xcode swiftc), standard wasm32-unknown-wasip1 links 11 MB libswiftCore.a plus 1.1 MB libswift_Concurrency.a and 3.9 MB libc/libc++, and Embedded Swift forbids untyped throws and existential protocols used by ExactApp. Use app.kt, app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on the web.
- `app.swift` on Linux (2026-12-31): Linux cannot build app.swift yet: Linux ships no system Swift runtime, so standalone releases must bundle Swift runtime libraries (~8.3 MB stripped core, ~62 MB with Foundation and ICU), and no Swift toolchain is installed on the Linux build host. Use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on Linux.
- `app.swift` on Windows (2026-12-31): Windows cannot build app.swift yet: Windows ships no system Swift runtime, so standalone releases must bundle Swift runtime DLLs (~8.3 MB stripped core, ~62 MB with Foundation and ICU), and no Swift toolchain is installed on the Windows build host. Use app.rs, app.c, app.cpp, app.zig, app.blood, or app.ts on Windows.
- `app.kt` on macOS (2026-12-31): macOS cannot build app.kt yet: Kotlin/Native 2.5.0 compiled a 1-source library to 550 KB stripped with 3.9–4.2 ms warm dlopen and 0.16 ms first turn, but took 11.4 s unoptimized and 15.6 s optimized per single-file edit (exceeding the 2 s edit budget), requires a ~1.0 GB konanc + LLVM distribution separate from kotlinc, and lacks JVM/Android APIs. Use app.swift, app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on macOS.
- `app.kt` on iOS (2026-12-31): iOS cannot build app.kt yet: Kotlin/Native 2.5.0 produced a 1.30 MB static archive for ios_simulator_arm64, but took 12.3–15.6 s per single-file edit (exceeding the 2 s edit budget), requires a ~1.0 GB konanc + LLVM distribution separate from kotlinc, and lacks JVM/Android APIs. Use app.swift, app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on iOS.
- `app.kt` on watchOS (2026-12-31): watchOS cannot build app.kt yet: Kotlin/Native 2.5.0 takes 11–16 s per single-file edit, requires a ~1.0 GB konanc + LLVM distribution separate from kotlinc, and adds a second GC runtime. Use app.swift, app.rs, app.c, app.cpp, app.zig, app.lsr, or app.blood on watchOS.
- `app.kt` on Linux (2026-12-31): Linux cannot build app.kt yet: Kotlin/Native 2.5.0 takes 11–16 s per single-file edit, requires a ~1.0 GB konanc + LLVM + Linux sysroot distribution separate from kotlinc, and no Kotlin/Native toolchain is installed on the Linux build host. Use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on Linux.
- `app.kt` on Windows (2026-12-31): Windows cannot build app.kt yet: Kotlin/Native 2.5.0 takes 11–16 s per single-file edit, requires a ~1.0 GB konanc + LLVM + MinGW sysroot distribution separate from kotlinc, and no Kotlin/Native toolchain is installed on the Windows build host. Use app.rs, app.c, app.cpp, app.zig, app.blood, or app.ts on Windows.
- `app.aln` on watchOS (2026-12-31): Alien 0.1.1 has no watchOS target; remove app.aln or use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.swift on watchOS.
- `app.aln` on Windows (2026-12-31): Alien 0.1.1 publishes no Windows host compiler binary (its unreleased cross-built alien.exe rejects --lib); remove app.aln on Windows or use another language.

### Send HTTP

| Language | exact test | macOS | iOS | watchOS | Android | Web | Linux | Windows |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| TypeScript (`app.ts`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) |
| Rust (`app.rs`) | Works | Works | Works | Works | Works | Works | Works | Works |
| C (`app.c`) | Works | Works | Works | Works | Works | Works | Works | Works |
| C++ (`app.cpp`) | Works | Works | Works | Works | Works | Works | Works | Works |
| Zig (`app.zig`) | Works | Works | Works | Works | Works | Works | Works | Works |
| Laser S (`app.lsr`) | Works | Works | Works | Works | Works | Works | Works | Refused |
| Blood (`app.blood`) | Works | Works | Works | Works | Refused | Works | Works | Works |
| Swift (`app.swift`) | Works | Works | Works | Works | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) |
| Kotlin (`app.kt`) | Works | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Works | Works | Gap (2026-12-31) | Gap (2026-12-31) |
| Alien (`app.aln`) | Works | Works | Works | Gap (2026-12-31) | Works | Works | Works | Gap (2026-12-31) |

**Gaps**

- `app.ts` on exact test (2026-12-30): Ordinary app.ts can send exact:http only from a sent mutation, not from a resource, outside dataActor.
- `app.ts` on macOS (2026-12-30): Ordinary app.ts can send exact:http only from a sent mutation, not from a resource, outside dataActor.
- `app.ts` on iOS (2026-12-30): Ordinary app.ts can send exact:http only from a sent mutation, not from a resource, outside dataActor.
- `app.ts` on Android (2026-12-30): Ordinary app.ts can send exact:http only from a sent mutation, not from a resource.
- `app.ts` on Web (2026-12-30): Ordinary app.ts on the web requires modules app-sources or dataActor to send HTTP.
- `app.ts` on Linux (2026-12-30): Ordinary app.ts on Linux can send exact:http only from a sent mutation, not from a resource.
- `app.ts` on Windows (2026-12-30): Ordinary app.ts on Windows can send exact:http only from a sent mutation, not from a resource.
- `app.swift` on Android (2026-12-31): Android cannot build app.swift yet: the official Swift 6.4.4 Android SDK requires a separate open-source swift.org toolchain (incompatible with Xcode swiftc) and adds 8.31 MB stripped / 2.81 MB APK-deflated per ABI for the minimum Swift + Concurrency runtime alone (62.48 MB stripped / 22.89 MB deflated with Foundation and ICU). Use app.kt, app.rs, app.c, app.cpp, app.zig, app.lsr, or app.ts on Android.
- `app.swift` on Web (2026-12-31): The web cannot build app.swift yet: the official Swift 6.4.4 WebAssembly SDK requires a separate open-source swift.org toolchain (incompatible with Xcode swiftc), standard wasm32-unknown-wasip1 links 11 MB libswiftCore.a plus 1.1 MB libswift_Concurrency.a and 3.9 MB libc/libc++, and Embedded Swift forbids untyped throws and existential protocols used by ExactApp. Use app.kt, app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on the web.
- `app.swift` on Linux (2026-12-31): Linux cannot build app.swift yet: Linux ships no system Swift runtime, so standalone releases must bundle Swift runtime libraries (~8.3 MB stripped core, ~62 MB with Foundation and ICU), and no Swift toolchain is installed on the Linux build host. Use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on Linux.
- `app.swift` on Windows (2026-12-31): Windows cannot build app.swift yet: Windows ships no system Swift runtime, so standalone releases must bundle Swift runtime DLLs (~8.3 MB stripped core, ~62 MB with Foundation and ICU), and no Swift toolchain is installed on the Windows build host. Use app.rs, app.c, app.cpp, app.zig, app.blood, or app.ts on Windows.
- `app.kt` on macOS (2026-12-31): macOS cannot build app.kt yet: Kotlin/Native 2.5.0 compiled a 1-source library to 550 KB stripped with 3.9–4.2 ms warm dlopen and 0.16 ms first turn, but took 11.4 s unoptimized and 15.6 s optimized per single-file edit (exceeding the 2 s edit budget), requires a ~1.0 GB konanc + LLVM distribution separate from kotlinc, and lacks JVM/Android APIs. Use app.swift, app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on macOS.
- `app.kt` on iOS (2026-12-31): iOS cannot build app.kt yet: Kotlin/Native 2.5.0 produced a 1.30 MB static archive for ios_simulator_arm64, but took 12.3–15.6 s per single-file edit (exceeding the 2 s edit budget), requires a ~1.0 GB konanc + LLVM distribution separate from kotlinc, and lacks JVM/Android APIs. Use app.swift, app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on iOS.
- `app.kt` on watchOS (2026-12-31): watchOS cannot build app.kt yet: Kotlin/Native 2.5.0 takes 11–16 s per single-file edit, requires a ~1.0 GB konanc + LLVM distribution separate from kotlinc, and adds a second GC runtime. Use app.swift, app.rs, app.c, app.cpp, app.zig, app.lsr, or app.blood on watchOS.
- `app.kt` on Linux (2026-12-31): Linux cannot build app.kt yet: Kotlin/Native 2.5.0 takes 11–16 s per single-file edit, requires a ~1.0 GB konanc + LLVM + Linux sysroot distribution separate from kotlinc, and no Kotlin/Native toolchain is installed on the Linux build host. Use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on Linux.
- `app.kt` on Windows (2026-12-31): Windows cannot build app.kt yet: Kotlin/Native 2.5.0 takes 11–16 s per single-file edit, requires a ~1.0 GB konanc + LLVM + MinGW sysroot distribution separate from kotlinc, and no Kotlin/Native toolchain is installed on the Windows build host. Use app.rs, app.c, app.cpp, app.zig, app.blood, or app.ts on Windows.
- `app.aln` on watchOS (2026-12-31): Alien 0.1.1 has no watchOS target; remove app.aln or use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.swift on watchOS.
- `app.aln` on Windows (2026-12-31): Alien 0.1.1 publishes no Windows host compiler binary (its unreleased cross-built alien.exe rejects --lib); remove app.aln on Windows or use another language.

### Direct functions

| Language | exact test | macOS | iOS | watchOS | Android | Web | Linux | Windows |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| TypeScript (`app.ts`) | Refused | Refused | Refused | Refused | Refused | Refused | Refused | Refused |
| Rust (`app.rs`) | Works | Works | Works | Refused | Works | Works | Works | Works |
| C (`app.c`) | Works | Works | Works | Refused | Works | Works | Works | Works |
| C++ (`app.cpp`) | Works | Works | Works | Refused | Works | Works | Works | Works |
| Zig (`app.zig`) | Works | Works | Works | Refused | Works | Works | Works | Works |
| Laser S (`app.lsr`) | Works | Works | Works | Refused | Works | Works | Works | Refused |
| Blood (`app.blood`) | Works | Works | Works | Refused | Refused | Works | Works | Works |
| Swift (`app.swift`) | Works | Works | Works | Refused | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) |
| Kotlin (`app.kt`) | Works | Gap (2026-12-31) | Gap (2026-12-31) | Refused | Works | Works | Gap (2026-12-31) | Gap (2026-12-31) |
| Alien (`app.aln`) | Works | Works | Works | Refused | Works | Works | Works | Gap (2026-12-31) |

**Gaps**

- `app.swift` on Android (2026-12-31): Android cannot build app.swift yet: the official Swift 6.4.4 Android SDK requires a separate open-source swift.org toolchain (incompatible with Xcode swiftc) and adds 8.31 MB stripped / 2.81 MB APK-deflated per ABI for the minimum Swift + Concurrency runtime alone (62.48 MB stripped / 22.89 MB deflated with Foundation and ICU). Use app.kt, app.rs, app.c, app.cpp, app.zig, app.lsr, or app.ts on Android.
- `app.swift` on Web (2026-12-31): The web cannot build app.swift yet: the official Swift 6.4.4 WebAssembly SDK requires a separate open-source swift.org toolchain (incompatible with Xcode swiftc), standard wasm32-unknown-wasip1 links 11 MB libswiftCore.a plus 1.1 MB libswift_Concurrency.a and 3.9 MB libc/libc++, and Embedded Swift forbids untyped throws and existential protocols used by ExactApp. Use app.kt, app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on the web.
- `app.swift` on Linux (2026-12-31): Linux cannot build app.swift yet: Linux ships no system Swift runtime, so standalone releases must bundle Swift runtime libraries (~8.3 MB stripped core, ~62 MB with Foundation and ICU), and no Swift toolchain is installed on the Linux build host. Use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on Linux.
- `app.swift` on Windows (2026-12-31): Windows cannot build app.swift yet: Windows ships no system Swift runtime, so standalone releases must bundle Swift runtime DLLs (~8.3 MB stripped core, ~62 MB with Foundation and ICU), and no Swift toolchain is installed on the Windows build host. Use app.rs, app.c, app.cpp, app.zig, app.blood, or app.ts on Windows.
- `app.kt` on macOS (2026-12-31): macOS cannot build app.kt yet: Kotlin/Native 2.5.0 compiled a 1-source library to 550 KB stripped with 3.9–4.2 ms warm dlopen and 0.16 ms first turn, but took 11.4 s unoptimized and 15.6 s optimized per single-file edit (exceeding the 2 s edit budget), requires a ~1.0 GB konanc + LLVM distribution separate from kotlinc, and lacks JVM/Android APIs. Use app.swift, app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on macOS.
- `app.kt` on iOS (2026-12-31): iOS cannot build app.kt yet: Kotlin/Native 2.5.0 produced a 1.30 MB static archive for ios_simulator_arm64, but took 12.3–15.6 s per single-file edit (exceeding the 2 s edit budget), requires a ~1.0 GB konanc + LLVM distribution separate from kotlinc, and lacks JVM/Android APIs. Use app.swift, app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on iOS.
- `app.kt` on Linux (2026-12-31): Linux cannot build app.kt yet: Kotlin/Native 2.5.0 takes 11–16 s per single-file edit, requires a ~1.0 GB konanc + LLVM + Linux sysroot distribution separate from kotlinc, and no Kotlin/Native toolchain is installed on the Linux build host. Use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on Linux.
- `app.kt` on Windows (2026-12-31): Windows cannot build app.kt yet: Kotlin/Native 2.5.0 takes 11–16 s per single-file edit, requires a ~1.0 GB konanc + LLVM + MinGW sysroot distribution separate from kotlinc, and no Kotlin/Native toolchain is installed on the Windows build host. Use app.rs, app.c, app.cpp, app.zig, app.blood, or app.ts on Windows.
- `app.aln` on Windows (2026-12-31): Alien 0.1.1 publishes no Windows host compiler binary (its unreleased cross-built alien.exe rejects --lib); remove app.aln on Windows or use another language.

### Tables

| Language | exact test | macOS | iOS | watchOS | Android | Web | Linux | Windows |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| TypeScript (`app.ts`) | Works | Works | Works | Refused | Works | Works | Works | Works |
| Rust (`app.rs`) | Works | Works | Works | Works | Works | Works | Works | Works |
| C (`app.c`) | Works | Works | Works | Works | Works | Works | Works | Works |
| C++ (`app.cpp`) | Works | Works | Works | Works | Works | Works | Works | Works |
| Zig (`app.zig`) | Works | Works | Works | Works | Works | Works | Works | Works |
| Laser S (`app.lsr`) | Works | Works | Works | Works | Works | Works | Works | Refused |
| Blood (`app.blood`) | Works | Works | Works | Works | Refused | Works | Works | Works |
| Swift (`app.swift`) | Works | Works | Works | Works | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) |
| Kotlin (`app.kt`) | Works | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Works | Works | Gap (2026-12-31) | Gap (2026-12-31) |
| Alien (`app.aln`) | Works | Works | Works | Gap (2026-12-31) | Works | Works | Works | Gap (2026-12-31) |

**Gaps**

- `app.swift` on Android (2026-12-31): Android cannot build app.swift yet: the official Swift 6.4.4 Android SDK requires a separate open-source swift.org toolchain (incompatible with Xcode swiftc) and adds 8.31 MB stripped / 2.81 MB APK-deflated per ABI for the minimum Swift + Concurrency runtime alone (62.48 MB stripped / 22.89 MB deflated with Foundation and ICU). Use app.kt, app.rs, app.c, app.cpp, app.zig, app.lsr, or app.ts on Android.
- `app.swift` on Web (2026-12-31): The web cannot build app.swift yet: the official Swift 6.4.4 WebAssembly SDK requires a separate open-source swift.org toolchain (incompatible with Xcode swiftc), standard wasm32-unknown-wasip1 links 11 MB libswiftCore.a plus 1.1 MB libswift_Concurrency.a and 3.9 MB libc/libc++, and Embedded Swift forbids untyped throws and existential protocols used by ExactApp. Use app.kt, app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on the web.
- `app.swift` on Linux (2026-12-31): Linux cannot build app.swift yet: Linux ships no system Swift runtime, so standalone releases must bundle Swift runtime libraries (~8.3 MB stripped core, ~62 MB with Foundation and ICU), and no Swift toolchain is installed on the Linux build host. Use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on Linux.
- `app.swift` on Windows (2026-12-31): Windows cannot build app.swift yet: Windows ships no system Swift runtime, so standalone releases must bundle Swift runtime DLLs (~8.3 MB stripped core, ~62 MB with Foundation and ICU), and no Swift toolchain is installed on the Windows build host. Use app.rs, app.c, app.cpp, app.zig, app.blood, or app.ts on Windows.
- `app.kt` on macOS (2026-12-31): macOS cannot build app.kt yet: Kotlin/Native 2.5.0 compiled a 1-source library to 550 KB stripped with 3.9–4.2 ms warm dlopen and 0.16 ms first turn, but took 11.4 s unoptimized and 15.6 s optimized per single-file edit (exceeding the 2 s edit budget), requires a ~1.0 GB konanc + LLVM distribution separate from kotlinc, and lacks JVM/Android APIs. Use app.swift, app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on macOS.
- `app.kt` on iOS (2026-12-31): iOS cannot build app.kt yet: Kotlin/Native 2.5.0 produced a 1.30 MB static archive for ios_simulator_arm64, but took 12.3–15.6 s per single-file edit (exceeding the 2 s edit budget), requires a ~1.0 GB konanc + LLVM distribution separate from kotlinc, and lacks JVM/Android APIs. Use app.swift, app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on iOS.
- `app.kt` on watchOS (2026-12-31): watchOS cannot build app.kt yet: Kotlin/Native 2.5.0 takes 11–16 s per single-file edit, requires a ~1.0 GB konanc + LLVM distribution separate from kotlinc, and adds a second GC runtime. Use app.swift, app.rs, app.c, app.cpp, app.zig, app.lsr, or app.blood on watchOS.
- `app.kt` on Linux (2026-12-31): Linux cannot build app.kt yet: Kotlin/Native 2.5.0 takes 11–16 s per single-file edit, requires a ~1.0 GB konanc + LLVM + Linux sysroot distribution separate from kotlinc, and no Kotlin/Native toolchain is installed on the Linux build host. Use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on Linux.
- `app.kt` on Windows (2026-12-31): Windows cannot build app.kt yet: Kotlin/Native 2.5.0 takes 11–16 s per single-file edit, requires a ~1.0 GB konanc + LLVM + MinGW sysroot distribution separate from kotlinc, and no Kotlin/Native toolchain is installed on the Windows build host. Use app.rs, app.c, app.cpp, app.zig, app.blood, or app.ts on Windows.
- `app.aln` on watchOS (2026-12-31): Alien 0.1.1 has no watchOS target; remove app.aln or use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.swift on watchOS.
- `app.aln` on Windows (2026-12-31): Alien 0.1.1 publishes no Windows host compiler binary (its unreleased cross-built alien.exe rejects --lib); remove app.aln on Windows or use another language.

### Keep a table past a turn

| Language | exact test | macOS | iOS | watchOS | Android | Web | Linux | Windows |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| TypeScript (`app.ts`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) |
| Rust (`app.rs`) | Works | Works | Works | Works | Works | Works | Works | Works |
| C (`app.c`) | Works | Works | Works | Works | Works | Works | Works | Works |
| C++ (`app.cpp`) | Works | Works | Works | Works | Works | Works | Works | Works |
| Zig (`app.zig`) | Works | Works | Works | Works | Works | Works | Works | Works |
| Laser S (`app.lsr`) | Works | Works | Works | Works | Works | Works | Works | Refused |
| Blood (`app.blood`) | Works | Works | Works | Works | Refused | Works | Works | Works |
| Swift (`app.swift`) | Works | Works | Works | Works | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) |
| Kotlin (`app.kt`) | Works | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Works | Works | Gap (2026-12-31) | Gap (2026-12-31) |
| Alien (`app.aln`) | Works | Works | Works | Gap (2026-12-31) | Works | Works | Works | Gap (2026-12-31) |

**Gaps**

- `app.ts` on exact test (2026-12-30): Ordinary app.ts keeps no state between calls outside dataActor.
- `app.ts` on macOS (2026-12-30): Ordinary app.ts keeps no state between calls on macOS outside dataActor.
- `app.ts` on iOS (2026-12-30): Ordinary app.ts keeps no state between calls on iOS outside dataActor.
- `app.ts` on watchOS (2026-12-30): Ordinary app.ts keeps no state between calls on watchOS outside dataActor.
- `app.ts` on Android (2026-12-30): Ordinary app.ts keeps no state between calls on Android outside dataActor.
- `app.ts` on Web (2026-12-30): Ordinary app.ts forbids top-level mutable state on the web outside dataActor.
- `app.ts` on Linux (2026-12-30): Ordinary app.ts keeps no state between calls on Linux outside dataActor.
- `app.ts` on Windows (2026-12-30): Ordinary app.ts keeps no state between calls on Windows outside dataActor.
- `app.swift` on Android (2026-12-31): Android cannot build app.swift yet: the official Swift 6.4.4 Android SDK requires a separate open-source swift.org toolchain (incompatible with Xcode swiftc) and adds 8.31 MB stripped / 2.81 MB APK-deflated per ABI for the minimum Swift + Concurrency runtime alone (62.48 MB stripped / 22.89 MB deflated with Foundation and ICU). Use app.kt, app.rs, app.c, app.cpp, app.zig, app.lsr, or app.ts on Android.
- `app.swift` on Web (2026-12-31): The web cannot build app.swift yet: the official Swift 6.4.4 WebAssembly SDK requires a separate open-source swift.org toolchain (incompatible with Xcode swiftc), standard wasm32-unknown-wasip1 links 11 MB libswiftCore.a plus 1.1 MB libswift_Concurrency.a and 3.9 MB libc/libc++, and Embedded Swift forbids untyped throws and existential protocols used by ExactApp. Use app.kt, app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on the web.
- `app.swift` on Linux (2026-12-31): Linux cannot build app.swift yet: Linux ships no system Swift runtime, so standalone releases must bundle Swift runtime libraries (~8.3 MB stripped core, ~62 MB with Foundation and ICU), and no Swift toolchain is installed on the Linux build host. Use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on Linux.
- `app.swift` on Windows (2026-12-31): Windows cannot build app.swift yet: Windows ships no system Swift runtime, so standalone releases must bundle Swift runtime DLLs (~8.3 MB stripped core, ~62 MB with Foundation and ICU), and no Swift toolchain is installed on the Windows build host. Use app.rs, app.c, app.cpp, app.zig, app.blood, or app.ts on Windows.
- `app.kt` on macOS (2026-12-31): macOS cannot build app.kt yet: Kotlin/Native 2.5.0 compiled a 1-source library to 550 KB stripped with 3.9–4.2 ms warm dlopen and 0.16 ms first turn, but took 11.4 s unoptimized and 15.6 s optimized per single-file edit (exceeding the 2 s edit budget), requires a ~1.0 GB konanc + LLVM distribution separate from kotlinc, and lacks JVM/Android APIs. Use app.swift, app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on macOS.
- `app.kt` on iOS (2026-12-31): iOS cannot build app.kt yet: Kotlin/Native 2.5.0 produced a 1.30 MB static archive for ios_simulator_arm64, but took 12.3–15.6 s per single-file edit (exceeding the 2 s edit budget), requires a ~1.0 GB konanc + LLVM distribution separate from kotlinc, and lacks JVM/Android APIs. Use app.swift, app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on iOS.
- `app.kt` on watchOS (2026-12-31): watchOS cannot build app.kt yet: Kotlin/Native 2.5.0 takes 11–16 s per single-file edit, requires a ~1.0 GB konanc + LLVM distribution separate from kotlinc, and adds a second GC runtime. Use app.swift, app.rs, app.c, app.cpp, app.zig, app.lsr, or app.blood on watchOS.
- `app.kt` on Linux (2026-12-31): Linux cannot build app.kt yet: Kotlin/Native 2.5.0 takes 11–16 s per single-file edit, requires a ~1.0 GB konanc + LLVM + Linux sysroot distribution separate from kotlinc, and no Kotlin/Native toolchain is installed on the Linux build host. Use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on Linux.
- `app.kt` on Windows (2026-12-31): Windows cannot build app.kt yet: Kotlin/Native 2.5.0 takes 11–16 s per single-file edit, requires a ~1.0 GB konanc + LLVM + MinGW sysroot distribution separate from kotlinc, and no Kotlin/Native toolchain is installed on the Windows build host. Use app.rs, app.c, app.cpp, app.zig, app.blood, or app.ts on Windows.
- `app.aln` on watchOS (2026-12-31): Alien 0.1.1 has no watchOS target; remove app.aln or use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.swift on watchOS.
- `app.aln` on Windows (2026-12-31): Alien 0.1.1 publishes no Windows host compiler binary (its unreleased cross-built alien.exe rejects --lib); remove app.aln on Windows or use another language.

### Tables larger than 16 MiB

| Language | exact test | macOS | iOS | watchOS | Android | Web | Linux | Windows |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| TypeScript (`app.ts`) | Works | Works | Works | Works | Works | Works | Works | Works |
| Rust (`app.rs`) | Works | Works | Works | Works | Works | Refused | Works | Works |
| C (`app.c`) | Works | Works | Works | Works | Works | Refused | Works | Works |
| C++ (`app.cpp`) | Works | Works | Works | Works | Works | Refused | Works | Works |
| Zig (`app.zig`) | Works | Works | Works | Works | Works | Refused | Works | Works |
| Laser S (`app.lsr`) | Works | Works | Works | Works | Works | Refused | Works | Refused |
| Blood (`app.blood`) | Works | Works | Works | Works | Refused | Refused | Works | Works |
| Swift (`app.swift`) | Works | Works | Works | Works | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) |
| Kotlin (`app.kt`) | Works | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Works | Refused | Gap (2026-12-31) | Gap (2026-12-31) |
| Alien (`app.aln`) | Works | Works | Works | Gap (2026-12-31) | Works | Refused | Works | Gap (2026-12-31) |

**Gaps**

- `app.swift` on Android (2026-12-31): Android cannot build app.swift yet: the official Swift 6.4.4 Android SDK requires a separate open-source swift.org toolchain (incompatible with Xcode swiftc) and adds 8.31 MB stripped / 2.81 MB APK-deflated per ABI for the minimum Swift + Concurrency runtime alone (62.48 MB stripped / 22.89 MB deflated with Foundation and ICU). Use app.kt, app.rs, app.c, app.cpp, app.zig, app.lsr, or app.ts on Android.
- `app.swift` on Web (2026-12-31): The web cannot build app.swift yet: the official Swift 6.4.4 WebAssembly SDK requires a separate open-source swift.org toolchain (incompatible with Xcode swiftc), standard wasm32-unknown-wasip1 links 11 MB libswiftCore.a plus 1.1 MB libswift_Concurrency.a and 3.9 MB libc/libc++, and Embedded Swift forbids untyped throws and existential protocols used by ExactApp. Use app.kt, app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on the web.
- `app.swift` on Linux (2026-12-31): Linux cannot build app.swift yet: Linux ships no system Swift runtime, so standalone releases must bundle Swift runtime libraries (~8.3 MB stripped core, ~62 MB with Foundation and ICU), and no Swift toolchain is installed on the Linux build host. Use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on Linux.
- `app.swift` on Windows (2026-12-31): Windows cannot build app.swift yet: Windows ships no system Swift runtime, so standalone releases must bundle Swift runtime DLLs (~8.3 MB stripped core, ~62 MB with Foundation and ICU), and no Swift toolchain is installed on the Windows build host. Use app.rs, app.c, app.cpp, app.zig, app.blood, or app.ts on Windows.
- `app.kt` on macOS (2026-12-31): macOS cannot build app.kt yet: Kotlin/Native 2.5.0 compiled a 1-source library to 550 KB stripped with 3.9–4.2 ms warm dlopen and 0.16 ms first turn, but took 11.4 s unoptimized and 15.6 s optimized per single-file edit (exceeding the 2 s edit budget), requires a ~1.0 GB konanc + LLVM distribution separate from kotlinc, and lacks JVM/Android APIs. Use app.swift, app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on macOS.
- `app.kt` on iOS (2026-12-31): iOS cannot build app.kt yet: Kotlin/Native 2.5.0 produced a 1.30 MB static archive for ios_simulator_arm64, but took 12.3–15.6 s per single-file edit (exceeding the 2 s edit budget), requires a ~1.0 GB konanc + LLVM distribution separate from kotlinc, and lacks JVM/Android APIs. Use app.swift, app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on iOS.
- `app.kt` on watchOS (2026-12-31): watchOS cannot build app.kt yet: Kotlin/Native 2.5.0 takes 11–16 s per single-file edit, requires a ~1.0 GB konanc + LLVM distribution separate from kotlinc, and adds a second GC runtime. Use app.swift, app.rs, app.c, app.cpp, app.zig, app.lsr, or app.blood on watchOS.
- `app.kt` on Linux (2026-12-31): Linux cannot build app.kt yet: Kotlin/Native 2.5.0 takes 11–16 s per single-file edit, requires a ~1.0 GB konanc + LLVM + Linux sysroot distribution separate from kotlinc, and no Kotlin/Native toolchain is installed on the Linux build host. Use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.ts on Linux.
- `app.kt` on Windows (2026-12-31): Windows cannot build app.kt yet: Kotlin/Native 2.5.0 takes 11–16 s per single-file edit, requires a ~1.0 GB konanc + LLVM + MinGW sysroot distribution separate from kotlinc, and no Kotlin/Native toolchain is installed on the Windows build host. Use app.rs, app.c, app.cpp, app.zig, app.blood, or app.ts on Windows.
- `app.aln` on watchOS (2026-12-31): Alien 0.1.1 has no watchOS target; remove app.aln or use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.swift on watchOS.
- `app.aln` on Windows (2026-12-31): Alien 0.1.1 publishes no Windows host compiler binary (its unreleased cross-built alien.exe rejects --lib); remove app.aln on Windows or use another language.

### Timers, clock, and random

| Language | exact test | macOS | iOS | watchOS | Android | Web | Linux | Windows |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| TypeScript (`app.ts`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) |
| Rust (`app.rs`) | Works | Works | Works | Works | Works | Works | Works | Works |
| C (`app.c`) | Works | Works | Works | Works | Works | Works | Works | Works |
| C++ (`app.cpp`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) |
| Zig (`app.zig`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) |
| Laser S (`app.lsr`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused |
| Blood (`app.blood`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) |
| Swift (`app.swift`) | Works | Works | Works | Gap (2026-12-30) | Refused | Refused | Refused | Refused |
| Kotlin (`app.kt`) | Works | Refused | Refused | Refused | Works | Works | Refused | Refused |
| Alien (`app.aln`) | Works | Works | Works | Gap (2026-12-31) | Works | Works | Works | Gap (2026-12-31) |

**Gaps**

- `app.ts` on exact test (2026-12-30): Ordinary app.ts cannot await timers outside dataActor.
- `app.ts` on macOS (2026-12-30): Ordinary app.ts cannot await timers outside dataActor.
- `app.ts` on iOS (2026-12-30): Ordinary app.ts cannot await timers outside dataActor.
- `app.ts` on Android (2026-12-30): Ordinary app.ts cannot await timers outside dataActor.
- `app.ts` on Web (2026-12-30): Ordinary app.ts cannot await timers outside dataActor.
- `app.ts` on Linux (2026-12-30): Ordinary app.ts cannot await timers outside dataActor.
- `app.ts` on Windows (2026-12-30): Ordinary app.ts cannot await timers outside dataActor.
- `app.cpp` on exact test (2026-12-30): C++ host services SDK is not written yet.
- `app.cpp` on macOS (2026-12-30): C++ host services SDK is not written yet.
- `app.cpp` on iOS (2026-12-30): C++ host services SDK is not written yet.
- `app.cpp` on watchOS (2026-12-30): C++ host services SDK is not written yet.
- `app.cpp` on Android (2026-12-30): C++ host services SDK is not written yet.
- `app.cpp` on Web (2026-12-30): C++ host services SDK is not written yet.
- `app.cpp` on Linux (2026-12-30): C++ host services SDK is not written yet.
- `app.cpp` on Windows (2026-12-30): C++ host services SDK is not written yet.
- `app.zig` on exact test (2026-12-30): Zig host services SDK is not written yet.
- `app.zig` on macOS (2026-12-30): Zig host services SDK is not written yet.
- `app.zig` on iOS (2026-12-30): Zig host services SDK is not written yet.
- `app.zig` on watchOS (2026-12-30): Zig host services SDK is not written yet.
- `app.zig` on Android (2026-12-30): Zig host services SDK is not written yet.
- `app.zig` on Web (2026-12-30): Zig host services SDK is not written yet.
- `app.zig` on Linux (2026-12-30): Zig host services SDK is not written yet.
- `app.zig` on Windows (2026-12-30): Zig host services SDK is not written yet.
- `app.lsr` on exact test (2026-12-30): Laser S host services SDK is not written yet.
- `app.lsr` on macOS (2026-12-30): Laser S host services SDK is not written yet.
- `app.lsr` on iOS (2026-12-30): Laser S host services SDK is not written yet.
- `app.lsr` on watchOS (2026-12-30): Laser S host services SDK is not written yet.
- `app.lsr` on Android (2026-12-30): Laser S host services SDK is not written yet.
- `app.lsr` on Web (2026-12-30): Laser S host services SDK is not written yet.
- `app.lsr` on Linux (2026-12-30): Laser S host services SDK is not written yet.
- `app.blood` on exact test (2026-12-30): Blood host services SDK is not written yet.
- `app.blood` on macOS (2026-12-30): Blood host services SDK is not written yet.
- `app.blood` on iOS (2026-12-30): Blood host services SDK is not written yet.
- `app.blood` on watchOS (2026-12-30): Blood host services SDK is not written yet.
- `app.blood` on Web (2026-12-30): Blood host services SDK is not written yet.
- `app.blood` on Linux (2026-12-30): Blood host services SDK is not written yet.
- `app.blood` on Windows (2026-12-30): Blood host services SDK is not written yet.
- `app.swift` on watchOS (2026-12-30): watchOS host services for compiled app code are not wired yet.
- `app.aln` on watchOS (2026-12-31): Alien 0.1.1 has no watchOS target; remove app.aln or use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.swift on watchOS.
- `app.aln` on Windows (2026-12-31): Alien 0.1.1 publishes no Windows host compiler binary (its unreleased cross-built alien.exe rejects --lib); remove app.aln on Windows or use another language.

### App life

| Language | exact test | macOS | iOS | watchOS | Android | Web | Linux | Windows |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| TypeScript (`app.ts`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) |
| Rust (`app.rs`) | Works | Works | Works | Works | Works | Works | Works | Works |
| C (`app.c`) | Works | Works | Works | Works | Works | Works | Works | Works |
| C++ (`app.cpp`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) |
| Zig (`app.zig`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) |
| Laser S (`app.lsr`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused |
| Blood (`app.blood`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) |
| Swift (`app.swift`) | Works | Works | Works | Gap (2026-12-30) | Refused | Refused | Refused | Refused |
| Kotlin (`app.kt`) | Works | Refused | Refused | Refused | Works | Works | Refused | Refused |
| Alien (`app.aln`) | Works | Works | Works | Gap (2026-12-31) | Works | Works | Works | Gap (2026-12-31) |

**Gaps**

- `app.ts` on exact test (2026-12-30): Ordinary app.ts does not receive lifecycle or memory-warning streams.
- `app.ts` on macOS (2026-12-30): Ordinary app.ts does not receive lifecycle or memory-warning streams.
- `app.ts` on iOS (2026-12-30): Ordinary app.ts does not receive lifecycle or memory-warning streams.
- `app.ts` on Android (2026-12-30): Ordinary app.ts does not receive lifecycle or memory-warning streams.
- `app.ts` on Web (2026-12-30): Ordinary app.ts does not receive lifecycle or memory-warning streams.
- `app.ts` on Linux (2026-12-30): Ordinary app.ts does not receive lifecycle or memory-warning streams.
- `app.ts` on Windows (2026-12-30): Ordinary app.ts does not receive lifecycle or memory-warning streams.
- `app.cpp` on exact test (2026-12-30): C++ host services SDK is not written yet.
- `app.cpp` on macOS (2026-12-30): C++ host services SDK is not written yet.
- `app.cpp` on iOS (2026-12-30): C++ host services SDK is not written yet.
- `app.cpp` on watchOS (2026-12-30): C++ host services SDK is not written yet.
- `app.cpp` on Android (2026-12-30): C++ host services SDK is not written yet.
- `app.cpp` on Web (2026-12-30): C++ host services SDK is not written yet.
- `app.cpp` on Linux (2026-12-30): C++ host services SDK is not written yet.
- `app.cpp` on Windows (2026-12-30): C++ host services SDK is not written yet.
- `app.zig` on exact test (2026-12-30): Zig host services SDK is not written yet.
- `app.zig` on macOS (2026-12-30): Zig host services SDK is not written yet.
- `app.zig` on iOS (2026-12-30): Zig host services SDK is not written yet.
- `app.zig` on watchOS (2026-12-30): Zig host services SDK is not written yet.
- `app.zig` on Android (2026-12-30): Zig host services SDK is not written yet.
- `app.zig` on Web (2026-12-30): Zig host services SDK is not written yet.
- `app.zig` on Linux (2026-12-30): Zig host services SDK is not written yet.
- `app.zig` on Windows (2026-12-30): Zig host services SDK is not written yet.
- `app.lsr` on exact test (2026-12-30): Laser S host services SDK is not written yet.
- `app.lsr` on macOS (2026-12-30): Laser S host services SDK is not written yet.
- `app.lsr` on iOS (2026-12-30): Laser S host services SDK is not written yet.
- `app.lsr` on watchOS (2026-12-30): Laser S host services SDK is not written yet.
- `app.lsr` on Android (2026-12-30): Laser S host services SDK is not written yet.
- `app.lsr` on Web (2026-12-30): Laser S host services SDK is not written yet.
- `app.lsr` on Linux (2026-12-30): Laser S host services SDK is not written yet.
- `app.blood` on exact test (2026-12-30): Blood host services SDK is not written yet.
- `app.blood` on macOS (2026-12-30): Blood host services SDK is not written yet.
- `app.blood` on iOS (2026-12-30): Blood host services SDK is not written yet.
- `app.blood` on watchOS (2026-12-30): Blood host services SDK is not written yet.
- `app.blood` on Web (2026-12-30): Blood host services SDK is not written yet.
- `app.blood` on Linux (2026-12-30): Blood host services SDK is not written yet.
- `app.blood` on Windows (2026-12-30): Blood host services SDK is not written yet.
- `app.swift` on watchOS (2026-12-30): watchOS host services for compiled app code are not wired yet.
- `app.aln` on watchOS (2026-12-31): Alien 0.1.1 has no watchOS target; remove app.aln or use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.swift on watchOS.
- `app.aln` on Windows (2026-12-31): Alien 0.1.1 publishes no Windows host compiler binary (its unreleased cross-built alien.exe rejects --lib); remove app.aln on Windows or use another language.

### Secrets and hardware keys

| Language | exact test | macOS | iOS | watchOS | Android | Web | Linux | Windows |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| TypeScript (`app.ts`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Gap (2026-12-30) | Refused | Gap (2026-12-30) | Gap (2026-12-30) |
| Rust (`app.rs`) | Works | Works | Works | Works | Works | Refused | Works | Works |
| C (`app.c`) | Works | Works | Works | Works | Works | Refused | Works | Works |
| C++ (`app.cpp`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Gap (2026-12-30) | Gap (2026-12-30) |
| Zig (`app.zig`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Gap (2026-12-30) | Gap (2026-12-30) |
| Laser S (`app.lsr`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Gap (2026-12-30) | Refused |
| Blood (`app.blood`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Refused | Gap (2026-12-30) | Gap (2026-12-30) |
| Swift (`app.swift`) | Works | Works | Works | Gap (2026-12-30) | Refused | Refused | Refused | Refused |
| Kotlin (`app.kt`) | Works | Refused | Refused | Refused | Works | Refused | Refused | Refused |
| Alien (`app.aln`) | Works | Works | Works | Gap (2026-12-31) | Works | Refused | Works | Gap (2026-12-31) |

**Gaps**

- `app.ts` on exact test (2026-12-30): app.ts exact:secret is capped at 64 KiB and does not expose accessibility, unlock prompts, access groups, or hardware keys.
- `app.ts` on macOS (2026-12-30): app.ts exact:secret is capped at 64 KiB and does not expose accessibility, unlock prompts, access groups, or hardware keys.
- `app.ts` on iOS (2026-12-30): app.ts exact:secret is capped at 64 KiB and does not expose accessibility, unlock prompts, access groups, or hardware keys.
- `app.ts` on Android (2026-12-30): app.ts exact:secret is capped at 64 KiB and does not expose accessibility, unlock prompts, access groups, or hardware keys.
- `app.ts` on Linux (2026-12-30): app.ts exact:secret is capped at 64 KiB and does not expose hardware keys.
- `app.ts` on Windows (2026-12-30): app.ts exact:secret is capped at 64 KiB and does not expose TPM hardware keys.
- `app.cpp` on exact test (2026-12-30): C++ host services SDK is not written yet.
- `app.cpp` on macOS (2026-12-30): C++ host services SDK is not written yet.
- `app.cpp` on iOS (2026-12-30): C++ host services SDK is not written yet.
- `app.cpp` on watchOS (2026-12-30): C++ host services SDK is not written yet.
- `app.cpp` on Android (2026-12-30): C++ host services SDK is not written yet.
- `app.cpp` on Linux (2026-12-30): C++ host services SDK is not written yet.
- `app.cpp` on Windows (2026-12-30): C++ host services SDK is not written yet.
- `app.zig` on exact test (2026-12-30): Zig host services SDK is not written yet.
- `app.zig` on macOS (2026-12-30): Zig host services SDK is not written yet.
- `app.zig` on iOS (2026-12-30): Zig host services SDK is not written yet.
- `app.zig` on watchOS (2026-12-30): Zig host services SDK is not written yet.
- `app.zig` on Android (2026-12-30): Zig host services SDK is not written yet.
- `app.zig` on Linux (2026-12-30): Zig host services SDK is not written yet.
- `app.zig` on Windows (2026-12-30): Zig host services SDK is not written yet.
- `app.lsr` on exact test (2026-12-30): Laser S host services SDK is not written yet.
- `app.lsr` on macOS (2026-12-30): Laser S host services SDK is not written yet.
- `app.lsr` on iOS (2026-12-30): Laser S host services SDK is not written yet.
- `app.lsr` on watchOS (2026-12-30): Laser S host services SDK is not written yet.
- `app.lsr` on Android (2026-12-30): Laser S host services SDK is not written yet.
- `app.lsr` on Linux (2026-12-30): Laser S host services SDK is not written yet.
- `app.blood` on exact test (2026-12-30): Blood host services SDK is not written yet.
- `app.blood` on macOS (2026-12-30): Blood host services SDK is not written yet.
- `app.blood` on iOS (2026-12-30): Blood host services SDK is not written yet.
- `app.blood` on watchOS (2026-12-30): Blood host services SDK is not written yet.
- `app.blood` on Linux (2026-12-30): Blood host services SDK is not written yet.
- `app.blood` on Windows (2026-12-30): Blood host services SDK is not written yet.
- `app.swift` on watchOS (2026-12-30): watchOS host services for compiled app code are not wired yet.
- `app.aln` on watchOS (2026-12-31): Alien 0.1.1 has no watchOS target; remove app.aln or use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.swift on watchOS.
- `app.aln` on Windows (2026-12-31): Alien 0.1.1 publishes no Windows host compiler binary (its unreleased cross-built alien.exe rejects --lib); remove app.aln on Windows or use another language.

### App folders, picked files, assets, and watch

| Language | exact test | macOS | iOS | watchOS | Android | Web | Linux | Windows |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| TypeScript (`app.ts`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) |
| Rust (`app.rs`) | Works | Works | Works | Works | Works | Works | Works | Works |
| C (`app.c`) | Works | Works | Works | Works | Works | Works | Works | Works |
| C++ (`app.cpp`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) |
| Zig (`app.zig`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) |
| Laser S (`app.lsr`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused |
| Blood (`app.blood`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) |
| Swift (`app.swift`) | Works | Works | Works | Gap (2026-12-30) | Refused | Refused | Refused | Refused |
| Kotlin (`app.kt`) | Works | Refused | Refused | Refused | Works | Works | Refused | Refused |
| Alien (`app.aln`) | Works | Works | Works | Gap (2026-12-31) | Works | Works | Works | Gap (2026-12-31) |

**Gaps**

- `app.ts` on exact test (2026-12-30): Ordinary app.ts has no native folder paths, security-scoped picked files, or OS file watchers.
- `app.ts` on macOS (2026-12-30): Ordinary app.ts has no native folder paths, security-scoped picked files, or OS file watchers.
- `app.ts` on iOS (2026-12-30): Ordinary app.ts has no native folder paths, security-scoped picked files, or OS file watchers.
- `app.ts` on Android (2026-12-30): Ordinary app.ts has no native folder paths, security-scoped picked files, or OS file watchers.
- `app.ts` on Web (2026-12-30): Ordinary app.ts does not expose OPFS private files or bundled assets.
- `app.ts` on Linux (2026-12-30): Ordinary app.ts has no native folder paths or OS file watchers.
- `app.ts` on Windows (2026-12-30): Ordinary app.ts has no native folder paths or OS file watchers.
- `app.cpp` on exact test (2026-12-30): C++ host services SDK is not written yet.
- `app.cpp` on macOS (2026-12-30): C++ host services SDK is not written yet.
- `app.cpp` on iOS (2026-12-30): C++ host services SDK is not written yet.
- `app.cpp` on watchOS (2026-12-30): C++ host services SDK is not written yet.
- `app.cpp` on Android (2026-12-30): C++ host services SDK is not written yet.
- `app.cpp` on Web (2026-12-30): C++ host services SDK is not written yet.
- `app.cpp` on Linux (2026-12-30): C++ host services SDK is not written yet.
- `app.cpp` on Windows (2026-12-30): C++ host services SDK is not written yet.
- `app.zig` on exact test (2026-12-30): Zig host services SDK is not written yet.
- `app.zig` on macOS (2026-12-30): Zig host services SDK is not written yet.
- `app.zig` on iOS (2026-12-30): Zig host services SDK is not written yet.
- `app.zig` on watchOS (2026-12-30): Zig host services SDK is not written yet.
- `app.zig` on Android (2026-12-30): Zig host services SDK is not written yet.
- `app.zig` on Web (2026-12-30): Zig host services SDK is not written yet.
- `app.zig` on Linux (2026-12-30): Zig host services SDK is not written yet.
- `app.zig` on Windows (2026-12-30): Zig host services SDK is not written yet.
- `app.lsr` on exact test (2026-12-30): Laser S host services SDK is not written yet.
- `app.lsr` on macOS (2026-12-30): Laser S host services SDK is not written yet.
- `app.lsr` on iOS (2026-12-30): Laser S host services SDK is not written yet.
- `app.lsr` on watchOS (2026-12-30): Laser S host services SDK is not written yet.
- `app.lsr` on Android (2026-12-30): Laser S host services SDK is not written yet.
- `app.lsr` on Web (2026-12-30): Laser S host services SDK is not written yet.
- `app.lsr` on Linux (2026-12-30): Laser S host services SDK is not written yet.
- `app.blood` on exact test (2026-12-30): Blood host services SDK is not written yet.
- `app.blood` on macOS (2026-12-30): Blood host services SDK is not written yet.
- `app.blood` on iOS (2026-12-30): Blood host services SDK is not written yet.
- `app.blood` on watchOS (2026-12-30): Blood host services SDK is not written yet.
- `app.blood` on Web (2026-12-30): Blood host services SDK is not written yet.
- `app.blood` on Linux (2026-12-30): Blood host services SDK is not written yet.
- `app.blood` on Windows (2026-12-30): Blood host services SDK is not written yet.
- `app.swift` on watchOS (2026-12-30): watchOS host services for compiled app code are not wired yet.
- `app.aln` on watchOS (2026-12-31): Alien 0.1.1 has no watchOS target; remove app.aln or use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.swift on watchOS.
- `app.aln` on Windows (2026-12-31): Alien 0.1.1 publishes no Windows host compiler binary (its unreleased cross-built alien.exe rejects --lib); remove app.aln on Windows or use another language.

### Background work

| Language | exact test | macOS | iOS | watchOS | Android | Web | Linux | Windows |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| TypeScript (`app.ts`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Gap (2026-12-30) | Refused | Gap (2026-12-30) | Gap (2026-12-30) |
| Rust (`app.rs`) | Works | Works | Works | Works | Works | Refused | Works | Works |
| C (`app.c`) | Works | Works | Works | Works | Works | Refused | Works | Works |
| C++ (`app.cpp`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Gap (2026-12-30) | Gap (2026-12-30) |
| Zig (`app.zig`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Gap (2026-12-30) | Gap (2026-12-30) |
| Laser S (`app.lsr`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Gap (2026-12-30) | Refused |
| Blood (`app.blood`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Refused | Gap (2026-12-30) | Gap (2026-12-30) |
| Swift (`app.swift`) | Works | Works | Works | Gap (2026-12-30) | Refused | Refused | Refused | Refused |
| Kotlin (`app.kt`) | Works | Refused | Refused | Refused | Works | Refused | Refused | Refused |
| Alien (`app.aln`) | Works | Works | Works | Gap (2026-12-31) | Works | Refused | Works | Gap (2026-12-31) |

**Gaps**

- `app.ts` on exact test (2026-12-30): app.ts uses @exact/background module actions rather than compiled headless background sources.
- `app.ts` on macOS (2026-12-30): app.ts uses @exact/background module actions rather than compiled headless background sources.
- `app.ts` on iOS (2026-12-30): app.ts uses @exact/background module actions rather than compiled headless background sources.
- `app.ts` on Android (2026-12-30): app.ts uses @exact/background module actions rather than compiled headless background sources.
- `app.ts` on Linux (2026-12-30): app.ts uses @exact/background module actions rather than compiled headless background sources.
- `app.ts` on Windows (2026-12-30): app.ts uses @exact/background module actions rather than compiled headless background sources.
- `app.cpp` on exact test (2026-12-30): C++ host services SDK is not written yet.
- `app.cpp` on macOS (2026-12-30): C++ host services SDK is not written yet.
- `app.cpp` on iOS (2026-12-30): C++ host services SDK is not written yet.
- `app.cpp` on watchOS (2026-12-30): C++ host services SDK is not written yet.
- `app.cpp` on Android (2026-12-30): C++ host services SDK is not written yet.
- `app.cpp` on Linux (2026-12-30): C++ host services SDK is not written yet.
- `app.cpp` on Windows (2026-12-30): C++ host services SDK is not written yet.
- `app.zig` on exact test (2026-12-30): Zig host services SDK is not written yet.
- `app.zig` on macOS (2026-12-30): Zig host services SDK is not written yet.
- `app.zig` on iOS (2026-12-30): Zig host services SDK is not written yet.
- `app.zig` on watchOS (2026-12-30): Zig host services SDK is not written yet.
- `app.zig` on Android (2026-12-30): Zig host services SDK is not written yet.
- `app.zig` on Linux (2026-12-30): Zig host services SDK is not written yet.
- `app.zig` on Windows (2026-12-30): Zig host services SDK is not written yet.
- `app.lsr` on exact test (2026-12-30): Laser S host services SDK is not written yet.
- `app.lsr` on macOS (2026-12-30): Laser S host services SDK is not written yet.
- `app.lsr` on iOS (2026-12-30): Laser S host services SDK is not written yet.
- `app.lsr` on watchOS (2026-12-30): Laser S host services SDK is not written yet.
- `app.lsr` on Android (2026-12-30): Laser S host services SDK is not written yet.
- `app.lsr` on Linux (2026-12-30): Laser S host services SDK is not written yet.
- `app.blood` on exact test (2026-12-30): Blood host services SDK is not written yet.
- `app.blood` on macOS (2026-12-30): Blood host services SDK is not written yet.
- `app.blood` on iOS (2026-12-30): Blood host services SDK is not written yet.
- `app.blood` on watchOS (2026-12-30): Blood host services SDK is not written yet.
- `app.blood` on Linux (2026-12-30): Blood host services SDK is not written yet.
- `app.blood` on Windows (2026-12-30): Blood host services SDK is not written yet.
- `app.swift` on watchOS (2026-12-30): watchOS host services for compiled app code are not wired yet.
- `app.aln` on watchOS (2026-12-31): Alien 0.1.1 has no watchOS target; remove app.aln or use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.swift on watchOS.
- `app.aln` on Windows (2026-12-31): Alien 0.1.1 publishes no Windows host compiler binary (its unreleased cross-built alien.exe rejects --lib); remove app.aln on Windows or use another language.

### HTTP replies in parts

| Language | exact test | macOS | iOS | watchOS | Android | Web | Linux | Windows |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| TypeScript (`app.ts`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) |
| Rust (`app.rs`) | Works | Works | Works | Gap (2026-12-30) | Works | Works | Works | Works |
| C (`app.c`) | Works | Works | Works | Gap (2026-12-30) | Works | Works | Works | Works |
| C++ (`app.cpp`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) |
| Zig (`app.zig`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) |
| Laser S (`app.lsr`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused |
| Blood (`app.blood`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) |
| Swift (`app.swift`) | Works | Works | Works | Gap (2026-12-30) | Refused | Refused | Refused | Refused |
| Kotlin (`app.kt`) | Works | Refused | Refused | Refused | Works | Works | Refused | Refused |
| Alien (`app.aln`) | Works | Works | Works | Gap (2026-12-31) | Works | Works | Works | Gap (2026-12-31) |

**Gaps**

- `app.ts` on exact test (2026-12-30): Ordinary app.ts returns whole HTTP replies outside dataActor.
- `app.ts` on macOS (2026-12-30): Ordinary app.ts returns whole HTTP replies outside dataActor.
- `app.ts` on iOS (2026-12-30): Ordinary app.ts returns whole HTTP replies outside dataActor.
- `app.ts` on Android (2026-12-30): Ordinary app.ts returns whole HTTP replies outside dataActor.
- `app.ts` on Web (2026-12-30): Ordinary app.ts returns whole HTTP replies outside dataActor.
- `app.ts` on Linux (2026-12-30): Ordinary app.ts returns whole HTTP replies outside dataActor.
- `app.ts` on Windows (2026-12-30): Ordinary app.ts returns whole HTTP replies outside dataActor.
- `app.rs` on watchOS (2026-12-30): watchOS tests for streaming HTTP replies are not wired yet.
- `app.c` on watchOS (2026-12-30): watchOS tests for streaming HTTP replies are not wired yet.
- `app.cpp` on exact test (2026-12-30): C++ helper for streaming HTTP replies is not written yet; use app.rs or app.c.
- `app.cpp` on macOS (2026-12-30): C++ helper for streaming HTTP replies is not written yet; use app.rs or app.c.
- `app.cpp` on iOS (2026-12-30): C++ helper for streaming HTTP replies is not written yet; use app.rs or app.c.
- `app.cpp` on watchOS (2026-12-30): C++ helper for streaming HTTP replies is not written yet; use app.rs or app.c.
- `app.cpp` on Android (2026-12-30): C++ helper for streaming HTTP replies is not written yet; use app.rs or app.c.
- `app.cpp` on Web (2026-12-30): C++ helper for streaming HTTP replies is not written yet; use app.rs or app.c.
- `app.cpp` on Linux (2026-12-30): C++ helper for streaming HTTP replies is not written yet; use app.rs or app.c.
- `app.cpp` on Windows (2026-12-30): C++ helper for streaming HTTP replies is not written yet; use app.rs or app.c.
- `app.zig` on exact test (2026-12-30): Zig helper for streaming HTTP replies is not written yet; use app.rs or app.c.
- `app.zig` on macOS (2026-12-30): Zig helper for streaming HTTP replies is not written yet; use app.rs or app.c.
- `app.zig` on iOS (2026-12-30): Zig helper for streaming HTTP replies is not written yet; use app.rs or app.c.
- `app.zig` on watchOS (2026-12-30): Zig helper for streaming HTTP replies is not written yet; use app.rs or app.c.
- `app.zig` on Android (2026-12-30): Zig helper for streaming HTTP replies is not written yet; use app.rs or app.c.
- `app.zig` on Web (2026-12-30): Zig helper for streaming HTTP replies is not written yet; use app.rs or app.c.
- `app.zig` on Linux (2026-12-30): Zig helper for streaming HTTP replies is not written yet; use app.rs or app.c.
- `app.zig` on Windows (2026-12-30): Zig helper for streaming HTTP replies is not written yet; use app.rs or app.c.
- `app.lsr` on exact test (2026-12-30): Laser S helper for streaming HTTP replies is not written yet; use app.rs or app.c.
- `app.lsr` on macOS (2026-12-30): Laser S helper for streaming HTTP replies is not written yet; use app.rs or app.c.
- `app.lsr` on iOS (2026-12-30): Laser S helper for streaming HTTP replies is not written yet; use app.rs or app.c.
- `app.lsr` on watchOS (2026-12-30): Laser S helper for streaming HTTP replies is not written yet; use app.rs or app.c.
- `app.lsr` on Android (2026-12-30): Laser S helper for streaming HTTP replies is not written yet; use app.rs or app.c.
- `app.lsr` on Web (2026-12-30): Laser S helper for streaming HTTP replies is not written yet; use app.rs or app.c.
- `app.lsr` on Linux (2026-12-30): Laser S helper for streaming HTTP replies is not written yet; use app.rs or app.c.
- `app.blood` on exact test (2026-12-30): Blood helper for streaming HTTP replies is not written yet; use app.rs or app.c.
- `app.blood` on macOS (2026-12-30): Blood helper for streaming HTTP replies is not written yet; use app.rs or app.c.
- `app.blood` on iOS (2026-12-30): Blood helper for streaming HTTP replies is not written yet; use app.rs or app.c.
- `app.blood` on watchOS (2026-12-30): Blood helper for streaming HTTP replies is not written yet; use app.rs or app.c.
- `app.blood` on Web (2026-12-30): Blood helper for streaming HTTP replies is not written yet; use app.rs or app.c.
- `app.blood` on Linux (2026-12-30): Blood helper for streaming HTTP replies is not written yet; use app.rs or app.c.
- `app.blood` on Windows (2026-12-30): Blood helper for streaming HTTP replies is not written yet; use app.rs or app.c.
- `app.swift` on watchOS (2026-12-30): watchOS tests for streaming HTTP replies are not wired yet.
- `app.aln` on watchOS (2026-12-31): Alien 0.1.1 has no watchOS target; remove app.aln or use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.swift on watchOS.
- `app.aln` on Windows (2026-12-31): Alien 0.1.1 publishes no Windows host compiler binary (its unreleased cross-built alien.exe rejects --lib); remove app.aln on Windows or use another language.

### HTTP request bodies in parts and file transfers

| Language | exact test | macOS | iOS | watchOS | Android | Web | Linux | Windows |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| TypeScript (`app.ts`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) |
| Rust (`app.rs`) | Works | Works | Works | Gap (2026-12-30) | Works | Works | Works | Works |
| C (`app.c`) | Works | Works | Works | Gap (2026-12-30) | Works | Works | Works | Works |
| C++ (`app.cpp`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) |
| Zig (`app.zig`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) |
| Laser S (`app.lsr`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused |
| Blood (`app.blood`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) |
| Swift (`app.swift`) | Works | Works | Works | Gap (2026-12-30) | Refused | Refused | Refused | Refused |
| Kotlin (`app.kt`) | Works | Refused | Refused | Refused | Works | Works | Refused | Refused |
| Alien (`app.aln`) | Works | Works | Works | Gap (2026-12-31) | Works | Works | Works | Gap (2026-12-31) |

**Gaps**

- `app.ts` on exact test (2026-12-30): Ordinary app.ts does not expose streaming request bodies or direct file HTTP transfers.
- `app.ts` on macOS (2026-12-30): Ordinary app.ts does not expose streaming request bodies or direct file HTTP transfers.
- `app.ts` on iOS (2026-12-30): Ordinary app.ts does not expose streaming request bodies or direct file HTTP transfers.
- `app.ts` on Android (2026-12-30): Ordinary app.ts does not expose streaming request bodies or direct file HTTP transfers.
- `app.ts` on Web (2026-12-30): Ordinary app.ts does not expose streaming request bodies or direct file HTTP transfers.
- `app.ts` on Linux (2026-12-30): Ordinary app.ts does not expose streaming request bodies or direct file HTTP transfers.
- `app.ts` on Windows (2026-12-30): Ordinary app.ts does not expose streaming request bodies or direct file HTTP transfers.
- `app.rs` on watchOS (2026-12-30): watchOS tests for streaming uploads and file transfers are not wired yet.
- `app.c` on watchOS (2026-12-30): watchOS tests for streaming uploads and file transfers are not wired yet.
- `app.cpp` on exact test (2026-12-30): C++ helper for streaming uploads and file transfers is not written yet; use app.rs or app.c.
- `app.cpp` on macOS (2026-12-30): C++ helper for streaming uploads and file transfers is not written yet; use app.rs or app.c.
- `app.cpp` on iOS (2026-12-30): C++ helper for streaming uploads and file transfers is not written yet; use app.rs or app.c.
- `app.cpp` on watchOS (2026-12-30): C++ helper for streaming uploads and file transfers is not written yet; use app.rs or app.c.
- `app.cpp` on Android (2026-12-30): C++ helper for streaming uploads and file transfers is not written yet; use app.rs or app.c.
- `app.cpp` on Web (2026-12-30): C++ helper for streaming uploads and file transfers is not written yet; use app.rs or app.c.
- `app.cpp` on Linux (2026-12-30): C++ helper for streaming uploads and file transfers is not written yet; use app.rs or app.c.
- `app.cpp` on Windows (2026-12-30): C++ helper for streaming uploads and file transfers is not written yet; use app.rs or app.c.
- `app.zig` on exact test (2026-12-30): Zig helper for streaming uploads and file transfers is not written yet; use app.rs or app.c.
- `app.zig` on macOS (2026-12-30): Zig helper for streaming uploads and file transfers is not written yet; use app.rs or app.c.
- `app.zig` on iOS (2026-12-30): Zig helper for streaming uploads and file transfers is not written yet; use app.rs or app.c.
- `app.zig` on watchOS (2026-12-30): Zig helper for streaming uploads and file transfers is not written yet; use app.rs or app.c.
- `app.zig` on Android (2026-12-30): Zig helper for streaming uploads and file transfers is not written yet; use app.rs or app.c.
- `app.zig` on Web (2026-12-30): Zig helper for streaming uploads and file transfers is not written yet; use app.rs or app.c.
- `app.zig` on Linux (2026-12-30): Zig helper for streaming uploads and file transfers is not written yet; use app.rs or app.c.
- `app.zig` on Windows (2026-12-30): Zig helper for streaming uploads and file transfers is not written yet; use app.rs or app.c.
- `app.lsr` on exact test (2026-12-30): Laser S helper for streaming uploads and file transfers is not written yet; use app.rs or app.c.
- `app.lsr` on macOS (2026-12-30): Laser S helper for streaming uploads and file transfers is not written yet; use app.rs or app.c.
- `app.lsr` on iOS (2026-12-30): Laser S helper for streaming uploads and file transfers is not written yet; use app.rs or app.c.
- `app.lsr` on watchOS (2026-12-30): Laser S helper for streaming uploads and file transfers is not written yet; use app.rs or app.c.
- `app.lsr` on Android (2026-12-30): Laser S helper for streaming uploads and file transfers is not written yet; use app.rs or app.c.
- `app.lsr` on Web (2026-12-30): Laser S helper for streaming uploads and file transfers is not written yet; use app.rs or app.c.
- `app.lsr` on Linux (2026-12-30): Laser S helper for streaming uploads and file transfers is not written yet; use app.rs or app.c.
- `app.blood` on exact test (2026-12-30): Blood helper for streaming uploads and file transfers is not written yet; use app.rs or app.c.
- `app.blood` on macOS (2026-12-30): Blood helper for streaming uploads and file transfers is not written yet; use app.rs or app.c.
- `app.blood` on iOS (2026-12-30): Blood helper for streaming uploads and file transfers is not written yet; use app.rs or app.c.
- `app.blood` on watchOS (2026-12-30): Blood helper for streaming uploads and file transfers is not written yet; use app.rs or app.c.
- `app.blood` on Web (2026-12-30): Blood helper for streaming uploads and file transfers is not written yet; use app.rs or app.c.
- `app.blood` on Linux (2026-12-30): Blood helper for streaming uploads and file transfers is not written yet; use app.rs or app.c.
- `app.blood` on Windows (2026-12-30): Blood helper for streaming uploads and file transfers is not written yet; use app.rs or app.c.
- `app.swift` on watchOS (2026-12-30): watchOS tests for streaming uploads and file transfers are not wired yet.
- `app.aln` on watchOS (2026-12-31): Alien 0.1.1 has no watchOS target; remove app.aln or use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.swift on watchOS.
- `app.aln` on Windows (2026-12-31): Alien 0.1.1 publishes no Windows host compiler binary (its unreleased cross-built alien.exe rejects --lib); remove app.aln on Windows or use another language.

### Background HTTP transfers

| Language | exact test | macOS | iOS | watchOS | Android | Web | Linux | Windows |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| TypeScript (`app.ts`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Gap (2026-12-30) | Refused | Gap (2026-12-30) | Gap (2026-12-30) |
| Rust (`app.rs`) | Works | Works | Works | Gap (2026-12-30) | Works | Refused | Works | Works |
| C (`app.c`) | Works | Works | Works | Gap (2026-12-30) | Works | Refused | Works | Works |
| C++ (`app.cpp`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Gap (2026-12-30) | Gap (2026-12-30) |
| Zig (`app.zig`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Gap (2026-12-30) | Gap (2026-12-30) |
| Laser S (`app.lsr`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Gap (2026-12-30) | Refused |
| Blood (`app.blood`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Refused | Gap (2026-12-30) | Gap (2026-12-30) |
| Swift (`app.swift`) | Works | Works | Works | Gap (2026-12-30) | Refused | Refused | Refused | Refused |
| Kotlin (`app.kt`) | Works | Refused | Refused | Refused | Works | Refused | Refused | Refused |
| Alien (`app.aln`) | Works | Works | Works | Gap (2026-12-31) | Works | Refused | Works | Gap (2026-12-31) |

**Gaps**

- `app.ts` on exact test (2026-12-30): Ordinary app.ts does not expose background HTTP transfers.
- `app.ts` on macOS (2026-12-30): Ordinary app.ts does not expose background HTTP transfers.
- `app.ts` on iOS (2026-12-30): Ordinary app.ts does not expose background HTTP transfers.
- `app.ts` on Android (2026-12-30): Ordinary app.ts does not expose background HTTP transfers.
- `app.ts` on Linux (2026-12-30): Ordinary app.ts does not expose background HTTP transfers.
- `app.ts` on Windows (2026-12-30): Ordinary app.ts does not expose background HTTP transfers.
- `app.rs` on watchOS (2026-12-30): watchOS tests for background HTTP transfers are not wired yet.
- `app.c` on watchOS (2026-12-30): watchOS tests for background HTTP transfers are not wired yet.
- `app.cpp` on exact test (2026-12-30): C++ helper for background HTTP transfers is not written yet; use app.rs or app.c.
- `app.cpp` on macOS (2026-12-30): C++ helper for background HTTP transfers is not written yet; use app.rs or app.c.
- `app.cpp` on iOS (2026-12-30): C++ helper for background HTTP transfers is not written yet; use app.rs or app.c.
- `app.cpp` on watchOS (2026-12-30): C++ helper for background HTTP transfers is not written yet; use app.rs or app.c.
- `app.cpp` on Android (2026-12-30): C++ helper for background HTTP transfers is not written yet; use app.rs or app.c.
- `app.cpp` on Linux (2026-12-30): C++ helper for background HTTP transfers is not written yet; use app.rs or app.c.
- `app.cpp` on Windows (2026-12-30): C++ helper for background HTTP transfers is not written yet; use app.rs or app.c.
- `app.zig` on exact test (2026-12-30): Zig helper for background HTTP transfers is not written yet; use app.rs or app.c.
- `app.zig` on macOS (2026-12-30): Zig helper for background HTTP transfers is not written yet; use app.rs or app.c.
- `app.zig` on iOS (2026-12-30): Zig helper for background HTTP transfers is not written yet; use app.rs or app.c.
- `app.zig` on watchOS (2026-12-30): Zig helper for background HTTP transfers is not written yet; use app.rs or app.c.
- `app.zig` on Android (2026-12-30): Zig helper for background HTTP transfers is not written yet; use app.rs or app.c.
- `app.zig` on Linux (2026-12-30): Zig helper for background HTTP transfers is not written yet; use app.rs or app.c.
- `app.zig` on Windows (2026-12-30): Zig helper for background HTTP transfers is not written yet; use app.rs or app.c.
- `app.lsr` on exact test (2026-12-30): Laser S helper for background HTTP transfers is not written yet; use app.rs or app.c.
- `app.lsr` on macOS (2026-12-30): Laser S helper for background HTTP transfers is not written yet; use app.rs or app.c.
- `app.lsr` on iOS (2026-12-30): Laser S helper for background HTTP transfers is not written yet; use app.rs or app.c.
- `app.lsr` on watchOS (2026-12-30): Laser S helper for background HTTP transfers is not written yet; use app.rs or app.c.
- `app.lsr` on Android (2026-12-30): Laser S helper for background HTTP transfers is not written yet; use app.rs or app.c.
- `app.lsr` on Linux (2026-12-30): Laser S helper for background HTTP transfers is not written yet; use app.rs or app.c.
- `app.blood` on exact test (2026-12-30): Blood helper for background HTTP transfers is not written yet; use app.rs or app.c.
- `app.blood` on macOS (2026-12-30): Blood helper for background HTTP transfers is not written yet; use app.rs or app.c.
- `app.blood` on iOS (2026-12-30): Blood helper for background HTTP transfers is not written yet; use app.rs or app.c.
- `app.blood` on watchOS (2026-12-30): Blood helper for background HTTP transfers is not written yet; use app.rs or app.c.
- `app.blood` on Linux (2026-12-30): Blood helper for background HTTP transfers is not written yet; use app.rs or app.c.
- `app.blood` on Windows (2026-12-30): Blood helper for background HTTP transfers is not written yet; use app.rs or app.c.
- `app.swift` on watchOS (2026-12-30): watchOS tests for background HTTP transfers are not wired yet.
- `app.aln` on watchOS (2026-12-31): Alien 0.1.1 has no watchOS target; remove app.aln or use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.swift on watchOS.
- `app.aln` on Windows (2026-12-31): Alien 0.1.1 publishes no Windows host compiler binary (its unreleased cross-built alien.exe rejects --lib); remove app.aln on Windows or use another language.

### WebSockets

| Language | exact test | macOS | iOS | watchOS | Android | Web | Linux | Windows |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| TypeScript (`app.ts`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) |
| Rust (`app.rs`) | Works | Works | Works | Gap (2026-12-30) | Works | Works | Works | Works |
| C (`app.c`) | Works | Works | Works | Gap (2026-12-30) | Works | Works | Works | Works |
| C++ (`app.cpp`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) |
| Zig (`app.zig`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) |
| Laser S (`app.lsr`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused |
| Blood (`app.blood`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) |
| Swift (`app.swift`) | Works | Works | Works | Gap (2026-12-30) | Refused | Refused | Refused | Refused |
| Kotlin (`app.kt`) | Works | Refused | Refused | Refused | Works | Works | Refused | Refused |
| Alien (`app.aln`) | Works | Works | Works | Gap (2026-12-31) | Works | Works | Works | Gap (2026-12-31) |

**Gaps**

- `app.ts` on exact test (2026-12-30): Ordinary app.ts exposes WebSockets only inside dataActor, capped at 8 sockets and 1 MiB messages.
- `app.ts` on macOS (2026-12-30): Ordinary app.ts exposes WebSockets only inside dataActor, capped at 8 sockets and 1 MiB messages.
- `app.ts` on iOS (2026-12-30): Ordinary app.ts exposes WebSockets only inside dataActor, capped at 8 sockets and 1 MiB messages.
- `app.ts` on Android (2026-12-30): Ordinary app.ts exposes WebSockets only inside dataActor, capped at 8 sockets and 1 MiB messages.
- `app.ts` on Web (2026-12-30): Ordinary app.ts exposes WebSockets only inside dataActor, capped at 8 sockets and 1 MiB messages.
- `app.ts` on Linux (2026-12-30): Ordinary app.ts exposes WebSockets only inside dataActor, capped at 8 sockets and 1 MiB messages.
- `app.ts` on Windows (2026-12-30): Ordinary app.ts exposes WebSockets only inside dataActor, capped at 8 sockets and 1 MiB messages.
- `app.rs` on watchOS (2026-12-30): watchOS tests for WebSockets are not wired yet.
- `app.c` on watchOS (2026-12-30): watchOS tests for WebSockets are not wired yet.
- `app.cpp` on exact test (2026-12-30): C++ helper for WebSockets is not written yet; use app.rs or app.c.
- `app.cpp` on macOS (2026-12-30): C++ helper for WebSockets is not written yet; use app.rs or app.c.
- `app.cpp` on iOS (2026-12-30): C++ helper for WebSockets is not written yet; use app.rs or app.c.
- `app.cpp` on watchOS (2026-12-30): C++ helper for WebSockets is not written yet; use app.rs or app.c.
- `app.cpp` on Android (2026-12-30): C++ helper for WebSockets is not written yet; use app.rs or app.c.
- `app.cpp` on Web (2026-12-30): C++ helper for WebSockets is not written yet; use app.rs or app.c.
- `app.cpp` on Linux (2026-12-30): C++ helper for WebSockets is not written yet; use app.rs or app.c.
- `app.cpp` on Windows (2026-12-30): C++ helper for WebSockets is not written yet; use app.rs or app.c.
- `app.zig` on exact test (2026-12-30): Zig helper for WebSockets is not written yet; use app.rs or app.c.
- `app.zig` on macOS (2026-12-30): Zig helper for WebSockets is not written yet; use app.rs or app.c.
- `app.zig` on iOS (2026-12-30): Zig helper for WebSockets is not written yet; use app.rs or app.c.
- `app.zig` on watchOS (2026-12-30): Zig helper for WebSockets is not written yet; use app.rs or app.c.
- `app.zig` on Android (2026-12-30): Zig helper for WebSockets is not written yet; use app.rs or app.c.
- `app.zig` on Web (2026-12-30): Zig helper for WebSockets is not written yet; use app.rs or app.c.
- `app.zig` on Linux (2026-12-30): Zig helper for WebSockets is not written yet; use app.rs or app.c.
- `app.zig` on Windows (2026-12-30): Zig helper for WebSockets is not written yet; use app.rs or app.c.
- `app.lsr` on exact test (2026-12-30): Laser S helper for WebSockets is not written yet; use app.rs or app.c.
- `app.lsr` on macOS (2026-12-30): Laser S helper for WebSockets is not written yet; use app.rs or app.c.
- `app.lsr` on iOS (2026-12-30): Laser S helper for WebSockets is not written yet; use app.rs or app.c.
- `app.lsr` on watchOS (2026-12-30): Laser S helper for WebSockets is not written yet; use app.rs or app.c.
- `app.lsr` on Android (2026-12-30): Laser S helper for WebSockets is not written yet; use app.rs or app.c.
- `app.lsr` on Web (2026-12-30): Laser S helper for WebSockets is not written yet; use app.rs or app.c.
- `app.lsr` on Linux (2026-12-30): Laser S helper for WebSockets is not written yet; use app.rs or app.c.
- `app.blood` on exact test (2026-12-30): Blood helper for WebSockets is not written yet; use app.rs or app.c.
- `app.blood` on macOS (2026-12-30): Blood helper for WebSockets is not written yet; use app.rs or app.c.
- `app.blood` on iOS (2026-12-30): Blood helper for WebSockets is not written yet; use app.rs or app.c.
- `app.blood` on watchOS (2026-12-30): Blood helper for WebSockets is not written yet; use app.rs or app.c.
- `app.blood` on Web (2026-12-30): Blood helper for WebSockets is not written yet; use app.rs or app.c.
- `app.blood` on Linux (2026-12-30): Blood helper for WebSockets is not written yet; use app.rs or app.c.
- `app.blood` on Windows (2026-12-30): Blood helper for WebSockets is not written yet; use app.rs or app.c.
- `app.swift` on watchOS (2026-12-30): watchOS tests for WebSockets are not wired yet.
- `app.aln` on watchOS (2026-12-31): Alien 0.1.1 has no watchOS target; remove app.aln or use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.swift on watchOS.
- `app.aln` on Windows (2026-12-31): Alien 0.1.1 publishes no Windows host compiler binary (its unreleased cross-built alien.exe rejects --lib); remove app.aln on Windows or use another language.

### TCP and UDP sockets

| Language | exact test | macOS | iOS | watchOS | Android | Web | Linux | Windows |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| TypeScript (`app.ts`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Gap (2026-12-30) | Refused | Gap (2026-12-30) | Gap (2026-12-30) |
| Rust (`app.rs`) | Works | Works | Works | Gap (2026-12-30) | Works | Refused | Works | Works |
| C (`app.c`) | Works | Works | Works | Gap (2026-12-30) | Works | Refused | Works | Works |
| C++ (`app.cpp`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Gap (2026-12-30) | Gap (2026-12-30) |
| Zig (`app.zig`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Gap (2026-12-30) | Gap (2026-12-30) |
| Laser S (`app.lsr`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Gap (2026-12-30) | Refused |
| Blood (`app.blood`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Refused | Gap (2026-12-30) | Gap (2026-12-30) |
| Swift (`app.swift`) | Works | Works | Works | Gap (2026-12-30) | Refused | Refused | Refused | Refused |
| Kotlin (`app.kt`) | Works | Refused | Refused | Refused | Works | Refused | Refused | Refused |
| Alien (`app.aln`) | Works | Works | Works | Gap (2026-12-31) | Works | Refused | Works | Gap (2026-12-31) |

**Gaps**

- `app.ts` on exact test (2026-12-30): app.ts has no raw TCP or UDP socket API.
- `app.ts` on macOS (2026-12-30): app.ts has no raw TCP or UDP socket API.
- `app.ts` on iOS (2026-12-30): app.ts has no raw TCP or UDP socket API.
- `app.ts` on Android (2026-12-30): app.ts has no raw TCP or UDP socket API.
- `app.ts` on Linux (2026-12-30): app.ts has no raw TCP or UDP socket API.
- `app.ts` on Windows (2026-12-30): app.ts has no raw TCP or UDP socket API.
- `app.rs` on watchOS (2026-12-30): watchOS tests for raw TCP and UDP sockets are not wired yet.
- `app.c` on watchOS (2026-12-30): watchOS tests for raw TCP and UDP sockets are not wired yet.
- `app.cpp` on exact test (2026-12-30): C++ helper for raw TCP and UDP sockets is not written yet; use app.rs or app.c.
- `app.cpp` on macOS (2026-12-30): C++ helper for raw TCP and UDP sockets is not written yet; use app.rs or app.c.
- `app.cpp` on iOS (2026-12-30): C++ helper for raw TCP and UDP sockets is not written yet; use app.rs or app.c.
- `app.cpp` on watchOS (2026-12-30): C++ helper for raw TCP and UDP sockets is not written yet; use app.rs or app.c.
- `app.cpp` on Android (2026-12-30): C++ helper for raw TCP and UDP sockets is not written yet; use app.rs or app.c.
- `app.cpp` on Linux (2026-12-30): C++ helper for raw TCP and UDP sockets is not written yet; use app.rs or app.c.
- `app.cpp` on Windows (2026-12-30): C++ helper for raw TCP and UDP sockets is not written yet; use app.rs or app.c.
- `app.zig` on exact test (2026-12-30): Zig helper for raw TCP and UDP sockets is not written yet; use app.rs or app.c.
- `app.zig` on macOS (2026-12-30): Zig helper for raw TCP and UDP sockets is not written yet; use app.rs or app.c.
- `app.zig` on iOS (2026-12-30): Zig helper for raw TCP and UDP sockets is not written yet; use app.rs or app.c.
- `app.zig` on watchOS (2026-12-30): Zig helper for raw TCP and UDP sockets is not written yet; use app.rs or app.c.
- `app.zig` on Android (2026-12-30): Zig helper for raw TCP and UDP sockets is not written yet; use app.rs or app.c.
- `app.zig` on Linux (2026-12-30): Zig helper for raw TCP and UDP sockets is not written yet; use app.rs or app.c.
- `app.zig` on Windows (2026-12-30): Zig helper for raw TCP and UDP sockets is not written yet; use app.rs or app.c.
- `app.lsr` on exact test (2026-12-30): Laser S helper for raw TCP and UDP sockets is not written yet; use app.rs or app.c.
- `app.lsr` on macOS (2026-12-30): Laser S helper for raw TCP and UDP sockets is not written yet; use app.rs or app.c.
- `app.lsr` on iOS (2026-12-30): Laser S helper for raw TCP and UDP sockets is not written yet; use app.rs or app.c.
- `app.lsr` on watchOS (2026-12-30): Laser S helper for raw TCP and UDP sockets is not written yet; use app.rs or app.c.
- `app.lsr` on Android (2026-12-30): Laser S helper for raw TCP and UDP sockets is not written yet; use app.rs or app.c.
- `app.lsr` on Linux (2026-12-30): Laser S helper for raw TCP and UDP sockets is not written yet; use app.rs or app.c.
- `app.blood` on exact test (2026-12-30): Blood helper for raw TCP and UDP sockets is not written yet; use app.rs or app.c.
- `app.blood` on macOS (2026-12-30): Blood helper for raw TCP and UDP sockets is not written yet; use app.rs or app.c.
- `app.blood` on iOS (2026-12-30): Blood helper for raw TCP and UDP sockets is not written yet; use app.rs or app.c.
- `app.blood` on watchOS (2026-12-30): Blood helper for raw TCP and UDP sockets is not written yet; use app.rs or app.c.
- `app.blood` on Linux (2026-12-30): Blood helper for raw TCP and UDP sockets is not written yet; use app.rs or app.c.
- `app.blood` on Windows (2026-12-30): Blood helper for raw TCP and UDP sockets is not written yet; use app.rs or app.c.
- `app.swift` on watchOS (2026-12-30): watchOS tests for raw TCP and UDP sockets are not wired yet.
- `app.aln` on watchOS (2026-12-31): Alien 0.1.1 has no watchOS target; remove app.aln or use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.swift on watchOS.
- `app.aln` on Windows (2026-12-31): Alien 0.1.1 publishes no Windows host compiler binary (its unreleased cross-built alien.exe rejects --lib); remove app.aln on Windows or use another language.

### Collections beside app code

| Language | exact test | macOS | iOS | watchOS | Android | Web | Linux | Windows |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| TypeScript (`app.ts`) | Works | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Works | Refused | Works | Refused |
| Rust (`app.rs`) | Works | Works | Works | Refused | Works | Refused | Works | Refused |
| C (`app.c`) | Works | Works | Works | Refused | Works | Refused | Works | Refused |
| C++ (`app.cpp`) | Works | Works | Works | Refused | Works | Refused | Works | Refused |
| Zig (`app.zig`) | Works | Works | Works | Refused | Works | Refused | Works | Refused |
| Laser S (`app.lsr`) | Works | Works | Works | Refused | Works | Refused | Works | Refused |
| Blood (`app.blood`) | Works | Works | Works | Refused | Refused | Refused | Works | Refused |
| Swift (`app.swift`) | Works | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Refused | Refused | Refused | Refused |
| Kotlin (`app.kt`) | Works | Refused | Refused | Refused | Gap (2026-12-30) | Refused | Refused | Refused |
| Alien (`app.aln`) | Works | Works | Works | Refused | Works | Refused | Works | Refused |

**Gaps**

- `app.ts` on macOS (2026-12-30): Origin collections on macOS cannot run app.ts yet; use app.rs or app.c.
- `app.ts` on iOS (2026-12-30): Origin collections on iOS cannot run app.ts yet; use app.rs or app.c.
- `app.swift` on macOS (2026-12-30): Swift lane verifies app.swift beside Contract collections on macOS.
- `app.swift` on iOS (2026-12-30): Swift lane verifies app.swift beside Contract collections on iOS.
- `app.kt` on Android (2026-12-30): Kotlin lane verifies app.kt beside Contract collections on Android.

### Canvas and drawings

| Language | exact test | macOS | iOS | watchOS | Android | Web | Linux | Windows |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| TypeScript (`app.ts`) | Refused | Works | Works | Refused | Works | Works | Works | Works |
| Rust (`app.rs`) | Refused | Works | Works | Refused | Works | Works | Works | Works |
| C (`app.c`) | Refused | Works | Works | Refused | Works | Works | Works | Works |
| C++ (`app.cpp`) | Refused | Works | Works | Refused | Works | Works | Works | Works |
| Zig (`app.zig`) | Refused | Works | Works | Refused | Works | Works | Works | Works |
| Laser S (`app.lsr`) | Refused | Works | Works | Refused | Works | Works | Works | Refused |
| Blood (`app.blood`) | Refused | Works | Works | Refused | Refused | Works | Works | Works |
| Swift (`app.swift`) | Refused | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Refused | Refused | Refused | Refused |
| Kotlin (`app.kt`) | Refused | Refused | Refused | Refused | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Refused |
| Alien (`app.aln`) | Refused | Works | Works | Refused | Works | Works | Works | Gap (2026-12-31) |

**Gaps**

- `app.swift` on macOS (2026-12-30): Swift lane verifies app.swift beside canvases and worlds on macOS.
- `app.swift` on iOS (2026-12-30): Swift lane verifies app.swift beside canvases and worlds on iOS.
- `app.kt` on Android (2026-12-30): Kotlin lane verifies app.kt beside canvases and surfaces on Android.
- `app.kt` on Web (2026-12-30): Kotlin lane verifies app.kt beside canvases and shaders on the web.
- `app.aln` on Windows (2026-12-31): Alien 0.1.1 publishes no Windows host compiler binary (its unreleased cross-built alien.exe rejects --lib); remove app.aln on Windows or use another language.

### Signed updates

| Language | exact test | macOS | iOS | watchOS | Android | Web | Linux | Windows |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| TypeScript (`app.ts`) | Refused | Works | Works | Refused | Works | Works | Works | Refused |
| Rust (`app.rs`) | Refused | Works | Works | Refused | Works | Works | Works | Refused |
| C (`app.c`) | Refused | Works | Works | Refused | Works | Works | Works | Refused |
| C++ (`app.cpp`) | Refused | Works | Works | Refused | Works | Works | Works | Refused |
| Zig (`app.zig`) | Refused | Works | Works | Refused | Works | Works | Works | Refused |
| Laser S (`app.lsr`) | Refused | Works | Works | Refused | Works | Works | Works | Refused |
| Blood (`app.blood`) | Refused | Works | Works | Refused | Refused | Works | Works | Refused |
| Swift (`app.swift`) | Refused | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Refused | Refused | Refused | Refused |
| Kotlin (`app.kt`) | Refused | Refused | Refused | Refused | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Refused |
| Alien (`app.aln`) | Refused | Works | Works | Refused | Works | Works | Works | Refused |

**Gaps**

- `app.swift` on macOS (2026-12-30): Swift lane verifies app.swift with delivery.json signed updates on macOS.
- `app.swift` on iOS (2026-12-30): Swift lane verifies app.swift with delivery.json signed updates on iOS.
- `app.kt` on Android (2026-12-30): Kotlin lane verifies app.kt with delivery.json signed updates on Android.
- `app.kt` on Web (2026-12-30): Kotlin lane verifies app.kt with delivery.json signed updates on the web.

### Background tasks and live activities

| Language | exact test | macOS | iOS | watchOS | Android | Web | Linux | Windows |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| TypeScript (`app.ts`) | Refused | Refused | Works | Refused | Refused | Refused | Refused | Refused |
| Rust (`app.rs`) | Refused | Refused | Works | Refused | Refused | Refused | Refused | Refused |
| C (`app.c`) | Refused | Refused | Works | Refused | Refused | Refused | Refused | Refused |
| C++ (`app.cpp`) | Refused | Refused | Works | Refused | Refused | Refused | Refused | Refused |
| Zig (`app.zig`) | Refused | Refused | Works | Refused | Refused | Refused | Refused | Refused |
| Laser S (`app.lsr`) | Refused | Refused | Works | Refused | Refused | Refused | Refused | Refused |
| Blood (`app.blood`) | Refused | Refused | Works | Refused | Refused | Refused | Refused | Refused |
| Swift (`app.swift`) | Refused | Refused | Gap (2026-12-30) | Refused | Refused | Refused | Refused | Refused |
| Kotlin (`app.kt`) | Refused | Refused | Refused | Refused | Refused | Refused | Refused | Refused |
| Alien (`app.aln`) | Refused | Refused | Works | Refused | Refused | Refused | Refused | Refused |

**Gaps**

- `app.swift` on iOS (2026-12-30): Swift lane verifies app.swift with background_tasks and live activity press handlers on iOS.

### Modules and Rust query crates

| Language | exact test | macOS | iOS | watchOS | Android | Web | Linux | Windows |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| TypeScript (`app.ts`) | Works | Works | Works | Refused | Works | Works | Works | Works |
| Rust (`app.rs`) | Works | Works | Works | Works | Works | Works | Works | Works |
| C (`app.c`) | Works | Works | Works | Works | Works | Works | Works | Works |
| C++ (`app.cpp`) | Works | Works | Works | Works | Works | Works | Works | Works |
| Zig (`app.zig`) | Works | Works | Works | Works | Works | Works | Works | Works |
| Laser S (`app.lsr`) | Works | Works | Works | Works | Works | Works | Works | Refused |
| Blood (`app.blood`) | Works | Works | Works | Works | Refused | Works | Works | Works |
| Swift (`app.swift`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Refused | Refused | Refused |
| Kotlin (`app.kt`) | Gap (2026-12-31) | Refused | Refused | Refused | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Refused |
| Alien (`app.aln`) | Works | Works | Works | Gap (2026-12-31) | Works | Works | Works | Gap (2026-12-31) |

**Gaps**

- `app.swift` on exact test (2026-12-30): Swift lane verifies app.swift beside modules and Rust query crates.
- `app.swift` on macOS (2026-12-30): Swift lane verifies app.swift beside modules and host.macos.store on macOS.
- `app.swift` on iOS (2026-12-30): Swift lane verifies app.swift beside modules and Rust query crates on iOS.
- `app.swift` on watchOS (2026-12-30): Swift lane verifies app.swift beside modules on watchOS.
- `app.kt` on exact test (2026-12-31): Kotlin lane verifies app.kt beside modules and Rust query crates in hostless exact test.
- `app.kt` on Android (2026-12-30): Kotlin lane verifies app.kt beside native modules and Rust query crates on Android.
- `app.kt` on Web (2026-12-30): Kotlin lane verifies app.kt beside web modules app-sources.
- `app.aln` on watchOS (2026-12-31): Alien 0.1.1 has no watchOS target; remove app.aln or use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.swift on watchOS.
- `app.aln` on Windows (2026-12-31): Alien 0.1.1 publishes no Windows host compiler binary (its unreleased cross-built alien.exe rejects --lib); remove app.aln on Windows or use another language.

### Data actor beside app code

| Language | exact test | macOS | iOS | watchOS | Android | Web | Linux | Windows |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| TypeScript (`app.ts`) | Works | Works | Works | Refused | Refused | Works | Refused | Refused |
| Rust (`app.rs`) | Works | Works | Works | Refused | Refused | Works | Refused | Refused |
| C (`app.c`) | Works | Works | Works | Refused | Refused | Works | Refused | Refused |
| C++ (`app.cpp`) | Works | Works | Works | Refused | Refused | Works | Refused | Refused |
| Zig (`app.zig`) | Works | Works | Works | Refused | Refused | Works | Refused | Refused |
| Laser S (`app.lsr`) | Works | Works | Works | Refused | Refused | Works | Refused | Refused |
| Blood (`app.blood`) | Works | Works | Works | Refused | Refused | Works | Refused | Refused |
| Swift (`app.swift`) | Gap (2026-12-30) | Gap (2026-12-30) | Gap (2026-12-30) | Refused | Refused | Refused | Refused | Refused |
| Kotlin (`app.kt`) | Gap (2026-12-31) | Refused | Refused | Refused | Refused | Gap (2026-12-30) | Refused | Refused |
| Alien (`app.aln`) | Works | Works | Works | Refused | Refused | Works | Refused | Refused |

**Gaps**

- `app.swift` on exact test (2026-12-30): Swift lane verifies app.swift beside dataActor in app.ts.
- `app.swift` on macOS (2026-12-30): Swift lane verifies app.swift beside dataActor in app.ts on macOS.
- `app.swift` on iOS (2026-12-30): Swift lane verifies app.swift beside dataActor in app.ts on iOS.
- `app.kt` on exact test (2026-12-31): Kotlin lane verifies app.kt beside dataActor in app.ts in hostless exact test.
- `app.kt` on Web (2026-12-30): Kotlin lane verifies app.kt beside dataActor in app.ts on the web.

### Build-time web rendering

| Language | exact test | macOS | iOS | watchOS | Android | Web | Linux | Windows |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| TypeScript (`app.ts`) | Refused | Refused | Refused | Refused | Refused | Works | Refused | Refused |
| Rust (`app.rs`) | Refused | Refused | Refused | Refused | Refused | Works | Refused | Refused |
| C (`app.c`) | Refused | Refused | Refused | Refused | Refused | Works | Refused | Refused |
| C++ (`app.cpp`) | Refused | Refused | Refused | Refused | Refused | Works | Refused | Refused |
| Zig (`app.zig`) | Refused | Refused | Refused | Refused | Refused | Works | Refused | Refused |
| Laser S (`app.lsr`) | Refused | Refused | Refused | Refused | Refused | Works | Refused | Refused |
| Blood (`app.blood`) | Refused | Refused | Refused | Refused | Refused | Works | Refused | Refused |
| Swift (`app.swift`) | Refused | Refused | Refused | Refused | Refused | Refused | Refused | Refused |
| Kotlin (`app.kt`) | Refused | Refused | Refused | Refused | Refused | Gap (2026-12-30) | Refused | Refused |
| Alien (`app.aln`) | Refused | Refused | Refused | Refused | Refused | Works | Refused | Refused |

**Gaps**

- `app.kt` on Web (2026-12-30): Kotlin lane adds native build-time evaluation for app.kt on render=build web pages.

### Device packages and package events

| Language | exact test | macOS | iOS | watchOS | Android | Web | Linux | Windows |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| TypeScript (`app.ts`) | Works | Works | Works | Refused | Works | Works | Works | Works |
| Rust (`app.rs`) | Works | Works | Works | Gap (2026-12-31) | Works | Works | Works | Works |
| C (`app.c`) | Works | Works | Works | Gap (2026-12-31) | Works | Works | Works | Works |
| C++ (`app.cpp`) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) |
| Zig (`app.zig`) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) |
| Laser S (`app.lsr`) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Refused |
| Blood (`app.blood`) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Refused | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) |
| Swift (`app.swift`) | Works | Works | Works | Gap (2026-12-31) | Refused | Refused | Refused | Refused |
| Kotlin (`app.kt`) | Works | Refused | Refused | Refused | Works | Works | Refused | Refused |
| Alien (`app.aln`) | Works | Works | Works | Gap (2026-12-31) | Works | Works | Works | Gap (2026-12-31) |

**Gaps**

- `app.rs` on watchOS (2026-12-31): watchOS device package dispatch for compiled app code is not wired yet.
- `app.c` on watchOS (2026-12-31): watchOS device package dispatch for compiled app code is not wired yet.
- `app.cpp` on exact test (2026-12-31): C++ device package bindings are owned by the C++ language lane.
- `app.cpp` on macOS (2026-12-31): C++ device package bindings are owned by the C++ language lane.
- `app.cpp` on iOS (2026-12-31): C++ device package bindings are owned by the C++ language lane.
- `app.cpp` on watchOS (2026-12-31): C++ device package bindings are owned by the C++ language lane.
- `app.cpp` on Android (2026-12-31): C++ device package bindings are owned by the C++ language lane.
- `app.cpp` on Web (2026-12-31): C++ device package bindings are owned by the C++ language lane.
- `app.cpp` on Linux (2026-12-31): C++ device package bindings are owned by the C++ language lane.
- `app.cpp` on Windows (2026-12-31): C++ device package bindings are owned by the C++ language lane.
- `app.zig` on exact test (2026-12-31): Zig device package bindings are owned by the Zig language lane.
- `app.zig` on macOS (2026-12-31): Zig device package bindings are owned by the Zig language lane.
- `app.zig` on iOS (2026-12-31): Zig device package bindings are owned by the Zig language lane.
- `app.zig` on watchOS (2026-12-31): Zig device package bindings are owned by the Zig language lane.
- `app.zig` on Android (2026-12-31): Zig device package bindings are owned by the Zig language lane.
- `app.zig` on Web (2026-12-31): Zig device package bindings are owned by the Zig language lane.
- `app.zig` on Linux (2026-12-31): Zig device package bindings are owned by the Zig language lane.
- `app.zig` on Windows (2026-12-31): Zig device package bindings are owned by the Zig language lane.
- `app.lsr` on exact test (2026-12-31): Laser S device package bindings are owned by the Laser S language lane.
- `app.lsr` on macOS (2026-12-31): Laser S device package bindings are owned by the Laser S language lane.
- `app.lsr` on iOS (2026-12-31): Laser S device package bindings are owned by the Laser S language lane.
- `app.lsr` on watchOS (2026-12-31): Laser S device package bindings are owned by the Laser S language lane.
- `app.lsr` on Android (2026-12-31): Laser S device package bindings are owned by the Laser S language lane.
- `app.lsr` on Web (2026-12-31): Laser S device package bindings are owned by the Laser S language lane.
- `app.lsr` on Linux (2026-12-31): Laser S device package bindings are owned by the Laser S language lane.
- `app.blood` on exact test (2026-12-31): Blood device package bindings are owned by the Blood language lane.
- `app.blood` on macOS (2026-12-31): Blood device package bindings are owned by the Blood language lane.
- `app.blood` on iOS (2026-12-31): Blood device package bindings are owned by the Blood language lane.
- `app.blood` on watchOS (2026-12-31): Blood device package bindings are owned by the Blood language lane.
- `app.blood` on Web (2026-12-31): Blood device package bindings are owned by the Blood language lane.
- `app.blood` on Linux (2026-12-31): Blood device package bindings are owned by the Blood language lane.
- `app.blood` on Windows (2026-12-31): Blood device package bindings are owned by the Blood language lane.
- `app.swift` on watchOS (2026-12-31): watchOS device package dispatch for compiled app code is not wired yet.
- `app.aln` on watchOS (2026-12-31): Alien 0.1.1 has no watchOS target; remove app.aln or use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.swift on watchOS.
- `app.aln` on Windows (2026-12-31): Alien 0.1.1 publishes no Windows host compiler binary (its unreleased cross-built alien.exe rejects --lib); remove app.aln on Windows or use another language.

### Platform handles on the main thread

| Language | exact test | macOS | iOS | watchOS | Android | Web | Linux | Windows |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| TypeScript (`app.ts`) | Refused | Refused | Refused | Refused | Refused | Refused | Refused | Refused |
| Rust (`app.rs`) | Works | Works | Works | Gap (2026-12-31) | Works | Refused | Works | Works |
| C (`app.c`) | Works | Works | Works | Gap (2026-12-31) | Works | Refused | Works | Works |
| C++ (`app.cpp`) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Refused | Gap (2026-12-31) | Gap (2026-12-31) |
| Zig (`app.zig`) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Refused | Gap (2026-12-31) | Gap (2026-12-31) |
| Laser S (`app.lsr`) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Refused | Gap (2026-12-31) | Refused |
| Blood (`app.blood`) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Refused | Refused | Gap (2026-12-31) | Gap (2026-12-31) |
| Swift (`app.swift`) | Works | Works | Works | Gap (2026-12-31) | Refused | Refused | Refused | Refused |
| Kotlin (`app.kt`) | Works | Refused | Refused | Refused | Works | Refused | Refused | Refused |
| Alien (`app.aln`) | Works | Works | Works | Gap (2026-12-31) | Works | Refused | Works | Gap (2026-12-31) |

**Gaps**

- `app.rs` on watchOS (2026-12-31): watchOS platform handles for compiled app code are not wired yet.
- `app.c` on watchOS (2026-12-31): watchOS platform handles for compiled app code are not wired yet.
- `app.cpp` on exact test (2026-12-31): C++ platform handle wrapper is owned by the C++ language lane.
- `app.cpp` on macOS (2026-12-31): C++ platform handle wrapper is owned by the C++ language lane.
- `app.cpp` on iOS (2026-12-31): C++ platform handle wrapper is owned by the C++ language lane.
- `app.cpp` on watchOS (2026-12-31): C++ platform handle wrapper is owned by the C++ language lane.
- `app.cpp` on Android (2026-12-31): C++ platform handle wrapper is owned by the C++ language lane.
- `app.cpp` on Linux (2026-12-31): C++ platform handle wrapper is owned by the C++ language lane.
- `app.cpp` on Windows (2026-12-31): C++ platform handle wrapper is owned by the C++ language lane.
- `app.zig` on exact test (2026-12-31): Zig platform handle wrapper is owned by the Zig language lane.
- `app.zig` on macOS (2026-12-31): Zig platform handle wrapper is owned by the Zig language lane.
- `app.zig` on iOS (2026-12-31): Zig platform handle wrapper is owned by the Zig language lane.
- `app.zig` on watchOS (2026-12-31): Zig platform handle wrapper is owned by the Zig language lane.
- `app.zig` on Android (2026-12-31): Zig platform handle wrapper is owned by the Zig language lane.
- `app.zig` on Linux (2026-12-31): Zig platform handle wrapper is owned by the Zig language lane.
- `app.zig` on Windows (2026-12-31): Zig platform handle wrapper is owned by the Zig language lane.
- `app.lsr` on exact test (2026-12-31): Laser S platform handle wrapper is owned by the Laser S language lane.
- `app.lsr` on macOS (2026-12-31): Laser S platform handle wrapper is owned by the Laser S language lane.
- `app.lsr` on iOS (2026-12-31): Laser S platform handle wrapper is owned by the Laser S language lane.
- `app.lsr` on watchOS (2026-12-31): Laser S platform handle wrapper is owned by the Laser S language lane.
- `app.lsr` on Android (2026-12-31): Laser S platform handle wrapper is owned by the Laser S language lane.
- `app.lsr` on Linux (2026-12-31): Laser S platform handle wrapper is owned by the Laser S language lane.
- `app.blood` on exact test (2026-12-31): Blood platform handle wrapper is owned by the Blood language lane.
- `app.blood` on macOS (2026-12-31): Blood platform handle wrapper is owned by the Blood language lane.
- `app.blood` on iOS (2026-12-31): Blood platform handle wrapper is owned by the Blood language lane.
- `app.blood` on watchOS (2026-12-31): Blood platform handle wrapper is owned by the Blood language lane.
- `app.blood` on Linux (2026-12-31): Blood platform handle wrapper is owned by the Blood language lane.
- `app.blood` on Windows (2026-12-31): Blood platform handle wrapper is owned by the Blood language lane.
- `app.swift` on watchOS (2026-12-31): watchOS platform handles for compiled app code are not wired yet.
- `app.aln` on watchOS (2026-12-31): Alien 0.1.1 has no watchOS target; remove app.aln or use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.swift on watchOS.
- `app.aln` on Windows (2026-12-31): Alien 0.1.1 publishes no Windows host compiler binary (its unreleased cross-built alien.exe rejects --lib); remove app.aln on Windows or use another language.

### Streams to a screen

| Language | exact test | macOS | iOS | watchOS | Android | Web | Linux | Windows |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| TypeScript (`app.ts`) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Refused | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) |
| Rust (`app.rs`) | Works | Works | Works | Gap (2026-12-31) | Works | Works | Works | Works |
| C (`app.c`) | Works | Works | Works | Gap (2026-12-31) | Works | Works | Works | Works |
| C++ (`app.cpp`) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) |
| Zig (`app.zig`) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) |
| Laser S (`app.lsr`) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Refused |
| Blood (`app.blood`) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Refused | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) |
| Swift (`app.swift`) | Works | Works | Works | Gap (2026-12-31) | Refused | Refused | Refused | Refused |
| Kotlin (`app.kt`) | Works | Refused | Refused | Refused | Works | Works | Refused | Refused |
| Alien (`app.aln`) | Works | Works | Works | Gap (2026-12-31) | Works | Works | Works | Gap (2026-12-31) |

**Gaps**

- `app.ts` on exact test (2026-12-31): Ordinary app.ts without dataActor answers one-shot resources rather than Stream<T> pushes.
- `app.ts` on macOS (2026-12-31): Ordinary app.ts without dataActor answers one-shot resources rather than Stream<T> pushes.
- `app.ts` on iOS (2026-12-31): Ordinary app.ts without dataActor answers one-shot resources rather than Stream<T> pushes.
- `app.ts` on Android (2026-12-31): Ordinary app.ts without dataActor answers one-shot resources rather than Stream<T> pushes.
- `app.ts` on Web (2026-12-31): Ordinary app.ts without dataActor answers one-shot resources rather than Stream<T> pushes.
- `app.ts` on Linux (2026-12-31): Ordinary app.ts without dataActor answers one-shot resources rather than Stream<T> pushes.
- `app.ts` on Windows (2026-12-31): Ordinary app.ts without dataActor answers one-shot resources rather than Stream<T> pushes.
- `app.rs` on watchOS (2026-12-31): watchOS compiled streams are not wired yet.
- `app.c` on watchOS (2026-12-31): watchOS compiled streams are not wired yet.
- `app.cpp` on exact test (2026-12-31): C++ streams SDK is owned by the C++ language lane.
- `app.cpp` on macOS (2026-12-31): C++ streams SDK is owned by the C++ language lane.
- `app.cpp` on iOS (2026-12-31): C++ streams SDK is owned by the C++ language lane.
- `app.cpp` on watchOS (2026-12-31): C++ streams SDK is owned by the C++ language lane.
- `app.cpp` on Android (2026-12-31): C++ streams SDK is owned by the C++ language lane.
- `app.cpp` on Web (2026-12-31): C++ streams SDK is owned by the C++ language lane.
- `app.cpp` on Linux (2026-12-31): C++ streams SDK is owned by the C++ language lane.
- `app.cpp` on Windows (2026-12-31): C++ streams SDK is owned by the C++ language lane.
- `app.zig` on exact test (2026-12-31): Zig streams SDK is owned by the Zig language lane.
- `app.zig` on macOS (2026-12-31): Zig streams SDK is owned by the Zig language lane.
- `app.zig` on iOS (2026-12-31): Zig streams SDK is owned by the Zig language lane.
- `app.zig` on watchOS (2026-12-31): Zig streams SDK is owned by the Zig language lane.
- `app.zig` on Android (2026-12-31): Zig streams SDK is owned by the Zig language lane.
- `app.zig` on Web (2026-12-31): Zig streams SDK is owned by the Zig language lane.
- `app.zig` on Linux (2026-12-31): Zig streams SDK is owned by the Zig language lane.
- `app.zig` on Windows (2026-12-31): Zig streams SDK is owned by the Zig language lane.
- `app.lsr` on exact test (2026-12-31): Laser S streams SDK is owned by the Laser S language lane.
- `app.lsr` on macOS (2026-12-31): Laser S streams SDK is owned by the Laser S language lane.
- `app.lsr` on iOS (2026-12-31): Laser S streams SDK is owned by the Laser S language lane.
- `app.lsr` on watchOS (2026-12-31): Laser S streams SDK is owned by the Laser S language lane.
- `app.lsr` on Android (2026-12-31): Laser S streams SDK is owned by the Laser S language lane.
- `app.lsr` on Web (2026-12-31): Laser S streams SDK is owned by the Laser S language lane.
- `app.lsr` on Linux (2026-12-31): Laser S streams SDK is owned by the Laser S language lane.
- `app.blood` on exact test (2026-12-31): Blood streams SDK is owned by the Blood language lane.
- `app.blood` on macOS (2026-12-31): Blood streams SDK is owned by the Blood language lane.
- `app.blood` on iOS (2026-12-31): Blood streams SDK is owned by the Blood language lane.
- `app.blood` on watchOS (2026-12-31): Blood streams SDK is owned by the Blood language lane.
- `app.blood` on Web (2026-12-31): Blood streams SDK is owned by the Blood language lane.
- `app.blood` on Linux (2026-12-31): Blood streams SDK is owned by the Blood language lane.
- `app.blood` on Windows (2026-12-31): Blood streams SDK is owned by the Blood language lane.
- `app.swift` on watchOS (2026-12-31): watchOS compiled streams are not wired yet.
- `app.aln` on watchOS (2026-12-31): Alien 0.1.1 has no watchOS target; remove app.aln or use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.swift on watchOS.
- `app.aln` on Windows (2026-12-31): Alien 0.1.1 publishes no Windows host compiler binary (its unreleased cross-built alien.exe rejects --lib); remove app.aln on Windows or use another language.

### Wake and refresh owned resources

| Language | exact test | macOS | iOS | watchOS | Android | Web | Linux | Windows |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| TypeScript (`app.ts`) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Refused | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) |
| Rust (`app.rs`) | Works | Works | Works | Gap (2026-12-31) | Works | Works | Works | Works |
| C (`app.c`) | Works | Works | Works | Gap (2026-12-31) | Works | Works | Works | Works |
| C++ (`app.cpp`) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) |
| Zig (`app.zig`) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) |
| Laser S (`app.lsr`) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Refused |
| Blood (`app.blood`) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) | Refused | Gap (2026-12-31) | Gap (2026-12-31) | Gap (2026-12-31) |
| Swift (`app.swift`) | Works | Works | Works | Gap (2026-12-31) | Refused | Refused | Refused | Refused |
| Kotlin (`app.kt`) | Works | Refused | Refused | Refused | Works | Works | Refused | Refused |
| Alien (`app.aln`) | Works | Works | Works | Gap (2026-12-31) | Works | Works | Works | Gap (2026-12-31) |

**Gaps**

- `app.ts` on exact test (2026-12-31): app.ts relies on Contract mutation refreshes rather than an imperative refresh() push.
- `app.ts` on macOS (2026-12-31): app.ts relies on Contract mutation refreshes rather than an imperative refresh() push.
- `app.ts` on iOS (2026-12-31): app.ts relies on Contract mutation refreshes rather than an imperative refresh() push.
- `app.ts` on Android (2026-12-31): app.ts relies on Contract mutation refreshes rather than an imperative refresh() push.
- `app.ts` on Web (2026-12-31): app.ts relies on Contract mutation refreshes rather than an imperative refresh() push.
- `app.ts` on Linux (2026-12-31): app.ts relies on Contract mutation refreshes rather than an imperative refresh() push.
- `app.ts` on Windows (2026-12-31): app.ts relies on Contract mutation refreshes rather than an imperative refresh() push.
- `app.rs` on watchOS (2026-12-31): watchOS resource refresh for compiled app code is not wired yet.
- `app.c` on watchOS (2026-12-31): watchOS resource refresh for compiled app code is not wired yet.
- `app.cpp` on exact test (2026-12-31): C++ refresh SDK is owned by the C++ language lane.
- `app.cpp` on macOS (2026-12-31): C++ refresh SDK is owned by the C++ language lane.
- `app.cpp` on iOS (2026-12-31): C++ refresh SDK is owned by the C++ language lane.
- `app.cpp` on watchOS (2026-12-31): C++ refresh SDK is owned by the C++ language lane.
- `app.cpp` on Android (2026-12-31): C++ refresh SDK is owned by the C++ language lane.
- `app.cpp` on Web (2026-12-31): C++ refresh SDK is owned by the C++ language lane.
- `app.cpp` on Linux (2026-12-31): C++ refresh SDK is owned by the C++ language lane.
- `app.cpp` on Windows (2026-12-31): C++ refresh SDK is owned by the C++ language lane.
- `app.zig` on exact test (2026-12-31): Zig refresh SDK is owned by the Zig language lane.
- `app.zig` on macOS (2026-12-31): Zig refresh SDK is owned by the Zig language lane.
- `app.zig` on iOS (2026-12-31): Zig refresh SDK is owned by the Zig language lane.
- `app.zig` on watchOS (2026-12-31): Zig refresh SDK is owned by the Zig language lane.
- `app.zig` on Android (2026-12-31): Zig refresh SDK is owned by the Zig language lane.
- `app.zig` on Web (2026-12-31): Zig refresh SDK is owned by the Zig language lane.
- `app.zig` on Linux (2026-12-31): Zig refresh SDK is owned by the Zig language lane.
- `app.zig` on Windows (2026-12-31): Zig refresh SDK is owned by the Zig language lane.
- `app.lsr` on exact test (2026-12-31): Laser S refresh SDK is owned by the Laser S language lane.
- `app.lsr` on macOS (2026-12-31): Laser S refresh SDK is owned by the Laser S language lane.
- `app.lsr` on iOS (2026-12-31): Laser S refresh SDK is owned by the Laser S language lane.
- `app.lsr` on watchOS (2026-12-31): Laser S refresh SDK is owned by the Laser S language lane.
- `app.lsr` on Android (2026-12-31): Laser S refresh SDK is owned by the Laser S language lane.
- `app.lsr` on Web (2026-12-31): Laser S refresh SDK is owned by the Laser S language lane.
- `app.lsr` on Linux (2026-12-31): Laser S refresh SDK is owned by the Laser S language lane.
- `app.blood` on exact test (2026-12-31): Blood refresh SDK is owned by the Blood language lane.
- `app.blood` on macOS (2026-12-31): Blood refresh SDK is owned by the Blood language lane.
- `app.blood` on iOS (2026-12-31): Blood refresh SDK is owned by the Blood language lane.
- `app.blood` on watchOS (2026-12-31): Blood refresh SDK is owned by the Blood language lane.
- `app.blood` on Web (2026-12-31): Blood refresh SDK is owned by the Blood language lane.
- `app.blood` on Linux (2026-12-31): Blood refresh SDK is owned by the Blood language lane.
- `app.blood` on Windows (2026-12-31): Blood refresh SDK is owned by the Blood language lane.
- `app.swift` on watchOS (2026-12-31): watchOS resource refresh for compiled app code is not wired yet.
- `app.aln` on watchOS (2026-12-31): Alien 0.1.1 has no watchOS target; remove app.aln or use app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, or app.swift on watchOS.
- `app.aln` on Windows (2026-12-31): Alien 0.1.1 publishes no Windows host compiler binary (its unreleased cross-built alien.exe rejects --lib); remove app.aln on Windows or use another language.

## Minimum OS requirements

| Language | Host | Minimum | Refusal |
| --- | --- | --- | --- |
| `app.swift` | macOS | 14.0 | app.swift requires macOS 14.0 or later; set host.macos.minimumOS to "14.0" or later in app.json. |
| `app.swift` | iOS | 16.0 | app.swift requires iOS 16.0 or later; set host.ios.minimumOS to "16.0" or later in app.json. |
| `app.swift` | watchOS | 26.0 | app.swift on watchOS requires watchOS 26.0 or later. |
