# Write app logic in TypeScript

An app's `app.ts` holds functions that Contract calls by name, for work that is easier to write in TypeScript than in Contract, such as parsing, formatting, checking input and calculating. The web runs `app.ts` as JavaScript modules in the browser. Native hosts compile it to bytecode and run it in ibex, Exact's JavaScript engine, and `exact test` uses ibex for ordinary sources.

To write such functions in a compiled language instead, or beside `app.ts`, see [Compiled app code](compiled-app-code.md) (covering [`app.rs`](rust.md), [`app.c`](c.md), [`app.swift`](swift.md), [`app.kt`](kotlin.md), and more).

By default, a function in `app.ts` computes its answer from its arguments or awaits an operation from an [app-owned module](../../@main/modules/AUTHORING.md). For a network request, declare a `source` in Contract (see [Data on the web](../../@main/web/DATA.md)).

This guide covers that default and [session state](#share-typescript-state-across-calls). For browser APIs, shared module state or dynamic imports on the web, see [Trusted browser sources](../../@main/web/DATA.md#trusted-browser-sources). With `"modules": ["app-sources"]` in `app.json` and no `modules/web` directory, the web build uses the TypeScript tools to bundle `app.ts` with the page's full privileges.

## Export a function

In this example, a resource summarizes a title as you type. The **Save** button validates the title and reports an error if it's empty. To keep the title between launches, see [Keep data on the device](data.md).

Create `app.json`, `app.contract`, `app.ts` and `text.ts` in a new folder called `words`.

```json app.json
{
  "name": "Words",
  "app": { "id": "com.example.words", "name": "Words" }
}
```

```contract app.contract
type Summary = {
  words: number,
  longest: string,
}

type Saved = {
  title: string,
}

component Editor:
  state draft = "Exact runs TypeScript"
  resource summary = summarize(draft) as shape Summary
  mutation saved as shape Saved
  derive saveCode = match failure(saved) { case some(f) => f.code, case none => "" }
  action edit(v: string):
    draft = v
  action save:
    send saved = checkTitle(draft)
  view:
    column gap=8:
      input value=draft input=edit aria-label="Title" testId="draft"
      text `${summary.words} ${summary.words == 1 ? "word" : "words"}, longest: ${summary.longest}` testId="summary"
      button "Save" press=save testId="save"
      if saveCode != "":
        text `Not saved: ${saveCode}` role="status" testId="save-code"
```

```ts app.ts
import { words } from "./text";

export function summarize(text: string): { words: number; longest: string } {
  const list = words(text);
  let longest = "";
  for (const word of list) {
    if (word.length > longest.length) longest = word;
  }
  return { words: list.length, longest };
}

export async function checkTitle(title: string): Promise<{ title: string }> {
  const trimmed = title.trim();
  if (trimmed === "") {
    throw Object.assign(new Error("A title is required"), { code: "E_EMPTY" });
  }
  return { title: trimmed };
}
```

```ts text.ts
export function words(text: string): string[] {
  return text.split(/\s+/).filter(word => word !== "");
}
```

### Read the result in a view

The view reads `summary.words` and `summary.longest` from the record that `summarize` returns.

- If a name doesn't refer to a declared `source`, a built-in or a module operation, Contract calls the `app.ts` export with that name. Here, `summarize(draft)` calls `export function summarize`.
- A resource calls its function again whenever an argument changes, so the summary follows each keystroke.
- An action calls a function with `send`, as a mutation: `send saved = checkTitle(draft)`.
- A keyed resource calls a function once for each key, as in `resource answers = read(id) for id in ids as shape string`, and keeps the answers in the order of `ids`.

### Run the example

After [building the CLI](start.md), run these commands from the checkout. Replace `words` with the folder's path.

```sh
mkdir -p target/site
target/debug/exact --static-web build words --out target/site/words --json > target/site/words.json
bun web/serve/serve.mjs --publication target/site/words
```

The page shows **3 words, longest: TypeScript**. Clear the field and select **Save** to see **Not saved: E_EMPTY**.

To try an edit, open another terminal in `words` and run `exact dev web`, `exact dev ios` or `exact dev android`. In `text.ts`, replace `word !== ""` with `word.length > 4` and save. The initial title now gives **2 words, longest: TypeScript**. Restore the filter before running the tests below.

Keep the command running between saves. The compiler that tracks imports remembers what each module imports. The web bundler and the native file watcher also keep their copies of unchanged modules. They check recently written files again because two quick saves can have the same timestamp. Saving the same text again in this example starts no build.

To run the same functions in ibex, [choose the TypeScript tools](#check-your-code) for the import from `./text`. Add `app.test.contract` to the folder and run `target/debug/exact test words`.

```contract-test app.test.contract
test "summary":
  clock settle
  expect text "summary" == "3 words, longest: TypeScript"

test "empty title":
  type "draft" ""
  tap "save"
  clock settle
  expect text "save-code" == "Not saved: E_EMPTY"
```

## Show a write while it is pending

To update a total on the same tap that sends a write, derive the displayed value in Contract. Suppose each mark adds one to the total and the app sends one mark at a time.

```text
  resource total = loadTotal() as shape number else empty()
  mutation marked as shape bool refreshes total
  derive shownTotal = pending(marked) ? total + 1 : total
```

Display `shownTotal` and set `disabled=pending(marked)` on the button that sends `marked`. When the write succeeds or fails, the view goes back to reading `total`. It can show the previous answer until `loadTotal()` answers the refresh.

Named TypeScript sources receive only the arguments in their Contract calls. There is no automatic `overlay` hook. For a calculation in TypeScript, use a second resource that calls `projectTotal(total, pending(marked))`. The view gets the result when that call answers. If several writes can be outstanding, track the proposed changes in state and pass them explicitly. `pending(marked)` only tells you whether any write is pending.

## Match the types

Contract checks each answer against the type that the resource or mutation names. The function's TypeScript types follow from the Contract types:

| Contract | TypeScript |
| --- | --- |
| `number` | `number` |
| `bool` | `boolean` |
| `string` | `string` |
| A string enum such as `enum<"low", "high">` | A union of its string literals, such as `"low" \| "high"` |
| A record | An object with the same fields |
| A list, `T[]` | An array, `T[]` |
| An option, `T?` | `T \| null` |

A function can return its answer or a promise of it. Contract has no bytes type, so a function cannot return an `ArrayBuffer` or a `Uint8Array`. Without [`app-sources`](#keep-a-client-on-the-web), the web refuses TypeScript `enum` declarations, so use a string literal union for a Contract string enum. A declaration such as `enum Level = Low | High` defines cases and has a different type.

With the TypeScript tools installed (see [Check your code](#check-your-code)), a build also checks each function's signature against the call. A call such as `greet(name)` cannot use an export that requires both `name` and `suffix`.

You can reuse the types from `app.contract` instead of writing the return shapes twice. In the `words` folder, run `contract types app.contract -o app.contract.d.ts` to give your editor the declarations. Then import the types in `app.ts`.

```ts
import type { Result, Summary } from "./app.contract";
```

Use `Summary` as the return type of `summarize` and `Promise<Result<"checkTitle">>` as the return type of `checkTitle`. The import disappears when Exact compiles the script. An editor can also insert `import { Summary } from "./app.contract"` when you use `Summary` only as a type.

Exact checks against the current Contract declarations. If you change a source signature, run the same command again to refresh the editor's copy. `exact check` warns when `app.ts` imports the types and the copy is missing or out of date. With `--strict` it does not, so use `contract types app.contract --check` in a script that must fail on an old copy.

## Return a failure

A function fails by throwing, or by rejecting its promise. The failure's `code` is the error's own `code` property when that is a string of 1 to 64 printable ASCII characters without spaces, as `"E_EMPTY"` is above. Otherwise the code is `"error"`. A `code` that a getter returns does not count.

Read the code with `failure(saved).code`, inside a `match` as in the example.

An answer that does not have the declared type fails the call too. The code is `"shape"`. In ibex the `message` names the place, the declared type and the type found there, as in `rows[1].price: expected a number, got a string`. For a list over its length, it gives both lengths. It never contains a string from the answer. `exact test` prints the `message` as a warning.

## Wait for a promise

An `async` function works on every host. An `async` function can `await` an operation imported from an app-owned `local/<slug>` module (see [Build an app-owned module](../../@main/modules/AUTHORING.md)). On Windows, an `app.ts` that does so cannot import `exact:http`.

Some module operations need the press that sent the mutation, for example to ask for a permission on Android. Call them before the function's first `await`, as in this example for Android, iOS and the web:

```ts
import { getCurrentPosition } from "@exact/location";
import { setItem } from "local/kv-storage";

export async function checkIn(): Promise<string> {
  const place = await getCurrentPosition();
  await setItem({ key: "last-check-in", value: place.status, persistent: true });
  return place.status;
}
```

- **Android, Linux and Windows:** a call has the press only if the function makes it before its first `await`. A call after any `await` has none, and neither has code that runs when the module loads. Outside `dataActor`, calling `fetch` from `exact:http` ends the press too, even if the request fails or the function does not await it. On Android and Linux, the sources that `dataActor` names follow the same rule as the others.
- **iOS and macOS:** a call from `app.ts` never has the press.
- **Web:** the browser decides. A press counts [for a short time](https://developer.mozilla.org/en-US/docs/Web/Security/User_activation), also after an `await`.

On every host, call an operation that presents a screen, such as `pickMedia`, [from a Contract action](../../@main/modules/PACKAGES.md#call-a-package-from-typescript).

On iOS, macOS, Android, Linux, Windows and the web, `app.ts` can also read a module’s stream with `for await`, including one that carries `bytes` (see [Read a stream in `app.ts`](../../@main/modules/AUTHORING.md#read-a-stream-in-appts)). On Android, iOS and macOS you can read the stream alongside a device collection. On iOS leave out `dataActor` when using a device collection. Apple account collections cannot read module streams in `app.ts`. An async generator can [show each value while the loop runs](../../@main/modules/AUTHORING.md#show-each-value-while-the-loop-runs), also [for each row of a list](../../@main/modules/AUTHORING.md#follow-a-stream-in-each-row) and in each open screen. In an Android APK, a macOS app or an iOS app without collections, you can name the generator in `dataActor.sources` to share TypeScript state. Each reader owns its subscription. On Android, a successful `exactSignOut` closes the client’s subscriptions in that window. On iOS and macOS, a change of host login closes them in every window. If your app manages its own login, reset navigation on sign-out in each window.

Listing one source in `dataActor` leaves the other sources independent. This `app.json` puts only the preview in the actor.

```json
{
  "app": { "id": "dev.exact.workspace", "name": "Workspace" },
  "packages": ["local/workspace"],
  "dataActor": { "scope": "session-reset", "sources": ["preview"] }
}
```

Declare the stream in `modules/workspace/module.contract`. The test needs this file and supplies its own frames, so you can run it before writing the provider.

```text
type Frame = { workspace: string, cbor: bytes }
module:
  stream frames(workspace: string): Frame lossless(2)
```

In `app.ts`, the preview stops after one frame. The other reader keeps showing revisions. Here each frame contains a two-byte CBOR integer.

```ts
import { frames } from "local/workspace";

export async function* revision(workspace: string) {
  for await (const { cbor } of frames({ workspace })) {
    yield cbor[1];
  }
}

export async function preview(): Promise<number> {
  for await (const { cbor } of frames({ workspace: "preview" })) {
    return cbor[1];
  }
  return 0;
}
```

In `app.contract`, give each reader its own resource.

```contract
component App:
  resource latest = revision("notes") as shape number else empty()
  resource first = preview() as shape number else empty()
  view:
    column:
      text `Revision ${latest}, preview ${first}` testId="revision"
```

Run `exact test --target android`, `exact test --target ios` or `exact test --target macos` with this in `app.test.contract`. Each subscription gets the same two frames on the test clock. The test supplies the bytes in Base64.

```contract-test
test "Closing the preview leaves the notes reader running":
  answer events "frames" with [at 0 {"workspace":"notes","cbor":"GCk="}, at 10 {"workspace":"notes","cbor":"GCo="}]
  expect text "revision" == "Revision 41, preview 41"
  clock +10
  expect text "revision" == "Revision 42, preview 41"
  expect sent frames times == 2
```

On Android, iOS and macOS, you can add these two resources to a page with a device collection. On iOS, remove `dataActor` from the example manifest and build a standalone app from a source checkout with `exact build ios --sdk simulator`. Run `exact test` without a target while writing the module or to simulate the readers alongside an account partition. With a provider for your platform, run `exact test --target android`, `exact test --target ios` or `exact test --target macos` to check the collection and the import together. Each window opens its own readers. Closing the preview in one window leaves the other window’s subscriptions open.

On Linux, an app whose `app.ts` stands beside its own modules has these limits:

- It cannot read `exactTime()` or `exactViewport()`. Only an app with [`dataActor`](#keep-a-client-on-linux) can import `exact:http` or keep secrets.
- It cannot have a collection, a Contract HTTP source, remote images, clipboard calls or a module that uses the camera.
- An operation in `linux/lib.rs` cannot take or return `bytes`. One [in Rust for every host](../../@main/modules/AUTHORING.md#write-a-provider-in-rust) can.

A [session actor](#share-typescript-state-across-calls) can also await a request from `exact:http`, or a request and the parts of its reply from [`exact:fetch`](#read-a-reply-as-it-arrives). Outside an actor, other promises in ibex must settle from work the call itself does. A promise still waiting at the end of the call fails with the code `"error"`.

## Share TypeScript state across calls

In an [account app](sign-in.md#keep-records-per-account), each window has its own actor. Sources in that window can share module state and await `fetch` from `exact:http` in macOS and iOS builds. The host adds credentials for the issuer origin, shares a token refresh across requests and clears the actor when the login changes. Timers, WebSockets and async iterators work in that actor too. Use [`exact:fetch`](#read-a-reply-as-it-arrives) to read an HTTP response in parts.

The web, Linux, Android, iOS and macOS support this declaration. On iOS, use a standalone direct, App Drop or App Store build. To try the release in Simulator, run `exact build ios --release --sdk simulator`. Release builds on iOS, macOS and Android require secure WebSockets. For the web, run `exact dev web` or `exact build web`, and read [what differs there](#keep-a-client-on-the-web). For Linux, [install one more presenter](#keep-a-client-on-linux), then run `exact dev linux`, or `exact build linux --release` for a package. With the CLI built from source on a Mac with Xcode, use `exact build ios` for the simulator or `exact build macos --release` for a Mac release. On either Apple host, omit `delivery.json`. The app binary fixes which sources share state and whether it includes WebSocket support. For a device, `exact build ios --sdk device --unsigned` produces a bundle that you must sign separately. Installed host packs cannot include the actor.

If your feed comes from compiled code, [export a stream](migrate.md#move-app-logic-and-data) and call it directly from Contract. For example, with `transcript` in `app.rs` and `signedIn` derived from `exactAccount()`, use this resource alongside the actor’s resources.

```text
resource caption = transcript("general") when signedIn as shape string else empty()
```

On iOS and macOS each window reads its own captions. A token refresh keeps the stream open. Changing the login drops pending captions in all windows.

For Android, run `exact dev android` or `exact build android` from a clone of the Exact repository on macOS or Linux, and read [how the client lives there](#keep-a-client-on-android). The APK fixes the source list. Use a standalone APK without a host pack, the Play profile or `delivery.json`. Android supports `dataActor` with a device collection. For an account collection on Android, omit `dataActor`.

An Android actor can keep a client and await `exact:http` for a resource. It can also await the `async` operations that app-owned modules and [standard packages expose to TypeScript on Android](../../@main/modules/PACKAGES.md#call-a-package-from-typescript). For example, with the `storage.files` grant, a source can read a persistent preference with `getItem` from [`local/kv-storage`](../../@main/modules/AUTHORING.md#keep-drafts-and-preferences).

To let `getCurrentPosition()` ask for location permission, call it from a mutation started by a press, [before the first `await`](#wait-for-a-promise). For `@exact/clipboard`, call `readText()` directly from a press in a Contract action. Use `writeText(text=value)` as a Contract statement. Neither clipboard operation is available to TypeScript on Android.

On Android, both the client and an independent page function can [read a module stream](#wait-for-a-promise). Each loop asks for one value at a time. A full lossless queue makes the Rust sender wait while the client can still answer other calls. A navigation reset or a successful `exactSignOut` closes the client’s subscriptions in that window. With `dataActor`, keep `exact:app` and `exact:table` out of `app.ts` and its imports.

Add this field to `app.json` to keep one TypeScript client in memory between calls. List every Contract app source that uses the client. The list takes 1 to 256 distinct names. Export each one from `app.ts`.

```json
{
  "dataActor": { "scope": "session-reset", "sources": ["addNote", "notes"] }
}
```

```ts
const store: string[] = []

export function addNote(text: string): number {
  return store.push(text)
}

export function notes(): string {
  return store.join(", ")
}
```

Both sources use the same `store`. Bind them in Contract with `resource list = notes() as shape string else empty()` and `mutation saved as shape number refreshes list`. After `send saved = addNote("Milk")` in an action, `list` shows the new note. Only the named sources share their module state. Every other source starts fresh on each call.

When a source answers a long list and few rows change, freeze each row and keep the unchanged ones. From its third reply in a row, a frozen row is copied from the last answer instead of being read again. Freeze the objects and arrays inside the row too, and do not use getters.

```ts
type Quote = { id: string; price: number }
let rows: Quote[] = []

export function setPrice(id: string, price: number): number {
  rows = rows.map((row) => (row.id === id ? Object.freeze({ ...row, price }) : row))
  return price
}

export function quotes(): Quote[] {
  return rows
}
```

To share one refresh between callers, name `session` in `dataActor.sources` and keep its promise in the module. Replace the example origin in both the grant and the request. Keep credentials out of the bundle.

```ts
import { fetch } from "exact:http"

export const grants = "net.fetch https://api.example.test"
let refresh: Promise<number> | undefined

async function rotate() {
  const reply = await fetch("https://api.example.test/session", {method: "POST", exactTimeout: 5000})
  return reply.status
}

export function session(): Promise<number> {
  if (!refresh) refresh = rotate().finally(() => { refresh = undefined })
  return refresh
}
```

Together, the sources of an actor can have eight requests out. A ninth `fetch` throws until one of them ends. Each promise settles when its own reply comes, so a later request can finish first.

To read a reply in parts, use [`exact:fetch`](#read-a-reply-as-it-arrives). `exact:http` keeps each reply body in memory as a whole, unless it [saves the body to an app file](#save-a-reply-to-an-app-file). A body that does not fit beside the others is rejected with a `RangeError`, so load large files one after another.

With `exact:http`, use `await fetch(url, {})` for a GET. The options also accept string headers and a text or binary body. The reply contains `status`, lowercase `headers` and the complete `body` as an `ArrayBuffer`.

On iOS, Android, macOS and Linux, a source listed in `dataActor.sources` can give a buffered `exact:http` request an `exactTimeout` of 1 through 30000 whole milliseconds. The five seconds in the example include redirects and reading the reply. If the deadline expires first, the host cancels the request and the promise rejects with `kind` set to `"Timeout"`. Network errors can still end the request sooner. On iOS, Android and Linux a timeout closes the active HTTP/1.1 connection. The same actor can send another request to that server. Two calls with the same limit each get their own deadline, measured from the start of that call.

Omit `exactTimeout` outside the actor, with `exactBodyTo`, and when reading in parts with `exact:fetch`. In `exact test`, a held reply waits for the script to release it. Wall time does not expire it.

The client can answer other calls while it waits. Resetting navigation, closing the session or replacing the code cancels its requests. Losing one caller leaves a shared refresh running. A cancelled write may already have reached the server.

Save anything you need after a restart separately. On Linux, iOS, macOS and Android, an app without a collection can keep a token with [`exact:secrets`](#keep-a-secret). On Linux and macOS, an app with `dataActor` can also keep one beside a [collection](data.md) that stays on the device.

A source that `dataActor` names can call `setTimeout`, `setInterval`, `clearTimeout` and `clearInterval`. Use them to try a request again after a pause or to refresh a token before it expires, here with a `refresh` function of your own:

```ts
let retry: ReturnType<typeof setTimeout> | undefined

export function refreshSoon(): number {
  clearTimeout(retry)
  retry = setTimeout(() => { void refresh() }, 30_000)
  return 30
}
```

The timers keep running after the call returns, and each one runs alone, in order. At most 256 can wait at a time, and the next `setTimeout` throws a `RangeError`. While the app is suspended no timer runs. One that came due runs once when the app returns, and so does an interval that came due several times. All of them end when a reset, a reload or the end of the session discards the client. In a function that `dataActor` does not name, these calls throw a `ReferenceError`.

On Linux, iOS, macOS and Android, a source that `dataActor` names can also open a `WebSocket`. Grant its origin with `net.websocket`:

```ts
export const grants = "net.websocket wss://feed.example.com"

let socket: WebSocket | undefined
let last = ""

export function latest(): string {
  if (!socket || socket.readyState === WebSocket.CLOSED) {
    socket = new WebSocket("wss://feed.example.com/prices", "v1")
    socket.onopen = () => socket?.send(JSON.stringify({ watch: "EUR" }))
    socket.onmessage = ({ data }) => { last = String(data) }
  }
  return last
}
```

A Mac release requires `wss://`. Remove any `net.websocket` grant that allows `ws://`. Give the client its own heartbeat. Send a message the server will answer and reconnect if the reply misses its deadline. After sleep, refresh the list because the connection can look open after the server drops it.

Name `latest` in `dataActor.sources`. The socket is the one of the web, with its events, `readyState`, `bufferedAmount`, `send` and `close`:

- A message is text or an `ArrayBuffer`, never a `Blob`, and takes at most 1 MiB. A longer one from the server ends the connection.
- Each event is one turn, in the order it arrived. For a source like `latest`, ask again to show a new message, for example with a [task](contract-grammar.md#tasks).
- An actor can have eight sockets open. The next `new WebSocket` throws a `RangeError`.
- Without a grant for the origin, the socket fires `error` and `close`, and nothing leaves the device. The `message` of the `error` event names the grant to add.
- Everything that discards the client closes its sockets with code 1000, and no handler runs for what arrives later. The system can close a socket while the app is suspended. Its `close` event then runs when the app returns.

On iOS, macOS, Linux and Android, each connection checks every address returned for the server name, including when you reconnect. If any address falls outside your grants, the socket fires `error` and then `close`. Read `event.message` in `onerror` for the reason. The connection uses a checked address and keeps the server name for TLS and the `Host` header. On iOS and macOS, if a connection stalls or fails, Exact [tries the next address](#what-a-function-can-use). Only the chosen connection sends the upgrade and carries subsequent messages.

If the feed above runs on your local network, grant its private address as well as its name. For a feed that can move between devices on that network, use these two lines in `app.ts` instead of the single grant above.

```ts
export const grants = `net.websocket wss://feed.example.com
net.websocket local-network`
```

Web builds and releases for Android, iOS and macOS refuse `net.websocket local-network`. On the web, remove that line: a page needs a grant only for the origin in the socket's URL. For a native release, replace that line with one `net.websocket wss://` grant for each private address that the name can lead to. Use the same port as in the grant for the name.

In a function that `dataActor` does not name, `new WebSocket` throws a `ReferenceError`. To show a feed without code of your own, [declare the socket](../../@main/contract/reference/docs/recipes/socket-ticket.md) in `app.json`.

**With a host login on iOS or macOS**, the host adds the bearer to the WebSocket handshake when the socket matches the issuer’s host, port and security scheme. For example, an issuer of `https://chat.example.com` matches `wss://chat.example.com`. Another granted origin gets no token. If a message echoes the bearer, the host disconnects before the script sees it. A refresh leaves open sockets alone. A new connection uses the current token. Signing in, signing out or switching accounts ends the actor and all its subscriptions.

On Android, the host does not add a bearer to an actor’s WebSocket handshake, even at the issuer origin. A successful `exactSignOut()` ends the actor and its subscriptions. A cancelled sign-out leaves them running.

To follow a conversation, add `"messages"` to `dataActor.sources` and add these two files. The source in `app.ts` sends the conversation name. The server sends the complete list as a JSON array of strings whenever it changes.

`newest.ts` turns a subscription into an iterator that keeps only the newest value.

```ts newest.ts
/** An iterator over the newest value that `start` pushes. `start` returns how to stop. */
export function newest<T>(
  start: (push: (value: T) => void, fail: (error: Error) => void) => () => void
): AsyncIterator<T> {
  let latest: { value: T } | undefined
  let failure: Error | undefined
  let closed = false
  let wake: (() => void) | undefined
  const stop = start(
    value => { latest = { value }; wake?.() },
    error => { failure = error; wake?.() })
  return {
    async next(): Promise<IteratorResult<T>> {
      while (!closed && !failure && !latest) {
        await new Promise<void>(resolve => { wake = resolve })
      }
      wake = undefined
      if (closed) return { done: true, value: undefined }
      if (failure) throw failure
      const { value } = latest!
      latest = undefined
      return { done: false, value }
    },
    async return() {
      closed = true
      stop()
      wake?.()
      return { done: true, value: undefined }
    }
  }
}
```

```ts feed.ts
import { newest } from "./newest"
export const grants = "net.websocket wss://chat.example.com"

export function messages(channel: string): AsyncIterator<string[]> {
  return newest<string[]>((push, fail) => {
    const socket = new WebSocket("wss://chat.example.com/live")
    socket.onopen = () => socket.send(channel)
    socket.onmessage = ({ data }) => {
      try { push(JSON.parse(String(data))) }
      catch { fail(new Error("Invalid message list")) }
    }
    socket.onclose = () => fail(new Error("Conversation disconnected"))
    return () => socket.close()
  })
}
```

In the root component, read the list while the account is signed in.

```text
resource list = messages("general") when account.state == "signed-in" as shape string[] else empty()
```

**Without a host login, reset navigation on sign-out and every account switch.** Run `nav = reset(nav, path("home"))` with your own route name. Changing only the user ID in state leaves the previous user’s client in memory. A guard can redirect to the login page without resetting navigation. Neither `exact check` nor `exact build` can detect an account change without a reset.

The store, pending writes and subscriptions live only in memory. Save any write that must survive an app restart before sending it. After a timeout, check whether the server committed it before retrying.

Every reset discards the client, even when returning home for another reason. Calls sent in the same action as the reset run on the new client. Push and back keep the client. Each window has its own client. An unguarded reset affects only that window. In an app with route guards, a reset discards the client in every window.

A reset discards pending replies from the old client. Every resource that stays open shows its `else` value and asks the new client again, also one whose answer had arrived or whose iterator had ended. Pending mutations fail without a retry. Calls outside the actor still deliver their replies in the window that resets. In [another native window](sign-in.md#drop-the-answer-to-a-write-at-sign-out), a guarded reset also fails ordinary mutations, including queued sends.

A reset clears the last value of an active iterator even if its `when` condition becomes false in the same action. For a live list, `current(list)` stays false until the new client answers. In a resource declared with `for`, one active iterator makes the reset clear every item and ask for each again.

To avoid asking for the list while signed out, give the resource a `when` condition that becomes false in the same action, as `list` has above.

In a standalone iOS or macOS window, use [`restartSession(path("login"))`](platforms/macos.md#check-the-window-lifetimes) after revoking the account to discard pending replies and replace the Swift providers. Clear any private values already displayed by your app. Closing the session or reloading code also discards the client. A thrown error fails one call. A timeout or memory limit ends the actor and fails all its pending calls.

Run `exact check android`, `exact check linux`, `exact check ios` or `exact check macos` first. For the unsigned device build, run `exact check ios --sdk device --unsigned`. Add `--release` to check release eligibility. [Test the client](testing.md#test-a-session-actor) with `exact test`, then exercise it in the built app. `exact open`, `exact verify`, shared development hosts, Canvas products and Windows refuse this declaration.

A public `render=build` route can share an app with a `render=client` feed that uses the actor. Keep the feed request in the client screen. The build checks the app root, parent screens, layouts and their children, including providers and `else` sources. When you open a top-level page outside the tabs or a `notfound` page, the first tab (or the first route if there are no tabs) also sits on its stack. Keep all app source calls out of these prerendered screens. Even a call to compiled app code can load the shared `app.ts` module and run actor code.

### Keep a client on Linux

An app with `dataActor` opens in a presenter of its own. Install it from the clone, with the development files of libsecret, because the app keeps its secrets in the desktop keyring:

```sh
sudo apt install libsecret-1-dev
cargo install --locked --profile linux --path host/linux --features script-actor --bin exact-linux-script-actor
```

An app that also has a [collection](data.md) opens in this presenter instead:

```sh
cargo install --locked --profile linux --path host/linux --features origin,script-actor --bin exact-linux-origin-script-actor
```

Add `wall-clock` or another [presenter feature](platforms/linux.md#install-the-tools) to `--features` if the app needs it. Apps without `dataActor` use neither presenter. An app with [compiled app code](compiled-app-code.md) or a package that runs Rust on Linux, such as `local/<slug>`, `@exact/clipboard` or `@exact/notifications`, needs neither, because `exact build linux` compiles its window.

This app follows prices over a WebSocket and keeps a login token. Replace the two example addresses with your server.

```json app.json
{
  "app": { "id": "com.example.prices", "name": "Prices" },
  "dataActor": { "scope": "session-reset", "sources": ["price", "signIn", "signOut"] }
}
```

```ts app.ts
import { fetch } from "exact:http"
import { read, remove, write } from "exact:secrets"

export const grants = `net.fetch https://feed.example.com
net.websocket wss://feed.example.com
secret.keep feed.token`

let latest = "Waiting for a price"
let wake: (() => void) | undefined
let socket: WebSocket | undefined

async function connect() {
  const token = await read("feed.token")
  if (!token || socket) return
  socket = new WebSocket("wss://feed.example.com/prices")
  socket.onopen = () => socket?.send(token)
  socket.onmessage = ({ data }) => { latest = String(data); wake?.() }
  socket.onclose = () => { socket = undefined; setTimeout(() => { void connect() }, 5_000) }
}

export async function* price(): AsyncGenerator<string> {
  await connect()
  while (true) {
    yield latest
    await new Promise<void>((resolve) => { wake = resolve })
  }
}

export async function signIn(code: string): Promise<boolean> {
  const reply = await fetch("https://feed.example.com/session", { method: "POST", body: code })
  if (reply.status !== 200) return false
  await write("feed.token", new TextDecoder().decode(reply.body))
  await connect()
  return true
}

export async function signOut(): Promise<boolean> {
  await remove("feed.token")
  return true
}
```

```contract app.contract
routes nav:
  home "/"

component App:
  state code = ""
  resource line = price() as shape string else empty()
  mutation entered as shape bool
  mutation left as shape bool then finish
  action enter:
    send entered = signIn(code)
  action leave:
    send left = signOut()
  action finish:
    nav = reset(nav, path("home"))
  view:
    column(gap=8):
      text line
      input bind=code aria-label="Code" type="password"
      button "Sign in" press=enter
      button "Sign out" press=leave
```

After a restart, the app reads the token from the keyring and connects again. The reset after `signOut` closes the socket and discards the module, so the next person starts with a new client.

With this `app.contract` instead, the app also saves prices in a collection on the device:

```contract
routes nav:
  home "/"

type Mark = { id: string, price: string }
collection marks: Mark key id origin:
  order (id)

component App:
  state code = ""
  resource line = price() as shape string else empty()
  mutation entered as shape bool
  mutation left as shape bool then finish
  action keep:
    write marks.add(Mark(price=line))
  action enter:
    send entered = signIn(code)
  action leave:
    send left = signOut()
  action finish:
    nav = reset(nav, path("home"))
  view:
    column(gap=8):
      text line
      button "Keep this price" press=keep
      list virtualized=true height=200 estimated-item-height=24:
        for mark in marks:
          text mark.price height=24
      input bind=code aria-label="Code" type="password"
      button "Sign in" press=enter
      button "Sign out" press=leave
```

A new price can arrive while a row is saved, and the saved rows stay after a reset. Test such an app with `exact test --target linux`.

A request can have a time limit beside the collection. Here `dataActor.sources` names `quote`, and the app saves each price that arrives within five seconds:

```ts
import { fetch } from "exact:http"

export const grants = "net.fetch https://api.example.com"

export async function quote(): Promise<string> {
  const reply = await fetch("https://api.example.com/quote", { exactTimeout: 5000 })
  return new TextDecoder().decode(reply.body)
}
```

```contract
routes nav:
  home "/"

type Mark = { id: string, price: string }
collection marks: Mark key id origin:
  order (id)

component App:
  mutation got as shape string then keep
  action ask:
    send got = quote()
  action keep:
    write marks.add(Mark(price=got ?? ""))
  view:
    column(gap=8):
      button "Save the price" press=ask
      text match failure(got) { case some(e) => "No price arrived", case none => "" }
      list virtualized=true height=200 estimated-item-height=24:
        for mark in marks:
          text mark.price height=24
```

If the limit passes first, `quote` fails and `keep` does not run, so a late reply adds no row. A reset while the request is out does the same. Rows saved in the meantime stay, also after a restart.

An app that has no collection can use [drag and drop](interactions.md#drag-and-drop) instead. Install its presenter with `transfers`:

```sh
cargo install --locked --profile linux --path host/linux --features script-actor,transfers --bin exact-linux-script-actor
```

With this `app.contract`, a person drags the live price to a box that keeps it:

```contract
routes nav:
  home "/"

component App:
  state code = ""
  state kept = "nothing yet"
  resource line = price() as shape string else empty()
  mutation entered as shape bool
  mutation left as shape bool then finish
  action keep(e: DragEvent):
    kept = e.items.slice(0, 1).map((item) => item.data).join("")
  action enter:
    send entered = signIn(code)
  action leave:
    send left = signOut()
  action finish:
    kept = "nothing yet"
    nav = reset(nav, path("home"))
  view:
    column(gap=8):
      link href="/" draggable=true dataTransfer=DataTransfer(type="x-exact/price", data=line, effectAllowed="copy"):
        text line
      view padding=16 background-color="-exact-fill" dropAccept="x-exact/price" drop=keep:
        text `Kept: ${kept}`
      input bind=code aria-label="Code" type="password"
      button "Sign in" press=enter
      button "Sign out" press=leave
```

`finish` clears `kept` itself, because a reset keeps the `state` of the root component.

To ship changes to such an app, turn on [signed updates](platforms/linux.md#signed-updates) in `nextLaunch` mode. Its `app.ts` and `app.contract` then change at the next launch, and the client starts in the new code. Install the update presenter with `script-actor`, and with `transfers` if the app has drags:

```sh
cargo install --locked --profile linux --path host/linux --bin exact-linux-updates --features signed-live,signed-network,orientation,script-actor,transfers
```

Add the features of the other window parts that the app uses: `tray` for a status item, `popover-commands` for popovers that an action opens or closes, `custom-sidebar` for a sidebar of your own, and `reader` for an `iframe`. `exact build` names a part that the presenter lacks.

- Each window has its own client. A reset, a reload in `exact dev linux` or closing the window ends it. Requests still out are cancelled, sockets close with code 1000, and late replies are dropped.
- Each `new WebSocket` follows the [address rules of requests](#what-a-function-can-use), with `net.websocket` grants. A granted name that leads to a private address also needs a grant for that address or `net.websocket local-network`. Use `wss://`. Only `exact dev linux` opens `ws://`, and only at a granted `127.0.0.1` or `[::1]`. The `message` of the `error` event names what to change.
- The release package names `libsecret-1-0` as a dependency. On a desktop without a running keyring, `read`, `write` and `remove` fail with the code `SecretUnavailable`. The rest of the client works.
- A device collection, [compiled app code](compiled-app-code.md), and packages work in the same window. Linux refuses a package of your own (`local/<slug>`) beside a collection, with or without a client. The sources that `dataActor` names share the client. Compiled app code answers its own sources, so `dataActor` cannot name one of them. The other sources of `app.ts` start with fresh module state on each call.
- A reset or closing the window also cancels what the client asked of a package. It keeps the rows of a collection, so delete those that belong to a person who signs out.
- `exact check linux` refuses `dataActor` beside `host.linux.drawing` and live activities, because those windows run no `app.ts`. It also refuses a collection of an account and `rust.module`. The message names the one to remove.
- Drag and drop needs an app without `app.rs`, `app.c`, native modules, gestures or animations. Signed updates need `nextLaunch` mode. They work beside `app.rs`, which changes only with a new build.
- An app with a document store (`host.linux.store`) opens in `exact-linux-documents`, or in `exact-linux-documents-motion` if it has gestures or animations. Install the one that your app needs with `--features documents,script-actor`. `dataActor` cannot name a source that the store answers, and the documents stay after a reset. Such an app takes no signed updates.

### Keep a client on Android

Use the [price example for Linux](#keep-a-client-on-linux) without the collection. Set the two server addresses and their grants in `app.ts`. For a standalone APK, run these commands in the app folder.

```sh
exact check android --release
exact build android --release
```

In a release, every socket grant of the actor must permit secure WebSockets only, even a grant the code never uses. `net.websocket wss://feed.example.com` and `net.websocket wss:` both do. The release was run on an Android 10 emulator and not yet on a phone. The token stays in the app's private files under a key of the Android Keystore, so after a restart the app connects again without a new sign-in.

For development with a server on your computer, grant its loopback address, as in `net.fetch http://127.0.0.1:8787` and `net.websocket ws://127.0.0.1:8787`, and forward the port to the device:

```sh
adb reverse tcp:8787 tcp:8787
exact dev android
```

- Rotating the device, going to another app and coming back keep the client and its open sockets. The system can end the process in the background. The next launch then starts a new client.
- Android can cut the network of an app in the background, for example in [Doze](https://developer.android.com/training/monitoring-device-state/doze-standby). The host sends a ping on a socket after 60 seconds of silence. Without a sign of life in the next 60 seconds, the socket fires `error` and `close` with code 1006. Connect again in `onclose`, as the example does. The server may not hear that the old connection ended, so let it drop connections that stay silent.
- A `WebSocket` uses no proxy.
- [Compiled code](compiled-app-code.md) can answer its own sources alongside the actor. Give compiled code its grants in `app.json` and the actor its grants in `app.ts`. The two clients use separate sockets.
- With host sign-in, a successful `exactSignOut()` ends the client in that window. A failed sign-out keeps it. The host owns the sign-in token. It does not remove secrets your code wrote. For an app-managed login, await `remove` before resetting navigation, as in the price example.
- An app with `rust.module` cannot grant the actor `net.websocket` or `secret.keep`. Use a separate compiled source such as `app.rs` for Rust code.

### Keep a client on the web

A page starts the client at the first call to a source that `dataActor` names. Push and back keep it. A reset, a reload and leaving the page end it. Tabs do not share a client. A guarded reset ends the client in every tab. A reset leaves requests already sent in flight. When code that was waiting resumes on an ended client, the page refuses new calls to `fetch`. Call it by its plain name. This check does not cover `globalThis.fetch`, `window.fetch` or `XMLHttpRequest`.

The limits, events and grants of timers and sockets are those above, with these differences:

- When the person leaves the page, its sockets close. If the browser kept the page and shows it again, each open socket fires `error` and `close` with code 1006, so a client that connects again after a drop has one connection.
- A hidden tab keeps its sockets. The browser can delay its timers.
- If `app.json` lists origins under [`host.web.csp.connect-src`](../../@main/contract/reference/APP-JSON.md#add-tags-to-every-page), the `net.websocket` origins join the list.
- The build refuses `net.websocket local-network`, `auth` and `rust.module` beside `dataActor`.

With `dataActor` in the browser, `app.ts` cannot import npm packages or send HTTP requests unless `app.json` has `"modules": ["app-sources"]`. That line gives the module the [privileges of the page](../../@main/web/DATA.md#trusted-browser-sources), with the browser's `fetch`. Then `pickFiles`, `shareFiles`, `saveFile` and the functions that `dataActor` does not name share one other instance until the page reloads. Without that line, each call of a function that `dataActor` does not name gets an instance of its own.

Those instances also run the top level of `app.ts`, but they have no timers and no `WebSocket`: `new WebSocket` or `setTimeout` at the top level makes their functions fail with a `ReferenceError`. If `app.ts` has such functions, open the connection in the first call of a source that `dataActor` names.

On the web, on Linux, in a standalone Android APK built from source, and in a standalone macOS or iOS app, a resource can keep receiving answers from a source in `dataActor.sources`. To try it in an account app, run `exact test` without a target. Return an async iterator directly. Each value must match the resource shape. Exact waits for one value at a time and keeps the last one when the iterator finishes. An empty iterator or a rejected read sets `failure`. Each mutation takes one answer.

A [paginated resource](contract.md#load-more-pages) opens a separate iterator for each loaded page. On Android a source can yield pages from a [module stream](../../@main/modules/AUTHORING.md#read-a-stream-in-appts) inside or outside `dataActor`.

A resource in a [route's screen](#follow-a-list-in-each-screen) has an iterator for each open screen. A resource with `for` has one for each item. When a screen or an item goes away, Exact calls `return()` on its iterator alone.

A mutation ends after the values that the iterators had ready when its source returned, so its `then` action reads the new list.

When the resource leaves the page, its arguments change or navigation resets, Exact calls `return()` even if `next()` is waiting. If the resource stays on screen after a reset, Exact subscribes again on the new client even when the arguments are unchanged. Unsubscribe before the first `await` in `return()`. An async generator waiting for a message can delay its `finally` block until that message arrives.

### Use Convex

`@exact/convex` keeps queries of a [Convex](https://docs.convex.dev/) deployment live on the web, on Linux, in standalone macOS, iOS and Android apps. The package comes with Exact and runs the `convex` package of your app, so install that one:

```sh
bun add convex
```

Set `CONVEX_URL` to your deployment URL before building, and name the functions of `app.ts` in `dataActor`. The setting is public. Keep credentials out of it. Leave `packages` as it is, because it lists what Contract imports. For an app without a web build, omit `"modules"`.

```json
{
  "app": { "id": "com.example.messages", "name": "Messages" },
  "modules": ["app-sources"],
  "env": ["CONVEX_URL"],
  "dataActor": { "scope": "session-reset", "sources": ["messages", "send", "connection"] }
}
```

Here `messages.list` returns an array of strings, and both it and `messages.send` take a channel. The types come from your generated `api`.

```ts app.ts
import { convex } from "@exact/convex"
import { api } from "./convex/_generated/api"

export const grants = `net.websocket wss://happy-animal-123.convex.cloud
clock
crypto.random`

const client = convex(import.meta.env.CONVEX_URL)

export const { connection } = client

export function messages(channel: string) {
  return client.live(api.messages.list, { channel })
}

export async function send(channel: string) {
  await client.mutation(api.messages.send, { channel })
  return "ok"
}
```

In `app.contract`, a change from another window updates `list` without a `refresh`.

```contract app.contract
type Connection = { open: bool, code: number, reason: string }

component App:
  state channel = "general"
  resource list = messages(channel) as shape string[] else empty()
  resource connection = connection() as shape Connection else empty(open=false, code=0, reason="")
  mutation sent as shape string
  action post:
    send sent = send(channel)
  view:
    column:
      if connection.code != 0:
        text `Connecting again. ${connection.reason}` role="status"
      text `Messages: ${list.length}` testId="messages"
      button "Send" press=post testId="send"
      if failed(sent):
        text "Could not send" testId="failure"
```

To exercise this app without a deployment, [answer the client in an app test](testing.md#test-a-convex-deployment). You can write from another client, refuse a write or drop the connection before the reply.

- **`client.live(query, args)` follows a query.** If the resource has another shape than the answer, pass a function that converts it, as in `client.live(api.todos.list, {}, (todos) => todos.map(({ _id, text }) => ({ id: _id, text })))`.
- **`client.mutation(mutation, args)` ends once the lists on screen show the write.** The client sends a write again after a drop, under the same number, so Convex runs it once.
- **`client.query` and `client.action`** ask once.
- **For a long list or a file,** see [Load a Convex list page by page](#load-a-convex-list-page-by-page) and [Send a file to Convex](#send-a-file-to-convex).
- **`client.connection()`** has the state of the connection. After a drop, `code` and `reason` say why it closed, as the server gave them. A lost network has code 1006 and no reason. The lists keep their last answers while the client connects again.

On Linux, Android, iOS and macOS, the client times its retries with the `clock` grant and draws its session ID with `crypto.random`. A function that `dataActor` does not name cannot call the client.

#### Let Exact write the shapes

You can leave out the declaration of `Connection` above. Keep its name in `as shape` and run these commands in the app folder. The check reports the missing declaration and `exact fix` writes it from the types that `app.ts` uses.

```sh
exact check web --json > check.json
exact fix check.json
```

Here is a backend that keeps tasks.

```ts convex/schema.ts
import { defineSchema, defineTable } from "convex/server"
import { v } from "convex/values"

export default defineSchema({
  tasks: defineTable({
    text: v.string(),
    kind: v.union(v.literal("home"), v.literal("work")),
    done: v.boolean(),
    due: v.optional(v.number()),
  }),
})
```

```ts convex/tasks.ts
import { v } from "convex/values"
import { mutation, query } from "./_generated/server"

export const list = query({
  args: {},
  handler: (ctx) => ctx.db.query("tasks").take(50),
})

export const add = mutation({
  args: { task: v.object({ text: v.string(), kind: v.union(v.literal("home"), v.literal("work")) }) },
  handler: async (ctx, { task }) => { await ctx.db.insert("tasks", { ...task, done: false }) },
})
```

In `dataActor.sources`, list `"tasks"` and `"add"`.

```ts app.ts
import { convex } from "@exact/convex"
import type { FunctionArgs } from "convex/server"
import { api } from "./convex/_generated/api"

export const grants = `net.websocket wss://happy-animal-123.convex.cloud
clock
crypto.random`

const client = convex(import.meta.env.CONVEX_URL)

export const tasks = () => client.live(api.tasks.list, {})

export async function add(task: FunctionArgs<typeof api.tasks.add>["task"]) {
  await client.mutation(api.tasks.add, { task })
  return "ok"
}
```

You write the component. `exact fix` adds the two types above it.

```contract app.contract
type Task = {
  _creationTime: number,
  _id: string,
  done: bool,
  due: number? = none,
  kind: enum<"home", "work">,
  text: string,
}

type NewTask = { kind: enum<"home", "work">, text: string }

component App:
  resource list = tasks() as shape Task[] else empty()
  mutation added as shape string
  action water:
    send added = add(NewTask(text="Water the plants", kind="home"))
  view:
    scroll width="100%" height="100%":
      column:
        for task in list key=task._id:
          text task.text
        button "Add" press=water
```

**Preview a task offline.** Replace `text task.text` with `TaskRow(label=task.text)` and add this component and preview at the end of `app.contract`.

```text
component TaskRow(label: string):
  view:
    text label

preview "Task row":
  TaskRow(label="Buy apples")
```

Run `exact dev macos --preview "Task row"` or `exact dev ios --preview "Task row"` to see “Buy apples” without connecting to Convex. Keep `tasks` and `add` in `dataActor.sources`. Exact checks the app’s types, then opens the row with the sample label. Pass values as props even if a helper in the same `app.ts` could supply them. The preview leaves out the whole module that defines the actor. To see the live list, omit `--preview "Task row"`.

**When a result no longer fits its shape, Exact names the field.** Suppose the table's `text` becomes `title`. `exact check`, `exact build`, `exact test` and `exact dev web` then report `` `Task` is old. In what `tasks` answers, `text` is now `title: string`. `` You also get this message in `exact dev macos` and `exact dev ios` on the simulator. Run the two commands again, then change the places that read `task.text` to read `task.title`. Compatible changes need no edit. For example, `due: number? = none` still works if the backend starts returning a number for every task.

**Functions can share a shape if their fields agree.** Suppose a second query, `done`, also has `as shape Task[]`, but answers only `_id` and `text`. The message then names both functions, as in `` `kind` is in what `tasks` answers, but not in what `done` answers ``. `exact fix` leaves the shape as it is. Give one function a shape of its own, such as `as shape DoneTask[]`, and run the two commands again.

The commands read your local `convex` folder and do not contact the deployment. Run `npx convex dev` after changing the backend to keep `convex/_generated` up to date.

- A document ID becomes a `string`, and a union of literals an `enum<…>`.
- A field with `v.optional` gets the default `none`, because Convex leaves it out of the answer. A shape for an argument omits the field.
- An object inside a record gets its own type, named after both, such as `TaskOwner` for the field `owner` of `Task`.
- A result of type `[string, string]` fits `string[]`. An argument that requires exactly two strings needs a conversion in `app.ts`. For a read-only array in a result, return a mutable copy with `[...items]`.
- Contract has no type for a `v.record`, `v.bytes`, `v.int64` or a union of objects. The check names such a field, as in `tasks.scores`. Convert it with a function as the third argument of `client.live`.
- If several files use the same query and lack its type, `exact fix` declares it once and adds it to the other files’ `use` lines. When the app and a component share the query, the declaration goes in the component file.
- Exact checks the proposed declarations in memory. If a mutation starts requiring a field such as `note` and `NewTask(…)` supplies no value for it, change the type and the call together. Exact names the field and leaves the files unchanged.
- `exact fix` keeps a declaration that has a comment as it is. Change the fields that the check names yourself.

#### Follow a list in each screen

A chat screen can declare its own list. The subscription starts when the screen opens and ends when it leaves the navigation stack. Two open chats have a subscription each, and a chat below another one stays up to date. This `app.contract` uses the `app.ts` above.

```contract
routes nav:
  home "/" Home
  chat "/chat/:channel" Chat

component App:
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=`${top(nav).id}` navigate=follow:
      outlet

component Home:
  view:
    column:
      link "General" href=path("chat", "general")
      link "Random" href=path("chat", "random")

component Chat:
  props:
    channel: string
  resource list = messages(channel) as shape string[] else empty()
  mutation sent as shape string
  action post:
    send sent = send(channel)
  view:
    column:
      for message in list key=message:
        text message
      button "Send" press=post
```

### Load a Convex list page by page

`convexPages` follows a [paginated query](https://docs.convex.dev/database/pagination) of your deployment. Every loaded page stays live, and a message that arrives between two pages appears once. Here `messages.page` takes a channel and `paginationOpts`, and returns the result of `.paginate(paginationOpts)`. Start from the app above, and list `"messages"` and `"older"` in `dataActor.sources`.

```ts app.ts
import { convex, convexPages } from "@exact/convex"
import { api } from "./convex/_generated/api"

export const grants = `net.websocket wss://happy-animal-123.convex.cloud
clock
crypto.random`

const client = convex(import.meta.env.CONVEX_URL)
const pages = convexPages(client, api.messages.page, 20)

export function messages(channel: string) {
  return pages.live({ channel }, (rows) => rows.map(({ _id, body }) => ({ id: _id, body })))
}

export function older(channel: string) {
  return pages.loadMore({ channel })
}
```

```contract app.contract
type Message = { id: string, body: string }
type Messages = { results: Message[], status: string }

component App:
  state channel = "general"
  resource list = messages(channel) as shape Messages else empty(results=[], status="LoadingMore")
  mutation asked as shape bool
  action more:
    send asked = older(channel)
  action again:
    refresh list
  view:
    column:
      list virtualized=true height=400 estimated-item-height=40 reachend=more:
        for message in list.results key=message.id:
          row min-height=40:
            text message.body
      if failed(list):
        button "Try again" press=again
      elif list.status == "LoadingMore":
        text "Loading" role="status"
      elif list.status == "Exhausted":
        text "No older messages"
```

- **`convexPages(client, query, 20)` loads 20 rows a page.** The client can also be one with a [sign-in](#sign-in-to-convex).
- **`live(args, show)` returns the rows of all loaded pages** in `results`, in the order of the query. `show` turns the rows into the shape of the resource. Leave it out if they have it already.
- **`loadMore(args)` adds a page** to the lists on screen with the same arguments. It returns `false` and does nothing while a page is loading or at the end of the list, so `reachend` can call it at any time.
- **`status` is `CanLoadMore`, `LoadingMore` or `Exhausted`.** Until the first page arrives, `pending(list)` is true.
- **If a page fails, the list fails** and keeps its last rows. `refresh list` starts again at the first page. After a deployment changes the query, its cursors are no longer valid, and the list starts again by itself.

### Send a file to Convex

`convexUpload` asks a mutation for an [upload URL](https://docs.convex.dev/file-storage/upload-files), sends an app file there and returns its storage ID. Here `files.generateUploadUrl` returns `ctx.storage.generateUploadUrl()`, and `files.save` stores the ID in a document. In `dataActor.sources`, list `"attach"` and `"sent"`.

```ts app.ts
import { convex } from "@exact/convex"
import { convexUpload } from "@exact/convex/upload"
import { uploadProgress } from "exact:http"
import { api } from "./convex/_generated/api"

export const grants = `net.websocket wss://happy-animal-123.convex.cloud
net.fetch https://happy-animal-123.convex.cloud
fs.read app:/tmp
fs.read app:/data
clock
crypto.random`

const client = convex(import.meta.env.CONVEX_URL)

export async function attach(path: string, type: string) {
  const storageId = await convexUpload(client, api.files.generateUploadUrl, {}, { path, type })
  await client.mutation(api.files.save, { storageId })
  return "ok"
}

export function sent() {
  const progress = uploadProgress()
  return progress?.total ? Math.floor((100 * progress.loaded) / progress.total) : 0
}

/** Only a web page calls this. The other hosts keep a chosen file in app:/tmp themselves. */
export async function pickFiles(files: File[]) {
  return Promise.all(files.map(async (file) => {
    const path = `app:/data/${crypto.randomUUID()}`
    await import.meta.storage.fs.writeFile(path, file)
    return { path, name: file.name, type: file.type, size: file.size }
  }))
}
```

```contract app.contract
component App:
  resource percent = sent() as shape number else empty()
  mutation attached as shape string
  action receive(files: Picked[]):
    match first(files)
      case some(file)
        send attached = attach(file.path, file.type)
      case none
  action look:
    refresh percent
  task watch when pending(attached):
    every(250, look)
  view:
    column gap=8 padding=16:
      input type="file" accept="image/*" change=receive aria-label="Picture" testId="picture"
      if pending(attached):
        text `Sending ${percent}%` role="status"
      elif failed(attached):
        text "Could not send the picture." role="alert"
      elif attached != none:
        text "Sent" role="status"
```

- **The `net.fetch` grant names the origin of the upload URL,** which is the deployment’s. An `fs.read` grant covers the file. See [Send an app file](#send-an-app-file) for paths and limits.
- **`attach` fails if Convex refuses the file** or the connection drops, and the mutation that keeps the ID does not run. Choose the file again or send the same path again. Each attempt gets a new URL, because one expires after an hour.
- **`type` is the media type that Convex serves the file with.** Pass `""` if you do not know it.
- **The second argument object goes to the mutation that returns the URL,** for one that checks who may send.
- **On the web, `pickFiles` saves the chosen file in the browser** until the app removes it with `import.meta.storage.fs`.

### Sign in to Convex

This example signs in with a name and a password through the functions `signInWithUsernamePassword`, `refreshSession` and `signOut`, which `convex/auth.ts` exports with [Convex Auth](https://www.npmjs.com/package/@convex-dev/auth) 2.1. Start from the app above. In `dataActor.sources`, list `"messages"`, `"connection"`, `"account"`, `"resume"`, `"signIn"` and `"signOut"`.

```ts app.ts
import { convexAccount, convexAuth } from "@exact/convex"
import { api } from "./convex/_generated/api"

export const grants = `net.websocket wss://happy-animal-123.convex.cloud
clock
crypto.random`

const client = convexAccount(import.meta.env.CONVEX_URL, convexAuth(api.auth))

export const { account, connection, resume, signIn, signOut } = client

export function messages(channel: string) {
  return client.live(api.messages.list, { channel })
}
```

```contract app.contract
type Account = { signedIn: bool, refused: string }
type Connection = { open: bool, code: number, reason: string }

routes nav:
  home "/"

component App:
  state username = ""
  state password = ""
  resource account = account() as shape Account else empty(signedIn=false, refused="")
  resource connection = connection() as shape Connection else empty(open=false, code=0, reason="")
  resource resumed = resume() as shape bool else empty()
  resource list = messages("general") when account.signedIn as shape string[] else empty()
  mutation entered as shape bool
  mutation left as shape bool then leave
  action setUsername(value: string):
    username = value
  action setPassword(value: string):
    password = value
  action enter:
    send entered = signIn(username, password)
    password = ""
  action exit:
    send left = signOut()
  action leave:
    if left == some(false):
      nav = reset(nav, path("home"))
  view:
    column gap=8 padding=16:
      if connection.code != 0:
        text `Connecting again. ${connection.reason}` role="status"
      if account.signedIn:
        text `Messages: ${list.length}`
        button "Sign out" press=exit disabled=pending(left)
      elif pending(resumed):
        text "Signing in" role="status"
      else:
        input value=username input=setUsername autocomplete="username" placeholder="Name" aria-label="Name"
        input type="password" value=password input=setPassword placeholder="Password" aria-label="Password"
        button "Sign in" press=enter disabled=pending(entered) testId="enter"
        if account.refused == "SESSION_ENDED":
          text "The sign-in ended. Sign in again." role="status"
        elif account.refused == "TOKEN_REFUSED":
          text "Convex refused this sign-in." role="status"
        elif account.refused == "RATE_LIMITED":
          text "Too many tries. Wait a moment." role="status"
        elif account.refused != "":
          text "Check the name and the password." role="status"
        if failed(entered):
          text "Could not reach the server." role="alert"
        if failed(left):
          text "This device may still keep the sign-in." role="alert"
```

- **The tokens stay in the package.** No source returns them, and the client does not log them. Clear the password field after the send, as `enter` does.
- **The client asks for the next token 10 seconds before the current one expires** and sends it on the same connection. Convex Auth’s tokens last a minute by default. The lists stay subscribed. If Convex refuses a token, the client asks for a new one up to three times, then `refused` is `TOKEN_REFUSED`.
- **`refused` is `SESSION_ENDED` when the server has ended the session.** The other words are those of Convex Auth, such as `INVALID_CREDENTIALS`. It is empty while someone is signed in.
- **A sign-in fails after 15 seconds without an answer**, for example without a network, and `failed(entered)` shows it. A refresh waits until the network is back, so a long drop signs nobody out.
- **`signIn` and `resume` return whether someone is signed in then.** Before that, `live`, `query`, `mutation` and `action` fail with `Sign in first`.
- **You can sign in while `signOut` waits for the server.** The wait lasts up to 3 seconds. When it ends, `signOut` leaves the new sign-in alone. It waits until the server has checked the new password, and returns `true` if that signed someone in, even if the new connection is not ready yet. A reset would end that sign-in too, so `leave` resets only on `false`.
- **Signing out closes the connection.** The `reset` in `then` also clears the live list. Each window or tab has its own sign-in, unless you add [route guards](sign-in.md#show-screens-only-to-signed-in-people), whose reset ends it in all of them, or [keep the sign-in on the web](#keep-the-convex-sign-in-on-the-web).

### Keep the Convex sign-in on Linux, iOS and macOS

On Linux and macOS without an account collection, and in a standalone iOS app without a collection, a session actor can [keep a secret](#keep-a-secret). Pass its functions to `convexAccount` to stay signed in after a restart. This `app.ts` replaces the one above, and `app.contract` stays as it is. Set `app.id` in `app.json`.

```ts app.ts
import { convexAccount, convexAuth } from "@exact/convex"
import { read, remove, write } from "exact:secrets"
import { api } from "./convex/_generated/api"

export const grants = `net.websocket wss://happy-animal-123.convex.cloud
secret.keep convex.refresh
clock
crypto.random`

const client = convexAccount(import.meta.env.CONVEX_URL, convexAuth(api.auth), {
  read: () => read("convex.refresh"),
  write: (token) => write("convex.refresh", token),
  remove: () => remove("convex.refresh"),
})

export const { account, connection, resume, signIn, signOut } = client

export function messages(channel: string) {
  return client.live(api.messages.list, { channel })
}
```

- **`resume` exchanges the kept token for a new pair at launch,** and each exchange replaces the kept one. Without a network it waits, and `pending(resumed)` shows that. If the device cannot read the token, as on an iPhone before its first unlock, the app asks for the password.
- **A sign-out removes the token.** So does a session that ended on the server.
- **Open one window at a time.** Two windows would exchange the same token, and the server can end a session whose token is used twice.
- **Try it on a Mac in a signed build.** An ad hoc build signs in but cannot reach the Keychain, so it keeps nothing and each sign-out fails. Build with `exact build macos --unsigned` and [sign the app with its profile](platforms/macos.md#keep-a-secret-on-the-mac).
- **The web build refuses `exact:secrets`,** because every script of a page can read what the page stores. Give a web app its own folder and [keep the sign-in there](#keep-the-convex-sign-in-on-the-web) in another way.

### Sign in to Convex with another service

For a server other than Convex Auth, pass your own `signIn`, `refresh` and `signOut` in place of `convexAuth(api.auth)`. This one uses the HTTP routes of the [Better Auth component](https://www.convex.dev/components/better-auth) from Linux, iOS and macOS. Its session token takes the place of the refresh token.

```ts better-auth.ts
import type { Auth } from "@exact/convex"
import { fetch } from "exact:http"

const site = "https://happy-animal-123.convex.site"

async function ask(path: string, method: string, headers: Record<string, string>, body?: object) {
  const reply = await fetch(`${site}/api/auth/${path}`, {
    method,
    headers: { "content-type": "application/json", ...headers },
    body: body && JSON.stringify(body),
  })
  if (reply.status === 401) return null
  if (reply.status !== 200) throw Error(`Status ${reply.status}`)
  return JSON.parse(new TextDecoder().decode(reply.body))
}

async function exchange(session: string) {
  const answer = await ask("convex/token", "GET", { authorization: `Bearer ${session}` })
  return answer && { accessToken: String(answer.token), refreshToken: session }
}

export const betterAuth: Auth<[email: string, password: string]> = {
  async signIn(_, email, password) {
    const answer = await ask("sign-in/email", "POST", {}, { email, password })
    return (answer && await exchange(String(answer.token))) ?? { refused: "INVALID_CREDENTIALS" }
  },
  refresh: (_, session) => exchange(session),
  signOut: (_, session) => ask("sign-out", "POST", { authorization: `Bearer ${session}` }, {}),
}
```

Pass `betterAuth` to `convexAccount`, and add `net.fetch https://happy-animal-123.convex.site` to the grants in `app.ts`.

- **`refresh` returns `null` only when the session has ended.** If it throws, for example without a network, the package tries again after one second and then after longer pauses of up to 30 seconds. Nobody is signed out.
- **The first argument calls a mutation of the deployment** before anyone is signed in, for a server whose sign-in is a Convex function.
- **On the web, use the browser's `fetch`** in place of `exact:http`, and `await reply.json()` for its body. The server must allow your page's origin. If it sets a cookie, [leave the session there](#keep-the-convex-sign-in-in-a-cookie).
- **`signOut` can get a token whose exchange still runs,** when the person signs out during `resume`. End the whole session of that token.

### Keep the Convex sign-in on the web

By default, reloading the page ends the sign-in. If your auth server sets an `HttpOnly` cookie, [keep the sign-in in that cookie](#keep-the-convex-sign-in-in-a-cookie), which no script can read. For a server that only returns tokens, such as the functions of Convex Auth above, use this store. Add an import to [the sign-in example](#sign-in-to-convex) and pass a store to its client. Choose a name that no other app on this origin uses.

```ts
import { keptInStorage } from "@exact/convex/storage"

const client = convexAccount(import.meta.env.CONVEX_URL, convexAuth(api.auth), keptInStorage("messages"))
```

Any script on the page can read the refresh token in `localStorage`.

- **Keep `account()` and `resume()` in the root component.** After a reload or a navigation reset, `resume` exchanges the saved token for a new one. Without a network it waits.
- **Tabs share one sign-in.** Signing in or out in one tab changes the account in the others. A new sign-in ends the one before it as soon as it starts. If it fails or gets no answer, every tab stays signed out.
- **Signing out while `resume` still waits** removes the token. When the restore has a token, its session ends on the server too, or at its expiry if the server does not answer within 3 seconds. If the browser cannot read the store, only the sign-in on this page ends.
- **Publish over HTTPS.** On HTTPS and localhost, [Web Locks](https://developer.mozilla.org/en-US/docs/Web/API/Web_Locks_API) let one tab at a time exchange the token. A reload can lose the reply, so the server must accept the old token until the next one is used, as Convex Auth 2.1 does.
- **If the browser blocks storage**, the sign-in lasts only on this page. If it refuses to remove the token, `failed(left)` lets the app warn the person.
- **Use `keptInStorage` only on the web, in a session actor.** Name the functions of `app.ts` in `dataActor`, as the example does. Native builds and `exact test` refuse it. Test the page with `exact test web`.

### Keep the Convex sign-in in a cookie

`cookieAccount` takes the place of `convexAccount` and leaves the session in an `HttpOnly` cookie of your auth server. The page asks that server for a Convex token at each start and before the token expires. This example uses the HTTP routes of the [Better Auth component](https://www.convex.dev/components/better-auth) on a server at `auth.example.com`, for a page at `app.example.com`. Put this file beside the `app.contract` of [the sign-in example](#sign-in-to-convex).

```ts cookie-auth.ts
import type { CookieServer } from "@exact/convex/cookie"

const server = "https://auth.example.com/api/auth"

async function ask(path: string, init: RequestInit, body?: object) {
  const reply = await fetch(`${server}/${path}`, body ? {
    ...init,
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
  } : init)
  if (!reply.ok && reply.status !== 401) throw Error(`Status ${reply.status}`)
  return reply
}

async function refresh(init: RequestInit) {
  const reply = await ask("convex/token", init)
  if (reply.status === 401) return null
  const accessToken = String((await reply.json()).token)
  const claims = accessToken.split(".")[1].replace(/-/g, "+").replace(/_/g, "/")
  return { accessToken, id: JSON.parse(atob(claims)).sessionId }
}

export const cookieAuth: CookieServer<[email: string, password: string]> = {
  async signIn(init, email, password) {
    const reply = await ask("sign-in/email", init, { email, password })
    if (reply.status === 401) return { refused: "INVALID_CREDENTIALS" }
    const session = await refresh(init)
    if (!session) throw Error("The browser did not send the cookie of the sign-in")
    return session
  },
  refresh,
  async signOut(init) {
    const reply = await ask("sign-out", init, {})
    if (!reply.ok || !(await reply.json()).success) throw Error("The session has not ended")
  },
}
```

This `app.ts` replaces the one of the sign-in example, and `app.contract` stays as it is. Choose a name in place of `"messages"` that no other app on this origin uses.

```ts app.ts
import { cookieAccount } from "@exact/convex/cookie"
import { api } from "./convex/_generated/api"
import { cookieAuth } from "./cookie-auth"

export const grants = `net.websocket wss://happy-animal-123.convex.cloud
clock
crypto.random`

const client = cookieAccount(import.meta.env.CONVEX_URL, "messages", cookieAuth)

export const { account, connection, resume, signIn, signOut } = client

export function messages(channel: string) {
  return client.live(api.messages.list, { channel })
}
```

- **Serve the page and the auth server from the same site over HTTPS,** such as `app.example.com` and `auth.example.com`, or send `/api/auth` of the page's own origin to the auth server. Browsers can block the cookie of another site, such as `convex.site`. Set the cookie with `HttpOnly`, `Secure` and `SameSite=Lax`.
- **On another origin, the auth server must allow the page by name.** It answers with `Access-Control-Allow-Origin: https://app.example.com` and `Access-Control-Allow-Credentials: true`, and allows the `content-type` header. For Better Auth, also add the page to `trustedOrigins`. If `app.json` lists origins under [`host.web.csp.connect-src`](../../@main/contract/reference/APP-JSON.md#add-tags-to-every-page), add the auth server there.
- **Pass `init` to every `fetch`.** It sends the cookie and stops the request when a later call takes its place. That call waits until the request has ended, for at most 15 seconds, so that no late reply can change its cookie.
- **`id` names the session.** It must stay the same when the server replaces the cookie, and must not be a token, because `localStorage` keeps it to tell the other tabs who is signed in. In the example it is the `sessionId` claim, which Better Auth's [`convex` plugin](https://www.convex.dev/components/better-auth) adds to the token on the server. If you issue the token with Better Auth's own `jwt` plugin, return `sessionId: session.id` from [`jwt.definePayload`](https://www.better-auth.com/docs/plugins/jwt). Without an `id`, `signIn` and `resume` fail, and `failure(resumed)` has a `message` that names the claim.
- **`signIn` returns `refused` only when the server has set no cookie.** For every other answer that is not a session, it throws.
- **`refresh` returns `null` only when the cookie has no session.** If it throws, the package asks again after one second, and then after longer pauses of up to 30 seconds.
- **`signOut` returns only when the server has said that the cookie has no session now,** also if it had none before. It throws for every other answer, a 401 included, because the session can still live then.
- **Keep `account()` and `resume()` in the root component.** `resume` asks the server at each start, also on a first visit.
- **Tabs share one sign-in, and one at a time asks the server.** Signing in or out in one tab changes the account in the others.
- **The browser must have [Web Locks](https://developer.mozilla.org/en-US/docs/Web/API/Web_Locks_API) and `localStorage`.** Chrome, Firefox and Safari have all had Web Locks since 2022, on HTTPS and localhost. Without Web Locks, `signIn` and `resume` fail. Without `localStorage`, `signIn` fails, and so does a `resume` that finds a session. [`failure`](contract-grammar.md) gives the app the message to show.
- **A new sign-in replaces the cookie,** whoever it belongs to, once the server accepts it. A wrong password changes nothing for the other tabs, and a reload shows the earlier account again. The page cannot end the replaced session, so it lasts on the server until it expires, unless your server ends it at the sign-in.
- **`signOut` signs the browser out.** It ends whichever session the cookie has, also when somebody else has signed in on another site of the auth server since. The page shows the sign-in at once, and `signOut` resolves when the server has answered.
- **If a sign-out fails,** `failed(left)` lets the app warn the person, because only the server can remove the cookie. The next start of the page finishes the sign-out first. If the server refuses again, or does not answer for 15 seconds, `resume` fails and the app can show its sign-in. A sign-in also finishes the sign-out first. It goes on if that request fails, and fails itself if no answer comes within 15 seconds.
- **Scripts on the page cannot read the cookie,** but they can still send requests with it while the page is open. Better Auth also returns its session token in the answer to a sign-in. The example drops it.
- **Use `cookieAccount` only on the web, in a session actor,** as with `keptInStorage`.

### Read a reply as it arrives

On Linux, in a standalone Android APK built from source, and in a standalone macOS or iOS app, a source that `dataActor` names can import `fetch` from `exact:fetch`. Its promise settles when the headers of the final response arrive, and the source then reads the body in parts. Use it for a chat reply that a server sends word by word.

Name `answer` in `dataActor.sources`. This source sends the question once and returns the text so far after each read. Each conversation has its own reader.

```ts
import { fetch } from "exact:fetch"

export const grants = "net.fetch https://api.example.test"

export function answer(question: string): AsyncIterator<string> {
  const pending = fetch("https://api.example.test/chat", {
    method: "POST", body: question
  }).then(async reply => {
    if (reply.status !== 200) {
      await reply.body.cancel()
      throw new Error(`Status ${reply.status}`)
    }
    return reply.body.getReader()
  })
  const decoder = new TextDecoder()
  let text = ""
  let ended = false
  return {
    async next() {
      if (ended) return { done: true as const, value: undefined }
      const reader = await pending.catch(error => {
        if (!ended) throw error
        return undefined
      })
      if (!reader) return { done: true as const, value: undefined }
      const part = await reader.read()
      if (part.done) {
        ended = true
        text += decoder.decode()
      } else {
        text += decoder.decode(part.value, { stream: true })
      }
      return { done: false as const, value: text }
    },
    async return() {
      ended = true
      const reader = await pending.catch(() => undefined)
      if (reader) await reader.cancel()
      return { done: true as const, value: undefined }
    }
  }
}
```

In an account app, put this resource on the page that shows the answer. Set `question` when the person sends it.

```text
resource reply = answer(question) when account.state == "signed-in" && question != "" as shape string else empty()
```

Show `text reply`. In an app without a login, omit the account condition.

In a [Mac or iPad app with several windows](windows.md#share-an-account-between-windows), keep `question` in the page’s own state. Each window has its own actor and reader. Closing a window or resetting its navigation stops its reply. The other windows keep reading. All windows share one token refresh, and signing out ends every reply.

Start the request in the source or in `next()`, before the first `await`, so the account host can cancel it even before headers arrive. Leaving the page or replacing the question calls `return()`, which cancels the reader even during a read. Signing out or switching accounts clears the actor.

The host adds the bearer only at the issuer origin and stops a response that echoes it. The account door handles a 401 challenge before releasing the reply. If the final status is 401, the body is empty.

Have the server flush each part and send `X-Content-Type-Options: nosniff`. A client or proxy can otherwise buffer small writes. A read can combine several writes or split one in two.

- Each part is a `Uint8Array` of up to 64 KiB. `{ stream: true }` keeps a UTF-8 character that is split between two parts whole.
- A body takes one reader. In place of `for await`, you can call `reply.body.getReader()`, then `read()` and `cancel()` on the reader.
- A reply holds one of the actor's eight requests until its body ends, fails or is cancelled. Leaving the loop early cancels it. Call `reply.body.cancel()` on a body that you do not read.
- The request fails when no data arrives for 60 seconds. The 35-second limit of `exact:http` does not apply.
- `exact:fetch` refuses `exactBodyTo`. To [save a reply to an app file](#save-a-reply-to-an-app-file), use `exact:http`.
- In `exact test`, the call fails. Try the source in the built app.

## Keep a client for one iOS session

In a standalone macOS or iOS app, return an [async iterator](#keep-a-client-on-the-web) from a session actor to keep a resource live. You can also keep a client in an instance property of an [app-owned Swift module](../../@main/modules/AUTHORING.md). Exact creates one instance per session on first use. A second session starts fresh, even in the same process.

On macOS, two windows can [share a Swift store](platforms/macos.md#share-a-swift-store-across-mac-windows). Open one SQLiteData database per login and keep each window’s subscription on its own module.

A standalone [account app](sign-in.md#keep-records-per-account) on iOS or macOS can run TypeScript with a session actor. Each window starts a fresh runtime at each login. Keep private records in the account collection. The Swift counter below uses an app-owned module in an ordinary standalone app.

Try it with a counter. Put these five files in a new app directory.

```json app.json
{
  "name": "Counter",
  "app": { "id": "com.example.counter", "name": "Counter" },
  "packages": ["local/counter"]
}
```

```text modules/counter/module.contract
module:
  async increment() -> number
  stream counts: number latest-value
```

```swift modules/counter/ios/Counter.swift
import ExactAppModules
import Foundation
import struct ExactModules.CallContext

private struct Counter {
  private(set) var value = 0.0

  mutating func increment() -> Double {
    value += 1
    return value
  }
}

final class CounterModule: ExactModule {
  private var client = Counter()
  private var subscribers: [UUID: AsyncStream<Double>.Continuation] = [:]

  func increment(
    context: CallContext, args: LocalCounter_IncrementArgs
  ) async throws -> Double {
    let value = client.increment()
    for subscriber in subscribers.values { subscriber.yield(value) }
    return value
  }

  func counts(context: CallContext) -> AsyncStream<Double> {
    AsyncStream(bufferingPolicy: .bufferingNewest(1)) { continuation in
      let id = UUID()
      subscribers[id] = continuation
      continuation.yield(client.value)
      continuation.onTermination = { [weak self] _ in
        Task { @MainActor in self?.subscribers[id] = nil }
      }
    }
  }

  override func destroy() {
    for subscriber in subscribers.values { subscriber.finish() }
    subscribers.removeAll()
  }
}
```

Expose each operation that returns one result as an `async` member. While `app.ts` waits for a local operation, ibex clears its default two-second deadline. When the call resumes, it gets another two seconds.

```ts app.ts
import { increment } from "local/counter";

export async function addOne(): Promise<number> {
  return await increment();
}
```

Subscribe to the stream in a Contract resource. The view shows the latest count, even if another caller changed it.

```contract app.contract
use counts from "local/counter"

routes nav:
  home "/"

component App:
  resource count = counts() as shape number
  mutation added as shape number
  action add:
    send added = addOne()
  view:
    column padding=24 gap=12:
      text `Count ${count}` role="status"
      button "Add" press=add disabled=pending(added)
      if failed(added):
        text "Could not add"
```

[Build a standalone iOS Simulator app](platforms/ios.md#run-the-app-in-the-simulator). Tap **Add** twice to see **Count 1** and **Count 2**.

Each subscriber gets the current count, then the latest value. When a subscription ends, `onTermination` removes it. If the client runs a shared producer, stop it when the last subscriber leaves and in `destroy()`.

A session can end while the process keeps running. If a pending write must survive a restart, save it to durable storage before reporting success.

For a web-only cache, queue or image, enable `"modules": ["app-sources"]` in `app.json` and use [the browser file API](../../@main/web/DATA.md#trusted-browser-sources) through `import.meta.storage.fs`. This opts the module into the full privileges of the page. Native named sources and the pure web compiler do not supply this object.

## Split code into files

`app.ts` imports other files of the app by relative path, with named imports, such as `import { words } from "./text"`. The path can also end in `.ts`, as in `"./text.ts"`, on every host.

For a pure calculation, install a package in the app folder and import the functions you need by name. For example, run `npm install viem@2.57.20` and put this in `app.ts`.

```ts
import { keccak256, toHex } from "viem"

export const grants = ""

export function hashHello(): { hex: string } {
  return { hex: keccak256(toHex("hello")) }
}
```

In `app.contract`, read the result from a resource.

```text
type HashOut = { hex: string }

component App:
  resource digest = hashHello() as shape HashOut
  view:
    text digest.hex
```

Run `exact check web` and `exact dev web`. The page shows a hash beginning with `0x1c8aff95`. This needs the [TypeScript tools](start.md#typescript-tools) and no entry in `modules`.

- The web build looks for the nearest installation in `node_modules`, starting in the app folder and continuing up through its parents. It resolves the package with the `browser` condition. The browser loads it only when a source needs it, even if a compiled source runs first. Each call that uses a package starts a fresh worker and has 30 seconds to load and run. If the app also uses account operations, its other TypeScript sources run in fresh workers too, so a new login cannot see the previous one’s state. Keep state between calls in Contract.
- The package can compute property names. It cannot use Node built-ins, load remote code or call `eval`. Run `exact check web` to check the installed version and see which import failed.
- On the web, the build refuses a package import if the app uses `dataActor` without [`app-sources`](#keep-a-client-on-the-web), or if its TypeScript imports a device or local module operation or calls compiled code directly. Without `app-sources`, also use named imports in app files: the web build refuses default exports, re-exports and `import()` in those files. Native builds accept default exports and re-exports inside imported files.
- If a package's default entry point cannot be bundled for a native host, `exact open`, `exact test` or `exact verify`, for example because it imports `node:path`, the build tries again with the `browser` condition in the `exports` of every package. If that fails too, the error describes the default entry point. A package that bundles but uses a refused global, such as `window`, gets no second try.
- With [`app-sources`](#keep-a-client-on-the-web), the web build bundles packages for the browser, with or without `dataActor`. It uses the `browser` condition and accepts a package that writes a key it computes, as `table[key] = value` does. `exact test web` runs this build.
- In a workspace, an import through a link in `node_modules` can reach a package listed in an ancestor’s `workspaces` or a folder declared in `app.json` under `typescript.sources`. For example, with `"typescript": {"sources": {"tables": "../../common/env/.generated"}}`, a link to `common/env` can supply `@workspace/env/.generated/pricing.generated`. The package’s `exports` still apply.
- App files and packages can read and write computed keys, such as `labels[code]` and `table[key] = value`, in native builds and in `exact test`. With `dataActor`, this works on Linux, in a standalone Android APK built from source, in a standalone macOS or iOS app, and in `exact test`.
- A file that `app.ts` imports only for its types, with `import type`, is checked but not published.
- Without `app-sources`, each file can be at most 256 KiB on the web.
- Native hosts refuse an export of `app.ts` that Contract does not call, other than `grants` (`contract-ts-exports`). Keep helpers in another file, as `words` is in `text.ts`. They leave out `pickFiles`, `saveFile` and `shareFiles`, which [only a page calls](../../@main/web/DATA.md#share-a-file), with the code that nothing else uses.
- `app.ts` can import operations and types from an app-owned `local/<slug>` module listed in `app.json` (on the web, iOS, macOS, Android and Linux).
- `app.ts` can also import operations and types from a [standard package](../../@main/modules/PACKAGES.md#call-a-package-from-typescript) listed in `app.json`, such as `import { getCurrentPosition } from "@exact/location"`. Operations that need a press stay in Contract.

### Import a package that the web does not have

On the web, a file of `app.ts` can call a package if the package has a web implementation and `app.json` has neither `app-sources` nor `dataActor`. With either setting, call the package from Contract. An `import type` is always allowed. `exact check web` and the build refuse an import that the page cannot run. The message gives its file and line, the package and the platforms that have it.

An import for another platform can stay if the page does not run `app.ts`. That is so if the page reads no source of `app.ts`, or if it has `app-sources` and its own `modules/web/index.mjs`. In this app, only iOS reads `readDraft`:

```contract
type Page = { platform: string }

component App:
  resource page = exactPage() as shape Page
  view:
    column:
      if page.platform == "ios":
        Draft()
      else:
        text "Your drafts are on your phone"

component Draft:
  resource draft = readDraft() as shape string else empty()
  view:
    text draft
```

`modules/draft-store` has an `ios` folder and no `web` folder, and declares `async load() -> string`. This `app.ts` passes `exact check web`:

```ts
import { load } from "local/draft-store"

export const readDraft = () => load()
```

## Keep a secret

`exact:secrets` reads and changes small strings in the device's secret store, such as the keys of an authenticator app. Declare each name with a `secret.keep` line in `grants`, and pass each name as a literal:

```ts
import { read, write } from "exact:secrets"
export const grants = "secret.keep totp.entries"

export async function addKey(key: string): Promise<number> {
  const keys = JSON.parse((await read("totp.entries")) ?? "[]") as string[]
  keys.push(key)
  await write("totp.entries", JSON.stringify(keys))
  return keys.length
}
```

- `read` runs in any call of an export, and `write` and `remove` only in an action's `send`. In a source that `dataActor` names, and in its timers and socket events, all three run once the module has loaded. A value is at most 64 KiB in UTF-8. A call that is not allowed fails with `CAP_DENIED`, whatever its value is.
- A write fails with `ECHANGED` when another writer changed the item after this call last read or wrote it, and the item keeps the other writer's value. A session actor remembers what it read or wrote across calls, so `read` the item again before the next write.
- The entry must be `app.ts`. [`exact test`](testing.md#steps), `exact verify`, [`exact build ios`](platforms/ios.md#build-the-app), [`exact build macos`](platforms/macos.md#keep-a-secret-on-the-mac) and [`exact build android`](platforms/android.md#keep-a-secret) run the import. `exact dev ios` runs it only [from an Exact checkout](platforms/ios.md#link-the-whole-app-from-a-checkout). On Linux it needs [`dataActor`](#keep-a-client-on-linux). `exact open` and the other hosts refuse it.
- Set `app.id` in `app.json`. The Apple and Android hosts keep values under the app’s identifier. A Mac app needs a signature with a provisioning profile for that identifier. In an ad hoc build each call fails with `SecretUnavailable`.
- An iOS app keeps each value in the Keychain on this device only. After a restart, each call fails with `SecretUnavailable` until the first unlock. In an iOS app with an [account collection](sign-in.md#keep-records-per-account), values belong to the app and remain available across sign-ins. Use a separate name for each value you want to keep apart.
- An Android app keeps each value encrypted with an Android Keystore key, in a folder that backup and device transfer leave out.
- To require authentication for each use in a standalone iOS app without an account collection, add a policy after the name, as in `secret.keep vault.key biometry-current-set`. The other policies are `user-presence`, `biometry-any` and `device-credential`. You can append `apple.accessible=whenUnlockedThisDeviceOnly` or `apple.accessible=whenPasscodeSetThisDeviceOnly`. Each policy and accessibility setting has separate storage. Switching back can reveal the value saved under the earlier setting.
- Call [`authenticate`](../../@main/modules/PACKAGES.md#exactlocal-auth) from a press with `secret` set to the name. In the mutation’s `then` action, check for `"authenticated"` before sending a `read`, `write` or `remove`. The unlock lasts for one operation in the same session within 10 seconds. Without it the call fails with `PresenceRequired` and shows no prompt. A timer or a socket event of a session actor has no press, so it cannot ask for Face ID. Leave the policy off each name that such a turn uses.
- To let one prompt serve the reads of a list that refreshes, end the line with `hold=` and a time of at most 5 minutes, after `apple.accessible=whenUnlockedThisDeviceOnly` or `apple.accessible=whenPasscodeSetThisDeviceOnly`, as in `secret.keep totp.entries user-presence apple.accessible=whenUnlockedThisDeviceOnly hold=5m`. Call `authenticate` with `secret` and `hold="foreground"`. Each `read` then uses the unlock until the time passes, the screen goes to the background or the device locks. A `write` or `remove` still needs its own prompt. Adding a hold or making it longer needs approval in an update.
- iOS refuses `optional`, `apple.orWatch` and `apple.orCompanion`. macOS and Android builds refuse every presence policy. Under `exact test`, a call on a protected name fails with `PresenceRequired` before the store is read.
- An answer, a console line or an error that holds a string the call read or wrote fails instead, and the failure names the secret but not the value. In development the failure also says where the string lies in the value, as `[0].key`, with `*` for an object key of 8 or more characters. The console lines of a call that fails are dropped. The check looks for the last eight values of each name, and a session actor remembers them in later calls. An error that belongs to no call is checked too. A host does not show the console of a session actor. A failed hostless `exact test` [reports console lines](testing.md#run-the-tests) from both failed calls and actors and applies the same check to each line.
- A [session actor](#share-typescript-state-across-calls) can keep a secret on Linux, in a standalone Android APK, in a standalone macOS app with or without a local collection, in a standalone iOS app without a collection, and in `exact test`. Linux keeps it in the desktop keyring and refuses every presence policy. In an [account app](sign-in.md#keep-records-per-account), the host keeps the login and adds it to requests, and the build refuses the import beside `dataActor`. [Keep the Convex sign-in](#keep-the-convex-sign-in-on-linux-ios-and-macos) is a complete example.

Keep what the screen shows outside the secret. An authenticator app keeps issuer and account names in ordinary storage and only the keys in `totp.entries`, because an answer that held a name from the secret is refused.

The check finds strings of 8 or more characters: each string in a JSON array, object or string, including the keys of an object, or else the whole value. So an answer that holds a property name such as `algorithm` is refused too, if the secret has it as a key. It does not find shorter values, such as a six-digit PIN, numbers inside JSON, or a key in another encoding. It catches mistakes; it does not prove that nothing leaks.

**Upgrading from Exact 2 on Apple platforms.** Keep your bundle ID, default Keychain access group and plain `secret.keep` name. For a session your app manages, check for a saved value on launch and call `signOut` from an action's `send` when the person signs out.

```ts
import { read, remove } from "exact:secrets"
export const grants = "secret.keep chat.session"

export async function hasSession(): Promise<boolean> {
  return (await read("chat.session")) !== null
}

export async function signOut(): Promise<boolean> {
  await remove("chat.session")
  return true
}
```

Quit older copies before upgrading. If the new service has no value, the first read or write moves the item from the bundle ID to `<bundle-id>/exact.secrets` in the data protection Keychain. The old app loses access under the old name. A token refresh keeps the item’s device-only access rules, including any requirement that the device be unlocked.

If both services already have a value, Exact uses the newer service and leaves the old value in place until you call `remove`. Removal clears both locations even if you never read the secret. Exact leaves other access groups and non-UTF-8 items in the old service alone. If the Keychain requires interaction, the operation fails without prompting.

This covers iOS and Mac apps that already use the data protection Keychain. Exact 2 normally used the login Keychain on macOS. Those users still need to sign in again. This move also excludes secrets with a presence policy and Exact's built-in account records.

## What a function can use

The web and ibex give `app.ts` different sets of globals. This table lists what works on each:

| Feature | Web | ibex (native hosts and `exact test`) |
| --- | --- | --- |
| Strings, arrays, `RegExp`, `TextEncoder` | Yes | Yes |
| `Intl` | Yes | Only [`Intl.Locale` and `Intl.DisplayNames`](swift.md#localize-a-language-picker), on iOS, macOS, Android and Windows, and in `exact test` on a Mac or a Windows computer |
| `Date.now()`, `new Date()` | With the `clock` grant | With the `clock` grant |
| `Date.parse()`, `Date.UTC()` | Yes | Yes |
| `crypto.randomUUID()` | With `crypto.random`, on a page from HTTPS or `localhost` | With `crypto.random` |
| `crypto.getRandomValues()`, `crypto.subtle.digest()` | No | With the `crypto.random` grant |
| `Math.random()` | No | No |
| `fetch`, `setTimeout` and `WebSocket` | No. A [session actor](#keep-a-client-on-the-web) has `setTimeout` and `WebSocket` | No. A [session actor](#share-typescript-state-across-calls) has `setTimeout` and `WebSocket` |
| `window`, `document`, `navigator`, `self` | No | No |

Without [`app-sources`](#keep-a-client-on-the-web), the web refuses each "No" when it builds the app, with `web.static-required`. The native build refuses `Math.random()`, `setTimeout`, and `Date` and `crypto` without their grants, with `contract-ts-admission`. Test for the browser before reading `window` or `document`. Linux builds refuse `Intl.Locale` and `Intl.DisplayNames`. Every native build refuses `Intl.NumberFormat` and `Intl.DateTimeFormat`, so format numbers and dates with [Contract's functions](contract.md#the-date).

ibex has no global `fetch`. In an ordinary app a call that uses it fails.

If the app declares `dataActor`, both app code and packages can test for global `fetch` with `typeof fetch` or `typeof (fetch)`. Both return `"undefined"`. The build rejects reads of global `fetch` in app code and at package load. A package function that reads it later throws when it does. Use the [granted import](#share-typescript-state-across-calls) inside the actor.

For HTTP reads, use a Contract source with a `url`. In `exact dev ios`, a standalone iOS app without a collection, a standalone macOS app or an Android, Linux or Windows app, you can use `import { fetch } from "exact:http"` for a mutation. For a resource, list the source in [`dataActor.sources`](#share-typescript-state-across-calls) and use `await fetch(url, {})`. This works in standalone Android APKs built from source, on Linux, and in standalone macOS and iOS builds. Windows supports only the mutation form. In `exact test`, [the test answers the request](testing.md#answer-a-request-from-typescript).

On Linux, an app that imports `exact:http` can also have a [device collection](data.md#check-which-hosts-run-it) or a [declared stream](../../@main/web/DATA.md#follow-a-declared-stream), but not both. It cannot have an account or any other Contract HTTP source, and it needs [`dataActor`](#keep-a-client-on-linux) to have a document store or native modules. Without a collection, an app with `app.ts` cannot read `exactTime()` or `exactViewport()` on Linux. The import needs [a presenter with an HTTP client](platforms/linux.md#install-the-tools).

On Windows, an `app.ts` that imports `exact:http` cannot also call a native module. Call the module from an action in `app.contract`, or use a Contract HTTP source.

`app.ts` can import from `exact:http` and [`exact:secrets`](#keep-a-secret). In an app with `dataActor`, it can also import from [`exact:fetch`](#read-a-reply-as-it-arrives). Beside compiled app code such as `app.rs`, it can [import from `exact:app` and `exact:table`](rust.md#call-rust-from-typescript), except on Android in an app with `dataActor`, and on iOS and macOS in an [account app](sign-in.md#keep-records-per-account). In those apps, export a source from the compiled file and call it from Contract. Native builds and `exact test` refuse every other `exact:` import, including `exact:env`, `exact:fs` and `exact:mod/*`, with `Cannot find module`.

| To | Use |
| --- | --- |
| Read a setting | [`import.meta.env`](#read-a-public-setting) |
| Keep data on the device | [`persist` or a `collection`](data.md) in Contract |
| Read a file, or use a device feature such as haptics | [A standard package](../../@main/modules/PACKAGES.md) called from Contract or `app.ts`, or [a module of your own](../../@main/modules/AUTHORING.md) |
| Show an empty state | [`use EmptyState from "exact:content"`](controls.md#content-helpers) in a Contract file |
| Animate a loading indicator | [Contract keyframes](motion.md#play-a-sequence-with-keyframes). No host plays the shared clock from `exact:motion` yet. |

The `fetch` URL must match a `net.fetch` grant in `app.ts`. Module initialization cannot send requests. An actor source can send one on any one-shot call. In an app without a collection, any other function can send one only for a non-durable mutation that a Contract action issued with `send`. A resource outside the actor cannot send a request, even when it calls the same function as the mutation.

With `exact:http`, use `fetch(url, method?, body?)` to send text and read the response as text. To set headers, send bytes or read the status, pass an options object. An app with `dataActor` has only the options form of `exact:http`, and every function in its `app.ts` must `await` the result.

```ts
const response = fetch(url, {
  method: "PUT",
  headers: { "Content-Type": "application/octet-stream" },
  body: bytes,
});
const type = response.headers["content-type"];
const received = new Uint8Array(response.body);
```

Omit any fields you don't need. To send a file, see [Send an app file](#send-an-app-file). The method defaults to `GET`. Use string header values. A string body sends UTF-8 text. An `ArrayBuffer` sends all its bytes. A typed array or `DataView` sends only the bytes in the view. A detached buffer or a view outside the current buffer throws a `TypeError` before the request starts.

The options form returns a frozen object with a numeric `status`, frozen `headers`, a frozen `setCookies` array and the whole `body` in one `ArrayBuffer`. Look up a header by lowercase name. A missing header gives `undefined`. Exact joins repeated fields in `headers`, including `Set-Cookie`, with `, `. Read cookies from `setCookies`, which holds each `Set-Cookie` value on its own with its attributes, and is empty when the response sets none. iOS and macOS report the values already joined, so Exact splits them where a comma is followed by a name and `=`. A cookie value that itself contains such text, like `a=1,b=2`, is split there too. On Android a response with more than 255 header fields fails the request.

Leave `host`, `content-length`, `transfer-encoding`, `connection`, `proxy-connection`, `keep-alive`, `te`, `trailer`, `upgrade` and `expect` to the transport. The worker refuses those names, invalid header names and values containing ASCII control characters other than a horizontal tab. See [RFC 9110 §5.5](https://www.rfc-editor.org/rfc/rfc9110.html#section-5.5). On a redirect to another origin it removes `authorization`, `cookie` and `proxy-authorization`.

In `app.ts`, choose how broadly to grant HTTPS access. Use one line of `grants` for each rule.

| Line | What it admits |
|---|---|
| `net.fetch https://api.example.com` | That origin. |
| `net.fetch https://*.example.com` | All subdomains of `example.com`. Grant `example.com` separately. |
| `net.fetch https:` | Every public `https` server, on any port. |

In the first two forms, include the port if it differs from 443. The app worker checks the original URL and every redirect before connecting. If a public HTTPS origin lacks a grant, the request throws and the message names the line to add.

The worker also checks every resolved address, even for `localhost`. Each non-public address needs its own matching IP grant or a matching `net.fetch local-network` grant. The latter covers private and link-local addresses and includes loopback only with `development`. Cloud metadata addresses are always denied.

A 301 or 302 redirect changes POST to GET. A 303 changes every method to GET, including HEAD. When the method changes to GET, the worker drops the body and its `content-type`, `content-encoding`, `content-language` and `content-location` headers. A 307 or 308 keeps the method and body. The grant for the destination must allow the resulting method.

Use HTTPS. The host accepts the certificates that the system trusts, and iOS and macOS also apply App Transport Security. Plain HTTP reaches only a granted loopback address or a [device on the local network](#talk-to-a-device-on-the-local-network). For local HTTPS on macOS, grant and use a loopback IP with a matching certificate. The worker refuses `https://localhost` there because the system can bypass the selected address.

The request headers you supply and the body must fit together in the VM's remaining heap budget. A response kept in memory has one limit for the status, headers and body together. The worker counts three bytes for the status code and the UTF-8 bytes of every header name and value in the response, including `Location`. Only the remaining bytes can go to the body. The worker cancels the transfer if it exceeds the available heap or the grant’s response limit.

A body that is [saved to an app file](#save-a-reply-to-an-app-file) or read in parts with [`exact:fetch`](#read-a-reply-as-it-arrives) can be larger than the available heap. The grant’s response limit still applies.

Replacing the mutation or closing the session cancels its pending request.

On iOS and macOS, keep the server name in the URL. If the first address refuses the connection, Exact tries the next checked address. If the first attempt is still pending after 250 ms, Exact starts the next one, switching between IPv6 and IPv4 when both are available. Only one connection carries the request. A slow reply or a lost connection after sending does not start another attempt. Each allowed redirect starts a new hop.

On an IPv6-only network with DNS64 and NAT64, Exact checks and uses the IPv6 addresses the system supplies, including ones it synthesizes for an IPv4 server. Exact does not synthesize an address for an IPv4 literal.

For example, run a server on the Mac that accepts a POST to `/order` on port 48163 and returns status 201. It can listen on just `127.0.0.1`. In a Mac or iOS simulator app, grant the name and both loopback addresses. Call `order()` from a mutation with `send placed = order()`. The mutation receives `201` even if the system lists `::1` first.

```ts
import { fetch } from "exact:http"

export const grants = "net.fetch http://localhost:48163\nnet.fetch http://[::1]:48163\nnet.fetch http://127.0.0.1:48163"

export function order(): number {
  return fetch("http://localhost:48163/order", { method: "POST" }).status
}
```

Time spent waiting for `fetch` does not count toward the TypeScript call’s default two-second limit. If your code runs too long after the reply arrives, the call can still fail with `[js:timeout]` even though the server completed the write.

Each hop of the request has limits of its own, which depend on the host:

- On iOS and macOS, it fails if no data arrives for 30 seconds, or after 35 seconds in total. A request that [sends an app file](#send-an-app-file), [saves a reply](#save-a-reply-to-an-app-file) or uses [`exact:fetch`](#read-a-reply-as-it-arrives) drops the 35-second limit and fails when no byte has moved for 60 seconds.
- On Linux and Windows, it fails if connecting takes longer than five seconds, or if no byte moves for 60 seconds.
- On Android, it fails if connecting takes longer than 30 seconds, or if no byte moves for 60 seconds.

Android, Linux and Windows send HTTP/1.1. On iOS and macOS, with HTTP/2, the system may send the request again on the same connection when the server reports `REFUSED_STREAM`. A conforming server has not processed the first copy. Request bytes can therefore cross the wire twice on one connection. After receiving `GOAWAY`, the system cannot open another stream on that connection. A retry would require a new connection, which Exact does not open. See [RFC 9113 §8.7](https://www.rfc-editor.org/rfc/rfc9113.html#section-8.7) and [§6.8](https://www.rfc-editor.org/rfc/rfc9113.html#section-6.8).

Exact does not guarantee exactly-once execution. After a lost reply, the app cannot know whether the server acted.

Check what the server applied and reconcile your app’s state before retrying. For a two-step upload, make sure you can find or abandon a session the first request may have created, even if its reply never arrives.

### Talk to a device on the local network

Speakers, lamps and sensors at home often speak plain HTTP. Grant `net.fetch local-network` to reach them on iOS, macOS, Android, Linux and Windows. On iOS, macOS, Android and Linux, [`nearbyServices`](../../@main/modules/PACKAGES.md#exactlocal-network) finds the address and the port. An app on Linux needs [`dataActor`](#keep-a-client-on-linux) to use `exact:http` beside `nearbyServices`. Without it, ask for the address in a text field or send the request from an [app-owned module](../../@main/modules/AUTHORING.md).

```ts
import { fetch } from "exact:http";

export const grants = "net.fetch local-network";

export function setVolume(host: string, port: number, volume: number): string {
  const reply = fetch(`http://${host}:${port}/volume`, { method: "PUT", body: String(volume) });
  if (reply.status !== 200) throw new Error(`The speaker answered ${reply.status}`);
  return new TextDecoder().decode(new Uint8Array(reply.body));
}
```

To allow a single device with a fixed address, grant its origin instead, such as `net.fetch http://[fd00::7]:1400`.

- The URL needs a private or link-local address, or a name that ends in `.local`, and the name must lead to such an address. Anything else fails with `Use HTTPS for …`.
- A redirect from the device to anything outside the local network fails, and so does one from outside to a device in plain HTTP.
- The request carries the headers that you write and general ones such as `User-Agent`, but no cookies and no saved password. Anyone on the same network can read it, so do not send a password or a token of your service.
- For requests from `app.ts`, Exact adds no setting that opens plain HTTP to pictures, web views or modules. An Android app with [compiled app code](compiled-app-code.md) differs: `net.fetch local-network` under `grants` in `app.json` makes Android allow plain HTTP for the whole app. To open plain HTTP to only one device's address, grant its IP address there instead, as in `net.fetch http://[fd00::7]:1400`.
- iOS and macOS ask the person before the first connection. The request can fail while they ask, for example with `No route to host`. It fails the same way when they refuse. Send it again after a press.
- The question shows the reason that you write for `@exact/local-network`. An iOS app without that package writes it in `host.ios.localNetworking`. That setting also opens plain HTTP to local hosts for the rest of the app, unless you set `host.ios.appTransportSecurity.allowsLocalNetworking` to `false`.
- An Android update cannot add this grant to an app that was built without it. Build a new version of the app.

On the web, a page from HTTPS cannot load plain HTTP, so it cannot talk to these devices.

### Send an app file

On iOS, macOS, Android, Linux and Windows, `exactBodyFrom` sends an app file, or part of one, as the body. The host reads the file while it sends it, so a video of several gigabytes needs no more memory than a small one.

```ts
import { fetch } from "exact:http";

export const grants = `net.fetch https://uploads.example.com
fs.read app:/data/videos`;

export function sendPart(url: string, path: string, start: number, end: number): string {
  const reply = fetch(url, { method: "PUT", exactBodyFrom: { path, start, end } });
  if (reply.status !== 200) throw new Error(`The server answered ${reply.status}`);
  return reply.headers["etag"] ?? "";
}
```

- Pass a path to send the whole file, or `{ path, start, end }` to send part of it. `end` is exclusive. Leave out `start` to begin at 0 and `end` to stop at the end of the file.
- A path starts with `app:/data/`, `app:/cache/` or `app:/tmp/`. `grants` needs an `fs.read` line that covers it, beside the `net.fetch` line for the URL.
- To send a file that a person picked with [`input type="file"`](controls.md) on Android, iOS, macOS, Linux or Windows, pass the `path` of its `Picked` record and grant `fs.read app:/tmp`. On Linux and Windows the path works only in the window where the person picked the file. Closing the window ends access. On Linux, signing out does too.
- On macOS, including beside a local collection, [install `local/files`](../../@main/modules/AUTHORING.md#keep-files-between-launches) to read a range, check the size or copy a pick into `app:/data/` before sending it. For a server that needs a SHA-256 digest, see [Hash a picked file](../../@main/modules/AUTHORING.md#hash-a-picked-file).
- On Android, a Kotlin [native module](../../@main/modules/AUTHORING.md) can also put a file where a request can read it. The [`documents` module](../../@main/modules/AUTHORING.md#edit-documents-in-place-on-android) does it for a file that the person picks: call `importDocument`. `app:/data/` is the folder `data` in the `filesDir` of the app, and `app:/cache/` and `app:/tmp/` are the folders `cache` and `tmp` in its `cacheDir`.
- On Windows a [native module](platforms/windows.md) saves its files in `app:/data/modules/<name>/`. On Linux, send a picked file or one in `app:/data/`, which is the app's folder below `$XDG_DATA_HOME/exact`. An app that sends requests there needs [`dataActor`](#keep-a-client-on-linux) to have a native module.
- A missing file, an ungranted path, a number that is not a whole number of bytes, or a range past the end of the file throws and sends nothing.
- The file is opened once. Replacing it during the upload changes nothing. If the open file is cut short, the request fails.
- `Content-Length` is the length of the part. Set `Content-Type` yourself if the server needs one.
- A 307 or 308 redirect sends the same part again from its start. Exact does not retry. After a failure, call again with the same range.
- Sending the file does not count toward the call's time limit. The request fails when no byte has moved for 60 seconds, and an upload runs only while the app runs.
- A server can refuse a request, for example for an expired signature, before it has read the whole part. If it closes the connection at once, `fetch` can throw a lost connection instead of returning the server's reply. On Android it returns the reply.

While an ordinary function sends a file, the other functions in `app.ts` wait for it. Send a large file in parts of a few megabytes, each from its own `send`. Show progress by counting the finished parts, and send only the failed part again.

In an app with `dataActor`, the other functions keep running. While `await fetch(…)` sends a file, `uploadProgress()` from `exact:http` returns `{ loaded, total }` in bytes of the part. When several files are on their way, it adds them up. Return it from another source of the actor, and refresh that resource from an [`every` task](contract.md#timers).

In `exact test`, a [`pick` step](testing.md#steps) supplies the file, and `expect request` can compare the bytes that went out. `exact open` has no app files to send.

On the web, [trusted TypeScript sources](../../@main/web/DATA.md) can save a picked `File` with `await import.meta.storage.fs.writeFile(path, file)` and use `await fetch(url, { method: "PUT", exactBodyFrom: { path, start, end } })` from `exact:http`. The web import returns a browser `Response`. It uploads stored files from `app:/data` and `app:/cache`, as well as temporary crops under `app:/tmp/picked`. Each upload needs `net.fetch self` or one exact origin per grant line. `uploadProgress()` counts the bytes there too, but `loaded` leaves out a file for the page’s own origin. A page that imports it asks the server with a preflight request before each upload. In the same app, [a Rust source can send the part](../../@main/web/DATA.md#send-the-parts-from-rust) on the web.

On iOS, macOS, Android and the web, [crop a visitor photo](../../@main/modules/PACKAGES.md#accept-only-a-photo-of-a-whole-face) with `cropImage` from `@exact/vision`. Grant `fs.read app:/tmp/picked` in `app.ts` and pass the returned path to `exactBodyFrom` to send just the PNG crop. On Android, also grant `fs.read app:/tmp` in `app.json` so that `cropImage` can read a photo from `pickMedia`. To meet an upload limit or remove the location from a whole photo, [resize it](../../@main/modules/PACKAGES.md#make-a-photo-small-enough-to-upload) with `resizeImage`.

### Save a reply to an app file

On iOS, macOS, Android, Linux and Windows, `exactBodyTo` writes the body of a reply to an app file as it arrives. The body never enters the function's memory, so a download can be larger than its 64 MiB.

```ts
import { fetch } from "exact:http";

export const grants = `net.fetch https://media.example.com
fs.write app:/data/videos`;

export function save(url: string, path: string): number {
  const reply = fetch(url, { exactBodyTo: path });
  if (!reply.exactBodyTo) throw new Error(`The server answered ${reply.status}`);
  return reply.exactBodyTo.bytes;
}
```

- A path starts with `app:/data/`. `grants` needs an `fs.write` line that covers it, beside the `net.fetch` line for the URL. Exact makes the folders in the path.
- A reply with a status from 200 to 299 replaces the file once its whole body has arrived. `reply.exactBodyTo` is then `{ path, bytes }`, and `reply.body` is empty.
- Any other reply leaves the file as it was. `reply.exactBodyTo` is `undefined`, and `reply.body` holds the body.
- If the connection is lost, the call throws and the file is as it was. A download runs only while the app runs, and Exact does not resume one. If the app ends in the middle, the next download into the same folder removes the part that arrived. On Windows, a part that another program has open can stay until a later download.
- An ungranted path, a path outside `app:/data/` or a `HEAD` request throws and sends nothing.
- The time limits are those of [an upload](#send-an-app-file), and other functions in `app.ts` wait in the same way.

`exact open` and `exact test` refuse `exactBodyTo`. There, and on the web, read `body`.

A bare `typeof window` returns `"undefined"` in ibex. A single property read behind its own test, as in `typeof navigator !== "undefined" ? navigator.userAgent : ""`, works in every native build.

On the native targets that [accept computed keys](#check-your-code), a function can also call a browser method or follow a chain of properties. Test for the browser before the first read.

```ts
export function openPopup(url: string): boolean {
  if (typeof window === "undefined") return false
  return window.open(url, "_blank", "noopener") !== null
}
```

Use [trusted browser sources](../../@main/web/DATA.md#trusted-browser-sources) to run the browser path on the web. On native, a read of `window`, `document`, `navigator` or a browser property such as `globalThis.document` inside the function throws a `ReferenceError` naming the global if execution reaches it. Keep these reads out of module initialization. Even `typeof navigator.userAgent` reads `navigator`.

A package from `node_modules` gets one more allowance. Inside its functions the native build replaces each read it would refuse with a throw, so the package builds. It does the same for `typeof navigator.userAgent` anywhere in a package, including outside a function, where a package may keep it behind a test the build does not recognize, such as an `if` block. Code that reaches such a throw fails with a `ReferenceError` whose message names the global. If a line in `grants` would admit the call, as `clock` does for `Date.now()`, the message names that grant too. The build still refuses a read that is certain to run while the package loads, such as `(() => window.name)()` outside other functions, and gives its place in the package.

A package can call `Math.random()` directly when `app.ts` declares `crypto.random`. With `dataActor`, this works on Linux, in a standalone Android APK built from source, in a standalone macOS or iOS app, and in `exact test`. Without `dataActor`, it works in native builds and in `exact open`, `exact test` and `exact verify`. Some packages, such as `bignumber.js`, make this call while they load, so they need the grant even if your code uses no random numbers. With [`app-sources`](#keep-a-client-on-the-web), the web build lets a package make the call with or without the grant.

`app.ts` declares grants in one export, one grant on each line:

```ts
export const grants = `clock
crypto.random`;
```

A build reads this value without running the file. It can come from strings, templates, `+`, a list joined in place such as `["clock", "crypto.random"].join("\n")`, and top-level `const` strings declared above it in `app.ts`. The build refuses a value that calls a function or comes from another file, and names the line.

A `secret.keep` name needs a simpler value in two places:

- A source in an iOS app with `auth` in `app.json` [uses the secret in a header](sign-in.md#use-another-secret-in-a-header).
- A hostless test names the secret in `stored secret`, `expect stored secret` or `fail secret`.

There, write all the grants in one plain string literal, such as `export const grants = "secret.keep device.key"`, or in one template without `${…}`. If you use `+`, `join` or a constant, the compiler reports `app-auth-source-secret` for the header, and `exact test` refuses the test steps.

Named sources receive no `Storage` object. Native builds and the hostless runner refuse `sqlite.open` in `grants`. For [data kept on the device](data.md), check which hosts support `persist` and `collection`. If your iOS app needs SQLite, [keep the connection on a Swift module](#keep-a-client-for-one-ios-session) and expose each transaction as one async operation.

On the web, call the clock and UUID functions directly inside a function. The grants in `app.ts` apply to its imports too. Avoid generating IDs inside a resource that may refresh.

Write functions that use only their arguments and constants, so they behave the same on every host. Without [`app-sources`](#keep-a-client-on-the-web), the web refuses more of TypeScript than the native build does, and without `dataActor` it also refuses state outside a function:

| The web refuses | Write |
| --- | --- |
| A top-level `let` or `var`, or a statement such as a call | State in Contract, passed as an argument |
| A top-level array or object, as in `const SIZES = [1, 2]` | `const SIZES = Object.freeze([1, 2])`, with each inner array or object in an `Object.freeze` of its own |
| A top-level `const` made by a call, `new`, a spread or a member, as in `new Map()`, `[...A]` or `SIZES.length` | The value itself, one computed from the constants above it, as in `WIDTH * HEIGHT`, or a function |
| Two indexes in a row, as in `rows[i][j]`, also with `!` between them | `const row = rows[i]`, then `row[j]` |
| A call through an index, as in `steps[0]()` | `const step = steps[0]`, then `step()` |
| `enum`, `namespace`, `declare const`, a `this` parameter | A string literal union, a plain declaration, an ordinary parameter |
| `private`, `readonly` and the like on a parameter of a constructor | A field that the constructor sets |
| A computed name when taking an object apart, as in `const { [key]: value } = table` | A `Map`, and `table.get(key)` |

Casts, `!`, `satisfies` and generic functions work on every host. The [rules for a text key in brackets](#check-your-code) depend on the target. To hear of both, run `exact check web` and `exact check ios` early.

ibex gives a call two seconds to run, with a [fresh deadline after a local operation](#keep-a-client-for-one-ios-session). Waiting for `fetch` from `exact:http` or `exact:fetch` does not count, nor does a direct function from [compiled app code](compiled-app-code.md#call-compiled-code-from-contract-and-typescript) that you import from `exact:app`. Each runtime has 64 MiB of memory and 1 MiB of stack. ibex refuses `eval` and `Function`.

## Check your code

`exact check ios` and `exact check android` compile `app.ts` for named sources with the same compiler as a standalone build. Plain `exact check` includes the iOS check when `app.json` declares `host.ios`.

In native builds, and in `exact test` with the TypeScript tools installed, the compiler can leave a lookup like `labels[code] ?? code` or `rows[i]` to ibex. For a call like `mod[key]()`, use known method names so the compiler can rule out locale methods that need `Intl`.

Builds that also publish the JavaScript module need a number or fixed name the compiler can prove. For a numeric parameter write `rows[+i]`, including on typed arrays. For a text key use a `Map`.

`exact check web`, `exact check macos`, `exact check linux` and `exact check windows` also compile `app.ts`. The preview check in `exact check --strict` validates the `grants` export and flags `sqlite.open` without compiling TypeScript.

Before a release build, add `--release`, as in `exact check ios --release`. For iOS, Android and macOS, the check then compiles `app.ts` with `process.env.NODE_ENV` set to `"production"`. It finds errors in code that a plain check leaves out, such as a call to `eval` behind `process.env.NODE_ENV !== "development"`. For an iOS app with a collection, `exact check ios` does not compile `app.ts`, with or without `--release`.

In an app with no `app.ts` (and on iOS, no collection), `exact check ios --release` and `exact check android --release` also refuse a Contract call to a function that nothing answers. A plain check accepts it. Export the function from `app.ts`, or [answer it in app.rs](rust.md).

[Install the TypeScript tools](start.md#typescript-tools) in the cache. Exact looks for `exact/ts-tools/esbuild-0.28.2-tsc-7.0.2` under `$XDG_CACHE_HOME` and then `$HOME/.cache`. If you set `EXACT_TS_TOOLS_DIR`, Exact looks only there. Set it to the folder that holds `esbuild-0.28.2-tsc-7.0.2`, with `bin/exact-ts-build` beside it for Android.

To check types with another program than the pinned `tsc`, set `EXACT_TS_CHECKER` to its path or to its name on `PATH`. `EXACT_TS_CHECKER=bun` runs `bun check` and needs Bun 1.4.5 or later. On Windows, a name finds only an `.exe` file. Set `EXACT_TS_BUNDLER=bun` to bundle with Bun instead of esbuild: `app.ts` on every host, and on the web also the code of modules, such as a provider in `modules/<name>/web`, an `image-decoder`, or the map and barcode scanner that Exact supplies. It needs Bun 1.4.5 or later, accepts only lowercase `bun` and looks it up on `PATH`. Each setting replaces only its own tool. For example, with Bun on `PATH`, you can run Words without installing either `tsc` or esbuild.

```sh
EXACT_TS_CHECKER=bun EXACT_TS_BUNDLER=bun target/debug/exact test words
```

With Bun, four things differ:

- Bun keeps modern syntax as you wrote it, such as `??=` and private fields. esbuild rewrites it for ES2020.
- In the web code of a module, Bun follows [`paths`](https://www.typescriptlang.org/tsconfig/#paths) in the app's `tsconfig.json`. esbuild ignores them there. Import by a relative path or a package name to get the same file from both.
- In the web code of a module, Bun accepts an `await` outside a function. esbuild refuses it there.
- In the web code of a module, Bun cannot import a file `with { type: "bytes" }`, and the build stops. Both bundlers accept `"text"` and `"json"`.

A web build whose toolchain includes TypeScript uses that copy and ignores both variables.

Without the tools, `exact check ios` and `exact check android` still check the Contract and grants. They warn that they skipped `app.ts` and exit 0 if there are no errors. `exact check android` also warns when `bin/exact-ts-build` is missing, because the build needs it. With `--strict`, these warnings fail the check. An app with `dataActor` requires the tools even without `--strict`.

Without the tools, the web still builds the Words example and reports `web.ts-check-skipped`. Both `exact check macos` and `exact check linux` fail with `contract-ts-tools-missing` for any `app.ts`. `exact check windows` needs the tools when the Contract calls a function of `app.ts`. The `exact test` command needs the tools for imports, for public settings and for `dataActor`. It runs a single-file `app.ts` inline when the app uses none of them.

## Read a public setting

On iOS, Android, macOS, Linux and in [trusted browser sources](../../@main/web/DATA.md#trusted-browser-sources), add `"env": ["API_BASE"]` to `app.json` and read `import.meta.env.API_BASE` in TypeScript. Use the name directly. You cannot copy the `env` object or look up a key with brackets. An app-owned module gets a setting [as an argument](../../@main/modules/AUTHORING.md#give-a-module-a-server-address).

The build uses the first value it finds in the process environment, `.env.local` or `.env` beside `app.json`. A missing value is `undefined`. The value ships in the bundle, so keep secrets out of it. Each declared name must be read in TypeScript or used as a [Contract API base](contract.md).

A setting can also belong to a file that only the iPhone app carries. Every host counts the reads in `app.ts`, in [`share.ts`](../../@main/contract/reference/APP-JSON.md#handling-text-inside-the-ios-share-sheet) and in [`watchos.ts`](../../@main/contract/reference/APP-JSON.md#an-apple-watch-app). For example, with `"env": ["API_BASE", "SHARE_LABEL"]`, read `API_BASE` in `app.ts` and `SHARE_LABEL` in `share.ts`:

```ts
export function submitShared({ score }: { score: string }) {
  const label = import.meta.env.SHARE_LABEL ?? "Saved";
  return { outcome: "done", message: `${label}: ${score}` } as const;
}
```

The web build accepts both names, although it does not carry `share.ts`. A name that none of these files and no API base reads is refused with `Remove unused SHARE_LABEL from app.json env`.

## Choose where logic goes

- A short calculation over state: a `derive` in Contract.
- A longer calculation, parsing or formatting: a function in `app.ts`.
- Heavy compute, zero-JS builds, or native libraries and frameworks: [compiled app code](compiled-app-code.md), called directly from Contract or synchronously from `app.ts` via `exact:app`.
- A request to a server: a `source` in Contract.
- A platform feature, such as the camera or a file: a standard package or an [app-owned module](../../@main/modules/AUTHORING.md).

A Contract source can call [Rust](rust.md) on every host. Each source has one implementation, so `app.ts` and `app.rs` can live beside each other. For local writes on macOS, `host.macos.store` selects `store.rs`.

An app-owned module can answer its `async` and `read` operations [in Rust](../../@main/modules/AUTHORING.md#write-a-provider-in-rust) on iOS, macOS, Android, Linux, Windows and the web. `app.ts` can await the module's `async` operations, on Linux and Windows within the limits listed under [Wait for a promise](#wait-for-a-promise). Request a `read` operation from a Contract resource, not from `app.ts`.
