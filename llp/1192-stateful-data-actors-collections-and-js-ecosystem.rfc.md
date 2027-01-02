# LLP 1192: Unified stateful data actors, the collection vertical slice, storage bake-off, and JavaScript SDK readiness

**Type:** RFC
**Status:** Draft, 2026-11-25
**Systems:** `engine/api/`, `engine/wire/`, `data/actor-api/`, `store/`, `loader/`, `data/`, `js/admit/`, `web/`, `apple/`, `explore/`
**Governs:** `engine/wire/tables/actor_v2.toml`, `engine/wire/src/budget.rs`, `data/actor-api/`, `js/admit/`, `loader/src/lib.rs`, `apple/src/mac_calls/`, `js/ibex/src/actor.rs`, `android/hybrid/src/data_actor.rs`
**Related:** LLP 1172 (P1, P2, P3, P5, P9, P11, P12, P13, P14, P16), LLP 1172.000, LLP 1172.003, LLP 1172.005, LLP 1172.006, LLP 1172.008, LLP 1172.009, LLP 1172.016, LLP 1172.017, LLP 1172.024, LLP 1172.026, LLP 1172.026.004, LLP 1172.026.004.000, LLP 1172.026.004.001, LLP 1177, LLP 1177.010, LLP 1177.023, LLP 1185, LLP 1185.000, LLP 1185.002, LLP 1191, LLP 1193, LLP 1194, LLP 1203, LLP 1203.000, LLP 1207

## Properties

| Id | Statement | Check | Status |
|---|---|---|---|
| `1192/apple-session-actor` | The declared Apple sources share one realm between navigation resets. Other exports stay isolated. A reset or a containment failure revokes pending work (D1). | `cargo test -p exact-apple-session --features data-actor --lib seeded_data_actor` | holds |
| `1192/linux-session-actor` | On Linux the declared sources share one realm in each window between navigation resets. A reset or the end of the window cancels their requests, closes their sockets and drops late replies (D1). | `cargo test -p exact-linux --features query-needs,web-writes,data-actor --lib -- data_actor::` | holds |
| `1192/stateful-actor-wire-v2` | `data/actor-api/` and generated table `engine/wire/tables/actor_v2.toml` govern stateful data actors with stream sequencing, credit bounds, `DecodeBudget`, ordering keys, durable `op_id`/`Unknown` recovery, cancellation at `Engine::deliver`, and binary transferable framing (D1). | — | unmeasured |
| `1192/collection-vertical-slice` | Retired (`store/collection-slice/` is retired per LLP 1207 D4): effective-row overlay and durable outbox moved above the collection into `sync/` (LLP 1203 D1; in-engine versions superseded), rekey on confirmation is not needed while keys are drawn on the client (LLP 1203.000), secondary orders and counted prefixes are not owed by `store/collection` (LLP 1203 D1), and the resident bound and `Overflowed` state are deferred with no beta app consumer (D2). | — | unmeasured |
| `1192/web-storage-bakeoff-gate` | Retired (superseded by LLP 1207 D4): Exact's own byte store ships on every platform behind `store/api` (browser Format 1 on web, native Format 2 on devices), with `store/sqlite` kept only as the native measurement yardstick and power-cut rig arm (D2). | — | unmeasured |
| `1192/guarded-js-sdk-admission` | `js/admit/` enforces a total `(origin × position × guard)` table amending `LLP 1172.005 E17` (admitting granted `E14` deterministic globals under read-marking, build-refusing ungranted app nondeterminism and unknown syntax, trapping unproved `node_modules` foreign globals), paired with bounded ≤ 4 MiB streaming uploads (D3). | — | unmeasured |
| `1192/os-suspension-and-flush-safety` | iOS `ActivePrewarm=1` gates pre-UIKit work, store-owner shutdown releases all App Group SQLite `-shm`/`flock` locks cleanly before suspension, strict preconnect transmits zero HTTP bytes prior to `Store::commit(..., Durability::Strict)` returning `Ok`, and Web Locks enforce total ordering (D4). | — | unmeasured |

## Summary

Three parts of exact3's data architecture currently move on uncoordinated seams (`LLP 1185.002`):

1. **Unreconciled worker and actor contracts:** `LLP 1172.026` assumes two web workers (Worker 1 running app source code and sockets; Worker 2 running the Collection Engine and OPFS byte store), whereas `LLP 1177.023` builds a stateless serial web worker (`engine/wire/tables/call.toml` v1) refusing stateful modules and streams until its §5.1 actor contract exists — while the planned native JS carrier (`js/runtime/`, not yet in the tree; `js/` currently holds only `js/value/`) also awaits §5.1. Meanwhile, `LLP 1177.023` measured 4.6 ms of main-thread JSON argument encoding at 8.4M UTF-16 units, violating `LLP 1172.005 E7`'s 2 ms budget.
2. **Bottom-up web storage ahead of consumers:** `store/web/src/` (5,499 lines; ~7,264 lines across `store/web`, `store/web-host`, and `store/reader`; 58.8/64 KiB Brotli) implements custom OPFS LSM Format 1 with zero callers above `store/`, while off-commit-checkpoint SQLite over `opfs-sahpool` already cleared the slow Android phone commit bar and native hosts stay on SQLite (`LLP 1185.002 D2`). Three collection semantics remain unbuilt (`LLP 1185.002 D1`): pending outbox writes did not propagate into derives/counts/results, optimistic forms covered `insert` only (not `patch` or `remove`), and realistic boards drive ~40 secondary indexes (~64 key rewrites per drag).
3. **Ecosystem and OS lifecycle traps:** Pure-JS backend client SDKs routinely fail static global bans on guarded feature probes (`typeof window !== "undefined"`), uploads above 64 MiB hit eager buffering, and mobile hosts face iOS `ActivePrewarm=1`, App Group `0xdead10cc` terminations (including SQLite `-shm` locks and `data/src/lib.rs:56-72` `flock`), 30–100+ ms flash sync send latency, and Web Lock AB/BA deadlocks (`LLP 1185.002 D3–D4`).

This RFC establishes four buildable decisions (**D1–D4**), stages the Collection Engine slice cleanly (`S2a` → `S2b` → `S2c`) right behind a minimal `§5.1` actor seam + `DecodeBudget`, and fixes every wire-authority, store-owner, and suspension boundary.

## 1. Decisions (D1–D4)

### D1. Version 2 Stateful Data-Actor Contract (`engine/wire/tables/actor_v2.toml` + `data/actor-api/`)

When a native session actor retires, the runtime revokes access to secrets,
HTTP and the turn host before calling `return()` on its iterators. Cleanup
can release local state but cannot restore a token after sign-out, send a
request or open another socket. Cancelling one reader in a live actor
leaves the actor's grants in force.

