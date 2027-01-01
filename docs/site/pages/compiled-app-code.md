# Compiled app code

Write app logic in a compiled language file beside `app.contract` and call its
functions from Contract resources, mutations, or TypeScript. Exact compiles
these files to native machine code (or Android DEX for Kotlin) on native hosts
and to WebAssembly on the web. An app with compiled app code and no `app.ts`
ships without a JavaScript engine.

Compiled app code changes only with a new release of the app. If a function
needs to change in a
[signed update over the air](../../@main/toolchain/guides/app.md#opt-a-build-into-signed-updates),
keep that function in [`app.ts`](typescript.md).

## Supported languages and hosts

Each compiled language uses a fixed file name beside `app.contract`:

| Language | File | Supported hosts | Refused or not yet |
| --- | --- | --- | --- |
| [Rust](rust.md) | `app.rs` | macOS, iOS, watchOS, widgets, Android, Web, Linux, Windows, `exact test` | None |
| [C (C11)](c.md) | `app.c` | macOS, iOS, watchOS, widgets, Android, Web, Linux, Windows, `exact test` | None |
| [C++ (C++20)](cpp.md) | `app.cpp` | macOS, iOS, watchOS, widgets, Android, Web, Linux, Windows, `exact test` | None |
| [Zig](zig.md) | `app.zig` | macOS, iOS, watchOS, widgets, Android, Web, Linux, Windows, `exact test` | None |
| [Laser S](laser-s.md) | `app.lsr` | macOS, iOS, watchOS, widgets, Android, Web, Linux, `exact test` | Refused: Windows |
| [Blood](blood.md) | `app.blood` | macOS, iOS, watchOS, widgets, Web, Linux, Windows, `exact test` | Refused: Android |
| [Swift](swift.md) | `app.swift` | macOS 14.0+, iOS 16.0+, watchOS 26.0+, widgets, Android, Web, Linux, Windows, `exact test` | None |
| [Kotlin](kotlin.md) | `app.kt` | macOS, iOS, Android (API 29+), Web (Wasm-GC), Linux, Windows, `exact test` | Not yet: watchOS |
| [Alien](alien.md) | `app.aln` | macOS, iOS, Android (`arm64-v8a`), Web, Linux, `exact test` | Refused: `armeabi-v7a`; not yet: watchOS, Windows |

- **Apple minimum versions for `app.swift`:** requires macOS 14.0+, iOS 16.0+,
  or watchOS 26.0+. `exact check` refuses lower `host.macos.minimumOS` or
  `host.ios.minimumOS` settings.
- **Apple Watch and widgets:** `app.rs`, `app.c`, `app.cpp`, `app.zig`,
  `app.lsr`, `app.blood`, and `app.swift` link into Apple Watch apps and into
  iPhone, Apple Watch, and Mac widget extensions when a `watch` entry or
  `widgets` `refresh` source calls them.
- **Android ABIs:** `app.kt` runs on ART on Android API 29+. `app.aln` builds
  for `arm64-v8a` only and refuses `armeabi-v7a`.
- **Host refusals:** `exact check <host>` stops when an app includes a language
  that host does not support (for example, `check.finding` on Android for
  `app.blood` and on Windows for `app.lsr`).

## Combine languages in one app

An app can combine multiple compiled language files with each other and with
`app.ts` in the same folder:

- **One owner per name:** each Contract source and each direct function belongs
  to exactly one file. Exporting the same name from two compiled files, or from
  both a compiled file and `app.ts`, is refused at check and build time.
- **Small-runtime languages combine freely:** `app.rs`, `app.c`, `app.cpp`,
  `app.zig`, `app.lsr`, `app.blood`, and `app.swift` can appear together in the
  same app on hosts that support each chosen language.
- **At most one large-runtime language:** `app.kt` and `app.aln` each carry
  their own collector, so an app cannot include both `app.kt` and `app.aln`.
  Either one can still combine with `app.ts` and the small-runtime languages.
- **`dataActor` stays in `app.ts`:** compiled app code keeps its own session
  state. Listing a source exported by compiled code inside `dataActor.sources`
  in `app.json` is refused.

## Call compiled code from Contract and TypeScript

Contract calls compiled sources through `resource` and `mutation` (`send`) by
name, in the same way it calls `app.ts`. Exact generates typed bindings
(`exact_types`, `exact_types.h`, `exact_types.hpp`, `ExactTypes`, or
`exact.types`) directly from `app.contract` when it checks or builds.

`app.ts` can also call synchronous direct functions exported by any of the nine
compiled languages via `"exact:app"`, passing flat record tables from
`"exact:table"`. Native calls read the table in place. On the web, passing a
table between WebAssembly modules copies its rows into the receiving module.
Direct calls require a host that runs both `app.ts` and the compiled language.
The watch entry runs no `app.ts`.

| Language | Export Contract sources | Export direct functions for `app.ts` |
| --- | --- | --- |
| Rust (`app.rs`) | `exact_app::export!(App: ...)` | `exact_app::export!(direct: ...)` |
| C (`app.c`) | `EXACT_EXPORT(App, ...)` | `EXACT_EXPORT_DIRECT(...)` |
| C++ (`app.cpp`) | `EXACT_EXPORT(App, ...)` | `EXACT_EXPORT_DIRECT(...)` |
| Zig (`app.zig`) | `pub const exact_sources = .{ ... };` | `pub const exact_direct = .{ ... };` |
| Laser S (`app.lsr`) | `const EXACT_SOURCES = "..."` | `const EXACT_DIRECT = "..."` |
| Blood (`app.blood`) | `pub const EXACT_SOURCES: str = "..."` | `pub const EXACT_DIRECT: str = "..."` |
| Swift (`app.swift`) | `let exactApp = exactExport(App.self, ...)` | `let exactApp = exactExport(direct: ...)` |
| Kotlin (`app.kt`) | `val exactApp = exactExport(::App, ...)` | `val exactApp = exactExport(direct = listOf(...))` |
| Alien (`app.aln`) | `(def exact-sources () -> str "...")` | `(def exact-direct () -> str "...")` |

Rust, Swift, and Kotlin allow only one column-1 export declaration per file:
combine sources and direct functions in that declaration (for example,
`exact_app::export!(App: greeting; total);`,
`let exactApp = exactExport(App.self, "greeting", direct: "total")`, or
`val exactApp = exactExport(::App, "greeting", direct = listOf("total"))`).

In this example, Contract reads `greeting()` straight from `app.rs`, while
`report(5)` runs in `app.ts` and calls the synchronous `total` function in
`app.rs` over a table. The screen shows **Daily orders** and **2 orders, 55**.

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
  resource title = greeting() as shape string else empty()
  resource report = report(5) as shape string else empty()
  view:
    column gap=8 padding=16:
      text title testId="title"
      text report testId="report"
```

```rust app.rs
use exact_app::{Error, Rows};
use exact_types::{Order, Total};

exact_app::export!(App: greeting; total);

#[derive(Default)]
struct App;

impl App {
    async fn greeting(&self) -> Result<String, Error> {
        Ok("Daily orders".into())
    }
}

fn total(orders: Rows<'_, Order>, least: f64) -> Total {
    let mut out = Total { amount: 0.0, orders: 0.0 };
    for order in orders {
        if order.price() >= least {
            out.amount += order.price() * order.quantity();
            out.orders += 1.0;
        }
    }
    out
}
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

- **Direct function limits:** a direct function takes at most 16 parameters
  (numbers, booleans, strings, borrowed `Rows<T>`, or owned `Table<T>`), runs
  synchronously on the caller's thread without a turn, and has no access to
  session state or Exact host services.
- **No ibex deadline charge:** time spent inside a direct function imported
  from `"exact:app"` does not count against ibex's two-second limit in `app.ts`.

## Configure builds, grants, and toolchains

Declare network, secret, and background grants under `grants` in `app.json`
(`net.fetch`, `net.websocket`, `secret.keep`, `background.sync`), and list
headless background entry points under `background_tasks` (required on iOS and
Android when scheduling background work).

- **Rust (`app.rs`):** put `[dependencies]` (and target-specific dependencies)
  in a sibling `Cargo.toml` and commit the generated `Cargo.lock`.
- **Other compiled languages:** list sibling source files, include directories,
  libraries, flags, Swift packages, or Kotlin Maven dependencies under
  `code.<lang>` in
  [`app.json`](../../@main/contract/reference/APP-JSON.md#packages-and-modules)
  (`c`, `cpp`, `zig`, `laser`, `blood`, `alien`, `swift`, or `kotlin`), with
  per-host overrides where needed.

| Language | Required tools and environment variables |
| --- | --- |
| Rust (`app.rs`) | Rust toolchain (pinned in `rust-toolchain.toml`), the Rust targets for each host you build (such as `wasm32-unknown-unknown` for web), and MSVC on Windows (plus `clang-cl` when combining with `app.ts`) |
| C / C++ (`app.c`, `app.cpp`) | C11 / C++20 compiler (`clang` / `clang++` from Xcode Command Line Tools, LLVM, or Android NDK, or MSVC on Windows; web builds require `clang` / `clang++` with the `wasm32` target) |
| Zig (`app.zig`) | Zig `0.15.2` on `PATH` or pointed to by `EXACT_ZIG` |
| Laser S (`app.lsr`) | Python 3, a C compiler (`clang` with the `wasm32` target for web builds), and Laser S at commit `ccbb448` pointed to by `EXACT_LASER_S` |
| Blood (`app.blood`) | Blood `0.0.28` on `PATH` or pointed to by `EXACT_BLOOD`, a C compiler for native hosts (LLVM `clang.exe` via `BLOOD_CC` or `PATH` on Windows), and `wasm-ld` (`lld` on `PATH` or `BLOOD_WASM_LD`) for web builds |
| Swift (`app.swift`) | Xcode (Swift 6) for Apple hosts. Android, web, Linux and Windows builds need Swift 6.4.4 pointed to by `EXACT_SWIFT_TOOLCHAIN`, as [the Swift guide](swift.md#where-it-runs) describes |
| Kotlin (`app.kt`) | JDK 17+ pointed to by `EXACT_JAVA_HOME`. Android and web builds need Kotlin 2.5.0 pointed to by `EXACT_KOTLIN_HOME`, and Android also the Android SDK. macOS, iOS, Linux and Windows builds need Kotlin/Native 2.5.0 pointed to by `EXACT_KOTLIN_NATIVE_HOME`, as [the Kotlin guide](kotlin.md#where-it-runs) describes |
| Alien (`app.aln`) | Alien `0.1.1` on `PATH` or pointed to by `EXACT_ALIEN`, plus a C compiler for native hosts (web compiles straight to plain WebAssembly) |

## Development, hot reload, and limits

`exact check` type-checks compiled app code against `app.contract` and refuses
missing grants, host mismatches, or duplicate source exports. `exact test` runs
compiled app code natively (or on the JVM for `app.kt` on macOS and Linux), and `exact test web`
runs its WebAssembly build in Chrome. See
[Answer a request from compiled app code](testing.md#answer-a-request-from-compiled-app-code).

### How `exact dev` reloads compiled code

- **macOS and iOS Simulator (`exact dev macos`, `exact dev ios`):** when a save
  changes only compiled app code and keeps the same exported sources and direct
  signatures, Exact recompiles only `AppCode.dylib`, replaces it inside the
  installed development app, and relaunches at the current screen. Adding or
  removing an export or changing a direct signature triggers a full build.
- **Android (`exact dev android`):** runs on macOS or Linux from a source
  checkout or an installed toolchain with `android-builder`. When a save
  changes only compiled app code with unchanged exports and direct signatures,
  Exact recompiles only `libexact_app_code.so` (or a child-first DEX through a
  warm JVM worker for `app.kt`-only apps), pushes it to the device, and reopens
  at the current page.
- **Web (`exact dev web`):** caches compiled WebAssembly per language across
  saves while its source files and generated `exact_types` stay unchanged, and
  keeps the last working page visible when a compile error occurs.
- **Linux and Windows (`exact dev linux`, `exact dev windows`):** rebuild and
  restart the desktop app after each valid edit.

### Packaging and runtime limits

- **No `--host-pack` on Apple and Android:** prebuilt host packs (`--host-pack`)
  on Apple hosts and Android cannot link compiled app code. Omit `--host-pack`
  to build from source (or use an installed toolchain with `android-builder`
  without `--host-pack` on Android). On desktop hosts, install the
  compiled-code presenters on [Linux](platforms/linux.md#install-the-tools) or
  runners on [Windows](platforms/windows.md#install-the-tools), or let Exact
  compile a host window when the app also uses host services or linked features.
- **Signed updates:** `delivery.json` (and `host.linux.updates`) pin compiled
  app code by digest over source text, exported types, grants, and
  dependencies. Over-the-air updates can replace Contract screens and `app.ts`
  while keeping the installed compiled library; changing compiled code requires
  a new binary release.
- **Build-time web rendering:** pure sources in `app.rs`, `app.c`, `app.cpp`,
  `app.zig`, `app.lsr`, `app.blood`, and `app.aln` evaluate at build time for
  `render=build` and `web.url_states` routes. An app that contains `app.kt`
  or `app.swift` cannot evaluate any compiled source at build time, including pure sources in
  its other compiled files, and `app.ts` sources that call direct `"exact:app"`
  functions cannot run on build-time routes; render routes that read those
  sources with `render=client`. For request rendering, `render_compiled` refuses
  apps with resources backed by compiled code. In an app with compiled code,
  `prepare_public` cannot prepare even an `app.ts` source. See the
  [static web reference](../../@main/web/REFERENCE.md#refusals).
- **Table and WebAssembly limits:** native IBSL v1 tables support up to 64
  columns per row and 4 GiB per table (2 GiB for `app.kt` on Android and
  hostless JVM), bounded by host memory. WebAssembly caps each turn batch at
  4,096 records and 16 MiB and caps kept tables at 256 MiB per open library.
  Streaming HTTP replies lift the 16 MiB response limit on the web.
- **When to choose another layer:** use [`app.ts`](typescript.md) for ordinary
  app logic or code that needs over-the-air updates,
  [Answer data requests in Rust](rust-data.md) for legacy `exact-data-seam`
  fixed answers or `rust.module.package` query crates, and
  [app-owned modules](../../@main/modules/AUTHORING.md) for custom native UI
  views or reusable packages shared across apps.
