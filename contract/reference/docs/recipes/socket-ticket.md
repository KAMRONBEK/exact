<!-- Published on exact.expo.dev. Keep contributor notes, LLPs, and checklists in README.md or issues/. -->

# Recipe: subscribe to a WebSocket on the web

Open a declared WebSocket on a web page, subscribe to a feed, and show the latest price it sends.

**Targets** Web

Use a declared WebSocket when a feed waits for a subscription before it sends
the first price. In `app.contract`, point the subscription at the **source** `book`.
The resource `last` starts empty. Each text message must contain one
JSON value of type `Book`, for example `{"price":42}`.

```contract
type Book = { price: number }
source book() -> Book:
  url "wss://stream.example.com/ws"
source subscribe(method: string, params: string[]) -> bool:
  socket book
  body json

component App:
  resource last = book() as shape Book?
  mutation joined as shape bool queue
  state status = "Connecting"
  action opened:
    status = "Waiting for a price"
    send joined = subscribe("SUBSCRIBE", ["depth.200ms.SOL_USDC", "trade.SOL_USDC"])
  action record:
    status = "Live"
  action closed:
    status = failed(last) ? "Feed failed" : "Closed"
  action reconnect:
    refresh last
  view:
    column:
      text (failed(joined) ? "Subscription failed" : status)
      text (match last { case some(book) => book.price.toString(), case none => "No price" })
      button "Reconnect" press=reconnect
```

In `app.json`, grant the origin and name the resource that receives messages.

```json app.json
{
  "app": {"id": "dev.example.feed", "name": "Feed"},
  "grants": ["net.websocket wss://stream.example.com"],
  "event_streams": {
    "last": {"on_open": "opened", "on_event": "record", "on_end": "closed", "idle_ms": 60000}
  }
}
```

`send` writes one JSON object with the parameter names as keys. The mutation
returns `true` when the browser accepts the message. An acknowledgement from
the service arrives separately on the stream. Use `queue` for several sends
in order. Each send belongs to the connection open during its action.
If there is no open connection, or it closes before the send leaves the
queue, the send fails with `InvalidStateError`. This includes a send in the
same action as `refresh last` or closing the resource gate. To send on the
new connection, use `on_open`.
More than 1 MiB waiting in the browser fails the send with `QuotaExceededError`.

Each message renews the idle deadline. Silence for 60 seconds, a binary
message, invalid data or a message over 64 KiB ends this stream with a
failure. Reconnect explicitly with `refresh last`. Each new connection runs
`opened` again. Closing the resource gate or leaving the page also closes
the connection.

## Authenticate the connection

If the service selects a subprotocol, add
`header "Sec-WebSocket-Protocol" "graphql-transport-ws"` to `book`.
The browser cannot attach an Authorization header. For a service you control,
you can authenticate in the first JSON message.

If the service requires a single-use ticket in the upgrade URL, use a
[trusted browser source](../../../../web/DATA.md#trusted-browser-sources).
A declared stream has a fixed URL. Never bake a ticket into it. Request a
fresh ticket over authenticated HTTPS for each connection, consume it once
on the server and redact it from logs.

`exact check web` and release builds require `wss:`. To test a loopback
server over `ws:`, use `exact --static-web build . --dev --out dist` with
a matching grant. These declarations require a standalone web entry.