A session actor can coexist with prerendered routes. For each `render=build` route the compiler checks the app root, the selected screen and its ancestors, layout components and their transitive uses. Provider requests, fallback sources and page enumeration count. Any reachable app source may run the shared TypeScript module, so an uncertain call fails admission with the route and source. A static landing page loads no actor code (`bun test web/tests/app-client-browser.test.mjs -t "prerendered landing"`).

#### Android session driver

The first call starts the worker. Only an app that uses the network waits
for the launcher to install its clients. A queued call keeps the scope that
issued it, so a reset before launch cancels it too. If the worker cannot start,
the owner wakes and fails the calls already waiting. One worker runs calls, iterator pulls, replies
and socket events. Between jobs it checks silent sockets and gives one due
timer a turn, so a busy queue cannot starve either.
The owner changes the reply queue on every navigation reset, before asking
the engine to retry outstanding reads. A value already in the old queue
cannot reach the next user. The worker retires the old realm before
starting the next call. A reset or the end of the session cancels the requests from
the owner's thread and closes the sockets with code 1000. Once the reset returns,
nothing that the old turn still asks for reaches the network. A read still
in Keystore returns no secret to that turn. A reset and the final rename
or removal of a secret take the same lock. Neither the lease wait nor
encryption holds it.

A standalone Android APK binds the source names at build time and wakes the window
owner through the same callback as a login change. Each of up to eight HTTP requests
uses a thread and the client of `exact:http`. One request may serve several callers.
A reset revokes the request immediately. A thread inside a system name lookup
can exit only once the lookup returns.

Development and release APKs support WebSockets and `exact:secrets`.
A release requires secure WebSockets, including in grants the bundle drops.
Only a module that keeps a `net.websocket` grant links the actor's socket
client and checks for silence. Sockets alone link no HTTP client. Compiled
code gets its own HTTP client only with a `net.fetch` grant in `app.json`.
Sockets use the WebSocket client of
compiled libraries, which asks Rust for the addresses and port to dial. Rust resolves the
name and applies the address check of `exact:http` with the `net.websocket`
grants, so the connection cannot follow a second lookup or a proxy elsewhere.
The client counts the fragments of a message and closes with code 1009 past 1 MiB,
before it copies them. A write that fails closes only its own connection.
The actor reports code 1006 with an empty reason when a connection ends
without a closing handshake. A call can settle in the close handler even
when the failed socket was its last source of events. At most one message of a socket waits for the worker. A socket that is silent
for 60 seconds gets a ping, and ends when 60 more bring nothing. `exact:secrets`
encrypts each saved secret with a key from Android Keystore. Rotation keeps
the activity, so the session and its actor survive.

Installed hosts, host packs, the Play profile and apps with signed updates
refuse `dataActor`, because the APK binds the source names. An app with `rust.module`
cannot have WebSockets or secrets in the actor. An app with host sign-in
or compiled sources can. Android does not add a host login's bearer to
the actor's WebSocket handshake. Only a grant for compiled code installs
the compiled socket factory. Each library opening gets its own pool with
a 64 MiB message limit. Only the actor's pool uses the actor's address
checks and 1 MiB message limit. Closing a connecting socket removes its
entry. A late lookup can only name that socket in that pool. The actor
keeps increasing socket numbers across resets, and a new login cannot
receive the old reply.

The window owner sends the module calls of the actor to Kotlin, through the
queue that the other calls of `app.ts` use. A call belongs to the realm, because
several sources can await the same promise. It therefore continues when its first
caller leaves. Each ticket carries the realm number. When a reset or fault
retires the realm, the worker advances that number before waking the owner.
The owner checks it before passing a call to Kotlin or accepting a reply,
even while the retirement event is queued. It cancels only calls Kotlin
received. An empty reply rejects the shared promise with `targetGone`.
Operations that require a press to present a screen belong in Contract.
The compiler refuses their TypeScript imports by name.

The APK links actor module tickets, cancellations and ownership checks only
when Kotlin providers are staged and the actor can call one. The TypeScript build
bundles the exports of `dataActor.sources` alone and records in `actor_modules`
whether a module binding is left. That bundle keeps module initialization, which the
actor runs too. A build with a source map records nothing, and the actor then links this
part if any source can call a module. Calls from Contract and from other sources need
only the providers.

Ibex marks the requests that a source makes from its invocation until it first
waits or returns (`LocalRequest::before_wait`). On Android, Linux and Windows only
these carry the press that started the mutation, in the actor and in every other
source. Module initialization runs before that interval. Outside the actor, `fetch` of
`exact:http` blocks the turn and can take as long as the network does, so calling it
ends the interval, whether it returns or throws. iOS and macOS give no press to a request
of TypeScript. An Android actor built with `exact_no_actor_modules` marks nothing.

Android supports a session actor alongside a device collection. Each module
stream keeps one Kotlin ticket across pulls. The iterator opens during
its first `next()` so a loop before the first `await` belongs to the source
that started it (LLP 1172.008.003 D3). The last caller
leaving, a loop closing or a realm ending retires that ticket. A pull carries
the next promise on the same ticket and admits one sample. If the provider
ends or fails between pulls, the next pull receives that outcome. When the
last caller leaves, the worker rejects any pending pull so the loop can run
its cleanup. The account provider reports sign-out success independently
of the fields the app reads. A successful sign-out or a refused token refresh
ends that window’s client without retrying its reads. A cancelled sign-out leaves it running.

With `exact-ts-build` and its TypeScript tools installed, run the
[Android session tests](../android/hybrid/tests/data_actor.rs), including the
generated bindings for `@exact/location` and `@exact/clipboard`, with
`EXACT_ANDROID_ACTOR=other,notes RUSTFLAGS="--cfg exact_android_canvas --cfg exact_native --cfg exact_native_views --cfg exact_local_calls --cfg exact_app_http --cfg exact_app_upload --cfg exact_app_download --cfg exact_app_sockets --cfg exact_actor_sockets --cfg exact_android_open_url" cargo test -p exact-android --features data-actor --lib --test all -- data_actor:: --include-ignored`.

#### One Apple actor per session between navigation resets

A standalone app can use a session actor on macOS, including Mac App Store
releases, and in direct, App Drop and App Store builds on iOS. Both hosts refuse
`delivery.json` because updates do not bind the source list or WebSocket
transport linked into the binary. Both hosts refuse release grants that allow
cleartext WebSockets. Run `cargo test -p exact-cli --test all seeded_data_actor`
to check these product boundaries.

