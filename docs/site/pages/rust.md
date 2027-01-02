# Write app logic in Rust

An app's `app.rs` holds Rust functions that Contract calls by name, as it calls the functions of [`app.ts`](typescript.md). Exact compiles the file to machine code for a Mac, an iPhone, an Apple Watch, widgets, Android, Linux and Windows, and to WebAssembly on the web. An app with `app.rs` and no `app.ts` contains no JavaScript engine.

Use it when you want Rust's speed, its types or its crates, or when Rust is the language you prefer. An app can combine `app.rs` with `app.ts` and other [compiled languages](compiled-app-code.md); each source or direct function lives in one file.

`app.rs` changes only with a new release of the app. If a function has to change in an [update over the air](../../@main/toolchain/guides/app.md#opt-a-build-into-signed-updates), write that function in `app.ts`.

If your app uses `DataSource`, follow [Move a data crate to app.rs](rust-data.md).

## Write a function

In this example, one resource lists trips, a second one adds them up, and a button adds a trip.

Create `app.json`, `app.contract` and `app.rs` in a new folder called `trips`.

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

```rust app.rs
use exact_app::{Error, State, Table};
use exact_types::{Saved, Summary, Trip};

exact_app::export!(App: trips, summarize, addTrip);

#[derive(Default)]
struct App {
    added: State<Vec<Trip>>,
}

impl App {
    async fn trips(&self) -> Result<Table<Trip>, Error> {
        let trips = [trip("Harbor", 4.0, 14.0), trip("Forest", 18.0, 52.0)];
        Ok(trips.into_iter().chain(self.added.get()).collect())
    }

    async fn summarize(&self, trips: Table<Trip>, least: f64) -> Result<Summary, Error> {
        let mut summary = Summary {
            count: 0.0,
            km: 0.0,
            fastest: "none".into(),
        };
        let mut best = 0.0;
        for trip in trips.iter() {
            if trip.km() < least {
                continue;
            }
            summary.count += 1.0;
            summary.km += trip.km();
            let speed = trip.km() / trip.minutes();
            if speed > best {
                best = speed;
                summary.fastest = trip.name().into();
            }
        }
        Ok(summary)
    }

    async fn add_trip(&self, name: String, km: f64) -> Result<Saved, Error> {
        let name = name.trim().to_owned();
        if name.is_empty() {
            return Err(Error::code("E_EMPTY", "A name is required"));
        }
        self.added
            .with_mut(|added| added.push(trip(&name, km, 30.0)));
        Ok(Saved { name })
    }
}

fn trip(name: &str, km: f64, minutes: f64) -> Trip {
    Trip {
        name: name.into(),
        km,
        minutes,
    }
}
```

You need [Rust](https://rust-lang.org/tools/install) and a clone of the Exact repository. After [building the CLI](start.md), run this from the clone, with the path of your folder:

```sh
target/debug/exact dev macos ../trips
```

The window shows **Trips: 2, 22 km, fastest: Forest**. Select **Only long trips** to see **Trips: 1, 18 km**. Select **Add 12 km** with an empty field to see **Not saved: E_EMPTY**. When you save an edit of `app.rs`, the app restarts with the new code and stays on the same screen.

To test the app, add this file and run `target/debug/exact test ../trips`. `exact test web ../trips` runs the same test in Chrome:

```contract-test app.test.contract
test "Adds a trip and refuses an empty name":
  expect text "summary" == "Trips: 2, 22 km, fastest: Forest"
  tap "save"
  expect text "save-code" == "Not saved: E_EMPTY"
  type "draft" "Coast"
  tap "save"
  expect text "summary" == "Trips: 3, 34 km, fastest: Coast"
```

A test answers the requests of `app.rs` as it does those of `app.ts`. See [Answer a request from compiled app code](testing.md#answer-a-request-from-compiled-app-code).

- The `export!` line names the functions as Contract does. It starts in the first column, once in the file.
- Each function is an `async fn` of the struct that the line names. `addTrip` in Contract is `add_trip` in Rust.
- `exact_types` has a Rust type for each type in your Contract. Exact writes this crate when it builds, so there is nothing to generate or import by hand.
- `exact check` compiles `app.rs` too. If a type differs from the Contract, the error points at your function.

## Share an operation between apps

Give the operation a module folder. For example, add `"local/item-code"`
to `packages` in `app.json` and declare the operation in
`modules/item-code/module.contract`.

```text
module:
  async normalize(value: string) -> string
```

Write `modules/item-code/app.rs` beside the declaration.

```rust
use exact_app::Error;
use exact_types::NormalizeOptions;

#[derive(Default)]
struct ItemCode;

exact_app::export!(ItemCode: normalize);

impl ItemCode {
    async fn normalize(&self, args: NormalizeOptions) -> Result<String, Error> {
        Ok(args.value.trim().to_ascii_uppercase())
    }
}
```

In the screen, write `use normalize from "local/item-code"` and
call `normalize(value=" ab ")` to get `"AB"`. Exact generates
the options record from the named arguments. Each module builds as a
separate library with its own state per session. The build qualifies the
operation as `local/item-code.normalize`. Two modules can export the same
name, even if they use different [compiled languages](compiled-app-code.md).
Import them with different aliases when you use both in one file.
Put each module's compiler settings in `module.json` beside the declaration.
Approve grants in the app's `app.json`. A web build includes the WebAssembly
library automatically. Choose one implementation per host. For example,
a module with a root `app.rs` cannot also have a `web/index.ts` provider.
A module with separate `linux/app.rs` and `windows/app.rs` can implement
the same operation on both.

A signed update pins `app.rs`, the Rust files beside it, `Cargo.toml`
and `Cargo.lock`. Exact follows `mod`, `#[path]` and literal paths in
`include!`, `include_str!` and `include_bytes!`. Local crates and their
local dependencies count by the files that Git tracks, so each clone of a
commit accepts the same updates. Add a new file to Git before a release.
Commit the lock file written by the first development build. Releases
with a Cargo manifest require it.

If code computes a path or a build script reads an extra file outside
its crate, list it in `module.json`. For example,
`{"code":{"inputs":["words.txt","../../shared/data"]}}` names a file
and a folder relative to that manifest. Use `app.json` for the app's
own code. With signed updates enabled, `exact check` and release builds
report missing declarations for files Cargo identifies.

Import direct functions from the module's own specifier in `app.ts`.

```ts
import * as deck from "exact:app/local/deck"
import { score as handScore } from "exact:app/local/hand"

export function total(): number {
  return deck.score() + handScore()
}
```

Use the same services as in the app's own `app.rs`. For example,
`exact_app::files::dirs().await?.module_dir("local/item-code")?` gives the
native path under the app's data folder. Use the full package name so
`@exact/item-code` and `local/item-code` have separate folders. Create the
folder before the first write. On the web use [private files](#read-and-write-files).

The web publisher runs a library that uses `blocking` in a worker of its
own. The page continues to draw and handles requests for host services.
A direct function must answer its caller in the same JavaScript step, so a
library with a direct export runs on the page. Put slow work in a separate
module. Use `{"code":{"restartable":true}}` only if a fresh instance can
continue after the last caller cancels. A search can discard a cache. An
editor must keep unsaved changes.

### Decode a picture in compiled code

Add `decodeImage` after the semicolon in the module's export list,
for example `exact_app::export!(Dots: name; decodeImage);` alongside
the declared operation `name`. The host tries
its built-in readers first. It lends the decoder the file and the target
width and height in device pixels. The decoder can run on an image thread,
so it must work without session state. A browser image worker uses a fresh
instance for each picture.

Here a file holds the letters `DOT` and the three colour bytes of one pixel.

```rust
fn decodeImage(file: &[u8], _width: f64, _height: f64) -> Vec<u8> {
    let Some(rgb) = file.strip_prefix(b"DOT") else {
        return Vec::new();
    };
    if rgb.len() != 3 {
        return [0u32.to_le_bytes().as_slice(), b"expected RGB"].concat();
    }
    let mut out = 1u32.to_le_bytes().repeat(4);
    out.extend_from_slice(rgb);
    out.push(255);
    out
}
```

Return no bytes to let the next decoder try. For a damaged file, return
a zero 32-bit word followed by a UTF-8 reason. For a picture, return four
unsigned 32-bit little-endian words giving original width, original height,
raster width and raster height. Follow them with upright sRGB pixels in
row order from the top left, four bytes per pixel in RGBA order with
straight alpha. A reduced picture must keep the original proportions.

## Match the types

| Contract | Rust |
| --- | --- |
| `string` | `String` |
| `number` | `f64` |
| `bool` | `bool` |
| `unit` | `()` |
| `T?` | `Option<T>` |
| `type Trip = { .. }` | `struct Trip`, with the same fields in Rust's spelling |
| `enum Size = Small \| Large` | `enum Size { Small, Large }` |
| `enum Kind = "" \| "Empty"` | `enum Kind { Empty_, Empty }`: `""` is `Empty`, and of two values with one Rust name, the one written differently takes a `_` |
| `T[]` | `Table<T>` if `T` is a flat record of numbers, booleans and strings, otherwise `Vec<T>` |

A `Table` is a list that Exact and your code share without a copy. Read it with `trips.iter()`, `trips.get(0)` or `trips.to_vec()`. Make one from any iterator with `.collect()`, from a `Vec` with `Table::from(rows)`, or row by row with `TableBuilder`. `trips.edit()` gives you a table to change, and copies the rows only if someone else still holds them.

You can keep a `Table` across an `.await`, in a `State`, or on another thread. A clone shares the same rows. A table holds up to 4 GiB in an installed app. On the web, one call passes at most 16 MiB of tables, and `app.rs` keeps at most 256 MiB.

## Keep values between calls

The struct lives as long as the app runs, or until the person signs out of an account that Exact manages. Put what you keep in its fields. All functions run on one thread and take turns at each `.await`, so `State<T>` needs no lock:

- `get()` returns a copy, and `set(value)` replaces the value.
- `with(|value| ..)` and `with_mut(|value| ..)` lend it for the length of the closure.

Do not keep an app's data in a `static`. A `static` outlives a sign-out.

To keep data between launches, declare a [collection](data.md) beside `app.rs` (your Rust sources receive collection rows and return values that Contract writes to the collection), or send data to your server.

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

```rust app.rs
use exact_app::{http, Error, Table};
use exact_types::Note;

exact_app::export!(App: notes, addNote);

const NOTES: &str = "http://127.0.0.1:4801/notes";

#[derive(Default)]
struct App;

impl App {
    async fn notes(&self) -> Result<Table<Note>, Error> {
        http::get(NOTES).send().await?.json()
    }

    async fn add_note(&self, title: String) -> Result<Note, Error> {
        let reply = http::post(NOTES).json(&title).send().await?;
        if reply.status != 201 {
            return Err(Error::code(
                "E_NOTE",
                format!("The server said {}", reply.status),
            ));
        }
        reply.json()
    }
}
```

- `get`, `post`, `put`, `patch` and `delete` start a request, and `request(method, url)` takes any method. Add to it with `header(name, value)`, `bearer(token)`, `body(bytes)` or `json(&value)`.
- A reply has a `status`, `headers`, `header(name)` and `body`. A status such as 404 is a reply and not an error.
- `reply.json()` uses the names and defaults of your Contract types. It skips fields that the type does not name. If a value does not fit, the error has the code `E_JSON` and says where, as in `at /items/1/title`.
- A request to a server that `grants` does not list fails with the code `E_NETWORK`.
- On a Mac, an iPhone and Android, plain HTTP reaches only the device itself and its local network, whatever you grant. Use HTTPS for any other server.
- To reach one device on the local network, grant its address, as in `net.fetch http://[fd00::7]:1400`, and use the same address in the URL. On Android, a grant for plain HTTP must name the IP address, also for a server on the device itself: `127.0.0.1` and not `localhost`.
- To reach any device on the local network, grant `net.fetch local-network`. The URL then needs a private or link-local IP address, or a name that ends in `.local`. This grant does not cover a server on the device itself. On Android, it also opens plain HTTP for the rest of the app, such as pictures and web views.
- To send plain HTTP to another device from an iPhone, also write the reason that iOS shows the person in `host.ios.localNetworking`. On a Mac, set `host.macos.appTransportSecurity.allowsLocalNetworking` to `true`.
- On a Mac, an iPhone and Android, a request ends when its server is silent for 60 seconds. `timeout(duration)` limits the whole request instead, and `no_timeout()` waits for as long as it takes. On the web, Exact sets no time limit unless you write `timeout(duration)`.

### Do several things at once

While one function waits for a reply, the others go on. One function can also wait for several things together, and Exact does not limit how many:

```rust
use exact_app::{http, join, join_all, spawn};

// Two different things:
let (user, orders) = join!(load_user(), load_orders());

// Any number of the same thing, with the results in the same order:
let replies = join_all(ids.iter().map(|id| http::get(format!("{API}/items/{id}")).send())).await;

// Work that goes on after this function has answered:
spawn(async {
    let _ = http::post(LOG).body("opened").send().await;
});
```

All requests share the system's connections. A server with HTTP/2 answers any number of them on one connection. On native hosts, Exact imposes no artificial per-host connection cap, so hundreds of long-lived HTTP/1.1 streams stay open without stalling unrelated requests to the same host. Work that you `spawn` ends when the app closes or the person signs out.

### Stream replies, stream uploads, and transfer files

Call `.open().await?` instead of `.send().await?` to receive the status and headers as soon as they arrive and pull the response body chunk by chunk with backpressure:

```rust
use exact_app::http;

let mut resp = http::get(STREAM_URL).open().await?;
let content_type = resp.header("content-type").map(str::to_owned);
while let Some(chunk) = resp.chunk().await? {
    process(&chunk);
}
```

- **Streaming uploads:** `let (tx, body) = http::body_channel();` returns a sender and a stream. Pass the stream to the request with `.body_stream(body)`. In a separate task started with `spawn`, push each chunk with `tx.send(chunk).await` and finish with `tx.close()`. If you know the size in bytes, use `http::body_channel_len(total)` instead.
  - `tx.send` waits until the request is opened and the host asks for more bytes, so awaiting it before the request's own `.send()` or `.open()` never finishes.
  - On macOS, iOS and Linux, your code can read the response while the upload is still running, if the server answers that early. On Android this holds for HTTPS and for uploads of unknown length when `HttpEngine` is available.
  - On Windows, on the web and for other streaming uploads on Android, the upload finishes before the response arrives. On the web, a streaming upload also needs HTTP/2 or HTTP/3.
- **Direct file uploads and downloads** use `.body_file(path)`, `.body_file_range(path, offset, len)`, and `.save_to_file(path).await?`. Bytes travel between storage and the network without passing through the library. A download replaces its destination atomically on a 2xx reply. Other replies leave it untouched. On the web, downloads go to `files::private` (OPFS). Upload from a relative private path or a picked file's `blob:` URL.
- **Foreground progress:** attach `.on_progress(|p| ...)` on `send()`, `open()`, or `save_to_file()` to receive `http::Progress { upload, bytes_done, bytes_total }` samples as request bytes go out and response bytes arrive.
- **Structured errors:** `http::Error::kind()` classifies failures across every host (`Timeout`, `NoConnection`, `NameNotFound`, `Tls`, `RefusedByGrant`, `Cancelled`, `HttpStatus`, `InvalidInput`, `Protocol`, `Other`, `Unsent`).
- **Background transfers** on native hosts can continue while the app is suspended. Use `http::background_download(url, dest).id(id).start()`, `http::background_upload(url, src).id(id).start()`, `http::background_transfers()`, `http::background_transfer(id)`, `http::cancel_background_transfer(id)`, `http::forget_background_transfer(id)`, and `http::transfer_events()`.
  - **Host daemons:** Apple uses `URLSessionConfiguration.background` (`nsurlsessiond`) wired into `application(_:handleEventsForBackgroundURLSession:completionHandler:)` so finished transfers collect results and wake `onBackgroundTransfer` if exported; Android uses `JobScheduler` (`LibraryTransferService`) resuming interrupted downloads with `Range` and `If-Range`, and supporting `.user_initiated(title)` for API 34+ [user-initiated data transfer jobs](https://developer.android.com/develop/background-work/background-tasks/uidt) with a notification (chosen over `DownloadManager` because `JobScheduler` supports both downloads and uploads into app-private storage, arbitrary headers, upload replies, and per-hop grant checks); Linux and Windows persist journals and resume downloads when the app runs again.
  - Native foreground requests and Android/desktop background transfers check `net.fetch` grants and strip cross-origin credentials on every redirect hop. Apple background `URLSession` transfers follow redirects inside `nsurlsessiond` while the app is suspended, so grant checks apply only to the initial request URL on Apple background transfers.
  - **At-least-once uploads:** if the app or device terminates after the server receives a background upload and before the host persists the reply, the system daemon or journal may send the upload again. Attach an `Idempotency-Key` header on background uploads so the server deduplicates retries.
  - **Uniqueness, replies, and retention:** starting a transfer with an `id` that is already queued or running fails with `E_ALREADY_RUNNING`. Non-2xx downloads fail without modifying the destination file. Upload replies (status, headers, and body up to 4 MiB) persist across relaunch. Call `forget_background_transfer(id)` to delete a finished record; finished records older than 7 days or beyond 256 are pruned automatically, and any record marked running without a live system task becomes `Failed`.

### Allow web pages

On the web, the browser sends the request, so your server must [allow the page's origin](https://developer.mozilla.org/en-US/docs/Web/HTTP/Guides/CORS). These rules apply to compiled sources in a browser.

- For a picked file, return `path: URL.createObjectURL(file)` from `pickFiles`. Revoke the URL when you finish using it. A script calling a compiled source may also pass a `File` as the path argument. For a file system handle use `await handle.getFile()`. Exact releases the temporary URL when that call or stream ends.
- `http::background_upload(url, path).start().await?` waits for the reply. The upload and its status record last only for the current page session. Use `.save_to_file()` for downloads.
- File uploads can follow redirects within the page's origin if `net.fetch` also allows GET there. A 307 or 308 resends the same bytes. For other requests use the final URL.
- To read only from the browser's cache, set `Cache-Control` to `only-if-cached` on a same-origin GET. A miss sends no request to the server.
- `.send()` collects the reply in memory. To process a large reply a chunk at a time, use `.open().await?` and `.chunk().await?`.
- The web refuses `net.fetch local-network` in an app with `app.rs`. List the origin of each server under `grants` instead.

## WebSockets

Declare each WebSocket origin under `grants` in `app.json` (`"net.websocket wss://chat.example.com"`). Sockets belong to the library opening rather than to one call, close automatically when the person signs out or the app reloads, and have no fixed limit on their number on native hosts. An incoming message has no fixed size limit there either, except 64 MiB on Android:

```rust
use exact_app::socket::{self, Message};

let sock = socket::connect("wss://chat.example.com/live")
    .header("X-Client", "exact")
    .protocol("chat.v1")
    .await?;
let (tx, rx) = sock.split();
tx.send_text("hello").await?;
while let Some(msg) = rx.recv().await? {
    match msg {
        Message::Text(text) => handle_text(text),
        Message::Binary(bytes) => handle_bytes(bytes),
        Message::Ping(_) | Message::Pong(_) => {}
    }
}
tx.close(1000, "done").await?;
```

- **Backpressure and ordered close.** Each `rx.recv().await?` returns one message. On native hosts, the first call that finds the queue empty asks for a read. Exact delivers all complete messages from that read together, even when there is only one. It waits for the reader to drain them and ask again before reading more. You receive queued messages in order before the peer’s close frame. `close(code, reason)` flushes queued outbound frames, sends an [RFC 6455](https://datatracker.ietf.org/doc/html/rfc6455) close frame, waits for the peer's close frame, and reports the peer's code, reason, and `clean: true` only when that handshake completes.
- **Refused handshakes and error kinds:** when a server refuses the upgrade (such as `401` or `503`), `socket::Error` carries `ErrorKind::HttpStatus`, `.status()`, and `.headers()` / `.header(name)` alongside the shared network `ErrorKind` variants.
- **Browser limits on the web:** browser WebSockets refuse custom handshake headers (pass credentials via subprotocols, cookies, or query parameters), handle ping/pong frames internally without exposing application pings, and ignore `net.websocket local-network`.

### Keep chat connected

See `apps/chat-rust` for a complete client with a Contract and an `app.rs`. Run its local server from the repository root with `cargo run -p exact-library-session --features sockets --example chat_server`. Leave standard input open. Sign in with the demo values and search for `cobalt-harbor` to find message 42,000.

The session owns the socket so that typing in the search field cannot restart it. On return to the foreground the app reads any messages saved by the background handler, even while offline. When it reconnects it asks for messages after the last uninterrupted sequence. A later live message never hides a gap. The app saves a client ID before it sends a message and uses that same ID to look up the receipt after a lost reply.

Use **Load older** to expand the 50-row window. Under **More**, choose **Receive picture** to save the demo image, then **Send file** to send its file ranges and see progress. **Pick picture** opens the system picker.

To receive alerts, choose **More** and then **Alerts**. The press lets the host request notification permission before a live message arrives. **Background** requests a refresh where the system supports it. The system decides when to run the handler.

Type `hold` in the server terminal before sending to see the pending row, then `release`. Try `drop` to lose a reply after the server saves the message, `repeat` for repeated frames, or `flap` for successive disconnects. Type `quit` to stop the server.

The demo uses loopback. For an Android emulator, run `adb -s <serial> reverse tcp:18442 tcp:18442` first. A Mac build without the Keychain entitlement asks for sign-in on each launch. Use HTTPS and WSS for a remote service. On the web the app keeps the token in memory, sends it in the first socket frame and asks you to sign in again on reload.

The release comparison in `app-library/chat-bench` prints a `PHONE` line per operation. Its README describes the file layout, socket traffic, first-frame estimate and upload receipt.

## TCP, UDP, and your own async runtime

On macOS, iOS, Android, Linux, and Windows, `app.rs` can open raw TCP and UDP clients and servers through `std::net` or an async runtime such as `tokio` in `Cargo.toml`, bridging results into turns with `exact_app::blocking`, `exact_app::channel`, `wake`, and `exact_app::life()` to close or reopen sockets across background transitions. Raw TCP and UDP sockets are refused on the web.

In `app.test.contract`, `answer fetch` can give a reply in `parts`, and `answer socket` plays the server of a WebSocket. Each `at` is a time in milliseconds, counted from the start of the reply or from the opening of the socket. In this test, `load` and `connect` are buttons that call `app.rs`, and `reply` is a text that shows the whole streamed reply:

```contract-test
answer fetch "https://api.example.com/stream" with 200 parts [at 0 "one-", at 50 "two"]
answer socket "wss://chat.example.com/live" with [at 0 "hi"] close 1000 at 500

test "The app reads the stream and says hello":
  tap "load"
  clock +50
  expect text "reply" == "one-two"
  tap "connect"
  expect sent "wss://chat.example.com/live" == "hello"
```

`clock +50` delivers the part that is due at 50. If a separate call reads that part, put the `clock` step before the `tap` that starts the call. `expect sent` checks the last message that the app sent to an address with this prefix.

See [Answer a request from compiled app code](testing.md#answer-a-request-from-compiled-app-code) for the other request steps, and [Answer a WebSocket from TypeScript](testing.md#answer-a-websocket-from-typescript) for the other forms of `answer socket` and `expect sent`.

## Timers, clock and randomness

Any number of timers can run at once without rounding or a shared slow tick:

```rust
use exact_app::{interval, now, now_ms, random_array, random_bytes, sleep, timeout, Instant};
use std::time::Duration;

let start = Instant::now();
sleep(Duration::from_millis(50)).await;
let elapsed = start.elapsed();

let mut ticks = interval(Duration::from_millis(250));
let _ = ticks.tick().await;

let reply = timeout(Duration::from_secs(5), load_data()).await?;
let timestamp_ms = now_ms();
let wall = now();
let nonce: [u8; 32] = random_array();
let token = random_bytes(16);
```

- On macOS, iOS, and Apple Watch, Exact arms `kqueue` (`EVFILT_TIMER`, `NOTE_NSECONDS | NOTE_CRITICAL`). On Linux and Android, it uses `timerfd_create(CLOCK_MONOTONIC)` (with `PR_SET_TIMERSLACK` set to 1 ns on Linux). On Windows, it uses high-resolution waitable timers (`CreateWaitableTimerExW` with `CREATE_WAITABLE_TIMER_HIGH_RESOLUTION`). On the web, it uses the browser's timers.
- `sleep`, `interval`, `timeout`, `now`, `now_ms` and `Instant` follow `clock +N` in both `exact test` and `exact test web`.
- These clocks stand still while your code runs and move on at an `.await` that waits. `start.elapsed()` after a loop is 0 ms. To time work, keep `performanceNow()` in a Contract `state` when you start the call and subtract it when the answer arrives, or use `std::time::Instant` in an app without a web build.
- `random_bytes` and `random_array` draw from the system's secure random source (and from a deterministic seed in `exact test`).

## Follow the app's life

Subscribe to `exact_app::life()` to hear foreground, background, memory-warning and task-expiration transitions, or read `life::state()` directly:

```rust
use exact_app::{life, spawn};

spawn(async {
    let mut events = exact_app::life();
    while let Some(event) = events.next().await {
        match event {
            life::Event::Background => flush_state().await,
            life::Event::Foreground => refresh().await,
            life::Event::MemoryWarning => clear_caches(),
            life::Event::TaskExpiring(id) => stop_work(id),
        }
    }
});
```

How long code can run after the app leaves the foreground depends on the host:

| Host | After backgrounding | Asking for brief finish time (`life::begin_background_task`) |
| --- | --- | --- |
| iOS | The system suspends the process within a few seconds unless a finish task is active | Calls [`UIApplication.beginBackgroundTask`](https://developer.apple.com/documentation/uikit/uiapplication/beginbackgroundtask(withname:expirationhandler:)), granting roughly 30 seconds; delivers `Event::TaskExpiring(id)` before suspension. Drop or call `task.end()` as soon as work finishes |
| Apple Watch | `WKApplicationDelegate` delivers foreground and background transitions alongside memory-pressure notifications | Calls [`ProcessInfo.performExpiringActivity`](https://developer.apple.com/documentation/foundation/processinfo/1617030-performexpiringactivity) and delivers `Event::TaskExpiring(id)` if watchOS asks the activity to finish early |
| macOS | The process continues running, though App Nap can throttle or terminate idle processes | Calls [`ProcessInfo.beginActivity`](https://developer.apple.com/documentation/foundation/processinfo/beginactivity(options:reason:)) to keep work running until `task.end()` |
| Linux | Tracks GTK window activation/visibility and listens to systemd `logind` `PrepareForSleep` on D-Bus before suspend and after resume | Holds a `logind` `Inhibit` delay lock (`sleep`, `delay`) until `task.end()` so suspend pauses briefly for cleanup |
| Windows | Tracks window state and listens to `WM_POWERBROADCAST` / `WM_WTSSESSION_CHANGE` on a hidden `HWND_MESSAGE` window | Calls [`PowerCreateRequest`](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-powercreaterequest) (`PowerRequestExecutionRequired`) until `task.end()` |
| Android 12+ | No silent equivalent to `beginBackgroundTask` exists | Refused with `E_UNSUPPORTED`. Schedule deferred work through `exact_app::background` (`JobScheduler`) or use a foreground service for user-visible work |
| Web | Fires `Background` and `Foreground` from `visibilitychange` and `pagehide`; tabs are throttled or discarded when hidden | Refused with `E_UNSUPPORTED` |

## Keep secrets and hardware keys

Declare each secret or key name under `grants` in `app.json` (`"secret.keep api.token"`). Native stores enforce no 64 KiB cap; store whatever size the system keychain or keystore accepts.

```rust
use exact_app::secrets::{self, keys, Accessible, UnlockPolicy};

let opts = secrets::Options::new()
    .accessible(Accessible::WhenPasscodeSetThisDeviceOnly)
    .unlock(UnlockPolicy::UserPresence)
    .prompt("Confirm your identity to read your token")
    .access_group("TEAMID.com.example.shared");

secrets::write_with("api.token", b"opaque-bytes", &opts).await?;
let token = secrets::read_with("api.token", &opts).await?;
secrets::delete_with("api.token", &opts).await?;
```

- **Accessibility (`Accessible`):** `AfterFirstUnlockThisDeviceOnly` (default), `AfterFirstUnlock`, `WhenUnlockedThisDeviceOnly`, `WhenUnlocked`, `WhenPasscodeSetThisDeviceOnly`.
- **Unlock policy (`UnlockPolicy`):** `None`, `UserPresence`, `BiometryAny`, `BiometryCurrentSet`, `DevicePasscode`, paired with custom `prompt` words (`LAContext.localizedReason` on Apple, `BiometricPrompt` on Android, Windows Hello `UserConsentVerifier` on Windows). On iOS, biometric unlock policies require `apple.permissions.NSFaceIDUsageDescription` in `app.json`, and `.access_group(...)` requires `host.ios.keychainGroups`; `exact check` names any missing grant or setting before a build starts.
- **Per-host backing stores:**
  - **macOS, iOS, and Apple Watch:** Apple Keychain and Secure Enclave (`P-256` ECDSA-SHA256 `sign`, ECIES `decrypt`, ECDH `agree`).
  - **Android:** Android Keystore (StrongBox when present, otherwise TEE; `sign` and ECDH `agree` on API 31+, biometry-only ECDH on API 36.1+; `decrypt` returns `E_UNSUPPORTED`).
  - **Linux:** Secret Service (`org.freedesktop.secrets`) via the shared `libsecret` client (`exact-secrets`) scoped by `(app.id, dev)`. Locked default keyrings prompt interactively to unlock (cancellable with the call); per-item `UnlockPolicy` other than `None` is refused with `E_UNSUPPORTED` because Secret Service does not enforce per-item presence policies. If no Secret Service daemon is running, calls fail with an error naming `org.freedesktop.secrets` and write nothing to plain files. Hardware keys use TPM 2.0 via `tss2` when `/dev/tpmrm0` is accessible to the user, or return `E_UNSUPPORTED` explaining why.
  - **Windows:** Credential Manager for secrets up to 2,560 bytes and user-scoped DPAPI (`CryptProtectData`) for any size (including headless/service sessions without a Credential Manager logon session, never writing plaintext), scoped by `(app.id, dev)`. Hardware keys run inside the Windows Platform Crypto Provider TPM 2.0 (`tbs.dll`, supporting `sign`, `agree`, and `decrypt` on a non-exportable P-256 TPM key stored atomically in one file). Both secrets and keys persist their `UnlockPolicy` and enforce the stricter of the stored and caller policies on every read, write, use, or delete via Windows Hello (`IUserConsentVerifierInterop::RequestVerificationForWindowAsync` attached to the app's window when open, with no artificial timeout).
- **Other key types:** `exact_app::secrets::keys` offers only P-256, the curve common to Apple Secure Enclave, Android StrongBox/TEE, and TPM 2.0. For RSA, Ed25519, or other platform key types, call the host API directly from `app.rs`:

```rust
// Apple (Security.framework): SecKeyCreateRandomKey(attrs_dict, &mut cf_err)
// Android (JNI via exact_app): KeyPairGenerator.getInstance("RSA", "AndroidKeyStore").generateKeyPair()
```
- **Web:** Refused at build time because browsers have no OS keychain or secure hardware key API.
- **Tests:** `exact test` uses an isolated per-test store bridged with `stored secret`, `expect stored secret ... none`, and `fail secret`, plus in-memory P-256 hardware keys that persist across `reload`.

## Read and write files

On macOS, iOS, Apple Watch, Android, Linux, and Windows, use Rust's own `std::fs` directly for reading, writing, seeking and memory-mapping. Exact supplies what native code cannot discover on its own:

```rust
use exact_app::{blocking, files};

let dirs = files::dirs().await?;
let path = dirs.data.join("cache.bin");
let bytes = blocking(move || std::fs::read(&path)).await??;

let banner = files::asset_string("welcome.txt").await?;

let mut watcher = files::watch(&dirs.data, false).await?;
while let Some(change) = watcher.next().await {
    handle_change(change);
}
```

- **`files::dirs()`** returns `data`, `caches`, `temp`, optional App Group `shared` (for Apple extensions and widgets; requires `host.ios.appGroups` on iOS or `host.macos.appGroups` on macOS, checked by `exact check`), and bundled read-only `assets`. On Linux, folders follow the XDG Base Directory Specification (`XDG_DATA_HOME`, `XDG_CACHE_HOME`); on Windows, they use Known Folders (`FOLDERID_LocalAppData`). In `exact test`, each test gets its own isolated temporary folder that survives `reload` and is removed when the test ends.
- **`files::pick` and `files::open_picked`** open user-chosen files or folders through security-scoped URL bookmarks on macOS/iOS, Storage Access Framework (`takePersistableUriPermission` + detached POSIX file descriptor) on Android, `xdg-desktop-portal` file chooser + `org.freedesktop.portal.Documents` persistent document grants on Linux, and native file/folder pickers with persistent bookmarks on Windows, returning a `PickedHandle` whose `path` or `fd` native code opens across launches. Apple Watch has no document picker and returns `E_UNSUPPORTED`.
- **`files::asset` and `files::asset_string`** read bundled files under `assets/`.
- **`files::watch(path, recursive)`** delivers OS file-change events (`FSEvents` on macOS, `kqueue` on iOS and Apple Watch, shared per-session `inotify` on Linux and Android with no Exact watch cap, and `ReadDirectoryChangesW` on Windows).
- **`exact_app::blocking(closure).await`** runs blocking I/O or CPU work on a worker pool on native hosts and wakes the turn when done.
- **`files::private`** (`read`, `write`, `remove`, `list`) works identically on native hosts (`dirs.data/private`) and on the web (backed by the browser's Origin Private File System, `navigator.storage.getDirectory()`).

## Run work in the background

Declare `"background.sync"` in `grants` and list each task in `background_tasks` of `app.json` (each `handler` is a zero-argument Contract app source returning `unit`, `bool`, or `string`):

```json app.json
{
  "grants": ["background.sync"],
  "background_tasks": [
    { "id": "sync", "kind": "refresh", "handler": "syncNow" },
    { "id": "compact", "kind": "processing", "handler": "compactIndex" }
  ]
}
```

```rust
use exact_app::background::{self, RequestSpec, TaskSpec};
use std::time::Duration;

let avail = background::availability().await?;
background::register(
    "sync",
    &TaskSpec::refresh("syncNow")
        .earliest(Duration::from_secs(15 * 60))
        .requires_network(true),
)
.await?;
background::request("sync", &RequestSpec::default()).await?;
```

- When the system grants a wake, Exact opens the library headlessly without a screen or JavaScript engine, runs the declared source, and cancels it if the system's budget expires.
- **iOS:** uses `BGTaskScheduler` (`BGAppRefreshTask` and `BGProcessingTask`).
- **Apple Watch:** uses `WKApplicationRefreshBackgroundTask` wired through `WKApplicationDelegate.handle(_:)`.
- **Android:** uses `JobScheduler` (`JobService`), enforcing a 15-minute minimum recurring interval.
- **Linux:** installs per-user `systemd` timer and service units under `$XDG_CONFIG_HOME/systemd/user/` using one-to-one dev-isolated names (`exact-app-<encoded-app_id>-<encoded-task_id>` for installed apps and `exact-dev-...` for development runs) with `ConditionFileIsExecutable`, `ConditionACPower=true` when `requires_power` is set, and runtime route checks with `systemd` retry (`RestartForceExitStatus=75`) when `requires_network` is set, launching `<app-exe> --background <source>` headlessly without opening a window (`availability().lifetime == "system-relaunch"`).
- **Windows:** registers Task Scheduler tasks under `\Exact\app\<encoded-app_id>\` (or `\Exact\dev\<encoded-app_id>\` for development runs) that launch `<app-exe> --background <source>` headlessly without opening a window (`availability().lifetime == "system-relaunch"`).
- **macOS:** runs while the app process is running (`availability().lifetime == "while-running"` via `NSBackgroundActivityScheduler`).
- **Web:** refused at build time because browsers do not relaunch closed pages for background code.
- **Removing desktop timers and scheduled tasks:** uninstalling a Linux `.deb` package (`prerm remove`, running `<app-exe> --clean-background` per active user and doing nothing on upgrade) or invoking `<app-exe> --clean-background` stops and removes every timer unit and scheduled task for that app; `exact cache prune` cleans only development schedules and leaves installed apps untouched. To remove them manually, run `<app-exe> --clean-background` (or remove `$XDG_CONFIG_HOME/systemd/user/exact-app-<encoded-app_id>-*.{timer,service}` and run `systemctl --user daemon-reload` on Linux, or `schtasks /Delete` under `\Exact\app\<encoded-app_id>\` on Windows).
- **Checks:** `exact check` refuses missing `"background.sync"` grants and missing `background_tasks` declarations on iOS and Android before a build starts, and `exact setup --check` reports missing host services on Linux (`org.freedesktop.secrets`, `/dev/tpmrm0`, `xdg-desktop-portal`, `systemd --user`) and Windows (TPM 2.0, Windows Hello, Task Scheduler).
- **Tests:** `exact test` opens a fresh headless library instance and invokes the declared source whenever `clock +N` crosses a scheduled task's due time.

## Call device packages

Every operation and event stream of a shipped device package in `modules/packages` — including operations declared with `activation: true` such as clipboard reads, pickers, biometric prompts, and passkeys — is callable concurrently from `app.rs` through the generated `exact_packages` crate. Declare the packages and any required grants in `app.json`; Exact generates bindings only for packages the app uses (zero code for unused packages).

```json app.json
{
  "packages": ["@exact/device", "@exact/location"],
  "grants": ["location.when-in-use"]
}
```

```rust
use exact_app::{join, Error};

let (info, net) = join!(
    exact_packages::device::get_info(),
    exact_packages::device::get_network(),
);
let info = info?;
let net = net?;

let mut changes = exact_packages::device::network_changes();
if let Some(next) = changes.next().await {
    let state = next?;
    let _ = state.connection;
}
// Dropping `changes` unsubscribes on the host.
```

- **One host implementation:** Calls run through the same host providers, permission prompts, grants, and platform refusals as `app.ts`, without linking the JavaScript engine.
- **Activation operations:** On native hosts (iOS, macOS, Android, Linux, Windows), none of the shipped packages have an OS-imposed press requirement, so every operation runs whenever compiled code calls it (sheets and pickers still require a foreground window or Activity). On the web, the browser enforces transient user activation (`navigator.userActivation.isActive`), so `activation: true` operations run inside a press-started action and fail with `USER_ACTIVATION_REQUIRED` otherwise.
- **Tests:** `exact test` and `exact test web` answer package calls and event streams with the same test doubles as `app.ts`.

### Post a reminder with a button

Declare `@exact/notifications` and the `notifications.deliver` grant. Bind
`notificationclick` on the root of the screen to receive the button's `action`.
Tapping the notification itself opens `tap_url`. Use `at` for one date in epoch
milliseconds or `daily` for a local time. The two triggers are mutually exclusive.

```rust
use exact_packages::notifications::{schedule_local, ReminderAction, ScheduleLocalOptions};

schedule_local(ScheduleLocalOptions {
    id: "visitor".into(),
    title: "Visitor".into(),
    daily: Some("08:30".into()),
    tap_url: Some("/".into()),
    actions: Some(vec![ReminderAction {
        action: "open".into(),
        title: "Open".into(),
        ..Default::default()
    }]),
    request_permission: Some(true),
    ..Default::default()
}).await?;
```

The example in `modules/packages/notifications/tests/compiled/app.rs`
runs this call on iOS and Android. Android buttons open the activity with an
immutable intent, so they cannot collect typed replies. The web provider
refuses alarms that must survive the page and buttons without a response handler.

Clipboard writes take `sensitive`, `local_only`, and `expires_in` (milliseconds).
The browser cannot guarantee those restrictions and refuses a protected copy.
macOS refuses an expiry because the pasteboard has no expiration date.

## Use the platform's own handles

For system APIs that no Exact package wraps, `exact_app::platform::main_thread(|platform| ..).await?` runs a closure on the host's real main UI thread and lends borrowed native handles for the duration of that closure. Dropping the returned future before the closure starts cancels it before it runs. In headless or viewless native runs where no window or Activity exists, the closure still runs on the main thread with `None` for window handles, or fails with `E_UNAVAILABLE` if the host has no main-thread dispatcher; a closure never falls back to the library's turn thread in any release build.

| Host | Borrowed handles on `Platform<'_>` |
| --- | --- |
| iOS | `ios_window_scene()` (`UIWindowScene`), `ios_window()` (`UIWindow`), `ios_view_controller()` (`UIViewController`) |
| macOS | `macos_window()` (`NSWindow`) |
| watchOS | `watchos_application()` (`WKApplication`), `watchos_device()` (`WKInterfaceDevice`) |
| Android | `android_application()` (`Application`), `android_activity()` (current `Activity?`), `java_vm()` (`JavaVM`), `class_loader()` (`ClassLoader`) |
| Windows | `windows_hwnd()` (`HWND`) |
| Linux | `linux_gtk_window()` (`GtkWindow`) |
| Web | Refused at runtime with `E_UNSUPPORTED` (browsers have no native UI handles) |

Because `Platform<'_>` carries an invariant closure lifetime, the compiler rejects any attempt to move a handle out of the closure where a screen or Activity could be destroyed. Pair it with `objc2`, `jni`, or `windows` in a sibling `Cargo.toml`, and declare any extra system frameworks, permissions, `Info.plist` keys, or Android manifest entries in `app.json`:

```json app.json
{
  "apple": {
    "permissions": {
      "NSPhotoLibraryAddUsageDescription": "Save shared items."
    }
  },
  "android": {
    "permissions": ["android.permission.VIBRATE"]
  },
  "host": {
    "ios": {
      "frameworks": ["UIKit", "CoreMotion"],
      "infoPlist": { "MyFeatureFlag": "enabled" }
    },
    "android": {
      "metadata": { "com.example.feature": "enabled" }
    }
  }
}
```

```rust
use exact_app::{platform, Error};

let battery: f32 = platform::main_thread(|p| {
    #[cfg(target_os = "ios")]
    {
        use objc2::MainThreadMarker;
        use objc2_ui_kit::UIDevice;
        let mtm = unsafe { MainThreadMarker::new_unchecked() };
        let dev = UIDevice::currentDevice(mtm);
        dev.setBatteryMonitoringEnabled(true);
        let _vc = p.ios_view_controller();
        dev.batteryLevel()
    }
    #[cfg(not(target_os = "ios"))]
    {
        let _ = p.kind();
        -1.0
    }
})
.await?;
```

## Stream values to a screen

A Contract resource can be answered as a live stream from any thread by adding a trailing `Stream<T>` (latest-value) or `EveryStream<T>` (lossless, backpressured) parameter to its `async fn`:

```rust
use exact_app::{Bytes, Error, EveryStream, Stream, Table, TableBuilder};
use exact_types::{Price, Row};

impl App {
    async fn prices(&self, out: Stream<Price>) -> Result<(), Error> {
        let tx = out.clone();
        std::thread::spawn(move || {
            let _ = tx.push(Price { amount: 42.5, currency: "USD".into() });
            tx.close();
        });
        Ok(())
    }

    async fn ticks(&self, out: EveryStream<f64>) -> Result<(), Error> {
        for i in 1..=10 {
            out.send(i as f64).await?;
        }
        out.close();
        Ok(())
    }

    async fn rows(&self, out: Stream<Table<Row>>) -> Result<(), Error> {
        let mut b = TableBuilder::<Row>::new();
        b.push(&Row { id: 1.0, label: "live".into() });
        out.send(b.finish()).await?;
        out.close();
        Ok(())
    }

    async fn raw(&self, out: Stream<Bytes>) -> Result<(), Error> {
        out.send(Bytes::from(&b"opaque payload"[..])).await?;
        out.close();
        Ok(())
    }
}
```

- **`Stream<T>` (`latest-value`):** Never holds the producer back. `out.push(value)` overwrites any undelivered sample in place from any thread. While the window is visible, each host paces commits to its own display frame source (`CADisplayLink` on iOS and macOS, `Choreographer` on Android, GTK's frame clock on Linux, DWM's frame interval on Windows, `requestAnimationFrame` on the web), committing at most once per display frame. When the app or window is hidden or windowless, hosts flush on a coalesced fallback (50 ms native, 100 ms web) so the newest value still arrives without queuing up.
- **`EveryStream<T>` (`every-value`):** Delivers every sample in order immediately, holding the producer back when the bounded credit window fills until the screen drains it. Call `send(..).await` on the library's turn thread (`send_blocking` is for background threads and returns an error if called on the turn thread).
- **Large payloads:** `Stream<Table<Row>>` crosses to Exact by borrowed handle without copying on native hosts (and copies once out of WebAssembly linear memory on the web). `Stream<Bytes>` crosses from the library to the engine by borrowed handle on native hosts and always encodes as standard base64 text into a `string` Contract resource (checked at build time; the form never depends on whether the bytes happen to be valid UTF-8).
- **The end:** Dropping or closing the stream ends it, and the screen keeps the last value. A stream that ends without a value fails its resource.
- **Tests:** A stream may stay open. `exact test` goes on once the stream has shown a value and then sent nothing for 100 ms, or has sent nothing for two seconds after it opened. A value that follows a timer or a reply arrives with it.

## Wake your own resources

Call `exact_app::refresh("sourceName")` to re-run one resource owned by this library, `exact_app::refresh_all()` to re-run every resource it owns, or clone `exact_app::refresher()` (`Send + Sync`) to trigger a refresh from a background thread on every host and the web:

```rust
use exact_app::{refresh, refresh_all, refresher};

refresh("prices");
refresh_all();

let handle = refresher();
std::thread::spawn(move || {
    handle.refresh("prices");
});
```

Requests naming a source owned by another library or by `app.ts` are ignored.

## Report a failure

Return `Err(Error::code("E_EMPTY", "A name is required"))`. Contract reads both parts with `failure(..)`, as in the examples above. `?` turns an error of a request or of JSON into an `Error`.

If the code panics, only `app.rs` stops. The calls that were waiting fail, and the next call starts it again with a new struct. `exact_app::after_failure()` then returns `true`.

If a call had already sent something, its failure has the code `E_UNKNOWN`: the server may have received it. Exact never sends it again by itself. Ask the server before you do.

## Use other crates

Put a `Cargo.toml` with your dependencies beside `app.rs`:

```toml Cargo.toml
[dependencies]
itoa = "1"

[target.'cfg(target_os = "ios")'.dependencies]
objc2 = "0.6"
```

Exact adds the rest, so the file can hold only `[dependencies]` and dependencies for a target. `exact check` and `exact dev` write `Cargo.lock`. Commit it, because a release needs it.

## Use threads and the system

On a Mac, an iPhone, Android, Linux and Windows, `app.rs` is ordinary native code. It can start threads, open sockets and call the system's own libraries. `exact_app::thread(|| ..).await?` runs a closure on another thread and gives you its result, while other calls go on.

`grants` cover what the code asks Exact to do, such as `http::get`. They do not confine what native code or its crates do by themselves, so choose crates as you would for any native app.

On the web, `app.rs` runs on the page's own thread, without threads or sockets. A long calculation holds the page until it ends.

## Call Rust from TypeScript

`app.ts` can call a Rust function directly and get its result at once. Name the function after `direct:`. It takes numbers, booleans, strings, `Rows<'_, T>` or `Table<T>`, and returns a number, a boolean, a record of them, or a `Table<T>` (handed back to `app.ts` as the same zero-copy table handle `exact:table` reads).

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

```rust app.rs
use exact_app::Rows;
use exact_types::{Order, Total};

exact_app::export!(direct: total);

fn total(orders: Rows<'_, Order>, least: f64) -> Total {
    let mut total = Total {
        amount: 0.0,
        orders: 0.0,
    };
    for order in orders {
        if order.price() >= least {
            total.amount += order.price() * order.quantity();
            total.orders += 1.0;
        }
    }
    total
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

The app shows **2 orders, 55**. `table.Order` fills a table once, and Rust reads it in place on each call. To export both kinds from one file, write `exact_app::export!(App: trips, addTrip; total);`.

## Where it runs

| Host | `app.rs` | What you need |
| --- | --- | --- |
| Mac, iPhone, Apple Watch, widgets (iPhone, Apple Watch, Mac), Android, web | Yes | [Rust](https://rust-lang.org/tools/install) and the host's usual Exact tools |
| Linux | Yes | Rust, a C compiler (`cc`), GTK 4 (`libgtk-4-1 >= 4.14`), and `libsoup-3.0-0` when `app.json` grants `net.fetch` (pre-installed on GNOME/GTK desktops and declared automatically in `.deb` packages) |
| Windows | Yes | Rust and Visual Studio's "Desktop development with C++" build tools (MSVC). Standalone `app.rs` builds need no `clang-cl`; combining `app.rs` with `app.ts` also needs `clang-cl` (`CC_x86_64_pc_windows_msvc`) when building a host from source |
| `exact test`, `exact test web` | Yes | Rust (hostless `exact test` builds and runs `app.rs` natively) |

On Linux, requests use a pooled `libsoup-3.0` client (loaded dynamically only when `net.fetch` is granted) with HTTP/2, system certificates and GNOME/environment proxy settings. On Windows, requests use Windows' asynchronous WinHTTP client (linked only when `net.fetch` is granted) with HTTP/2, system certificates and Windows proxy settings.

### Widgets and Apple Watch

A Watch entry can call sources in `app.rs`, `app.c`, `app.cpp`, `app.zig`, `app.lsr`, `app.blood`, `app.swift` or [`app.kt`](kotlin.md#where-it-runs). A `watchos.ts` entry takes over all local calls. The Watch app links the services the compiled code uses. It runs resources, mutations, streams and refreshes in its own session.

To call WatchKit from Swift, use `Platform.mainThread`. The application and device are borrowed for the duration of the closure.

```swift
#if os(watchOS)
  let width = try await Platform.mainThread { handles in
    Double(handles.device!.screenBounds.width)
  }
#endif
```

Declare additional system frameworks in `app.json`, for example `"host": {"watchos": {"frameworks": ["HealthKit", "CoreMotion"]}}`. Supply the entitlements and purpose strings the framework requires. Put an app-owned Swift provider in `modules/<slug>/watchos/`.

See the [Watch package list](../../@main/modules/PACKAGES.md#apple-watch) for the operations available on the Watch. For example, add `@exact/location` to `packages`, grant `geolocation` and supply `NSLocationWhenInUseUsageDescription` in `apple.permissions`. Read the current permission without opening a prompt.

```rust
let permission = exact_packages::location::geolocation_permission().await?;
let state = permission.state.as_str();
```

A shared `app.rs` can read the clipboard on the phone and export a separate greeting for the Watch. If only the compiled code refers to a package operation without a Watch provider, the Watch build warns with the package name and omits the operation. Calling it on the Watch returns `E_UNSUPPORTED`. Naming the same operation in the Watch Contract is a build error.

**Networking on a Watch**

- Use HTTP for ordinary connections. The shared `URLSession` transport supports replies in parts, uploads and file transfers. A [background session](https://developer.apple.com/documentation/watchkit/wkurlsessionrefreshbackgroundtask) can continue while the app is suspended. On a wake, Exact reconnects by session identifier. It completes each task after the session delivers its events and the app finishes processing them, or sooner if watchOS expires the task. Scheduling and delivery depend on the system's budget.
- Schedule [application refresh](https://developer.apple.com/documentation/watchkit/wkapplicationrefreshbackgroundtask) for work that can wait. watchOS chooses the delivery time and can throttle requests. An earliest date is no guarantee of a wake.
- A physical Watch restricts WebSockets and low-level TCP and UDP connections. [Apple TN3135](https://developer.apple.com/documentation/technotes/tn3135-low-level-networking-on-watchos) lists the permitted cases, including active audio streaming, an active CallKit VoIP call and a DeviceDiscoveryUI connection to a tvOS listener. Use Network.framework for low-level connections. Outside the allowed cases the path may be unsatisfied and the system can report `ENETDOWN`. The Watch Simulator allows low-level connections, including BSD sockets, which watchOS does not support on a device.

A WidgetKit extension that calls a compiled refresh source links the app library for its own target.

If the app has a `watchos.ts`, the watch entry takes all its app sources from that file and none from `app.rs`. Widgets on the watch still take their `refresh` sources from `app.rs`. To answer the watch entry from `app.rs`, leave `watchos.ts` out. See [An Apple Watch app](../../@main/contract/reference/APP-JSON.md#an-apple-watch-app).

WidgetKit enforces its own operating-system limits on every widget extension:

- **Reload budget:** WidgetKit caps timeline reloads per widget (typically 40–70 reloads per day under normal use) and ignores further reload requests until the budget replenishes ([Keeping a widget up to date](https://developer.apple.com/documentation/widgetkit/keeping-a-widget-up-to-date)).
- **Execution time and networking:** Timeline reloads run briefly in the background; extensions must complete requests promptly or hand long downloads to background `URLSession` tasks ([Making network requests in a widget extension](https://developer.apple.com/documentation/widgetkit/making-network-requests-in-a-widget-extension)).
- **Extension memory:** Widget extensions have a tight system memory limit (approximately 30 MB on iOS and watchOS); exceeding it terminates the extension ([Creating a widget extension](https://developer.apple.com/documentation/widgetkit/creating-a-widget-extension)).

### Answers fixed at build time

Only `render=build` and `web.url_states` ask Exact to fix an answer on the build machine. All eight compiled languages use the same libraries as `exact test`. A `render=client` route runs its sources in the browser, even with fixed arguments.

Use a source whose answer depends only on its arguments. Exact blocks HTTP, repeats calls to catch changing answers and scans the source for common clock reads such as `SystemTime::now()`. These checks help find mistakes. They cannot prove purity. A dependency that reads the time or a local file could give every visitor the build machine’s answer.

### Combining `app.rs` with other Exact features

`app.rs` works alongside Exact's other features wherever the host supports them:

- **Collections:** Declare `collection` beside `app.rs` on macOS, iOS, Android, Linux, and `exact test`. Rust sources read collection rows and answer mutations that Contract writes back through the engine, without requiring `app.ts`.
- **Canvases and drawings:** Combine `app.rs` with 2D `export_draw!` crates, Rust 3D `worlds`, `surfaces`, `@exact/shader` on the web, and `host.linux.drawing` on Linux.
- **Signed updates:** Use `delivery.json` (and `host.linux.updates` on Linux) beside `app.rs`. Updates replace Contract screens and `app.ts` over the air while keeping the installed compiled library. An installed app refuses an update when the compiled source text, exported types, grants or dependencies differ from those it was built with. A changed comment is enough, so publish updates for an installed version from the commit that version was built from.
- **Background tasks and live activities:** Declare `background_tasks` and live activity `press` handlers answered directly by `app.rs` on iOS without linking a JavaScript engine. Compiled handlers run through the single windowless runner with arguments, reply bytes, the active plan (including delivered updates when `delivery.json` is present), all app services the app uses (timers, secrets, files, and `net.fetch` HTTP), iOS's task budget, and cancellation when `expirationHandler` runs or authorization is lost.
- **Modules:** Combine `app.rs` with native `modules/`, web `modules: ["app-sources"]`, and `host.macos.store` (`store.rs`). Each source belongs to one owner.
- **Data actors:** Use `dataActor` in `app.ts` beside compiled app code (including direct `exact:app` and `exact:table` calls) on macOS, iOS, Linux, the web, and `exact test`. On Android, `app.ts` cannot import `exact:app` or `exact:table` in an app with `dataActor`, so remove the import or `dataActor`. In an [account app](sign-in.md#keep-records-per-account) on iOS or macOS, export a source from the compiled code and call it from Contract instead of importing either module in `app.ts`. The macOS check and build refuse the import (and require `dataActor` for `app.ts`). `exact check ios` accepts it, with or without `dataActor`, but calls through `app.ts` fail in the built app.
- **Build-time web pages:** Mix `render=build` routes backed by pure `app.rs` sources with `render=client` routes backed by impure `app.rs` sources in the same web app. If `app.rs` reads the system clock, write `render=client` on every route that calls one of its sources, `notfound` included.

### Publishing to app stores

- **iOS App Store and App Drop:** `exact build ios --release --profile app-store` (from source or via `toolchain/mobile_worker.py ios` and `--store-input`) and `exact build ios --profile app-drop` link compiled app code into an `.xcarchive` or `.ipa` and preserve its DWARF line-table symbols in `.app.dSYM` and `symbols.zip`.
- **Google Play:** `toolchain/mobile_worker.py android` and `exact build android --release --profile play --store-input ...` package a 16 KiB-aligned `libexact_app_code.so` and unstripped `.dbg` symbol metadata in the `.aab` and `symbols.zip` for every ABI declared in `host.android.abis` (`arm64-v8a`, `armeabi-v7a`).
- **Mac App Store:** `exact build macos --release --profile app-store` statically links compiled app code (no nested `AppCode.dylib`), extracts compiled library DWARF into `.dSYM.zip`, and applies the App Sandbox with `com.apple.security.network.client` only when `net.fetch` is granted (without `network.server`).

### Platform and packaging limits

- Prebuilt host packs (`--host-pack`) on Apple hosts and Android cannot link compiled app code; omit `--host-pack` to build from source (or use an installed toolchain with `android-builder` without `--host-pack` on Android).
- Features a host does not offer at all remain unavailable on that host (for example, collections on Windows, `dataActor` on Windows, its WebSockets and secrets on Android beside compiled code, and 2D `export_draw!` canvases on macOS).
- On Android, `dataActor` needs [a standalone APK built from source](typescript.md#share-typescript-state-across-calls), without a host pack or the Play profile. In that app, `app.ts` and the local files it imports cannot import `exact:app` or `exact:table`.
- `exact dev` cannot run an app on a physical iPhone (use the Simulator, or build for the phone). `exact dev android` runs on macOS or Linux from a source checkout or an installed Exact toolchain that includes `android-builder`.
