# LLP 1283: When an app is interrupted

**Type:** Research
**Status:** Draft
**Systems:** `engine/api/`, `data/seam/`, `store/`, `delivery/`, `android/hybrid/`, `apple/transport/`, `contract/`, `explore/`
**Related:** LLP 1172.000 (E12, E13), LLP 1172.006 (E13), LLP 1172.009 (E4, E8, E9, E15), LLP 1172.014 (E4), LLP 1192, LLP 1203, LLP 1209.000 (D1, D3, §3), LLP 1209.004, LLP 1231.000 (D16), LLP 1264.000
**Source:** Exact at `44c76ff013`, and the standards, papers, platform documentation and source code linked where they are used

## Question

A person buys tickets. What should happen to that order when:

1. the connection drops just after they press **Buy**;
2. the system ends the app during payment;
3. an update changes the shape of the saved cart, and the update is then rolled back;
4. they sign out while requests are waiting;
5. an older phone runs out of memory?

This document collects what standards, platforms, research and working code say, and compares it with what Exact has. [LLP 1283.000](1283.000-a-write-that-outlives-the-interruption.rfc.md) decides the design.

## What the sources agree on

- **The five cases are one problem.** A person started something, and the process, connection, version or account that carried it went away. In each case the app needs a record that outlives what went away.
- **"Unknown" is a third outcome.** After the bytes leave, a client often cannot tell a lost request from a lost reply. Showing "failed" is then a guess, and so is showing "done".
- **The transport repeats writes that the app sent once.** Two widely used HTTP stacks do. A write needs an idempotency key even if the app never retries.
- **Save first, then send.** The record of the intent must be on disk before the first byte leaves.
- **No callback can be relied on to save.** The system may end a process without a warning. Whatever is not yet saved is lost.
- **Rolling back code does not roll back data.** The older version must be able to read what the newer one wrote, and that has to be arranged before the update ships.
- **A queued write belongs to the account that made it.** It never leaves under another account.
- **Some promises need the server.** A seat, a balance or the last item in stock cannot be promised offline.

## What Exact has

| Interruption | Built | Designed, not built | Found in neither |
|---|---|---|---|
| Connection drops | Six kinds of failure. `Unsent` proves no server has the request; a lost write reports `unknown`. A mutation with `keep` is saved, sent again with one id and settled with the server (LLP 1283.000 D4). `exact verify` fails each request, and delivers replies late, twice and out of order | — | — |
| The system ends the app | `persist`. On Android, a write waits until `persist` values are on disk. Screens return on iOS and Android. A kept mutation goes on after a relaunch. `exact verify` ends the app at each of its steps, and other tests kill real processes | An outbox for the writes of a collection (LLP 1172.009 E15, LLP 1209.000 D1 and §3) | — |
| Update, then rollback | Return to the last good release after two failed launches. Publishing checks collections and shared `persist` states in both directions | Migrations (LLP 1172.014 E4) | — |
| Sign-out | Late replies are dropped. Collections and, in some apps, `persist` values are kept per account. A kept mutation waits for its owner to return | Waiting writes are counted for the person before sign-out (LLP 1209.000 D1) | — |
| Low memory | Image caches shrink on a warning. `exitReasons` reports the kill. A test on an iPhone SE (3rd generation), an iPad, a Pixel 5, a Galaxy Note 9 with Android 10 and an Android emulator takes memory until the system ends the app, and finds one order after the relaunch | Memory readings from phones in use (LLP 1172.006 E13) | The same on an Android phone with little memory, and a scheduled run on phones |

Two facts in the code matter most:

- `FailureKind` in `engine/api/src/lib.rs` has `Network`, `Timeout`, `Refused`, `Status`, `Decode` and `Unsent`. `Unsent` requires proof that no server has the request: none received all of it, or the only server that did refused it with 401. `Network` leaves the write unknown. Each host reports `Unsent` where it has this proof and else `Network`. Android has it for mutations declared in Contract, but not for a failed TLS handshake. Apple platforms never have it for a `GET`.
- A `persist` record reads fields by name, including nested records. New fields take defaults, `none` or `[]`; an unreadable value starts from the declared value ([Data](../docs/site/pages/data.md)). Preparation compares both plans and refuses a shared state that either release cannot read. An installed host built before this rule still needs an equal shape.