In `app.json`, `dataActor` has scope `session-reset` and a
`sources` array naming 1 to 256 distinct Contract app sources exported by `app.ts`.
The host indexes the names once and runs the listed sources in one realm, so a
read sees what a write left in module state. Every other export keeps the
fresh realm per call required by LLP 1208 D3, even in the same bytecode file.
A session has one actor. Separate lists would need a rule for the order of
calls between realms, and no app has asked for one.

The first call creates a realm on the session worker. Its key combines the
session, navigation reset epoch, SHA-256 of the admitted bytecode and runtime
generation. In a macOS or iOS account app, each window owns one worker
with its own realm, reply queue and readers. Closing a window drops its worker.
A login change drops every worker. A navigation reset retires only that
window’s actor. Check with `account_readers_follow_their_window_and_login`.
A window records each mutation when the action sends it. Its send number
identifies the login even if the mutation waits in a queue and receives a
ticket after the reset. Reads use their ticket number. A guarded reset
ends old sends in every window, and an unguarded reset ends them only in
the window that reset. The engine issues each failure under the current
reply authority, including for calls already dispatched. Calls from the
reset action itself belong to the new epoch. The worker checks the issuing
epoch before dispatch and the door checks it again at delivery, even after
waiting for the store lease. A token refresh preserves the login and realm.
On iOS and macOS, each new actor WebSocket resolves its name off the worker
and checks every address against the module’s `net.websocket` grants before
opening. One grant refusal ends the attempt. The transport tries the checked
addresses in the same order and at the same intervals as HTTP (LLP 1266.000).
Only the first connection ready for the upgrade may send it. The others
close before sending any HTTP headers. TLS and the upgrade use the original name.
A close or reset during lookup cancels the opening. In an account app the
door checks the login after lookup and keeps the addresses if it has to wait
for the lease. Check with `cargo test -p exact-apple-session --features data-actor --lib actor_tests::sockets`
and `cargo test -p exact-macos --test socket_streams an_actor_waits`.

The account worker runs timers, socket events and iterator pulls as
serial turns. When a timer and a queued event are both ready, they alternate.
The host checks that the login still owns the socket before handing each
message to the transport. Each iterator step waits for the door to commit the previous
one on its original ticket under the login lease. The actor owns the
socket and closes it when its realm ends. Only the handshake visits the
door. The actor needs a `net.websocket` grant, and the door adds the bearer
only for the issuer origin, matching `wss` to `https` and `ws` to `http`.
The host drops an echoed token and ends the connection. A refresh leaves
existing sockets alone. Only a bundle with a socket grant links the transport.

The account worker can await a complete
`exact:http` reply. Each hop needs its own `net.fetch` grant and uses the
addresses checked by the HTTP carrier, including on a token retry. The door
removes the fragment before matching the issuer origin and sending the request. Only the account door
may add the bearer, while signed in and for the issuer origin. A 401 uses the same
refresh and single retry as a declared request. If a reply echoes the
bearer, only a 401 status may pass through. The door checks the login,
navigation epoch and realm before resuming a shared promise. Each call
keeps its own engine ticket. Retiring the realm cancels its HTTP requests
even if the engine still expects a mutation result. This includes retirement
by Ibex when a call exceeds its time or memory limit. Only a build with
an HTTP actor links the Swift relay and reads its port from the request.
In apps without a host login the author must reset navigation
at sign-out and on every change of user. State changes alone preserve the
realm. Every navigation reset retires it. Unguarded resets stay local to the
window. Guarded routes keep their existing shared authentication fence.
Closing the session or replacing the worker on reload, update or rollback
ends the instance. Queued calls cannot start in the replacement.

The pump records the epoch of each outgoing actor ticket. It sends every
completion through the engine with the original capability. A reset can
overtake a resource call before the worker knows whether it returns an
iterator. A resource that still awaits that call asks again on a fresh ticket
(LLP 1209.001 D1). For a mutation or a page, the pump
replaces the retired actor's result with a source-named failure. Replies
from outside the actor pass through unchanged. The engine decides whether
the caller can still receive the answer. A provider operation belongs to the
actor instance so that losing one caller does not strand others waiting on
the same promise. The actor also owns its outstanding HTTP requests. A reset cancels
their tasks and retires their promises even if a network reply is in transit.

On Linux each window owns its actor, in development and release builds. The realm
has a worker thread of its own beside the worker of the other exports. The window
takes the actor's calls out of the turn, keeps the reset epoch of each and drops a
reply from an earlier one. A reset or the end of the window cancels the requests
from the window's thread, so a worker in the middle of a turn cannot delay it. The
worker then closes its sockets with code 1000. Each new socket passes the address
check of `exact:http` with the `net.websocket` grants, and dials only an address that
passed. It needs `wss://`, except for a numeric loopback address under
`exact dev linux`. `exact:secrets` keeps its values in
the desktop keyring, in the namespace that the Rust data sources use. The actor has
a presenter of its own, `exact-linux-script-actor`, and one for an app with a device
collection, `exact-linux-origin-script-actor`, so the other presenters link none of
this. Beside compiled app code or packages the build links the actor into the app's
program. There the window hands each call to the part that owns its source. The
packages answer both the actor and the other sources of `app.ts` through one gate,
and a reset or the end of the window cancels what the actor asked of them.
A document store answers its own sources on the window's worker, and the actor keeps
its thread. The presenters of documents and of signed updates link the actor with the
feature `script-actor` and end their protocol with `+client`, so a build can name what
is missing. The actor's presenter names drags with `+transfers`. An update at the next
launch opens the signed `app.ts` in the same windows as an unsigned app. Live updates
replace the view in an open window, where the client of the earlier code would
outlive it, so the build refuses them beside an actor. A live
activity and a drawing presenter have windows that run no `app.ts`. The build refuses
these by name, and an account's collection and a Rust query worker.

`exact test` runs the actor too, on the one thread of the session's
TypeScript functions. A test step plays the network, so a held request leaves
that thread free for other calls of the actor. `exact open` and `exact verify`
refuse the declaration: they restore a session by replaying its journal, which
does not record what the module kept.

On the web, on Linux, in standalone macOS and iOS apps and in
`exact test`, a resource can read successive answers from an actor's async iterator
(LLP 1209.001 D1). The wider wire protocol below remains unmeasured.
LLP 1209.001 D1 specifies the supported operations and
the effect of a failure.

#### Design

