# Write app logic in Laser S

An app's `app.lsr` holds Laser S functions that Contract calls by name, as it calls [`app.ts`](typescript.md) and [`app.rs`](rust.md). Exact compiles `app.lsr` to machine code on macOS, iOS, watchOS, widgets, Android, and Linux, and to WebAssembly on the web. An app with `app.lsr` and no `app.ts` contains no JavaScript engine.

Use it when you want Laser S's checked arithmetic and slice bounds, single-owner lists (`T[+]`), and law-based verification (`laser.py ask`, `check`, `stops`) for your app logic. An app can combine `app.lsr` with `app.ts` and other [compiled languages](compiled-app-code.md); each source or direct function lives in one file.

`app.lsr` changes only with a new release of the app. If a function has to change in an [update over the air](../../@main/toolchain/guides/app.md#opt-a-build-into-signed-updates), write that function in `app.ts`.

## Write a function

In this example, one resource lists trips, a second one summarizes them over a zero-copy table, and a button adds a trip. Laser S files use tabs for indentation.

Create `app.json`, `app.contract`, and `app.lsr` in a new folder called `trips`.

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

```laser app.lsr
use exact_app
use exact_types
use text

const EXACT_SOURCES = "trips, summarize, addTrip"

record App:
	added: Trip[+]

fn trips(edit app: App, call: u64):
	var b = TripBuilder_new()
	TripBuilder_push(edit b, Trip(name: str("Harbor"), km: 4.0, minutes: 14.0)) else:
		exact_fail(call, "E_TABLE", "push failed")
		return
	TripBuilder_push(edit b, Trip(name: str("Forest"), km: 18.0, minutes: 52.0)) else:
		exact_fail(call, "E_TABLE", "push failed")
		return
	for t in app.added:
		TripBuilder_push(edit b, t) else:
			exact_fail(call, "E_TABLE", "push failed")
			return
	let tbl = TripBuilder_finish(b) else:
		exact_fail(call, "E_TABLE", "finish failed")
		return
	answer_trips(call, tbl)
	TripTable_release(tbl)

fn summarize(edit app: App, call: u64, table: TripTable, least: f64):
	let rows = TripTable_open(table) else:
		exact_fail(call, "E_TABLE", "invalid table")
		return
	var count: f64 = 0.0
	var km: f64 = 0.0
	var best: f64 = 0.0
	var fastest = str("none")
	for i in 0..<TripRows_len(rows):
		let d = TripRows_km(rows, i)
		if d < least: continue
		count += 1.0
		km += d
		let speed = d / TripRows_minutes(rows, i)
		if speed > best:
			best = speed
			fastest = TripRows_name(rows, i)
	answer_summarize(call, Summary(count:, km:, fastest: take(edit fastest)))

fn addTrip(edit app: App, call: u64, name: u8[], km: f64):
	let p = trim(name)
	if p.from >= p.to:
		exact_fail(call, "E_EMPTY", "A name is required")
		return
	var clean = str(name[p.from..<p.to])
	app.added.add(Trip(name: copy(clean), km:, minutes: 30.0))
	answer_addTrip(call, Saved(name: take(edit clean)))
```

You need Python 3, Laser S at commit `ccbb448` pointed to by `EXACT_LASER_S` (Exact checks the commit and refuses mismatches without downloading a compiler), a C compiler for your target host, and a clone of the Exact repository. After [building the CLI](start.md), run:

```sh
EXACT_LASER_S=/path/to/laser-s target/debug/exact dev macos ../trips
```

The window shows **Trips: 2, 22 km, fastest: Forest**. Select **Only long trips** to see **Trips: 1, 18 km**. Select **Add 12 km** with an empty field to see **Not saved: E_EMPTY**. When you save an edit of `app.lsr`, the app restarts with the new code on the same screen.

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

- `use exact_app` provides the Laser S SDK and `use exact_types` imports records, sums, IBSL v1 tables, strict JSON codecs, and `answer_<source>` helpers generated from `app.contract`.
- `const EXACT_SOURCES = "trips, summarize, addTrip"` starts in column 1 and names each source as Contract spells it.
- `exact check` runs `laser.py build` to syntax-check, type-check, and ownership-check `app.lsr` against `exact_types.lsr`.

## Match the types

| Contract | Laser S |
| --- | --- |
| `string` | `u8[+]` (owned) / `u8[]` (parameter slice) |
| `number` | `f64` |
| `bool` | `bool` |
| `unit` | `u8` (omitted in `answer_<source>(call)`) |
| `T?` | Generated `OptNum`, `OptBool`, `OptStr`, or `Opt_<Type>` (`None`, `Some(v)`) |
| `type Trip = { .. }` | `record Trip` |
| `enum Size = Small \| Large` | `sum Size: Small, Large` |
| `enum Draft = Clean \| Editing(text: string)` | `sum Draft` with payload arms |
| `T[]` (flat record) | `<Record>Table` as both parameter and result (zero-copy IBSL v1) |
| `T[]` (other element) | `T[+]` (or `T[]` slice) |

### Tables and release semantics

Laser S runs single-threaded turns without user threads or custom destructors on table handles.

- `<Record>Table` parameters passed into a source or direct function are borrowed for that call and released automatically when the call returns.
- Call `<Record>Table_retain(table)` to keep a table past a call (for example, in a field of `record App:`), and call `<Record>Table_release(table)` when you replace or no longer need it.
- `<Record>Builder_new()`, `<Record>Builder_push(edit b, row)`, and `<Record>Builder_finish(b)` build a `<Record>Table` of any size on native hosts (up to 16 MiB on the web) with zero copy on native handoff. After `answer_<source>(call, tbl)`, call `<Record>Table_release(tbl)` (in a direct function, simply return `tbl` to hand ownership to Exact). Passing a received table directly to `answer_<source>(call, table)` hands the handle back without a copy.
- Every live table and unfinished builder is tracked by generational handle inside the active runtime or direct-call scope. Releasing a handle twice is a safe no-op, reading a stale handle returns `ExactErr.Table`, and dropping a call, tripping a runtime trap, or closing the library automatically releases every remaining table and builder with no leaks or double-frees.

## Keep values between calls

Keep all per-session state inside `record App:`. Exact initializes `App` to zero/empty lists when the library opens (calling optional `fn app_init(edit app: App)` if declared) and frees all owned lists automatically when the session closes or the person signs out. Laser S runs single-threaded turns without `--cores`.

## Send a request

List each server under `grants` in `app.json`. Laser S uses explicit state in `App` and tagged callbacks (`on_http` and optional `on_drop`):

```laser
const TAG_NOTES: u64 = 1

fn notes(edit app: App, call: u64):
	http_get(NOTES_URL).send(call, TAG_NOTES, 0)

fn on_http(edit app: App, call: u64, tag: u64, ctx: u64, reply: HttpReply):
	if not reply.ok:
		exact_fail(call, "E_HTTP", reply_error(reply))
		return
	if tag == TAG_NOTES:
		let items = Note_list_from_json(reply_body(reply)) else:
			exact_fail(call, "E_JSON", exact_last_error())
			return
		let tbl = NoteTable_from_list(items) else:
			exact_fail(call, "E_TABLE", "failed to build notes table")
			return
		answer_notes(call, tbl)
		NoteTable_release(tbl)
```

- `http_get`, `http_post`, `http_put`, `http_patch`, `http_del`, and `http_request(method, url)` chain `.header(k, v)`, `.bearer(token)`, `.body(bytes)`, `.json_bytes(bytes)`, `.timeout_ms(ms)`, and `.no_timeout()`.
- `.send(call, tag, ctx)` ties a request to `call` and cancels it if `call` is dropped; `.spawn(call, tag, ctx)` starts session-owned background work (`EXACT_SESSION`).
- `<Record>_from_json`, `<Record>_to_json`, `<Record>_list_from_json`, and `<Record>_list_to_json` enforce strict RFC 8259 JSON with Contract defaults, duplicate-key refusal, and RFC 6901 error paths (available via `exact_last_error()`).

## Runtime checks and traps

A failed `assert`, bounds check, or arithmetic overflow in Laser S ends only the library on native hosts (and traps and restarts the WebAssembly instance on the web), without bringing down the host process.

## Sibling files, libraries, and flags

Put sibling `.lsr` files beside `app.lsr` and import them with `use helper`. Configure additional `.lsr` or `.c` files, include directories, static archives, and C flags under `"code.laser"` in `app.json`.

## Call Laser S from TypeScript

Export synchronous direct functions with `const EXACT_DIRECT = "total, ping, greet"`. They accept `f64`, `bool`, `u8[]`, `<Record>Rows`, and `<Record>Table`, and return nothing (`fn ping(n: f64):` or `fn check(x: f64) or ExactErr:`), `f64`, `bool`, text (`u8[+]` or `u8[]`), `<Record>Table`, a flat record, or `<T> or ExactErr`. Returning `<Record>Table` hands the table to Exact without copying on native hosts (`drop_view`), and returning `u8[+]` / `u8[]` validates UTF-8 and hands Exact an owned byte view released via `drop_view`:

```laser app.lsr
use exact_app
use exact_types

const EXACT_DIRECT = "total"

fn total(orders: OrderRows, least: f64) -> Total:
	var amount: f64 = 0.0
	var count: f64 = 0.0
	for i in 0..<OrderRows_len(orders):
		let p = OrderRows_price(orders, i)
		if p >= least:
			amount += p * OrderRows_quantity(orders, i)
			count += 1.0
	return Total(amount:, orders: count)
```

Returning an `ExactErr` or tripping a check in a direct function throws a JavaScript error in `app.ts`.

## Services, sockets, packages, and streams

`exact_app.lsr` exposes host services, streaming HTTP, background transfers, WebSockets, platform main-thread handles, streams, and resource refresh over `exact_services.h` and `exact_net.h`. Add `use exact_packages` to call typed device package bindings generated only for the packages your code references:

- **Timers, clock, and randomness:** `timer_set(call, ms, tag, ctx)` (dispatched to `fn on_timer(...)`), `timer_clear(rt, tid)`, `clock_now_ms(rt)`, `clock_mono_ns(rt)`, and `random_bytes(rt, n)` follow `clock +N` in `exact test` and `exact test web`.
- **App life:** `life_state(rt)`, `life_on_event(rt, tag, ctx)` (dispatched to `fn on_life(...)`), `life_begin_task(call, name, tag, ctx)`, and `life_end_task(rt, task_id)`.
- **Secrets and hardware keys:** `secret_{read, write, delete}` / `secret_{read, write, delete}_opts` and `secret_key_{make, public, sign, decrypt, agree, delete}` / `_opts` (passing accessibility, unlock policy, prompt, and access group) deliver replies to `fn on_service(...)`, require `secret.keep <key>` in `grants`, and are refused on the web.
- **Files and background work:** `file_{dirs, asset, watch_start, watch_stop, pick, open_picked, close_picked, private_read, private_write, private_remove, private_list}` (with file change events delivered to `fn on_file_change(...)`) and `bg_{availability, register, request, unregister}` (with `bg_avail_lifetime` and `bg_avail_reason`) deliver replies to `fn on_service(...)`.
- **Streaming HTTP, transfers, and WebSockets:** `http_open_{stream, body_stream, body_stream_len, body_file, body_file_range, save_file}` (with `report_progress` and `HTTP_EV_PROGRESS`) deliver events to `fn on_http_stream(...)`; `transfer_new` / `transfer_method` / `transfer_header` / `transfer_start_{download, upload}_req` / `transfer_{list, status, cancel, forget, on_event, decode_info, decode_opt_info}` (with every info/event field and `transfer_ev_has_status`) deliver replies and events to `fn on_transfer(...)`; `ws_new` / `ws_header` / `ws_protocol` / `ws_connect_req` / `ws_send_{text, binary, ping, pong}` / `ws_open_header` / `ws_closed_clean` / `ws_error_{status, header}` and `net_error_kind_name` (including `unsent`) deliver socket events to `fn on_ws(...)`. On Android 14 and later, `transfer_user_initiated(req, title, body)` runs the transfer as a [user-initiated job](https://developer.android.com/develop/background-work/background-tasks/uidt) with that notification; other systems ignore it.
- **Packages, platform handles, streams, and refresh:** `use exact_packages` emits `pkg_<slug>_<op>` calls and `<Shape>_decode(reply)` helpers (plus raw `pkg_call` / `pkg_subscribe` / `pkg_resolve_bytes`) delivered to `fn on_package(...)`; `platform_main_thread(call, tag, ctx)` runs `fn on_main(handles: PlatformHandles, tag: u64, ctx: u64) -> u64` on the host's main thread and delivers its return value to `fn on_platform(...)` (with `ok` false when `on_main` stopped); `stream_open_{latest, every}` / `stream_on_demand` (delivered to `fn on_stream_demand(...)`) / `stream_emit_*` / `stream_end` stream values to Contract; and `refresh` / `refresh_many` / `refresh_all` / `refresher_new` / `on_wake_register` wake resources.

### Call lifetimes, sockets, and threads

- **How waits end with a call:** When a caller drops a call, Exact cancels its call-bound HTTP requests, timers, service calls, package calls, and main-thread requests and fires `on_drop` (if defined) without invoking later reply callbacks.
- **Opened sockets outlive their call:** A WebSocket connecting on a call's id closes automatically if that call is dropped before `WS_EV_OPEN`. Once opened, the socket moves to `EXACT_SESSION` and stays open until your code calls `ws_close` or `ws_drop`, or the library closes.
- **Threads and `on_main`:** `record App` belongs strictly to Exact's turn thread. `fn on_main(handles: PlatformHandles, tag: u64, ctx: u64) -> u64` runs on the host's main thread and receives no `App` parameter — inspect the borrowed OS handle addresses there and return a `u64` result that Exact delivers back to `fn on_platform(edit app: App, ...)` on the turn thread.

### Raw TCP and UDP on native hosts

Laser S has no threads of its own, and a blocking `recv` on the turn thread would stall the app. To run raw TCP or UDP sockets on a native host, add a small `.c` file under `code.laser.sources` in `app.json` that runs its socket work on its own OS thread and wakes the turn thread through `exact_refresher_wake` and `on_wake`:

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

```laser app.lsr
extern fn start_tcp_job(refresher: u64)

fn app_init(edit app: App, rt: u64):
	let _ = on_wake_register(rt, 1, 0)

fn fetch_tcp(edit app: App, call: u64):
	app.pending_call = call_id(call)
	start_tcp_job(refresher_new(call_rt(call)))

fn on_wake(edit app: App, rt: u64, tag: u64, ctx: u64):
	let c = call_by_id(rt, app.pending_call)
	if c != 0: answer_fetch_tcp(c, "done")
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

```laser app.lsr
use exact_app
use exact_types

const EXACT_SOURCES = "status, store, ticks"

const TAG_FILE_READ: u64 = 1
const TAG_SECRET_READ: u64 = 2
const TAG_FILE_WRITE: u64 = 3
const TAG_SECRET_WRITE: u64 = 4
const TAG_REFRESH: u64 = 5

record App:
	note: u8[+]
	token: u8[+]

fn status(edit app: App, call: u64):
	file_private_read(call, "note.txt", TAG_FILE_READ, 0)

fn store(edit app: App, call: u64, token: u8[]):
	app.token = str(token)
	file_private_write(call, "note.txt", "ready", TAG_FILE_WRITE, 0)

fn ticks(edit app: App, call: u64):
	stream_open_every(call, 8)
	stream_emit_f64(call, 1.0)
	stream_emit_f64(call, 2.0)
	stream_end(call)

fn on_service(edit app: App, call: u64, tag: u64, ctx: u64, reply: SvcReply):
	if not reply.ok:
		exact_fail(call, svc_code(reply), svc_message(reply))
		return
	if tag == TAG_FILE_READ:
		if svc_meta_bool(reply) and reply.has_data:
			app.note = svc_data(reply)
		else:
			app.note = str("none")
		secret_read(call, "api.token", TAG_SECRET_READ, 0)
		return
	if tag == TAG_SECRET_READ:
		var out: u8[+]
		out.add_all(app.note)
		out.add(':')
		if svc_meta_bool(reply) and reply.has_data:
			out.add_all(svc_data(reply))
		else:
			out.add_all("none")
		answer_status(call, out)
		return
	if tag == TAG_FILE_WRITE:
		secret_write(call, "api.token", app.token, TAG_SECRET_WRITE, 0)
		return
	if tag == TAG_SECRET_WRITE:
		let _ = timer_set(call, 10, TAG_REFRESH, 0)

fn on_timer(edit app: App, call: u64, tid: u64, tag: u64, ctx: u64):
	if tag != TAG_REFRESH: return
	refresh(call_rt(call), "status")
	answer_store(call, "ok")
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

| Host | `app.lsr` |
| --- | --- |
| Mac, iPhone, Apple Watch, widgets, Android, Linux, web | Yes |
| Windows | Refused (Laser S `ccbb448` requires a POSIX Python environment) |
| `exact test`, `exact test web` | Yes |