## Not sent, or unknown

### What a failure proves

| The client sees | What it proves | Source |
|---|---|---|
| The name did not resolve, the connection was refused, or the TLS handshake failed without early data | Not sent. Request bytes follow these steps | Follows from the order of the steps |
| HTTP/2 `REFUSED_STREAM`, or `GOAWAY` with a lower last stream | Not processed | [RFC 9113 §8.7](https://www.rfc-editor.org/rfc/rfc9113.html#section-8.7) |
| HTTP/3 `H3_REQUEST_REJECTED` | Not processed | [RFC 9114 §4.1.1](https://www.rfc-editor.org/rfc/rfc9114.html#section-4.1.1) |
| TLS early data rejected | Not processed. Only safe methods may be sent in early data | [RFC 8470](https://www.rfc-editor.org/rfc/rfc8470.html) |
| HTTP/3 `H3_REQUEST_CANCELLED` | Unknown | [RFC 9114 §4.1.1](https://www.rfc-editor.org/rfc/rfc9114.html#section-4.1.1) |
| A reset, a timeout or a cut reply after the first byte | Unknown | [Apple QA1941](https://developer.apple.com/library/archive/qa/qa1941/_index.html) describes this case with a bank transfer |
| `502` or `504` | Unknown. A gateway answered, not the server | [RFC 9110 §15.6](https://www.rfc-editor.org/rfc/rfc9110.html#section-15.6) |

A connectivity API cannot stand in for this table. Apple says to attempt the connection and not to check first ([Network framework talk](https://developer.apple.com/videos/play/tech-talks/111378/)). Android's `VALIDATED` describes the [last check](https://developer.android.com/reference/android/net/NetworkCapabilities#NET_CAPABILITY_VALIDATED), and `navigator.onLine` is [only a hint](https://developer.mozilla.org/en-US/docs/Web/API/Navigator/onLine). Here the browser also rejects `fetch` itself: with no network, no other device has the request. A server on the same machine is the exception.

### The transport repeats writes

[RFC 9110 §9.2.2](https://www.rfc-editor.org/rfc/rfc9110.html#section-9.2.2) says that a client should not repeat a request with a non-idempotent method unless it knows that the request is idempotent or was never applied. Stacks differ:

- **Chromium** sends a request again after a reset or a close when it was using a kept connection and no response headers had arrived. The method is not checked ([`HandleIOError` and `ShouldResendRequest`](https://github.com/chromium/chromium/blob/fd974def10e5a1f9e535294afbd949de2be03316/net/http/http_network_transaction.cc)). Android's `HttpEngine` is built on this stack.
- **OkHttp** repeats a request after most connection errors, also when sending had started and whatever the method, unless the body is marked one-shot or the option is off ([`RetryAndFollowUpInterceptor`](https://github.com/square/okhttp/blob/d5e2c18fd2c3d9c77d1c08c184b93531685ae9dd/okhttp/src/commonJvmAndroid/kotlin/okhttp3/internal/http/RetryAndFollowUpInterceptor.kt)). Developers [report duplicate records](https://stackoverflow.com/questions/48660663/okhttp-post-retries-corrupts-dynamodb-database) from it.
- **`URLSession`** may repeat an idempotent method and does not repeat `POST`. Apple warns that a proxy on the way may still do so ([QA1941](https://developer.apple.com/library/archive/qa/qa1941/_index.html)).

**Exact's Android transports send a write at most once.**

| Requests from | File | What stops the stack |
|---|---|---|
| `app.ts` | `AppHttp.kt` | Each request has a proxy that opens one connection |
| Compiled app code | `LibraryHttpEngine.kt` | The body of a write refuses to be rewound. An empty file or stream has a connection of its own |
| Contract | `PlatformHttpEngineBackend.kt` | The body of a write refuses to be rewound |
| Contract, before `HttpEngine` | `PooledUrlConnectionBackend` in `HttpTransport.kt` | The connection streams the body, also an empty one |

A device test closes a kept connection under each request (`android/hybrid/tests/writes_once.rs`). With a body that can be rewound, `HttpEngine` on API 36 delivers a `POST` twice and reports one success. It also repeats an empty write that declares a length of 0, so such a write from Contract goes out in chunks. `HttpURLConnection` on Android 10 repeats a write in the same way unless the connection streams the body. The test has run on a Pixel 5 and, for the clients without `HttpEngine`, on a Galaxy Note 9 with Android 10.

The engine marks the requests of mutations, because the method does not tell a write from a read: a GraphQL read is a `POST`. A read may still be repeated, which hides a connection that closed while the phone was idle. A write in that case now fails, and the app cannot tell whether the server took it.

On Apple platforms the same server (`apple/tests/failed_write.rs`) receives each `POST`, `PUT` and `DELETE` once, from Contract, `app.ts` and compiled app code, with its body as bytes, a file or a stream. `URLSession` repeats a `GET` whatever its headers say, so a write needs a method of its own.

On Linux and Windows a failed request is not sent again (`host/linux/src/http_tests.rs`).

`fetch` has no option that turns this off, so on the web the key described next is the only protection.

### What an idempotency key gives

The client makes one key for one intent and sends it with every attempt. The server does the work once and answers the same key with the first result. The [`Idempotency-Key` header](https://datatracker.ietf.org/doc/draft-ietf-httpapi-idempotency-key-header/) is an Internet-Draft, not a standard. It asks for `400` when a required key is missing, `409` while the first attempt is still running, and `422` when a key comes back with another payload.

Services differ in ways that a client must know:

| Service | A repeated key gets | The key lasts |
|---|---|---|
| [Stripe, API v1](https://docs.stripe.com/error-low-level) | The first result, also when it was a `500` | At least 24 hours |
| [Adyen](https://docs.adyen.com/development-resources/api-idempotency) | The first response | 7 to 14 days |
| [PayPal](https://developer.paypal.com/api/rest/reference/idempotency) | The latest status of the first request | Differs by API; a [migration guide](https://developer.paypal.com/api/rest/integration/payments-api/v1-v2-migration) gives 6 hours |
| [Square](https://developer.squareup.com/docs/build-basics/general-considerations/using-rest-api) | The original resource | Not published |

**A key expires, and then a retry can buy a second ticket.** Stripe says to stop after 24 hours without a result, to send neither the old key nor a new one, and to look the payment up instead. A phone can stay off for longer than that. The client's record therefore needs the time of the first attempt and the lifetime of the key, and the app needs a request that asks what became of the operation.

### What the server must do

- Claim the key with one conditional write. Reading first and inserting afterwards lets two attempts through. AWS Powertools claims with [one conditional put](https://github.com/aws-powertools/powertools-lambda-typescript/blob/main/packages/idempotency/src/persistence/DynamoDBPersistenceLayer.ts), gives the claim a deadline so that a crash releases it, and refuses a late write from an attempt that lost the claim.
- Store the key in the same transaction as the effect. If the effect is a call to another service, record "in progress" first and settle an old "in progress" by asking that service, not by calling again ([idempotent consumer pattern](https://learn.microsoft.com/en-us/azure/architecture/patterns/idempotent-consumer)).
- Keep the recovery steps readable across deployments. Shopify found that changing them can strand requests already under way ([resilient GraphQL APIs](https://shopify.engineering/building-resilient-graphql-apis-using-idempotency)).
- Refuse to charge when the ledger cannot be read or written. Twilio charged cards repeatedly in 2013 because its charges succeeded and its balance updates did not ([postmortem](https://www.twilio.com/en-us/blog/company/communications/billing-incident-post-mortem-breakdown-analysis-and-root-cause-html)).

### Retrying without harm

Retries need random delays, a cap for each request and a budget for the whole client ([Google SRE](https://sre.google/sre-book/addressing-cascading-failures/), [gRPC's retry design](https://github.com/grpc/proposal/blob/master/A6-client-retries.md)). In a study of 21 severe public outages, retries kept more than half of them going ([Metastable Failures in the Wild](https://www.usenix.org/publications/loginonline/metastable-failures-wild)). An outbox that drains on every phone when a service returns is this kind of load.

### What the person sees

In a study of 50 open-source Android apps, 304 defects appeared when the connection was poor. The largest group, 103 of them in 38 apps, was messages that did not say what had happened ([eventual connectivity study](https://arxiv.org/html/2110.08908v1)).

| State | Say | Offer |
|---|---|---|
| Saved, not sent | "Not sent yet. We'll send it when you're back online." | Cancel |
| Sent, no answer | "Checking whether your order went through." | Nothing that sends a new order |
| Unknown after the key's lifetime | "We couldn't confirm your order", with its reference | Look it up, or contact support |
| Refused | What was refused, and that nothing was charged if the server said so | Change it and try again |
| Done | The order, only from the server's answer | — |

The wording above is a proposal. It follows these sources:

- Say whether the answers were saved ([GOV.UK](https://design-system.service.gov.uk/patterns/problem-with-the-service-pages/)).
- Guard against a double press in code and on the server. A disabled button confuses people ([GOV.UK](https://design-system.service.gov.uk/components/button/)).
- Show "received" and "pending" apart from "authorised", and update the order only from the server's notice ([Adyen](https://docs.adyen.com/online-payments/build-your-integration/payment-result-codes)).
- Decide whether to deliver on the server. The person may close the app after the payment succeeded ([Stripe](https://docs.stripe.com/payments/finalize-payments-on-the-server)).
- A payment that a person left can stay undecided. GOV.UK Pay's status is certain only [90 minutes after the payment was created](https://docs.payments.service.gov.uk/making_payments/).

## When the system ends the app

**Data loss is common.** A study of 428 mature Android apps found confirmed data-loss bugs in 19.2% of them ([benchmark](https://arxiv.org/html/1905.11040v1)). A study cited in [later work](https://arxiv.org/html/2010.05584v1) tested 68 apps and found such faults in 60.

**Saved screen state is not storage.**

- Android keeps it across a kill by the system, but not after a force stop, a reboot or removal from Recents ([saved state](https://developer.android.com/topic/libraries/architecture/viewmodel/viewmodel-savedstate)). It holds only what was written before the [last stop](https://developer.android.com/topic/libraries/architecture/saving-states).
- iOS deletes it when the app crashes at launch, and Apple's documentation says that a force quit deletes it too ([restoring state](https://developer.apple.com/documentation/uikit/restoring-your-app-s-state)).

A draft or a selection can live there. An order cannot.

**A payment often leaves the app.** A bank's approval page is another app or a browser, and the system may end the first app meanwhile. The attempt's id has to be on disk before the person leaves, and the return only tells the app to ask the server.

**The operating system's own stores work this way.** StoreKit offers a transaction again until the app calls `finish()` ([`unfinished`](https://developer.apple.com/documentation/storekit/transaction/unfinished)). Google Play refunds a purchase that the app has not acknowledged within three days, and tells apps to ask for purchases again on each resume ([integration guide](https://developer.android.com/google/play/billing/integrate)). The store's record is the truth, delivery repeats until it is acknowledged, and "pending" gives the person nothing yet.

**The system can carry a request further, within limits.**

| Mechanism | Continues after | Limits |
|---|---|---|
| Background `URLSession` | Suspension, and a kill by the system | Uploads come from a file. The system delays transfers started in the background ([Apple](https://developer.apple.com/documentation/foundation/downloading-files-in-the-background)) |
| WorkManager | The process ending, and a reboot | Work that is stopped runs again, so each run must be safe to repeat ([stopped work](https://developer.android.com/develop/background-work/background-tasks/persistent/how-to/manage-work), [persistence](https://developer.android.com/develop/background-work/background-tasks/persistent)) |
| `fetch` with `keepalive` | The page closing | 64 KiB, and nobody is left to read the answer ([MDN](https://developer.mozilla.org/en-US/docs/Web/API/RequestInit#keepalive)) |
| Background Sync | The page closing | Chromium only ([web features](https://web-platform-dx.github.io/web-features-explorer/features/background-sync/)) |

None of them reports an outcome to a person. They change when a record is settled, not whether one is needed.

**"Saved" has two strengths.** A committed write survives the end of the process. Surviving a power cut takes a flush to the drive, which `fsync` alone does not do on Apple's systems ([`fsync`](https://developer.apple.com/library/archive/documentation/System/Conceptual/ManPages_iPhoneOS/man2/fsync.2.html)). A failed `fsync` cannot simply be repeated, because Linux filesystems may already have marked the lost pages as clean ([study](https://www.usenix.org/conference/atc20/presentation/rebello)). LLP 1172.009 E4's strict class already asks for the stronger kind.

Sending before saving fails in practice. With `persist` values saved about a tenth of a second after the request left, an Android app that was ended in between came back with its old draft although the server had the message, in 8 of 8 tries on an emulator. With the save first, it did so in none (`4b2ece298b`).

## When an update is rolled back

CircleCI's [incident of 8 November 2021](https://discuss.circleci.com/t/incident-report-november-8-2021-jobs-stuck-in-a-not-running-state/41890) is the third case on a server. A release changed the type of a field, and older rows failed. The team rolled back, and the rows written in between became unreadable. Service returned only after a new release that skipped bad rows.

Systems treat the data in four ways:

| Rule | Example | Cost |
|---|---|---|
| Put back a copy taken before the update | Android's [`RollbackManager`](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/services/core/java/com/android/server/rollback/README.md) | What the person did after the update is lost |
| Hold changes until the update is confirmed | Android's [User Data Checkpoint](https://source.android.com/docs/core/ota/user-data-checkpoint) | A failure restarts the device |
| Refuse the older version | [IndexedDB](https://www.w3.org/TR/IndexedDB/) answers `VersionError` | The older version does not work |
| Leave it to the app | [SQLite's `user_version`](https://sqlite.org/pragma.html#pragma_user_version) is a number that SQLite does not check | An unchecked mistake corrupts data |

For a cart, a copy put back can lose an order's reference, and a refusal leaves the person without an app. What remains is a rule about shapes: **the version before must read what this version writes.**

- **Add before removing.** First ship a version that reads both shapes. Write the new shape in a later one. Remove the old shape when no older version can come back.
- **Keep unknown fields.** Protocol Buffers retain a field that the reader does not know and write it out again ([proto3](https://protobuf.dev/programming-guides/proto3/)). An older version can then save a cart without erasing what the newer one added.
- **Never reuse a field's number** ([editions guide](https://protobuf.dev/programming-guides/editions/)).
- **Queued operations have a shape too.** Durable execution engines pin each running job to the version that started it, or mark each change in the code ([Temporal](https://docs.temporal.io/production-deployment/worker-deployments/worker-versioning), [DBOS](https://docs.dbos.dev/typescript/tutorials/upgrading-workflows)). An order saved by one version and sent by the next needs its bytes to stay as they were.

LLP 1172.014 E4 and LLP 1209.000 D3 already state this rule for Exact. Migrations remain unbuilt. Preparation checks `persist` state from both plans.

**Finding a bad release early.** Chromium falls back to its last known good settings after three crashes in a row, and to none after four ([`safe_seed_manager.h`](https://github.com/chromium/chromium/blob/fd974def10e5a1f9e535294afbd949de2be03316/components/variations/service/safe_seed_manager.h)). Neither step deletes the person's data.

## When the person signs out

- **Discard late answers by session.** A token refresh in one Swift client finished after sign-out and wrote the first person's session back over the second's. The [fix](https://github.com/supabase/supabase-swift/commit/8de0e62aa6b8e8914d33c7e9eef56f12cd6de92e) drops a refresh that outlived its session.
- **Give each account a store of its own.** Matrix clients keep unsent messages in the store of the client that wrote them ([store interface](https://github.com/matrix-org/matrix-js-sdk/blob/develop/src/store/index.ts)).
- **Say what will be lost.** Element separates a soft logout, which keeps data, from a full one, which deletes it with the unsent messages ([`Lifecycle.ts`](https://github.com/element-hq/matrix-react-sdk/blob/develop/src/Lifecycle.ts)). We found no warning about those messages in that code. AWS Amplify tells apps to [clear the local store](https://docs.amplify.aws/gen1/javascript/build-a-backend/more-features/datastore/additional-methods/) at sign-out. LLP 1209.000 D1 instead keeps the writes and shows their number.
- **Losing the reply to a token refresh can sign the person out.** With rotation, a second use of the old token looks like theft, and the server revokes the token in use ([RFC 9700 §4.14.2](https://www.rfc-editor.org/rfc/rfc9700.html#section-4.14.2)). Some servers accept the previous token again for a short time ([example](https://django-oauth-toolkit.readthedocs.io/en/stable/security.html)). The refresh is therefore an operation that can be `unknown`, as LLP 1172.000 E13 says.
- **Check whose answer it is.** In 2023 a cancelled Redis command left its reply on a shared connection, and some later requests received another person's data ([incident](https://openai.com/index/march-20-chatgpt-outage/)). A reply that names its account lets the client refuse a mix-up made on the server.

## When memory runs out

**A low-memory kill comes without a chance to save.** Android describes a kill of the app in the foreground as immediate, often without the lifecycle callbacks that save state ([low-memory kills](https://developer.android.com/google/play/vitals/lmk)). Since API 34, apps no longer receive several of the [warning levels](https://developer.android.com/reference/android/content/ComponentCallbacks2) they once could react to. Code that saves on a warning may never run.

**Small phones get there sooner.** In a [study of memory on Android](https://arxiv.org/html/2306.08345), compressed swap stopped helping after 12 days of use on a device with 4 GB, and after 19 days with 8 GB. The system then ended more apps.

**The next launch can learn the reason.** `ApplicationExitInfo` gives `REASON_LOW_MEMORY`, but [only on devices that support the report](https://developer.android.com/reference/android/app/ApplicationExitInfo). Others report `SIGKILL`, which `PriorExit.kt` in Exact already treats as not the app's fault.

The fifth case thus needs no recovery path of its own. It needs the second case's path, a test on a small device, and less memory in use.

## What cannot be promised offline

A rule such as "each seat has one owner" or "the balance stays above zero" cannot be kept by devices that do not talk to each other ([invariant confluence](https://arxiv.org/html/1402.2237v4)). Closing a cart at checkout needs agreement too, even if adding to it does not ([CALM](https://arxiv.org/html/1901.01930v2)). A server can hand out a share in advance, such as ten tickets for one door ([bounded counters](https://arxiv.org/html/1503.09052)).

Products draw the line in different places:

- Zero [refuses writes](https://zero.rocicorp.dev/docs/sync) while offline.
- Uber's driver app shows the expected result at once and saves both the request and that result to disk. It found this a [poor fit](https://www.uber.com/us/en/blog/driver-app-optimistic-mode/) where the server may refuse.
- Square takes card payments offline, limits the amount and the time, and [the seller carries the loss](https://squareup.com/help/us/en/article/7777-process-card-payments-with-offline-mode).

So an editor should show success at once, and a purchase should not. The author has to say which one a write is.

A queue also needs an answer for a write that the server will never accept. In [Replicache](https://doc.replicache.dev/reference/server-push) and [PowerSync](https://docs.powersync.com/handling-writes/write-path/concepts), such a write blocks every later one until the app marks it as handled.

## Testing it

**Simulate first.** FoundationDB and TigerBeetle run their real code in one thread with a simulated clock, network and disk, so that a seed repeats a failure exactly ([FoundationDB](https://apple.github.io/foundationdb/testing.html), [TigerBeetle](https://github.com/tigerbeetle/tigerbeetle/blob/main/docs/internals/vopr.md)). Dropbox tested its sync client this way, with crashes simulated by restoring an earlier state of the disk ([testing the sync engine](https://dropbox.tech/infrastructure/-testing-our-new-sync-engine)). `exact verify` already walks an app without a host, so the missing part is the set of faults.

**Separate a crash from a restart.** Turmoil has both: [`crash`](https://github.com/tokio-rs/turmoil/blob/main/crates/turmoil/src/sim.rs) drops writes that were not flushed, and `bounce` keeps them.

**A simulator finds only what its inputs reach.** Four fuzzers missed a TigerBeetle query bug, because the queries they made never took the path that had it ([account](https://tigerbeetle.com/blog/2025-06-06-fuzzer-blind-spots-meet-jepsen/)).

**Then end real processes, and prove it.** [process-death-check](https://github.com/byfedin/process-death-check) lists what makes an Android test honest:

1. Put the app in the background and wait until the system reports its state as saved.
2. End the process. `am kill` does nothing to an app the system still considers important.
3. Check that the process id changed. Otherwise the test passes without a kill.
4. Open the task as the launcher does, and compare the screen.

"Don't keep activities" does not end the process, so it does not test this. For iOS, Apple says to stop the app [from Xcode](https://developer.apple.com/documentation/uikit/restoring-your-app-s-state) and not from the app switcher. We found no open-source suite that ends an iOS app in the middle of an operation.

**The grid to cover.** Interrupt a purchase at each of these points:

| Point | On disk | On the server |
|---|---|---|
| Before the record is saved | Nothing | Nothing |
| Saved, not sent | Record | Nothing |
| Bytes sent | Record | Perhaps |
| Order made, reply not received | Record | Order |
| Reply received, not saved | Record | Order |
| Reply saved, not shown | Outcome | Order |

At each point, apply each of the five interruptions. Four statements must hold in every cell:

- the server has at most one order;
- the cart or the order is still there;
- no other account sees it or sends it;
- the screen never says "done" without the server's answer, or "failed" without proof.

The first is true only if the server honours the key, so the test server needs a mode that ignores it, and the check must fail there.

**Cut one request, not the whole radio.** Airplane mode and Apple's [Network Link Conditioner](https://developer.apple.com/library/archive/documentation/NetworkingInternetWeb/Conceptual/NetworkingOverview/WhyNetworkingIsHard/WhyNetworkingIsHard.html) impair every connection at once and cannot aim at a step. A TCP proxy such as [Toxiproxy](https://github.com/Shopify/toxiproxy) can reset a connection, or close it after a number of bytes. Losing only the reply is simplest with a test server that stores the order and then closes the connection.

## Operating it

- **Stopping a release does not undo it.** Halting a staged rollout on Google Play stops new installs only ([Play](https://support.google.com/googleplay/android-developer/answer/6346149)). Android refuses to install an older version code over a newer one ([versioning](https://developer.android.com/studio/publish/versioning)). Apple's phased release can be paused, but [anyone can still update by hand](https://developer.apple.com/help/app-store-connect/update-your-app/release-a-version-update-in-phases). Recovery has to be in the version already on the phone.
- **The emergency switch needs a rollout too.** In September 2026 an analytics SDK crashed apps at launch for 2 hours and 11 minutes. The bad setting went to every app at once, because the same channel served as the kill switch ([postmortem](https://firebase.blog/posts/2026/10/firebase-analytics-outage/)). Falling back to the previous settings limited it to one crash for each person.
- **Watch launches on phones, not only servers.** In that incident the status pages were updated hours late, and crash reports kept arriving long after the repair.
- **Give support the operation's record.** One reference, shown to the person and sent with the request, should find the attempts, the key, the outcome and the reason that the app last ended. OpenTelemetry's [client guidance](https://opentelemetry.io/docs/platforms/client-apps/) covers buffering and linking such records. Hashing a predictable id [does not make it anonymous](https://opentelemetry.io/docs/security/handling-sensitive-data/).
- **Settle what is left.** Some operations stay unknown. Payment teams compare their records with the provider's and keep the mismatches in a queue to be worked through ([Uber](https://www.uber.com/us/en/blog/ubers-advanced-settlement-accounting-system/)).

## Code worth reading

| Code | What it shows | What not to copy |
|---|---|---|
| [Workbox queue](https://github.com/GoogleChrome/workbox/blob/v7/packages/workbox-background-sync/src/Queue.ts) | A small ordered queue on disk that stops at the first failure and drops old entries | It drops them after seven days, and saves with relaxed durability |
| [TanStack Query's hydration](https://github.com/TanStack/query/blob/main/packages/query-core/src/hydration.ts) | What a saved write consists of: its key and its inputs, not its function | By default only paused writes are saved. One already on its way is not |
| [WorkManager's `WorkerWrapper`](https://github.com/androidx/androidx/blob/1569b77e38baf71ec21f2014df48b0c333b2a978/work/work-runtime/src/main/java/androidx/work/impl/WorkerWrapper.kt) | How stopped work goes back into the queue | It runs a whole job again, whatever the job had done |
| [AWS Powertools idempotency](https://github.com/aws-powertools/powertools-lambda-typescript/tree/main/packages/idempotency) | A claim with a deadline and an owner | Records last an hour by default, which is short for a phone |
| [durable-runs](https://github.com/kaxline/durable-runs) | A journal in the browser. For an unfinished step the author chooses: repeat, reconcile or stop | Work ends with the last tab |
| [expo-updates' launcher](https://github.com/expo/expo/blob/main/packages/expo-updates/android/src/main/java/expo/modules/updates/launcher/DatabaseLauncher.kt) | Never opens an older update after a newer one, and repairs missing files instead | It does not address data that a failed version already changed |
| [Turmoil](https://github.com/tokio-rs/turmoil), [madsim](https://github.com/madsim-rs/madsim) | Crash, restart and partition in Rust tests, repeated from a seed | Neither controls code outside its own runtime |

## What this means for Exact

Steps 1, 2 and 4 to 6 are built as LLP 1283.000 describes, and step 3 in part:

1. **Never let a transport repeat a write.** The transports of Android, Apple platforms, Linux and Windows [send it once](#the-transport-repeats-writes). Each host tests this with a server that reads the request and closes the connection. A browser may still repeat a write.
2. **Map host failures to `Unsent` only with proof**, using the table above. A mutation reports `unknown` whenever a host cannot tell. Each later step depends on this.
3. **Keep `persist` state through an update.** Named reads and the plan comparison cover compatible record changes. Migrations remain unbuilt.
4. **Give the author a word for the durable operation** of LLP 1172.000 E13. With `keep`, the author declares the write, how long to go on sending it, and the request that settles it. Exact makes the id, saves the record, sends, settles it after a relaunch, and exposes the states that the app shows.
5. **Interrupt each step in `exact verify`**, and end real processes too. Tests do so on an Android emulator, an iOS simulator, a Mac and Windows. They have also run on an iPhone SE (3rd generation), an iPad, a Pixel 5 and a Galaxy Note 9 with Android 10. There and on the emulator, the system also ends the app for its memory. None has run on an Android phone with little memory.
6. **Join the evidence.** One id leads from the person's screen to the attempts and the server's record, and the app can send it with `exitReasons` ([Send an order once](../docs/site/pages/orders.md#follow-one-order)).

The record of step 4 has these fields:

| Field | Why |
|---|---|
| Id and idempotency key | One intent, however many attempts |
| Account | It leaves only under the account that made it |
| The exact bytes of the request and of the closing request | Any version of the app sends what this one saved |
| Time of the press, and when sending and asking end | When to stop sending and only ask |
| Whether a server may have it, and the answer | After a relaunch, an attempt that had started counts as possibly received |

Exact is well placed for this. The compiler sees every declared write, the engine owns the network and the saved state, and one tool can interrupt an app at every step. A library added to an app has to ask the author to connect those parts.

Exact cannot supply the server's half. A key that the server ignores protects nobody, so `keep` comes with a [recipe for the server](../docs/site/pages/orders.md#what-the-server-does), and Softwear's tests send one id twice.

## Where the sources disagree

- **Repeating a dropped `POST`.** The HTTP standard advises against it. Two large stacks do it.
- **Replaying an error.** Stripe returns the stored `500`. AWS Powertools forgets a failure so that the work can run again.
- **Writing while offline.** Most sync engines accept the write and may take it back. Zero refuses it.
- **Data at rollback.** Android's `RollbackManager` puts back the old copy. Exact's design keeps what the person wrote.
- **Unsent work at sign-out.** Amplify advises deleting it. Exact's design keeps it.

## Limits of this evidence

- The search asked fifty questions and kept 352 findings, each with a quotation. A script found 328 quotations word for word in the page they cite, and 16 nearly so. The other eight are not used here.
- The standards, the HTTP client source, and the sources for the incidents and platform rules that this document leans on most were opened again and the passages read in place. The rest rely on the quotation check.
- Reddit refuses automated reading, so its posts are not cited. Papers that exist only as PDF were read through their abstracts or web pages.
- Vendors describe their own products, and nobody here measured those claims.
- We found no public account of a phone release that could not be rolled back because of data on the device. We also found no figure for how often an order ends in "unknown". Exact would have to measure that.

## Open questions

1. Which physical phones run the interruption tests, and how often?
2. How often does an order end in "unknown" on phones in use?