Keep the three execution roles strictly separated (P12 — one owner per process):
- **Stateful JS module actor (`LLP 1177.023 §5.1`):** Web Worker 1 (`trials/worker-carrier` → production worker) and the planned native JS carrier (`js/runtime/`, `LLP 1172.006`, when landed — never a blocker for S1 or S2).
- **Account-partition store/collection actor (`store/collection/`; the earlier `store/collection-slice/` crate is retired per LLP 1207 D4):** owns durable collections per `(app_handle, account_partition_id, account_partition_epoch)` (Worker 2 on web; store thread on native), with the outbox and effective-row overlay placed above the collection in `sync/` (LLP 1203 D1).
- **`engine/carrier` (`LLP 1172.005 E20`):** remains the session-scoped native subprocess answering one session's `deliver` calls and ending with the session.

Fix the shared actor contract in **`data/actor-api/`** (W3) and add a separate generated wire table **`engine/wire/tables/actor_v2.toml`** (`version = 2`, leaving `engine/wire/tables/call.toml` v1 untouched; `LLP 1177.023 §6`). S1 also defines the workspace's single **`DecodeBudget`** interface inside `engine/wire/` (reused by `LLP 1193 S4` for `game/store/` and `studio/server/`, P11) with explicit defaults: `max_bytes = 16_777_216`, `max_text = 4_096` (from `call.toml` v1), `max_alloc_bytes = 16_777_216`, `max_items = 67_108_864`, `max_depth = 64` (matching `plan/src/bytes.rs`).

1. **Identity, generation, and fencing (consuming `LLP 1191 S0` `InstanceKey`/`Owner` & `LLP 1185.000 D4.2`):**
   - Preserve distinct authorities: `carrier_generation` (transport lifetime), UI `InstanceKey` / `Owner` (`LLP 1191 S0`), `account_partition_epoch` (single writer: the account/session partition owner on sign-out, broadcast to sibling tabs via `BroadcastChannel` + persisted epoch check on web and Darwin/`NSFileCoordinator` on Apple; `LLP 1172.009 E15`), and runner-minted `DurableOpId` (`LLP 1172.005 E11` `Durable` capability class).
   - Stateless one-shot modules use a fresh realm per call (LLP 1177.023 §5.2). The only external import the native bundle may retain is `exact:http` for an engine-issued mutation (LLP 1209.001 D1). Stateful actors opt in explicitly in their declaration.
2. **Stateful wire protocol v2 (`engine/wire/tables/actor_v2.toml`):**
   - Define frames for: stream open/resume (`stream_id`, monotonic `seq: u64`, `resume_cursor`), `Credit { stream_id, delta_items, max_bytes }` backpressure (bounding queued deltas and memory independently of frame rate), `Delta { stream_id, seq, ordering_key, shape_id, bytes }`, `StreamEnd { stream_id, outcome }`, actor `Prepare { op_id, target }`, and `Ack { op_id, fate }`.
   - Enforce duplicate (`seq ≤ last_seq`) drop, gap (`seq > last_seq + 1`) refusal/resync, per-frame `VersionDisagreement` refusal on version mismatch (never retiring a healthy carrier on an unauthenticated version byte), actor restart/resume from persisted cursor, and `DecodeBudget` on every decoded frame.
3. **Two-stage strict effect issuance and indeterminate storage recovery (`store/api/src/lib.rs:168`):**
   - Every operation declares one effect class: `ReadOnly` (safe to cancel/retry), `RelaxedWrite` (applied optimistically in memory, reverted on definite failure; `LLP 1172.009 E4`), or `StrictDurable` (carrying `(DurableOpId, attempt_id)` and idempotency/recovery descriptor).
   - **Exact strict sequence (no circular gating):**
     1. Accepted engine turn releases a local journal intent (and optional preconnect intent via `Engine::take_work` → `Loader::pump` for HTTP declared sources, or actor `Prepare`, transmitting zero HTTP bytes).
     2. Partition store strictly commits the outbox record (`store/api::Store::commit(..., Durability::Strict)` returns `Ok`).
     3. Strict acknowledgement authorizes the external network/actor attempt with `(DurableOpId, attempt_id)`.
   - **Definite refusal vs. indeterminate commit:** Pre-commit refusal leaves the outbox absent and cleanly reverts optimistic state. Because `store/api::Store::commit` (`store/api/src/lib.rs:168`) permits a host failure to leave a batch wholly present or absent, any host commit failure refuses further commits on that handle, triggers reopen + reconciliation (`LLP 1172.026.004 §2`), and records fate `Unknown(op_id)` rather than blind retry or silent revert. Durable outcomes persist in the partition store independently of UI delivery (`LLP 1172.005 E11, E12`).
4. **Ordering keys, cancellation, binary framing, and door-backed Worker-1 → Worker-2 passthrough (`LLP 1172.026 §3.1`):**
   - Operations and deltas carry `ordering_key` (default serial actor queue; independent resources may declare distinct keys). Cancelling a UI owner revokes delivery at `Engine::deliver` (`StaleGeneration` / `OwnerGone`), never mid-transaction inside the store; in-flight transactions obey D4.2's store-owner shutdown protocol.
   - Replace main-thread JSON argument/reply encoding with `plan::Value` binary wire framing via zero-copy `ArrayBuffer` transfer on web and owned slices on native. Arguments above 64 KiB stay worker-born or handle-referenced so main-thread encoding stays within `LLP 1172.005 E7`'s **≤ 2 ms** budget.
   - **Door-backed passthrough (no capability leaves the engine door, `model/src/protocol.rs:88`, `LLP 1177.023 §2`):** The opaque capability stays strictly at the engine door. When an accepted intent authorizes a stream, the door registers a generated `(correlation, grant_id)` binding `(account_partition_id, account_partition_epoch, carrier_generation, permitted_shape_id, stream_id)`. Worker 1 sends only `(correlation, grant_id, stream_id, seq, shape_id, account_partition_epoch, bytes)` to Worker 2 over `MessageChannel`. Worker 2 verifies `grant_id`, current `account_partition_epoch` (fencing stale post-sign-out deltas before any store write), `DecodeBudget`, `Value::conforms`, and list-maximum bounds (`LLP 1172.024 V4`), commits, and returns a commit receipt keyed by `correlation` for capability lookup at `Engine::deliver` (`E11`/`E12`).
5. **Hostless explorer schedules:**
   - Every stateful actor passes 11 hostless `explore/` schedules: (1) refusal before issuance sends nothing, (2) crash/drop after durable write yields `Unknown`, (3) indeterminate `Store::commit` triggers reopen/reconcile, (4) read-after-write ordering per key, (5) UI owner cancellation mid-transaction preserves store integrity, (6) sign-out fences stale-epoch passthrough (commits nothing), (7) bfcache suspend/resume delivers one terminal outcome, (8) duplicate/gapped/forged-grant stream frames, (9) full credit queue backpressure, (10) actor restart + `VersionDisagreement`, and (11) an OS/OPFS handle finishing open after carrier retirement closes immediately before returning.

