# Write app logic in Blood

An app's `app.blood` holds Blood 0.0.28 functions that Contract calls by name, as it calls [`app.ts`](typescript.md) and [`app.rs`](rust.md). Exact compiles `app.blood` to machine code on macOS, iOS, watchOS, widgets, Linux, and Windows, and to freestanding WebAssembly on the web. An app with `app.blood` and no `app.ts` contains no JavaScript engine.

Use it when you want Blood's algebraic effects (`needs { exact.Host }`), checked failure rows (`fails { exact.Error }`), ownership and bounds checking, and fast native or WebAssembly binaries for your app logic. An app can combine `app.blood` with `app.ts` and other [compiled languages](compiled-app-code.md). On Windows, Blood and Kotlin cannot be in one app. Each source or direct function lives in one file.

`app.blood` changes only with a new release of the app. If a function has to change in an [update over the air](../../@main/toolchain/guides/app.md#opt-a-build-into-signed-updates), write that function in `app.ts`.

## Write a function

In this example, one resource lists trips, a second one summarizes them over a zero-copy table, and a button adds a trip.

Create `app.json`, `app.contract`, and `app.blood` in a new folder called `trips`.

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

```blood app.blood
namespace app

pub const EXACT_SOURCES: str = "trips, summarize, addTrip"

pub struct App {
    pub added: Vec<exact_types.Trip>
}

pub fn app_init() -> App {
    App { added: [] }
}

pub fn trips(mut app: App, call: exact.Call) needs { exact.Host } {
    let b = exact_types.TripBuilder_new()
    try {
        exact_types.TripBuilder_push(mut b, exact_types.Trip { name: "Harbor", km: 4.0, minutes: 14.0 })?
        exact_types.TripBuilder_push(mut b, exact_types.Trip { name: "Forest", km: 18.0, minutes: 52.0 })?
        let i: u64 = 0
        while i < app.added.len() {
            let t = app.added[i]
            exact_types.TripBuilder_push(mut b, exact_types.Trip { name: t.name.clone(), km: t.km, minutes: t.minutes })?
            i = i + 1
        }
    } catch {
        e => { exact.fail(call, e.code, e.message); return }
    }
    let tbl = try { exact_types.TripBuilder_finish(b)? } catch {
        e => { exact.fail(call, e.code, e.message); return }
    }
    exact_types.answer_trips(call, tbl)
    exact_types.TripTable_release(tbl)
}

pub fn summarize(mut app: App, call: exact.Call, table: exact_types.TripTable, least: f64) needs { exact.Host } {
    let rows = try { exact_types.TripTable_open(table)? } catch {
        e => { exact.fail(call, e.code, e.message); return }
    }
    let count: f64 = 0.0
    let km: f64 = 0.0
    let best: f64 = 0.0
    let fastest = "none"
    let n = exact_types.TripRows_len(rows)
    let i: u32 = 0
    while i < n {
        let d = exact_types.TripRows_km(rows, i)
        if d >= least {
            count = count + 1.0
            km = km + d
            let speed = d / exact_types.TripRows_minutes(rows, i)
            if speed > best {
                best = speed
                fastest = exact_types.TripRows_name(rows, i)
            }
        }
        i = i + 1
    }
    exact_types.answer_summarize(call, exact_types.Summary { count: count, km: km, fastest: fastest })
}

pub fn addTrip(mut app: App, call: exact.Call, name: str, km: f64) needs { exact.Host } {
    let clean = name.trim()
    if clean.is_empty() {
        exact.fail(call, "E_EMPTY", "A name is required")
        return
    }
    app.added.push(exact_types.Trip { name: clean.clone(), km: km, minutes: 30.0 })
    exact_types.answer_addTrip(call, exact_types.Saved { name: clean })
}
```

You need Blood `0.0.28` on `PATH` or pointed to by `EXACT_BLOOD` (Exact checks the version and refuses mismatches without downloading a compiler), `wasm-ld` (`lld`) for web builds, a C compiler for your target host, and a clone of the Exact repository. After [building the CLI](start.md), run:

```sh
EXACT_BLOOD=/path/to/blood target/debug/exact dev macos ../trips
```

The window shows **Trips: 2, 22 km, fastest: Forest**. Select **Only long trips** to see **Trips: 1, 18 km**. Select **Add 12 km** with an empty field to see **Not saved: E_EMPTY**. When you save an edit of `app.blood`, the app restarts with the new code on the same screen.

Add `app.test.contract` and run `target/debug/exact test ../trips` or `target/debug/exact test web ../trips`:

```contract-test app.test.contract
test "Adds a trip and refuses an empty name":
  expect text "summary" == "Trips: 2, 22 km, fastest: Forest"
  tap "save"
  expect text "save-code" == "Not saved: E_EMPTY"
  type "draft" "Coast"
  tap "save"
  expect text "summary" == "Trips: 3, 34 km, fastest: Coast"
```

- The `exact` namespace provides `exact.Host`, `exact.Call`, and HTTP helpers. The `exact_types` namespace holds the records, enums, zero-copy IBSL v1 tables and builders, strict JSON codecs, and `answer_<source>` functions generated from `app.contract`.
- `pub const EXACT_SOURCES: str = "trips, summarize, addTrip"` starts in column 1 and names each source as Contract spells it.
- `exact check` runs `blood check` against the generated `exact_types` and `exact_entry` modules.

## Match the types

| Contract | Blood |
| --- | --- |
| `string` | `str` |
| `number` | `f64` |
| `bool` | `bool` |
| `unit` | `()` (omitted in `answer_<source>(call)`) |
| `T?` | `Option<T>` (`.None` / `.Some(v)`) |
| `type Trip = { .. }` | `pub struct Trip` in `exact_types` |
| `enum Size = Small \| Large` | `pub enum Size { Small, Large }` |
| `enum Draft = Clean \| Editing(text: string)` | `pub enum Draft` with payload variants |
| `T[]` (flat record) | `exact_types.<Record>Table` as both parameter and result (zero-copy IBSL v1) |
| `T[]` (other element) | `Vec<T>` |

### Tables and release semantics

Blood 0.0.28 runs single-threaded turns inside `App` without custom destructors on table handles.

- `exact_types.<Record>Table` parameters passed into a source or direct function are borrowed for that call and released automatically when the call returns.
- Call `exact_types.<Record>Table_retain(table)` to keep a table past a call (for example, in a field of `App`), and call `exact_types.<Record>Table_release(table)` when you replace or no longer need it.
- `exact_types.<Record>Builder_new()`, `<Record>Builder_push(mut b, row)`, and `<Record>Builder_finish(b)` build a `<Record>Table` of any size on native hosts (up to 16 MiB on the web) with zero copy on native handoff. After `exact_types.answer_<source>(call, tbl)`, call `exact_types.<Record>Table_release(tbl)` (in a direct function, return `tbl` to hand ownership to Exact). Passing a received table directly to `answer_<source>(call, table)` hands the handle back without a copy.
- Every live table and unfinished builder is tracked by generational handle inside the active runtime or direct-call scope. Releasing a handle twice is a safe no-op, reading a stale handle fails with `exact.Error`, and dropping a call, tripping a runtime trap, or closing the library automatically releases every remaining table and builder with no leaks or double-frees.

## Keep values between calls

Blood has no mutable globals. Keep all per-session state inside `pub struct App` returned by `pub fn app_init() -> App`. Exact stores one `App` per open session through `std.hot.try_box_new_shared` and drops it automatically when the session closes or the person signs out.

## Send a request

List each server under `grants` in `app.json`. Blood uses explicit state in `App`, the `exact.Host` effect, and tagged callbacks (`pub fn on_http` and optional `pub fn on_drop`):

```blood
const TAG_NOTES: u64 = 1

pub fn notes(mut app: App, call: exact.Call) needs { exact.Host } {
    exact.http_send(exact.http_get(NOTES_URL), call, TAG_NOTES, 0)
}

pub fn on_http(mut app: App, call: exact.Call, tag: u64, ctx: u64, reply: exact.HttpReply) needs { exact.Host } {
    let _ = ctx
    if !reply.ok {
        exact.fail(call, "E_HTTP", exact.reply_error(reply))
        return
    }
    if tag == TAG_NOTES {
        try {
            let items = exact_types.Note_list_from_json(exact.reply_body(reply))?
            let tbl = exact_types.NoteTable_from_vec(items)?
            exact_types.answer_notes(call, tbl)
            exact_types.NoteTable_release(tbl)
        } catch {
            e => exact.fail(call, e.code, e.message),
        }
    }
}
```

- `exact.http_get`, `http_post`, `http_put`, `http_patch`, `http_del`, and `http_request(method, url)` compose with `http_header`, `http_bearer`, `http_body`, `http_json_bytes`, `http_timeout_ms`, and `http_no_timeout`.
- `exact.http_send(req, call, tag, ctx)` ties a request to `call` and cancels it if `call` is dropped; `exact.http_spawn(req, call, tag, ctx)` starts session-owned background work (`EXACT_SESSION`).
- `exact_types.<Record>_from_json`, `<Record>_to_json`, `<Record>_list_from_json`, and `<Record>_list_to_json` enforce strict RFC 8259 JSON with Contract defaults, duplicate-key refusal, and RFC 6901 error paths.

## Runtime traps

A failed `assert` or bounds trap in Blood ends only the library on native hosts (via Blood's framed export trap status) and traps and restarts the WebAssembly instance on the web, without bringing down the host process.

## Sibling files, libraries, and flags

Put sibling `.blood` files beside `app.blood` (in their own namespace, such as `namespace helper`) and call them directly (`helper.compute(...)`). Configure additional `.blood` or `.c` files, include directories, libraries, and C flags under `"code.blood"` in `app.json`.

## Call Blood from TypeScript

Export synchronous direct functions with `pub const EXACT_DIRECT: str = "total, ping, greet"`. They accept `f64`, `bool`, `str`, `exact_types.<Record>Rows`, and `exact_types.<Record>Table`, and return nothing (`pub fn ping(n: f64)` or `-> ()`), `f64`, `bool`, `str`, `exact_types.<Record>Table`, or a flat record (optionally with `fails { exact.Error }`). Returning `exact_types.<Record>Table` hands the table to Exact without copying on native hosts (`drop_view`), and returning `str` validates UTF-8 and hands Exact an owned byte view released via `drop_view`:

```blood app.blood
namespace app

pub const EXACT_DIRECT: str = "total"

pub fn total(orders: exact_types.OrderRows, least: f64) -> exact_types.Total needs { exact.Host } {
    let amount: f64 = 0.0
    let count: f64 = 0.0
    let n = exact_types.OrderRows_len(orders)
    let i: u32 = 0
    while i < n {
        let p = exact_types.OrderRows_price(orders, i)
        if p >= least {
            amount = amount + p * exact_types.OrderRows_quantity(orders, i)
            count = count + 1.0
        }
        i = i + 1
    }
    exact_types.Total { amount: amount, orders: count }
}
```

Failing with `exact.Error` or trapping in a direct function throws a JavaScript error in `app.ts`.

## Services, sockets, packages, and streams

The `exact` namespace exposes host services, streaming HTTP, background transfers, WebSockets, platform main-thread handles, streams, and resource refresh over `exact_services.h` and `exact_net.h`. Reference `exact_packages.<pkg>_<op>` to generate typed device package bindings only for the packages your code calls:

- **Timers, clock, and randomness:** `exact.timer_set(call, ms, tag, ctx)` (dispatched to `pub fn on_timer(...)`), `exact.timer_clear(rt, tid)`, `exact.clock_now_ms(rt)`, `exact.clock_mono_ns(rt)`, and `exact.random_bytes(rt, n)` follow `clock +N` in `exact test` and `exact test web`.
- **App life:** `exact.life_state(rt)`, `exact.life_on_event(rt, tag, ctx)` (dispatched to `pub fn on_life(...)`), `exact.life_begin_task(call, name, tag, ctx)`, and `exact.life_end_task(rt, task_id)`.
- **Secrets and hardware keys:** `exact.secret_{read, write, write_str, delete}` / `exact.secret_{read, write, delete}_opts` and `exact.secret_key_{make, public, sign, decrypt, agree, delete}` / `_opts` (passing accessibility, unlock policy, prompt, and access group) deliver replies to `pub fn on_service(...)`, require `secret.keep <key>` in `grants`, and are refused on the web.
- **Files and background work:** `exact.file_{dirs, asset, watch_start, watch_stop, pick, open_picked, close_picked}` and `exact.file_private_{read, write, write_str, remove, list}` (with file change events delivered to `pub fn on_file_change(...)`) and `exact.bg_{availability, register, request, unregister}` (with `bg_avail_lifetime` and `bg_avail_reason`) deliver replies to `pub fn on_service(...)`.
- **Streaming HTTP, transfers, and WebSockets:** `exact.http_open_{stream, body_stream, body_stream_len, body_file, body_file_range, save_file}` (accepting raw `[u8]` chunks via `exact.http_body_chunk` and reporting `HTTP_EV_PROGRESS`) deliver events to `pub fn on_http_stream(...)`; `exact.transfer_{new, method, header, start_download_req, start_upload_req, list, status, cancel, forget, on_event, decode_info, decode_opt_info}` (with every info/event field and `transfer_ev_has_status`) deliver replies and events to `pub fn on_transfer(...)`; `exact.ws_{new, header, protocol, connect_req, send_text, send_binary, send_ping, send_pong, open_header, closed_clean, error_status, error_header}` and `exact.net_error_kind_name` (including `unsent`) deliver socket events to `pub fn on_ws(...)`. On Android 14 and later, `exact.transfer_user_initiated(req, title, body)` runs the transfer as a [user-initiated job](https://developer.android.com/develop/background-work/background-tasks/uidt) with that notification; other systems ignore it.
- **Packages, platform handles, streams, and refresh:** `exact_packages.<slug>_<op>` and `exact_packages.<Shape>_decode(reply)` (plus raw `exact.pkg_call` / `pkg_subscribe` / `pkg_resolve_bytes`) deliver replies to `pub fn on_package(...)`; `exact.platform_main_thread(call, tag, ctx)` runs `pub fn on_main(handles: exact.PlatformHandles, tag: u64, ctx: u64) -> u64` on the host's main thread and delivers its return value to `pub fn on_platform(...)` (with `ok` false when `on_main` trapped); `exact.stream_open_{latest, every}` / `exact.stream_on_demand` (delivered to `pub fn on_stream_demand(...)`) / `stream_emit_*` (including raw `[u8]` `stream_emit_bytes`) / `stream_end` stream values to Contract; and `exact.refresh` / `exact.refresh_many` / `exact.refresh_all` / `exact.refresher_new` / `exact.on_wake_register` wake resources.

### Call lifetimes, sockets, and threads

- **How waits end with a call:** When a caller drops a call, Exact cancels its call-bound HTTP requests, timers, service calls, package calls, and main-thread requests and fires `on_drop` (if defined) without invoking later reply callbacks.
- **Opened sockets outlive their call:** A WebSocket connecting on a call's id closes automatically if that call is dropped before `WS_EV_OPEN`. Once opened, the socket moves to `EXACT_SESSION` and stays open until your code calls `exact.ws_close` or `exact.ws_drop`, or the library closes.
- **Threads and `on_main`:** `App` belongs strictly to Exact's turn thread. `pub fn on_main(handles: exact.PlatformHandles, tag: u64, ctx: u64) -> u64` runs on the host's main thread without access to `App` — inspect the borrowed OS handle addresses there and return a `u64` result delivered back to `pub fn on_platform(mut app: App, ...)` on the turn thread.

### Raw TCP and UDP on native hosts

Blood runs single-threaded turns without stalling the turn thread on blocking I/O. To run raw TCP or UDP sockets on a native host, add a small `.c` file under `code.blood.sources` in `app.json` that performs blocking socket work on its own OS thread and wakes the turn thread with `exact_refresher_wake`, then call it through `pub extern service` (Exact provides any `pub extern service` declared in `app.blood` at every entry root automatically):

```c socket_worker.c
#include "exact_app.h"
#include <pthread.h>
#include <sys/socket.h>

static void *worker(void *raw) {
    exact_refresher *r = (exact_refresher *)raw;
    /* Perform blocking TCP/UDP I/O on this worker thread, store result under a mutex. */
    exact_refresher_wake(r);
    exact_refresher_free(r);
    return NULL;
}

void start_tcp_job(uint64_t refresher_h) {
    pthread_t th;
    if (pthread_create(&th, NULL, worker, (void *)(uintptr_t)refresher_h) == 0) pthread_detach(th);
}
```

```blood app.blood
pub extern service SocketWorker {
    fn start_tcp_job(refresher: u64) = "start_tcp_job"
}

pub fn fetch_tcp(mut app: App, call: exact.Call) needs { exact.Host, SocketWorker } {
    let rt = exact.call_rt(call)
    app.pending_call = exact.call_id(call)
    let _ = exact.on_wake_register(rt, 1, 0)
    SocketWorker.start_tcp_job(exact.refresher_new(rt))
}

pub fn on_wake(mut app: App, rt: u64, tag: u64, ctx: u64) needs { exact.Host } {
    let _ = (tag, ctx)
    let c = exact.call_by_id(rt, app.pending_call)
    if c.raw != 0 { exact_types.answer_fetch_tcp(c, "done") }
}
```

This example writes a private file and secret, wakes a resource after a timer, and streams ticks to Contract:

```json app.json
{
  "name": "Vault",
  "app": { "id": "com.example.vault", "name": "Vault" },
  "grants": ["secret.keep api.token"]
}
```

```contract app.contract
component App:
  state run = false
  resource saved = status() as shape string else empty()
  resource tick = ticks() when run as shape number
  mutation wrote as shape string
  action save:
    send wrote = store("tok-42")
    run = true
  view:
    column:
      text saved testId="saved"
      text `${tick}` testId="tick"
      button "Save" press=save testId="save"
```

```blood app.blood
namespace app

pub const EXACT_SOURCES: str = "status, store, ticks"

const TAG_FILE_READ: u64 = 1
const TAG_SECRET_READ: u64 = 2
const TAG_FILE_WRITE: u64 = 3
const TAG_SECRET_WRITE: u64 = 4
const TAG_REFRESH: u64 = 5

pub struct App {
    pub note: str
    pub token: str
}

pub fn app_init() -> App {
    App { note: "", token: "" }
}

pub fn status(mut app: App, call: exact.Call) needs { exact.Host } {
    exact.file_private_read(call, "note.txt", TAG_FILE_READ, 0)
}

pub fn store(mut app: App, call: exact.Call, token: str) needs { exact.Host } {
    app.token = token.clone()
    exact.file_private_write_str(call, "note.txt", "ready", TAG_FILE_WRITE, 0)
}

pub fn ticks(mut app: App, call: exact.Call) needs { exact.Host } {
    exact.stream_open_every(call, 8)
    exact.stream_emit_f64(call, 1.0)
    exact.stream_emit_f64(call, 2.0)
    exact.stream_end(call)
}

pub fn on_service(mut app: App, call: exact.Call, tag: u64, ctx: u64, reply: exact.SvcReply) needs { exact.Host } {
    let _ = ctx
    if !reply.ok {
        exact.fail(call, exact.svc_code(reply), exact.svc_message(reply))
        return
    }
    if tag == TAG_FILE_READ {
        app.note = if exact.svc_meta_bool(reply) && reply.has_data { exact.svc_data_str(reply) } else { "none" }
        exact.secret_read(call, "api.token", TAG_SECRET_READ, 0)
        return
    }
    if tag == TAG_SECRET_READ {
        let tok = if exact.svc_meta_bool(reply) && reply.has_data { exact.svc_data_str(reply) } else { "none" }
        exact_types.answer_status(call, "${app.note}:${tok}")
        return
    }
    if tag == TAG_FILE_WRITE {
        exact.secret_write_str(call, "api.token", app.token, TAG_SECRET_WRITE, 0)
        return
    }
    if tag == TAG_SECRET_WRITE {
        let _ = exact.timer_set(call, 10, TAG_REFRESH, 0)
    }
}

pub fn on_timer(mut app: App, call: exact.Call, tid: u64, tag: u64, ctx: u64) needs { exact.Host } {
    let _ = (tid, ctx)
    if tag != TAG_REFRESH { return }
    exact.refresh(exact.call_rt(call), "status")
    exact_types.answer_store(call, "ok")
}
```

```contract-test app.test.contract
test "stores a file and secret, refreshes, and streams":
  expect text "saved" == "none:none"
  tap "save"
  clock +20
  expect text "saved" == "ready:tok-42"
  expect text "tick" == "2"
```

## Where it runs

| Host | `app.blood` |
| --- | --- |
| Mac, iPhone, Apple Watch, widgets, Linux, Windows, web | Yes (Windows requires LLVM `clang.exe` via `BLOOD_CC` or `PATH`) |
| Android | Refused (Blood 0.0.28 does not support Android targets) |
| `exact test`, `exact test web` | Yes |
