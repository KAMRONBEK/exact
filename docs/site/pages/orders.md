# Send an order once

A phone can lose its connection, or the system can end the app, just after a person pressed **Buy**. The order may have reached the server or not, and a second press can buy twice. With `keep`, Exact saves the request before sending, retries the same bytes and id through a relaunch, and settles an uncertain outcome with the server.

The server has a part in this. [What the server does](#what-the-server-does) is as necessary as `keep`.

## Know what a failure means

Without `keep`, `on failed(e)` receives a `Failure` with `code`, `message` and `reason`. `message` is a displayable detail; `reason` is the server's refusal string, or `""`.

| `code` | What is known |
| --- | --- |
| `offline` | This attempt was not sent |
| `unknown` | A connection failed, or an intermediary answered 502 or 504. The server may have done the work |
| `timeout` | No answer came in time. The server may have done the work |
| `refused` | Exact did not allow the request, or the answer was too large. In the second case the server has answered |
| `error`, or a server's refusal string | Inspect the message and the server's records; this alone does not prove a write was undone |

Use `keep` when repeating the write could buy or charge twice. With `keep`, connection failures and timeouts cause retries, rather than calling `on failed`. The handler receives a definite refusal, `storage` when the first record cannot be saved, `offline` when the sending time ends without a possible delivery, or `closed` when closing proves that nothing happened. A refusal of a repeat reaches it only after closing confirms that result. A lost operation stays visible through `operation`, rather than calling the handler. The server may have made its change, so the resources that `refreshes` names are asked again.

## Keep a purchase

```contract
type Placed = { id: string }

api shop:
  url "https://shop.example/api"
  refusal "error"
  source order(sku: string) -> Placed:
    post "/orders"
    header "Idempotency-Key" "{operation}"
    body json
    timeout 20000
  source close() -> Placed?:
    post "/orders/{operation}/close"

component App:
  state problem = ""
  state receipt = ""
  mutation bought as shape Placed
    keep 5m
    closes shop.close within 30d
    then thanks
    on failed(e):
      problem = e.reason == "" ? e.message : e.reason
  action buy:
    problem = ""
    receipt = ""
    send bought = shop.order("tee")
  action thanks:
    problem = ""
    receipt = match bought { case some(r) => r.id, case none => "" }
  action cancel:
    bought = none
  view:
    column gap=8:
      button "Buy" press=buy disabled=pending(bought)
      match operation(bought):
        case some(o):
          if o.state == "sending":
            text "Sending…"
          if o.state == "waiting":
            text "Saved. We'll send it when you're online."
            button "Cancel order" press=cancel
          if o.state == "checking" || o.state == "closing":
            text "Checking your order…"
          if o.state == "lost":
            text `We can't confirm this order. Give support this number: ${o.id}`
        case none:
          text "" display="none"
      if problem != "":
        text problem
      if receipt != "":
        text `Order ${receipt}`
```

- `keep 5m` is how long Exact goes on sending. Choose the time in which the person still wants it: minutes for tickets, a day for a message.
- `closes shop.close within 30d` names the request that settles an operation, and the server’s retention time. Exact closes when sending expires, a repeat is refused, or the app cancels, if a server may have an attempt. Without `closes`, such an operation becomes `"lost"` after its in-flight attempt ends.
- `{operation}` is the operation's id. Every attempt and the closing request have the same one.
- `keep 5m for member` ties the operation to an app’s member id. `for` accepts a string or an optional string, including a state or an account field. `""` and `none` identify the guest owner. Other owners neither see nor send the operation; it resumes when its owner returns. Apps with sign-in need an owner. Keep that identity available after a relaunch.
- `queue` before `keep` lets several wait in order. Without it, a `send` while one is open does nothing.

`pending(bought)` stays true throughout saving, waiting, retrying and closing. Keep the Buy button disabled for that whole time. `operation(bought)` is optional; match it before reading `id`, `since`, `attempts` or `state`.

`bought` has the answer after a relaunch too. `then` can run again if its acknowledgement was not saved. Set states or open an order using the answer; do not rely on a form that disappeared at relaunch. Bag cleanup needs a persisted submission snapshot and must leave later additions alone, also on a repeated callback. [Softwear’s checkout](../../@main/apps/softwear/app.contract) shows this.

`bought = none` cancels. If no server can have the request, it is gone at once. Otherwise Exact asks the server to settle it, and the person learns whether the order was made.

Exact saves the request without encryption: in IndexedDB on the web, and in the app’s private folder on native hosts. Pass a card as the token that the payment provider gives you, never as its number.

`keep` is accepted on web, iOS, macOS, Android, Linux and Windows. On Linux, an app whose collection has `partition account keep-sealed` cannot use kept mutations. All other targets, including tvOS, watchOS and terminal, refuse `keep`. The prebuilt host of `exact dev ios` cannot run it. From a source checkout, `exact dev ios` builds a host for the app; otherwise run `exact build ios`. For a simulator, run `exact build ios --sdk simulator --profile direct`, then install and launch the resulting app with `xcrun simctl`.

## Keep a purchase for the signed-in person

An iOS or macOS app with [records for each account](sign-in.md#keep-records-per-account) can keep a mutation too. Name the account with `for account.subject`:

```contract
type Note = { id: string, title: string }
type Account = { state: string, subject: string, error: string }
type AuthOutcome = { ok: bool, code: string, message: string, retryable: bool }

source order() -> string:
  url "https://shop.example/orders/{operation}"
  method "POST"
  header "Authorization" "Bearer {secret:auth.access_token}"

collection notes: Note key id origin:
  order (title)
  partition account keep-sealed

component Shop:
  resource account = exactAccount() as shape Account
  mutation entered as shape AuthOutcome
  mutation left as shape AuthOutcome
  mutation bought as shape string
    keep 5m for account.subject
  action signIn:
    send entered = exactSignIn()
  action signOut:
    send left = exactSignOut()
  action buy:
    send bought = order()
  view:
    column gap=8:
      if account.state == "signed-in":
        button "Buy" press=buy disabled=pending(bought)
        text bought ?? "Nothing ordered"
        button "Sign out" press=signOut
      else:
        button "Sign in" press=signIn
      list virtualized=true height=384 estimated-item-height=48:
        for note in notes:
          row height=48:
            text note.title
```

Use this `app.json`, with the addresses of [your sign-in service](sign-in.md#configure-sign-in):

```json app.json
{
  "app": { "id": "org.example.shop", "name": "Shop" },
  "auth": {
    "kind": "oauth2-pkce",
    "issuer": "https://login.example",
    "authorizationEndpoint": "https://login.example/authorize",
    "tokenEndpoint": "https://login.example/token",
    "clientId": "shop",
    "scopes": ["openid"],
    "callback": "org.example.shop:/oauth",
    "secret": "auth.access_token"
  }
}
```

Run `exact check ios` or `exact check macos`. The compiler refuses `on failed` in an app with a collection, so leave it out.

## What the server does

1. **Look up the id first**, before any check that can refuse, except the one of the credentials. An id belongs to one account: answer 409 to any other.
2. **Do the work and store the answer in one transaction**, under the id. Store refusals too.
3. **Answer a repeat with the stored answer.** Refuse with a status like 422. Exact reads 408, 409, 425, 429 and 5xx as "not decided yet", and asks again.
4. **Settle on request.** The closing request returns the result of an order that was made. Otherwise, also after a refusal, it answers `null`, and marks an unknown id as closed. A closed id is refused for good, because the order itself can still arrive late.
5. **Remember results, refusals and closed ids for `within`**, counted from the decision or the id’s timestamp, whichever is later. Answer 409 to an older id on both endpoints. The id is a UUID of version 7; its first 48 bits are its time in milliseconds.

[Softwear’s server](../../@main/apps/softwear/server.ts) uses `once` for both requests. It is a demo without authentication; a real shop must also enforce the account check.

If the work calls a payment provider, store the id as "working" before calling it and answer 409 meanwhile. Pass the provider an idempotency key derived from the id. Recover an unfinished claim by asking the provider; account for its key retention time too.

## Test the interruptions

Run `exact verify` and read the `kept-interruptions` claim of each mutation. It takes one press that sends the order and repeats it with an interruption at each step: a lost connection, a relaunch, an update and its rollback, another account, a second window and a failed save.

The walk gets no HTTP answers, so it cannot reach a purchase that waits for a stock check. Write a test in `app.test.contract` that gives the answer and presses the button, and the claim starts from that test.

A `held` claim covers those cases against a model of a server that follows the five rules. It does not test every path through the app, or what `then` does.

Test your own server for the five rules. Send the same id twice at the same time, repeat a refused order when it could succeed, close an id and then send it, and send an id that is older than `within`. [Softwear's tests](../../@main/apps/softwear/server.test.ts) do these.

## Follow one order

The `id` from `case some(o)` above is the same on the person's screen, in every attempt's request and in the server's record of operations. Show it, small, beside a state that lasts, so that a person can read it to support.

A record with a result identifies the order. One that is closed or refused proves that the order was not made. A missing one proves neither: an attempt may still be on its way, or the server may have lost its records. Settle the id before you invite the person to order again.

To see why an app stopped, send the id to your own diagnostics after a relaunch, with `attempts` and [`exitReasons()`](../../@main/modules/PACKAGES.md#read-how-the-app-ended-before). Compare their times before you blame an exit for a retry.

## Recover from a bad day

**An order hangs in "checking".** Look up its id. If the server is stuck on it, settle it there: store its result, or close the id. The app learns it with its next request. Never delete the row, because a late copy of the order would then be done.

**The server was down.** Nothing is needed in the app. While the app runs and storage works, retries back off from about 1 s to 30 s with jitter; a launch retries immediately. Orders whose time in `keep` is over are closed instead of sent.

**The server lost data.** A restored backup can lose decisions. Refuse affected ids with 409 on both endpoints until you reconcile them with durable order or payment records. Never interpret a missing row as proof of no order.

**An update is bad.** Publish the last good code again, [signed](../../@main/toolchain/guides/app.md#sign-an-update) with a higher sequence, because an app refuses a lower one. It normally takes effect at the next launch. An app that cannot start goes back by itself to the last release that worked.

An open order survives both: the app sends the bytes that it saved, whatever release runs. So the server must go on answering the requests of older releases. An answer that the running release cannot read shows as `"lost"`, with its id.

Before a release, `exact push --check` compares the types of saved states and kept answers, when it has the manifests of both releases. Without them it reports `admitted-no-evolution-check`, which means that it compared nothing.