---

### D2. Freeze standalone `store/web` Format 1 tuning; stage the Collection Slice (`S2a–S2c`) and symmetric bake-off

#### Design

1. **Freeze standalone Format 1 micro-optimizations** until S2 and S5 report.
2. **Staged Collection Engine vertical slice (`store/collection-slice/` retired per LLP 1207 D4; `store/collection/` is the single collection crate):** The earlier `store/collection-slice/` crate is retired. Effective-row overlay and the durable outbox relocated above the collection into `sync/` (LLP 1203 D1; the in-engine versions are superseded); rekey on confirmation is not needed while keys are drawn on the client (LLP 1203.000); secondary orders and counted prefixes are not owed by `store/collection` (LLP 1203 D1: one order a collection, no many-index engine inside it); the resident bound and its `Overflowed` state are deferred with no consumer among the beta's apps (`rules/DEFERRED.md`). Atomic follower-cursor batches with ordered delta coalescing are held in `store/collection`. The original S2a–S2c breakdown is kept below for context:
   - **S2a (thin slice against in-memory reference, W4):** One windowed collection, one sort order, insert-only durable outbox, verified differentially against `LLP 1172.026`'s in-memory reference over `store/api::Store` (`store/api/src/lib.rs:157,179`).
   - **S2b (full collection semantics):** Add `patch`, `remove`, stable-identity rekey on `tx.confirm(op, row)` (effective rows `confirmed_row ⊕ ordered_outbox_ops` propagated into windows, lookups, derives, counts, and secondary indexes), counted prefixes, atomic follower-cursor commits (`LLP 1172.026 §3.2`), and explicit **`Overflowed { bound, actual }`** semantics (freezes RAM admission, preserves last complete window snapshot, reports `Overflowed` loudly in `state`, refuses unbounded resident-only scans until compacted below `bound`, and supplies `bound` automatically to `LLP 1194 D2`'s termination check).
   - **S2c (workloads & two-worker web integration):** Drive **BOTH** realistic workloads end to end across native SQLite and web Worker 1 ↔ Worker 2: (a) a **64,000-row chat transcript** and (b) a **10,000-row filtered, draggable issue board with 40 declared secondary indexes** (~64 key rewrites/drag). `r-<hash>.mjs` (`LLP 1191`) stays on document controls/router; Worker 1 + Worker 2 emit coalesced window-diff receipts through `Engine::deliver`.
3. **Pre-registered symmetric web storage bake-off on physical hardware (S5):**
   - Benchmark **`store/web` Format 1** against a **trimmed `SQLITE_OMIT_*` wasm build over `opfs-sahpool`** (omitting FTS, R-Tree, JSON1, triggers, virtual tables, `ANALYZE`, off-commit WAL checkpoint) on **both** S2c workloads on a pinned physical mid-range Android test device (recorded by model + OS build in the trial report) plus desktop Safari, Firefox, and Chrome.
   - Pre-register **six symmetric metrics with explicit thresholds (W9):**
     1. Delivered Brotli closure (Format 1: **≤ 64 KiB**; trimmed SQLite wasm: **≤ 280 KiB**, lazy-loaded ONLY for apps declaring persistent collections — 0 B for stateless/static apps),
     2. Cold worker startup & wasm compile time (**≤ 150 ms** on pinned Android device),
     3. Initial sync fill time for **250,000–1,000,000 rows** (**≤ 2.5 s** for 250k rows on pinned Android device),
     4. Catch-up window read p95 (**≤ 12 ms**) and frame-drop rate under live sync + **40-index board drags** (tolerance **±10%** for "matches"),
     5. **Two-tab coordination and tab-handoff latency (`LLP 1172.009 E7`, `LLP 1185.002 D1`, ≤ 100 ms handoff)** proving exclusive `opfs-sahpool` handles transfer cleanly without deadlock,
     6. Maintenance complexity and crash-recovery surface (source lines + 100% pass on shared `store/faults` crash suite).
   - **Decision rule:** Keep Format 1 if it passes all 6 gates without needing Format 2 under 40-index churn AND matches (within 10%) or beats trimmed SQLite on metric 4. Adopt trimmed SQLite over `opfs-sahpool` (formally superseding `LLP 1172.026.004` S1/S8/S9 and amending `LLP 1172.026 §1.3`) ONLY if it passes all 6 gates AND beats Format 1 by > 10% on metric 4 or avoids a Format 2 rewrite. If neither passes all 6 gates, adopt neither and record the blocking gap. Document browser durability boundaries explicitly (`LLP 1172.026.004.001 U6`).

---

### D3. Guarded-global JS SDK admission (amending `LLP 1172.005 E17`), streaming uploads, and mixed-app parity

#### Design

1. **Dedicated JS/TS static admission crate (`js/admit/`, amending `LLP 1172.005 E17`):**
   - Separate JS/TS bundle analysis from `contract/analyze/` (`.ct` ASTs only). Pre-bundle module-graph provenance tags every module as **app-authored (`app.ts`/project source)** or **third-party (`node_modules`)**.
   - Borrow unchanged token text from the source. A colon in a complete JavaScript module needs no type annotation lookup. Resolve bindings when a rule needs them.
   - A browser name is local only at a declaration or reference resolved to that binding in the complete emitted module. Resolve across origin boundaries and check each unresolved reference in its own scope.
   - In either origin, a word after `#` names a private class element, even when it spells a global or a keyword, as in `this.#process` or `#with(x)`. Refuse and trap nothing there, and check what follows it.
   - In either origin, recognize static names such as `process` and `with` on methods and accessors of classes and objects in the parsed module, even when a segment ends inside a method. Use the key span so calls, computed names, parameter defaults and method bodies still receive their own checks. Refuse a `with` statement.
   - Resolve `crypto` in the complete emitted module because a dependency can declare the binding and the app can read it. Only declarations, resolved references and export names pass as local data. Apply the grant table to each free reference at its own origin.
   - A private module variable may cache `globalThis.crypto` behind a presence check. Accept the initializer at the declaration or as the sole assignment to an uninitialized module `var` in an `__esm` method. The assignment must be a statement so its value cannot escape. Require every use to test availability or make a direct call. Apply the same grant and trap rules at each call as for the global. Probing draws no entropy.
   - Admit `ArrayBuffer.isView(a) && a.constructor.name === "Uint8Array"` with the same local receiver and a literal comparison string. Preserve the property reads. Outside the stateless profile below, refuse the constructor as a value or a callee.
   - Apply app rules to unmapped code. When a refusal falls inside a generated helper in the unmapped bundle prefix, report the helper name and bundle line. If a call supplies an unproved record, include its mapped source location when available.
   - For standalone TypeScript, skip parsed type annotations before checking runtime expressions. An array type such as `unknown[]` performs no lookup. A `number` annotation cannot prove a key is numeric at runtime.
   - Prove numeric indices, string code point results and finite choices of unrestricted names on the complete emitted module (LLP 1192.000). Shared builds, standalone entries and build evaluation still require these proofs.
   - In a fully parsed native bundle under LLP 1192.001 D2, admit unresolved computed members and object literal data properties in either origin. Preserve checks on receivers, keys, values, nested operations and grants. Only packages can use the additional rules for ordinary `.constructor` reads, explicit `constructor: value` data properties, the private compiler probe, guest data slots and direct `Math.random()` calls with the `crypto.random` grant. Keep constructor assignments, updates, deletion and destructuring refused.
   - In those native builds, replace a deferred read of a browser global in either origin with a throw naming the global. This includes a static read such as `globalThis.document`. The complete module must show that the name is unbound and the read occurs in a function body. A bare `typeof window` probe remains intact. Keep the restrictions on spreads, writes to the binding, ungranted operations, `process`, `global` and dynamic access to `globalThis`.
   - Admit one static property read of a foreign host global as a false platform branch when it directly follows `&&`, or the `?` of a conditional, whose whole left operand or test is `typeof X` of the same name compared with `!==` or `!=` to `"undefined"`, with `===` or `==` to `"object"` or `"function"`, or with `<` to `"u"`, the bundler's short form. No native realm defines a foreign host global, so the comparison is false and the read never runs (`cargo test -p exact-js-ibex --test conformance_1209 seeded_no_native_realm_defines_a_foreign_host_global`). The comparison is the whole operand only at the start of the module or after `(`, `[`, `{`, `}`, `,`, `;`, `:`, `?`, `&&`, `=>`, `return`, an assignment, or the `)` that closes an `if`, `while` or `for` header. After any other token an operator can bind tighter and let the read run, as in `flag || typeof X !== "undefined" ? X.p : 0` and `!typeof X !== "undefined" && X.p`. Those reads, a call, a further member, a write, the members `constructor`, `eval`, `Function` and `require`, and every other read in the branch keep their rows in the table below. The guarded read may be the operand of `typeof`, as in `typeof X !== "undefined" && typeof X.p === "string"`.
   - For the table below, the body of a method, an accessor, a constructor and an arrow function is inside a function. A computed name, a `static` block and a field's own initializer are not: a class runs them where it stands or when it is built.
   - In either origin, a function called where it stands, as in `(() => window.name)()`, runs immediately. A throw there stops the app as it loads. Classify a read in it as top-level when loading the module is certain to reach it. A read behind a test, a loop, a `try` with a `catch` or an earlier `return` stays a lazy runtime trap, because a package may hold it behind a check this pass does not recognize. So does a read in an `async` function or a generator, which throws nothing where it is called.
   - A lazy runtime trap names the grant that would admit the call in the same build, and no grant when none would. Only the stateless profile admits `Math.random()`, so only its trap names `crypto.random` for that call.
   - A spread reads its operand. Refuse a foreign global directly after `...` in both origins, including inside a function.
   - Treat `typeof X` as a probe only when `X` is a bare name. `typeof X.p` evaluates `X` and throws `ReferenceError` where `X` is absent, so for a foreign host global, `setTimeout`, `setInterval`, `setImmediate` and `XMLHttpRequest` it is a read of `X` (`cargo test -p exact-js-ibex --test conformance_1209 seeded_typeof_of_a_member_evaluates_an_absent_global`). In app code, apply the same rule as for a direct read. In `node_modules`, `typeof X.p` with one static member and nothing after it is admitted as the lazy runtime trap at the top level as well as inside a function, because a package may hold the probe behind a test this pass does not recognize, such as an `if` block, where it never runs. Every other form (`typeof X.a.b`, `typeof X[k]`, `typeof X()`, `typeof X?.p`) and every read without `typeof` keeps its row in the table below.
   - In native bundles and trusted browser sources, replace each direct read of `import.meta.env.NAME` with the public string declared through `app.json` or `undefined` when unset (LLP 1209.001 D1). Resolve the value once per build and share it with Contract API bases (LLP 1218.000 D4). Reject undeclared names, unused declarations and reads of the settings object. Native admission refuses any remaining `import.meta`. App logic has no module URL.
   - Enforce a **total classification table** aligned with `LLP 1172.005 E14` (`crypto.getRandomValues`/`randomUUID` and declared host grants work in both app and dependency code under host read-marking, `data/src/crypto.rs:156,183`):

| Origin | Position | Recognized guarded probe (`typeof x`, `"k" in globalThis`, false platform branch) | Granted `E14` deterministic global (`crypto.getRandomValues`/`randomUUID`/`subtle.digest(...)`, granted clock/timers) | Ungranted nondeterminism (`Date.now` without grant, `Math.random`, `setInterval`) or foreign host global (`window`, `document`, `process`) | Residual / dynamic (`globalThis[expr]`, indirect `eval`, builtin import, unknown syntax) |
|---|---|---|---|---|---|
| **App-authored** | Top-level | Admitted (dead-stripped) | Bridged under host read-marking (`E14`) | **Build-refused** | **Build-refused** |
| **App-authored** | Inside reachable function | Admitted (dead-stripped) | Bridged under host read-marking (`E14`) | **Build-refused**, except deferred browser reads in the native builds above (lazy runtime trap) | **Build-refused** |
| **`node_modules`** | Top-level | Admitted (dead-stripped) | Bridged under declared grants (`E14`) | **Build-refused**, except the `typeof X.p` probe above (lazy runtime trap) | **Build-refused** |
| **`node_modules`** | Inside function | Admitted (dead-stripped) | Bridged under declared grants (`E14`) | **Admitted as lazy runtime trap** (a `ReferenceError` that names the global) | **Build-refused** |

Native app builds check the emitted module for uses of `Intl` (LLP 1172.005 E14).
The stateless app carrier has no locale catalogue. Before emitting app bytecode,
reject reads of the global and direct calls to `toLocaleString`, `toLocaleDateString`
and `toLocaleTimeString`. Check constant string concatenations too. For a finite choice of literal keys proved under
LLP 1192.000 D1, check each alternative. For a direct computed call
in a confined bundle, require the provider if the key could name a
formatter. Follow a local key to its initializer and inspect every
element of a literal list. A reassignment, another use of the list or
an unknown key leaves the provider required unless the receiver proves
a private table of arrows (LLP 1192.001 D3). A symbol returned by
the unmodified global `Symbol` or `Symbol.for` cannot name a formatter.
Follow calls through a statically named `call` or `apply`. Parentheses, optional chaining and
erased TypeScript assertions preserve a direct call such as `n[k]!()`.
On iOS, macOS, Android, Windows and in a hostless session on macOS or Windows, a bundled app
may read `Intl.Locale` and `Intl.DisplayNames` by their static names.
Record the first such use separately so the carrier can admit these two
constructors and still refuse a subsequent formatter. The development
cache distinguishes the host capability.
Name each refused operation. For `Intl.Locale` and `Intl.DisplayNames`, point to a direct
function imported from `exact:app` (LLP 1279 D4). For formatting, point
to Contract's `formatNumber` and `formatDate`.
Apply the same rule to standalone test entries. A local binding
named `Intl` and a bare `typeof Intl` probe need no catalogue. Reading
`typeof Intl.NumberFormat` evaluates `Intl` and requires it.

The timers of a stateful actor need no grant (LLP 1209.001 D1). Native builds and `exact test` reject the `timers` grant on an app entry even if the code never calls `setTimeout`. Mobile and strict preview checks point to the grant declaration. A Contract task can schedule a delayed action with `after(ms, action)`.

A `net.fetch` grant cannot enable a global `fetch`. Check and build warn at an unused `app.ts` grant and direct the author to a Contract `source` with a `url` (LLP 1162.001). Omit the warning when the grant covers a declared source's origin, a native operation in use requires it, or the entry or a relative dependency imports `exact:http` or `exact:fetch` as a value (LLP 1209.001 D1).

The Ibex host also provides `crypto.subtle.digest`. A direct call (including optional chaining and static member chains, matching `crypto.randomUUID()`) under the `crypto.random` grant uses the same classification as `crypto.randomUUID()`. The grant leaves aliases of `crypto.subtle` and other methods unavailable.

2. **Hourly third-party SDK matrix:**
   - Run an offline/local-server matrix in the hourly lane verifying schema-validation libraries and representative pure-JS realtime/REST/auth client SDKs (`LLP 1172.005 E17` acceptance targets) on web workers immediately, extending to native JS carriers once `js/runtime/` lands (never blocking S1/S2).
3. **Streaming uploads lifting the 64 MiB ceiling (`loader/` + `web/src/{resource.rs,mutation.rs}`):**
   - Stream from `doc:/` file handles on native and `Blob`/`File`/`FormData` on web (with chunked range/multipart fallback where `fetch` `ReadableStream` request bodies are unsupported), enforcing **≤ 4 MiB in-flight memory** per upload (distinct from `LLP 1193`'s 4 MiB Studio JSON cap).
4. **Build-time mixed Rust+TypeScript parity:**
   - `data/src/mixed.rs:146-162` already enforces disjoint runtime ownership; emit `RUST_SOURCES` once from the build manifest into shared metadata consumed identically by native and web emitters, and gate CI with a test proving web-only builds of mixed apps never fetch or link any native JS engine archive.

---

### D4. OS launch, store-owner suspension shutdown, durability-latency overlap, and HTTP/2 pooling

#### Design

1. **Gate pre-UIKit launch work on `ActivePrewarm=1` (`LLP 1172.003 E3`, `LLP 1172.009 E3`):**
   - At statement 1 of iOS `main`, inspect `ProcessInfo.processInfo.environment["ActivePrewarm"] == "1"`. Under prewarming, run zero network requests, zero Keychain reads, zero store writes, and zero non-`prewarmSafe` native module boot hooks (`LLP 1172.008 E1`). Start route preloads and Keychain reads on scene connect or `willFinishLaunching`.
2. **Store-owner suspension shutdown (`0xdead10cc` prevention, `LLP 1172.009 E13` step 10 & Q8):**
   - One **store owner** mediates all App Group handles (closing **all** SQLite connections — releasing `-shm` locks — AND migrating the `try_lock` callers at `data/src/documents/kept.rs:211` and `data/src/secrets.rs:159` onto short-lived `NSFileCoordinator`-bounded or per-transaction locks released before suspension).
   - **Shutdown state machine:** On `sceneDidEnterBackground` (app) or `NSProcessInfo.performExpiringActivity` (app extension): (a) stop admitting new transactions, (b) finish or safely interrupt any active transaction within the granted lifetime, (c) close every SQLite connection and file descriptor through the store owner, and (d) record unresolved fate as `Unknown` for reopen reconciliation. Distinguish ordinary background, expiration deadline, and sudden process kill; tests MUST assert both **0 open App Group locks** AND **acknowledged-write survival with 0 torn commits**.
   - Propagate committed store generations across processes/tabs via Darwin notifications + `NSFileCoordinator` marker (Apple), `BroadcastChannel` + monotonic epoch (web), and `ContentProvider`/broadcast + WAL notification (Android). The M3 update store (`LLP 1193`, `LLP 1172.014`) shares this App Group lock rule.
3. **Overlap network setup with strict outbox flush (`loader::Transport::preconnect`, `LLP 1172.009 E15`):**
   - Add `Transport::preconnect(target)` to `loader/src/lib.rs` (driven by an `engine/api` preconnect intent via `Engine::take_work` → `Loader::pump` for HTTP declared sources, distinct from `actor_v2.toml`'s actor `Prepare`). On turn acceptance for a `StrictDurable` send, overlap DNS, TCP, TLS, and in-memory serialization concurrently with `store/api::Store::commit(..., Durability::Strict)` (`F_FULLFSYNC` on Apple). **Zero HTTP request bytes (headers or body)** may be written to the socket until `Store::commit(..., Durability::Strict)` returns `Ok` on every host.
4. **Deterministic Web Lock ordering & 2-pool HTTP/2 experiment:**
   - Require release-before-acquire or total lock-id ordering on all Web Locks with multi-tab `explore/` schedules.
   - Run the bounded lossy-LTE (1–2% loss, 60 ms RTT) experiment comparing 1 shared pool vs. 2 pools per origin (1 API/control + 1 media, max 2 connections); adopt 2-pool (formally amending `LLP 1172.000 E1`) only if API TTFB p95 drops > 25 ms while cold launch L2 stays within 5 ms.

## 2. Implementation order and ceilings (`LLP 1177.010`)

New directories add `pieces.toml` rows and update `**Governs:**` in the commit that creates them. Every slice begins with failing checks and seeded faults (W1/W6):

| Slice | Deliverable | Primary crates & W2 ceiling | Exit gate & W10 numeric count law |
|---|---|---|---|
| **S1** | `DecodeBudget` in `engine/wire/` (≤ 120 lines, reused by `1193 S4`) + `data/actor-api/` (≤ 350 lines, W3) + `engine/wire/tables/actor_v2.toml` + binary transferable framing + 11 hostless explorer schedules | `data/actor-api/`, `engine/wire/`, `engine/api/`, `explore/` | All 11 explorer schedules pass; W10 (8 KiB vs. 64 KiB payloads): `bytes_copied ≤ 1 × payload`, `allocs ≤ 2`; W10 (8, 64, 512 open streams): per-`Delta` map lookups ≤ 2, `queued_bytes ≤ granted_credit`, `resume_steps ≤ deltas_after_cursor`, seeded excess fails; main encode ≤ 2 ms (`E7`) |
| **S2a** | Retired (`store/collection-slice/` retired per LLP 1207 D4): single-order windowed collections live in `store/collection/`; durable outbox moved above the collection into `sync/` (LLP 1203 D1) | — (retired) | Superseded by `store/collection/` and `sync/` checks |
| **S2b** | Retired (`store/collection-slice/` retired per LLP 1207 D4): outbox and effective-row overlay moved into `sync/` (LLP 1203 D1; in-engine versions superseded); rekey unneeded with client-drawn keys (LLP 1203.000); secondary orders and counted prefixes not owed by `store/collection` (LLP 1203 D1); resident bound and `Overflowed` deferred (`rules/DEFERRED.md`); atomic follower-cursor coalescing held in `store/collection/` | — (retired) | Atomic follower-cursor coalescing checked in `store/collection/tests/`; remaining behaviours relocated or deferred |
| **S2c** | Worker-1 ↔ Worker-2 door-backed channel + 64k-row chat AND 10k-row 40-index board workloads on pinned Android phone + desktop (`store/collection-slice/` retired per LLP 1207 D4; 40-index secondary orders are not owed by `store/collection/` per LLP 1203 D1) | `web/` (`store/collection-slice/` retired) | Stale-epoch/forged-grant passthrough commits 0 rows; 60 fps scroll during catch-up on pinned Android phone |
| **S3** | OS lifecycle & durability hardening (`ActivePrewarm=1`, store-owner shutdown closing SQLite `-shm` + `kept.rs`/`secrets.rs` `try_lock`, `loader::Transport::preconnect`, Web Lock ordering) | `apple/`, `store/`, `data/`, `loader/`, `explore/` | Suspension test verifies 0 open locks AND 0 torn/lost acknowledged commits; preconnect fault seed fails `Store::commit` and asserts 0 HTTP bytes written on every host; `ActivePrewarm=1` makes 0 network/Keychain calls |
| **S4** | `js/admit/` (≤ 500 lines, total `E17` table) + hourly web SDK matrix + ≤ 4 MiB streaming uploads (`loader/`, `web/src/{resource.rs,mutation.rs}`) + `RUST_SOURCES` manifest parity | `js/admit/`, `loader/`, `web/`, `data/` | `E17` SDK targets admit & run deterministically on web worker; 128 MiB upload holds ≤ 4 MiB RAM; web build of mixed app pulls 0 native JS archive |
| **S5** | Symmetric physical-device bake-off (`store/web` Format 1 vs. trimmed `SQLITE_OMIT_*` wasm over `opfs-sahpool` with two-tab `E7` check) + 2-pool HTTP/2 reading | `trials/`, `store/web/` | Pre-registered 6-metric table with explicit thresholds recorded; decisive keep, retire, or block ruling |

## 3. Amendments and cross-RFC couplings

- **Relationship to `LLP 1185.002`:** Turns `LLP 1185.002` D1–D4 into buildable staged contracts with symmetric bake-off gates.
- **Sibling amendments (landed with each governing slice):**
  - `LLP 1177.023 §6`: adds generated `engine/wire/tables/actor_v2.toml` without mutating v1 `call.toml`.
  - `LLP 1172.005 E17`: amends admission with the total `(origin × position × guard)` table (admitting lazy runtime traps inside `node_modules` functions while refusing unknown syntax and ungranted app nondeterminism).
  - `LLP 1172.009 E13` step 10 & Q8: closes App Group locking via store-owner shutdown + cross-process epoch notifications.
  - `LLP 1172.026 §1.3` & `LLP 1172.026.004` (`S1`/`S8`/`S9`): conditionally superseded ONLY if S5's symmetric decision rule selects trimmed SQLite wasm.
  - `LLP 1172.000 E1`: conditionally amended ONLY if S5's lossy-LTE experiment clears the 2-pool bar.
- **Cross-RFC couplings:**
  - `LLP 1191 S0, D2`: consumes `InstanceKey`/`Owner`; separates `r-<hash>.mjs` from Worker 1/Worker 2; preserves `LLP 1177.023 §5.6` `worker-src blob:` + conditional `'wasm-unsafe-eval'`.
  - `LLP 1193 D1, D3–D4`: exports `DecodeBudget` from `engine/wire/` to `1193 S4`; M3 update store shares D4.2's App Group lock rule; publication generations coordinate persisted collection compatibility (`LLP 1172.014 E4`).
  - `LLP 1194 D2`: declared `resident` row bounds supply static loop bounds to `verify` (`LLP 1172.024 V4`).

## 4. Not proposed

- Moving native hosts off SQLite onto a custom LSM (`LLP 1185.002 D2`).
- Building a server sync engine or CRDT conflict resolver inside Exact's runner (`LLP 1172.009 E10`, `LLP 1172.026 §8`).
- Continuing standalone Format 1 micro-optimizations before S2 and S5 report.
- Allowing ungranted nondeterministic globals (`Date.now` without grant, `Math.random`, `setInterval`) in app-authored `app.ts` functions.
- Folding `engine/carrier` (E20's session subprocess) into the account-partition store actor, or passing opaque engine capabilities across worker channels.
- Deciding native JS engine selection (Hermes per `LLP 1172.005 E14` vs. a size-profile alternative) before `js/runtime/` exists in the tree and runs the physical-device SDK matrix.

## 5. Open questions

1. **Native JS engine evaluation trigger:** Once `js/runtime/` lands (`LLP 1172.006` step 13), should S4's hourly SDK matrix automatically trigger the physical iPhone 12 + mid-range Android size/startup/memory comparison between Thin Hermes and a size-profile alternative before M3?
2. **Web repeat-journey cache split (`LLP 1172.000` step 18):** Confirm moving the split between strict RFC 9111 protocol-conforming API caching and app-declared immutable/SWR media caching into an explicit amendment of `LLP 1172.000`.
