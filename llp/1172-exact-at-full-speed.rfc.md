# LLP 1172: Exact at full speed: no work that a change does not ask for

**Type:** RFC
**Status:** Draft, 2026-11-14
**Systems:** All. Each sub-LLP names the code it covers.
**Related:** LLP 1177 (exact3, which builds this end state), LLP 1177.000 (one retained scene), LLP 1160 (the shop benchmark), LLP 1072 (the owner thread), LLP 1078 (rebinding rows), LLP 1115 (write the web, ship the platform), LLP 1171 (quiet scrolling). Sub-LLPs: 1172.000 to 1172.026.

## Summary

Where exact2 is slow, the cause is a few mechanisms, not the architecture as a whole. On a frame that changes nothing, exact2 still wakes threads and crosses the boundary between its engine and its presenter. It builds rows again where it could rebind them. It links by dispatch, so every app carries every handler. Its presenter's model is its views, so model work stays on the main thread (LLP 1172.006, LLP 1177.000).

So the end state keeps what the measurements support: a Rust engine shared by every host, Contract as the authoring model, and the platform's own views and controls where the author says nothing. It changes what they do not support. One retained scene in Rust is every presenter's model: applied by Swift on Apple, rendered by the painted hosts, and compiled away on the web (LLP 1177.000). An app is built from what it uses. LLP 1177 builds this core in a new repository, exact3, with exact2 as its oracle of behaviour.

This series says where the design arrives and what it is held to:

- **The bars** (§2): absolute numbers on the shop benchmark on an iPhone 12, size included, each also read as overhead above a hand-built app; a first frame that shows the app; the web as a first target with its own bar; field reports alongside lab and device readings; and three bars for what an agent pays to build.
- **Nineteen principles** (§3). P1 to P10 and P18 are about speed and navigation; P1 to P3 carry most of the distance between exact2 and the bars. P11 to P17 and P19 are about what keeps breaking.
- **One shape** (§4): one pipeline from Contract to every host, the web included; three kinds of thread with one direction of waiting; one scene below the hosts; and a boundary crossed only when structure changes.
- **Twenty-seven sub-LLPs** (§5), one per subsystem. Each states its end state as properties a measurement can settle, and orders its steps.

## 1. Why an end state

Performance work judged only against its own baseline can be locally right and globally beside the point: LLP 1171 D2 was built and then dropped on measurement, because its gain was not where the profile said it would be. A stated end state lets each step be judged against where the steps converge.

LLP 1177 builds the end state in exact3. exact2 continues meanwhile, with its own speed work taking the same steps where its seams allow; exact3's M2 compares the two (LLP 1177 §5).

## 2. The bars

**The shop benchmark** (LLP 1160): a product grid app with a launch, a scroll journey and push and pop navigation, run on an iPhone 12 (A14, 60 Hz, iOS 27.2). The phone is rebooted before each run, so L1 and L2 are close to a cold start. Values are medians of the benchmark's own runs. exact2 is measured at `fc149195`.

| Metric | Method | exact2 at `fc149195` | The bar |
|---|---|---|---|
| L1, first frame | Instruments App Launch, Initial Frame Rendering; held to a frame that shows the app | 211 ms | ≤ 118 ms |
| L2, content | Launch to the first frame with the grid's content | 301 ms | ≤ 142 ms |
| M1, after launch | Physical footprint | 20 MB | ≤ 20 MB |
| M2, journey peak | Peak physical footprint over the journey | 52 MB | ≤ 45 MB |
| M3, after the journey | Physical footprint at rest | 37 MB | ≤ 37 MB |
| C1, CPU over the journey | CPU seconds, all threads | 78.3 s | ≤ 56 s |
| C2, CPU while scrolling | Mean CPU % over the scroll phases | 16.7 % | ≤ 10.9 % |
| Hitches | Hitch time ratio, ms/s, scroll and push/pop | 0.0, 0.0 | 0.0, 0.0 |
| S2, size | `.app` size of a hello-class iOS app, built for size and linked by use | 34.7 MB (the shop app) | ≤ 5.8 MB at exact3's M2 |

- **L1 is held to a frame with content.** A first commit that holds only an empty root view is not a first frame. The meaningful first frame is measured beside L1 for every build (LLP 1172.003 E4). The aim below 118 ms is to do the first frame's work sooner, never to commit nothing.
- **Size.** The row is a fixed overhead above a hand-built app on each platform, read line by line by the size ledger (LLP 1172.006 E9).
  - A hello-class iOS app aims at 5.8 MB at exact3's M2. A miss does not fail M2; the ledger explains the gap line by line. exact2's hello is 12.35 MB built for size.
  - The mechanism is generated reachability: the compiler computes what the plan and its update envelope reach, and the build links only that (LLP 1172.006 E8; P9).
  - **Declared data is the common case.** The shop app is built on declared sources (LLP 1162.001), with no JavaScript engine in its binary, and is the app whose size and content time are scored: 5.8 MB at exact3's M2 (P18). A TypeScript app names Hermes's measured share as the one exception (its archive is about 5.9 MB before linking; LLP 1172.006 §2).
  - Size and an update's reach are shown to the author as one choice, because what links by use is also what an update cannot reach (LLP 1047.001; LLP 1172.014 E1).
  - Size is not bought with speed: the iOS default is the balanced build (LLP 1047.001 D9), and the size build launched no faster (LLP 1160).
- **Each bar is also read as overhead above a bare or hand-built app on the same device.** The table's numbers are each ratchet's first value. The overhead is what tests the mechanism: a number can be met on one day's build without it. For size, hello's overhead above an empty UIKit app is read and attributed at exact3's M1, against a target of about 3 MB. The owed executable ceiling applies when the shell replaces the interim at M2 (LLP 1177 §5; D5).
- **The simulator ranks; the phone decides.** Instructions retired are stable across runs to about 1.5 % (LLP 1171 §2), where a shared Mac's CPU seconds are not. They rank changes between phone runs.
- **The benchmark is not the whole bar.** It is one 60 Hz phone and an app with one request per screen. These are held beside it, each against a hand-built app on the same device:
  - **Responsiveness:** a tap and a drag to the presented frame, at p50 and p95, and the time to the first tap answered after launch. In exact2 every gesture move is a synchronous call (LLP 1172.012), and a launch evaluation can run 325 ms.
  - **What people experience:** the meaningful first frame, repeat use, and return latency (a relaunch, a Back, a tab switch, a return scroll). Every build compared runs the same screens, so a lighter build cannot win by omission (LLP 1172.003; LLP 1172.006 E13; LLP 1172.007 §7).
  - **The devices people hold:** a 120 Hz iPhone, where an 8.3 ms frame is already overrun on the Mac (LLP 1172.005 §2). A mid-range Android phone is outside the bar for now; an Android baseline of Exact alone is recorded.
  - **A heavy real app:** a large port's cold launch (45 requests and more than 10 s in exact2); a fast fling with no blank rows, by hitch time, at 120 Hz (LLP 1172.002 E9); a Mac fling against `NSTableView` (56 to 270 ms/s of hitches in exact2, against 3 to 47 for `NSTableView`).
  - **The app alone, and its energy.** CPU is scored with XCUITest's share removed, because cutting the harness moves C1 for no person. Energy is measured over the journey and for a launch nobody sees (LLP 1164 §5; LLP 1172.016).
  - **A design edit:** Exact Studio's time from a brief to an accepted diff, against a file-only baseline (LLP 1172.020 E1).
- **Field reports beside lab and device readings.** M1 and M2 use lab and physical-device readings for their decisions. The decision record includes available MetricKit and Android vitals reports from distribution cohorts and web vitals at p75 from opted-in sites. Each sub-LLP names its field measure. Any disagreement with the lab goes in the record for follow-up after the decision (LLP 1177 §5).
- **The web is a first target, with its own bar** (LLP 1172.011 §0). Measure bytes, LCP, CLS and INP on the fixture, with repeat use from the HTTP cache and the bfcache. An opted-in deployment reports web vitals at p75 against the published "good" thresholds.
- **The web stays small.** exact2's JS target runtime grew from 17,321 lines to 23,528 in twelve days, and several apps ship 1.5 to 2.2 times their byte budgets without a failure. A static route ships no script but the two small ones that LLP 1172.011 E1 names; every app's delivered closure holds a byte budget as a ratchet that fails the build; a feature that adds runtime bytes is linked by use (LLP 1172.011 E1).
- **Three bars for building** (LLP 1172.025). A fast runtime that costs twice as much to build on has not reached the end state.
  - **Building:** on fixed prompts and a fixed model, over five or more sessions per prompt with a port among them, every session reaches its acceptance check, and its cost, its wall-clock time to a verified build on a device and the defects found after it says it is done stay within the ceilings the agent benchmark sets (LLP 1172.010 E10).
  - **Empty machine to a verified hello:** from a machine with no Exact and no Rust to `verify` clean on a new app, the web in 60 s at p50, and the iOS simulator in 3 minutes at p50 once Xcode and a simulator runtime are present. For M1 and M2 the bar is read with the development toolchain installed from a checkout (LLP 1172.025 step 7).
  - **Task to a landed change in exact3:** the time a landed change spends outside the agent's own edit is 5 minutes at p50 and 15 at p95, with the blocking gate under 30 s at p95, the rest asynchronous, and no bounce the change did not cause (LLP 1176).
- **The harness is separated from the app.** XCUITest's accessibility snapshots are about 45 % of every app's CPU over the journey (LLP 1171 §2). A change that shrinks the snapshot moves the benchmark without making the app faster for a person; each sub-LLP says which of its gains are which.

## 3. Principles

Each sub-LLP ties its properties to these. The evidence named is exact2's, where the principle was earned.

- **P1. Work is proportional to change.** A frame that changes nothing costs nothing on any thread: no wake, no batch, no walk. *Evidence:* exact2's list report inside the built window commits nothing on most frames and still crosses to the owner thread and back; executor workers woken for nothing were 6.7 % of its CPU (LLP 1171 §2).
- **P2. The main thread does not wait on the engine, and no long piece of work holds the engine or a synchronous platform question.**
  - **The synchronous set is closed.** What must be answered inside the frame may be synchronous, from a closed, named set (LLP 1172.005 E4); nothing else is. In exact3 the set is a generated enum: boot, plan swap, resize and the agent. Whether a press joins it is measured at M1, posted against synchronous on a 120 Hz device (LLP 1177 §5). A member's bound covers its total main-thread blocking: its own dispatch, and everything it waits behind (its queue, a commit in flight, module work, the GPU thread's tick). So data-module and native work run asynchronously to the engine and commit their results whole; a call to a module bound to main is refused when its caller is on the engine's thread; input and lifecycle work for the GPU thread are posted (LLP 1172.005, LLP 1172.008, LLP 1172.018).
  - **A thread boundary is not a latency bound.** Long work is prepared in bounded slices and published in one small atomic step. Whether an urgent event also aborts and restarts a long low-priority commit from its checkpoint is admitted only on a measurement (LLP 1172.005 step 20; LLP 1177 §2 item 1). A synchronous platform question (a delegate's return value, a hit test, a keystroke predicate, a sheet's dismissal) is answered on main from the last published revision, never by waiting. Queues are bounded, with a stated policy for coalescing, cancellation and overload, and sessions and worlds are scheduled fairly (LLP 1172.017 E2, LLP 1172.018 E4).
  - *Evidence:* exact2's round trip blocks 2 to 5.5 ms of main's time per second of a fling (LLP 1072); the module budget is 100 ms, which a synchronous call from the engine to a module would hand to main.
- **P3. Boundaries are crossed when structure changes, and carry typed records.** No per-frame crossing. What crosses is a typed, fixed-layout record generated from the schema for each language, handed over without serialization, with its ownership, order and generation stated (LLP 1172.001 E4). A revision is applied whole: geometry, hit testing, accessibility and input bindings advance together. JSON is a debug and export rendering. The reason is one definition and no hand-written decoder, not speed: the wire is 0.4 to 1.9 % of a structural tap's blocked main time (LLP 1177.000 §2). Of the two costs, the per-frame crossing is the larger (LLP 1171 §2).
- **P4. Known before run, then reused.** What the build can know is computed once (P18). Rows, views, text layouts, text pixels and decoded images are kept by what they show and rebound. *Evidence:* rebinding rows cut the runner thread's time by 8 to 28 % on Android (LLP 1078); exact2's UIKit pool finds a row's shape at run time by concatenating strings, where binding classes the compiler derives would say it (LLP 1172.002 E4).
- **P5. Work starts when its inputs are known.** A request leaves at process start when it can; a navigation's requests leave when its URL is matched; nothing waits behind unrelated work or a main-queue turn. Before the launch URL is known only route-independent work starts; after it, speculative work runs against a discardable checkpoint, adopted if what it read is unchanged (LLP 1172.003 E5). *Evidence:* exact2's first request waits for the first commit and three main-queue turns (LLP 1164 §3).
- **P6. Pay for what is on screen or near it, and give back the rest by pressure and reuse.** A working set is kept, so that Back, a tab switch and a return scroll cost no refetch or redecode (LLP 1172.006 E3).
- **P7. The platform does what it does best** (LLP 1115). UIKit scrolls, ImageIO decodes, URLSession fetches, Core Text shapes; on each host its own. Exact does not reimplement what the platform does well, and does not make the platform work out what Exact already knows (a view's accessible name, a row's height). On Android, Linux and Windows each host chooses per control between the platform's control and Exact's painted one, by LLP 1115's test against a hand-built screen on the same OS version, and keeps the choice in a table with its reason and measurement (LLP 1177 §7a D6). Controls cooperate: focus, clipping, stacking, accessibility and gesture ownership cross their boundaries. So a row's choice must also pass a composition test for the surface that contains it, and where the combination fails the subtree is chosen whole, native or painted.
- **P8. Measured on the oldest supported phone, with the harness separated from the app's own work.** A simulator profile ranks changes. Lab and device readings decide the bars, with available field reports alongside them. *Evidence:* LLP 1171 D2, which the simulator's profile ranked and a measurement dropped.
- **P9. Pay for what you use: every feature optional by default, enforced by reachability** (LLP 1047).
  - **The rule.** A feature an app does not use adds no bytes to it, no launch time and no runtime cost.
  - **The mechanism is build reachability, not packaging alone.** The compiler computes what the plan and its update envelope can reach, and the build generates dispatch, decoders, delivery handlers and preloads from that set, so the linker drops the rest (LLP 1172.006 E8; LLP 1177 §2 item 6). An optional subsystem is its own link unit, reached only from that generated code; there are no cargo features on core crates and no registries filled by constructors. A package boundary or a ratchet alone does not establish zero unused cost: a single dispatcher, a universal door or one `Presenter.apply` makes everything reachable again. The same set is the plan's capability manifest (LLP 1172.024 §6.3).
  - **Exceptions are named.** A feature may be always-on only when making it optional would cost too much and nearly every app uses it. The exception is recorded where the feature lands, with both reasons.
  - **The check.** Hello's binary size, launch and web bytes are ratchets, and a package's marginal cost to an app that does not use it is gated at zero (LLP 1172.006 E12). A change that grows them fails unless it is a named exception (LLP 1172.006's ledger, LLP 1172.011 E1).
  - *Evidence:* exact2's hello on iOS is 12.35 MB built for size and is linked by dispatch, not by use. Canvas 2D's 3.98 MB is in every Apple bundle that takes updates. The web runtime's source grew 36 % in twelve days.
  - **The provisional iOS launch link.** The build retains SafariServices by default, with an app opt-out (LLP 1177.013): on the measured iPhone and policy, two accessibility bundles loaded through `NSBundle` activate 437 delayed images, and Foundation’s subsequent bundle bookkeeping costs about 40 ms on main. Eager linkage avoids that work, saving 37.130 ms paired on Home Screen launches; the exception is re-read on each new OS or device and withdrawn below 15 ms saving, above 5% unexplained linked image growth at first commit, or on a changed byte or memory cost.
- **P10. Every navigable state is a URL, and the URL is the state.** The same URL opens the same state on every host and survives a relaunch. Each host shows the router's value and reports what the person did natively, and keeps no navigation state machine of its own. The URL and stable item identity are the shared unit: a route's closure says which requests, chunks, kept entries and wake slices it needs; a named state the driver checkpoints is a URL; a world's state has one (LLP 1172.022 E16); item keys carry identity for accessibility and restoration (LLP 1172.002 E4). A published URL keeps working (LLP 1172.007 E10). *Evidence:* exact2's iOS host rebuilds its stacks from the view tree and follows UIKit's own pops, and that second owner is the source of its navigation geometry and transition-timing defects (LLP 1172.007 §2.5).
- **P18. Decide at build what can be decided at build.** Reachability, a route's requests and preloads, a row's static subtree and binding classes, a launch's closure, shader pipelines and a widget's template are computed by the compiler and the build, not discovered at run time. What can be built once is prebuilt, so no author's machine compiles Exact (LLP 1172.025 A1).
  - **Data is declared.** The common app's reads are declared sources, which the build can see: a route's requests, their keys and their shapes (LLP 1172.005 E19; LLP 1162.001). A data module, in TypeScript or Rust, is for logic. An app with only declared sources links no JavaScript engine.
  - **The executor.** The app's logic is interpreted over per-app tables. Compiling it is bounded first, and measured at exact3's M1 only if the bound clears a stated threshold (LLP 1172.005 §5.1; LLP 1177 §7a D2). Read on bytes, it does not: the interpreter and the plan decoders are 38,668 bytes of exact2's hello (LLP 1177.003).
  - *Evidence:* exact2's web target compiles each plan over a 10.9 KiB core while native interprets over one dispatch; a TypeScript app's first request waits 53 to 127 ms after the first frame (LLP 1172.003).

### 3.1 What keeps breaking

These principles come from the defects that recurred in exact2: each names a cause behind many separate fixes, and the fixes that held removed the cause rather than one instance of it.

- **P11. One semantics, one implementation.** A rule that exists in several places is implemented once, or its copies are generated from one source or checked against it on every commit. *Evidence:* a rule fixed in one copy and not another (a sticky fix that missed the Apple presenter; the JS target drifting from the runner); the runner, the JS target, the wasm target and the Lean semantics found apart, and `textflow` apart from Chrome; names, roles, focus and hit testing implemented in both Swift and Rust, with 219 and 97 node-keyed tables (LLP 1177.000 §1). The fixes that held removed a copy: the generated wire validator, one colour parser, the Swift bridge replaced by LLP 1067.
- **P12. One owner for each state.** A host never keeps or recomputes what the engine or the platform already knows.
  - **Each fact has one writer.** Its ownership is a contract: the writer, the projections allowed, the revision rule, and any time the platform owns it instead (a scroll offset during a native scroll, marked text during composition; §4).
  - **No state is process-wide.** Everything mutable hangs off a session, so two copies of an app run in one page and in one process. Exact Studio's board, embedding, forked worlds and tests all need it.
  - *Evidence:* UIKit's stacks against the router (LLP 1172.007); the safe area, list extents and root tabs kept in several places; node state surviving a restart; 36 `static let shared` singletons in exact2's `ExactKit` (at `f9ce2912a`); 411 module-level mutable bindings in its web runtime (LLP 1177.003).
- **P13. Check before acting, and fail loudly.** Nothing is committed before the step that can refuse it; limits are checked before the work; no default method body, flag default or exit status hides a failure. A refusal carries its fix as a structured edit or a command (LLP 1172.025 A5). *Evidence:* exact2 acted before checking in many places, and silent defaults and checks that fail open let features stop working without saying so.
- **P14. Asynchronous work carries its identity.** A completion names its session, generation and lease in its type, so an old one cannot land on a new session; a request's lifetime belongs to what asked for it, not to each app's bookkeeping. *Evidence:* exact2 added generation stamps one site at a time, and the same defect returned on paths not reached; request lifetimes and races are left to each app; a child component cannot own its requests.
- **P15. Rules are derived from one table, not kept in lists.** *Evidence:* hand-maintained lists of fields, inputs and admission rows that drifted; the compiler walks the view tree by hand in 93 places (LLP 1172.013).
- **P16. Verified where people are, and in a world no kinder than theirs.** Out of the process, with real input, on presented frames, against a network that delays, reorders and drops, on the oldest device. The asynchronous world has a model: one hostless explorer runs seeded reply schedules, crash points under every store, and interrupted staging and activation against the door's interface, and writes each failure out as a test (LLP 1172.000 E19); the semantics' world is widened to late and failing answers (LLP 1172.024 V3). *Evidence:* exact2's driver cannot see what a person sees; macOS VoiceOver defects shipped with a correct in-process tree (LLP 1172.015); a drag's velocity is zero under the frozen clock (LLP 1172.012); apps need to hold, delay, reorder and drop network answers in tests; the Lean world answers synchronously and never fails.
- **P17. General forms, not special cases; one way to say each thing.** For Contract, its vocabulary and every author-facing surface, the CLI's verbs included (LLP 1172.025 A4). *Evidence:* a conditional that works in some places and not others; 569 diagnostic ids while `??` and `.some` are missing; a long tail of forms that no app uses (LLP 1172.013).
- **P19. Every fact carries where it came from.** Each node, style value, write and refusal carries the source range that made it, and a resolved value the token that won, in a table linked only in development builds (LLP 1177 §2 item 10). Exact Studio's inspector, an agent's `why` and the diagnostic record read the same table. *Evidence:* silent degradation, and agents reading host source to find why a style or a control came out as it did (LLP 1172.025 §2.3); Exact Studio needs node-to-source and value-to-token links (LLP 1172.020).

Two further causes belong to one document each: build outputs shared and keyed by path rather than by content and session (LLP 1172.010), and seams that are closed or exist on one host only (LLP 1172.008, LLP 1172.016, Android throughout).

**What exact2 does well, and no step may lose:** diagnostics that name the fix, hostless tests, the driver, device substitutes, one source for every host, platform chrome from authored structure, and a one-command `verify`.

## 4. The shape

**One pipeline, which includes the web.** Contract is compiled to one lowered representation. That representation is printed twice: to the engine's tables, which the runner executes on native hosts, and to the page's script, which the browser executes. The state machines the two share (a request's life, a commit, a list's window) are written once, as tables with two printers (LLP 1172.011 E10). There are not two runtimes held together by a test.

At the end state a native Exact process has three kinds of thread, and waiting goes one way.

- **The main thread** owns the platform's views, input, scrolling and the display link. It applies the scene revisions it is handed and answers per-frame and synchronous questions itself, from the last published revision: a list's quiet interval (a summary of its built window; the row index and heights stay in the runner), a scroll view's offset, which handlers listen, hit regions and accessibility frames (LLP 1172.001 E3, LLP 1172.002 E2). It calls the engine synchronously only for the closed, named set LLP 1172.005 E4 owns; a press is posted unless exact3's M1 measurement admits it to the set (P2).
- **The engine thread** owns the runner, the kernel, the data sources and the retained scene (LLP 1072's owner thread). It runs when something changed: an event, a reply, a timer, a list's window reaching its edge. It prepares in bounded slices, publishes typed revisions atomically, and hands them to main without waiting (LLP 1172.005).
- **Workers** fetch, decode and raster: the executor's lanes, image decodes, text pixels (LLP 1172.000, LLP 1172.004). They wake only for work, and hand results to whoever asked.

Nothing waits on main except main's own apply. The engine never runs per frame unless the app asked for a frame (motion it evaluates, a frame task, a handler that reads the scroll offset). Running the engine on main would remove the crossing, but it gives up what LLP 1072 bought: a heavy row's mount took 14.7 ms on main in one turn. The end state keeps the engine off main and removes the per-frame crossing instead.

**One scene below the hosts** (LLP 1177.000, confidence 70; LLP 1172.001 E6; LLP 1172.023 E7). The scene is built once, in Rust: node records; the transform, clip, effect and scroll trees; hit regions; the accessibility shape; and each node's tier. Copies are revisions, never second models.
- **The scene is authoritative for authored intent; the platform owns live presentation state:** a scroll offset during a native scroll, an interactive transition, marked text during composition. The host reports these back as observations, under a stated protocol.
- **On Apple,** Swift applies it. Main holds the last applied revision as an immutable snapshot, read through generated accessors, and answers the platform's synchronous questions from it. Swift owns the platform: views and layers, controls and chrome, text input, gestures and scroll physics, and the Swift-only system APIs.
- **On Linux, Windows and in Android's reader,** Exact's painted host renders it. Each takes the platform's own control or paints one, per control (P7). Android's reader is painted because its presenter is shared with Windows and Linux and already has three of the end state's properties: a typed op stream, a main thread that never waits on the engine, and accessibility answered when asked (LLP 1172.001 §2). Where a control has behaviour the platform's would carry (text fields do), the per-control table can choose the platform's.
- **On the web,** the compiler lowers the scene away into DOM writes, and the browser owns focus, accessibility and scrolling (LLP 1172.011 E6). A standalone page is the document, in light DOM.
- **The reverse condition** is a working comparison at the start of exact3's M1: one navigation-and-editing screen built on the scene and on a host-specific projection over the shared facts, compared on duplicated decisions, ownership transitions, invalidation paths, main-thread work and bytes (LLP 1177.000 §5).

## 5. The series

| LLP | Subject | The largest gap in exact2 |
|---|---|---|
| 1172.000 | The network: requests, parallelism, caching, images from fetch to decode | No connection is shared: each executor worker, each image cache policy and the posters has its own `URLSession`; images do not show from disk at any age |
| 1172.001 | Presenters: one retained scene, its typed revisions, the applier, accessibility, paint | The platform's own control is not used where it should be; two owners of one state; a heavy applier: a structural tap is 8 to 15 ms of Exact's apply against 0.3 to 1.6 ms of bare UIKit |
| 1172.002 | Lists and scrolling | UIKit builds every entering row from nothing, and nothing bounds what lands in one frame |
| 1172.003 | Launch: to the first frame and to content | Content waits for the first frame and then the main queue: 82 ms after it on an iPhone 17 Pro Max |
| 1172.004 | Layout and text | Line breaking and balance disagree with Chrome, and the layout reference with itself; then each region's safe area. Not a benchmark cost (2.5 % of scroll CPU) |
| 1172.005 | The engine: the runner, data modules, threads and scheduling; interpreting or compiling | Completions and commits are guarded site by site; calls are synchronous by default (about 148 call sites in `Bridge.swift` against 7 asynchronous ones), and a commit is one job of any length |
| 1172.006 | Memory and size | Code is linked by dispatch, so every app carries most features, and no ledger says where its bytes go; an idle app holds more than its hand-built port |
| 1172.007 | Routing and navigation: every navigable state a URL, the same on every host | Some states have no URL, none survives a relaunch, and Android takes no App Links; the iOS host keeps a second state machine |
| 1172.008 | Native modules | Packages repeat lifetime and validation work the runtime should own; every launch loads every package; all module code runs on main |
| 1172.009 | Storage and kept state | Writes and reads act before checking; secrets are below the platform's bar on Android, Windows and the web |
| 1172.010 | The build and the dev loop; observability | Builds share outputs and judge staleness by hand; setup says ready when it is not; native builds compile Exact from source; Android has no dev loop |
| 1172.011 | The web | No absolute bar has been run; the JS target drifts from the runner; server rendering has two writers; one entry for every route |
| 1172.012 | Motion and gestures | Motion is lowered and emulated per host; every move of a gesture waits on the engine |
| 1172.013 | The Contract language: one small core, one way to say each thing | Exact's own vocabulary first; special cases where a general form belongs; components that cannot be features; rules in several copies; navigation boilerplate |
| 1172.014 | Delivery and updates | Android takes no update; no author-side rollback or staged rollout; the web has no release model |
| 1172.015 | Accessibility and input | Accessibility qualified in process; focus re-derived per host; Linux has no accessibility tree or IME |
| 1172.016 | Beyond the window: notifications, background work, widgets, intents, watchOS and tvOS | Android has almost none of it; wakes boot the window's session on main |
| 1172.017 | Embedding, and several sessions in one process | Process-wide state has grown back, and completions carry no identity; Android and the web cannot embed |
| 1172.018 | Canvas, the GPU and games | The painted desktops read every GPU canvas back to the CPU; on Apple the tick, encode and submit run on main |
| 1172.019 | Fresh cores, kept edges: landing the keystones in exact2 | The door has many entries and an untyped ticket; the presenter's model is its views |
| 1172.020 | Forma and Exact Studio | The tool is built but has no path to its users |
| 1172.021 | Seeing what people see | The driver and `verify` see Exact's model, not the screen, and say nothing when they miss |
| 1172.022 | The game engine | Component lookup is about 80 % of the busy CPU; the tick runs on Apple's main thread |
| 1172.022.005 | Features games are about | Input is per pad, not per player; a world has one view |
| 1172.023 | Ink, the painted host | Scroll replays on the CPU; the engine shares the window thread on the painted desktops |
| 1172.024 | Verifiability | The Lean semantics covers a world that answers at once and never fails, so one module read puts an app wholly outside it, and few apps use it |
| 1172.025 | Exact for agents | An app uses a mutable checkout by path and drives through one-shot commands; a refusal's fix is prose |

LLP 1177 builds this end state in exact3, and LLP 1177.000 settles the scene; neither is a sub-LLP of this one.

## 5a. First in exact3

| When | What |
|---|---|
| From the first commit, as rules with checks | P1 to P3 and P9 to P19 (`rules/RULES.md`) |
| Fresh at M0 | §4's pipeline and scene in thin form, in the walking skeleton; the ratchets of P9; P12's two-copies smoke; the explorer of P16 |
| Fresh at M1 | §4's threads, scene and typed revisions; P2's set and the press measurement; P10's typed navigation; P19's table |
| Ported, as a milestone's apps need it | What P4 to P6 govern: lists, images, launch, memory |
| M2 | §2's bars in the lab and on P8's oldest phone, with available field reports in the decision record |
| M3 or later | P7's per-control tables; the painted hosts of §4 |
| exact2 only | §6.1 to §6.3's tracks, and every "exact2 at" number in §2 |

## 6. Order

In exact3, LLP 1177 §5's milestones order the work. Each sub-LLP orders its own steps; step numbers are stable because siblings cite them.

exact2's own speed work takes the same steps where its seams allow, in the three tracks below, run at once. Two classes are outside them: what LLP 1177 places at exact3's M1 (the scene and its comparison, LLP 1172.001 steps 5 and 6; the typed records as the scene's revisions; the executor's bound, LLP 1172.005 §5.1), and what exact2 holds until M2 (the presenter's reader migration and the closed synchronous set; LLP 1172.019).

**The first wave:** the bar track's step 1; the keystone track's item 1; the authoring track's items 1 to 3; the web bar's harness (LLP 1172.011 step 1); Exact Studio's first slice and its session (LLP 1172.020 steps 1 to 3); the platform-controls inventory against a hand-built reference on the same OS (LLP 1172.001 step 7); and the hostless explorer (LLP 1172.000 step 22).

### 6.1 The bar track: the shop benchmark's seconds and megabytes

After step 1, the rest are re-ranked from the phone's trace against §7's gap budget.

1. **Measure the current build on the iPhone 12,** with a Time Profiler trace of the collection phase: cold after a reboot, after an install and on return (LLP 1172.003 step 1).
2. **What one frame applies, and quiet frames:** fill revisions bounded to a frame's room and cheaper landed rows (LLP 1172.002 step 8; LLP 1172.001 step 3), then no scroll frame that nothing reads waking the engine, for lists and plain scroll views (LLP 1172.002 E1, E2; LLP 1172.005 steps 2 and 3).
3. **Rows rebound on UIKit** (LLP 1172.001 step 2; LLP 1172.002 step 2 and E4), with reuse kept on under accessibility clients (LLP 1172.015 E6).
4. **The first frame and content sooner** (LLP 1172.003 steps 2 and 3; then LLP 1027.008 Part 2).
5. **Images drawn once** (LLP 1172.001 step 9; LLP 1172.000 steps 11 and 13).
6. **Images by who waits, from disk at any age, through one loader a process** (LLP 1172.000 steps 9, 18 and 1, then 7).
7. **Memory follows the screen, by pressure and reuse** (LLP 1172.006 E2, E3 and step 5), aimed at M2 ≤ 45 MB.
8. **The size ledger and generated reachability** (LLP 1172.006 steps 1 to 3), aimed at §2's 5.8 MB.
9. **The boundary's end shape in exact2,** after the keystone track's first two items: typed records read by a generated Swift reader (LLP 1172.001 step 4), a batch applied in one pass (step 3), reports proportional to what changed (LLP 1172.002 step 3), and an accessibility tree a hand-built app's size (LLP 1172.001 E8).
10. **Layout's cliffs and correctness** (LLP 1172.004 steps 6 and 3).

### 6.2 The keystone track: the changes the rest stands on, in dependency order

LLP 1172.019 says how each lands in exact2: an invariant becomes a type every site must satisfy, and a refusal is observed before it is enforced.

1. **One door for every completion, and one checkpoint** (LLP 1172.005 steps 10 and 11).
2. **No module code on the engine's thread** (LLP 1172.005 steps 7 and 9; LLP 1172.008 steps 5 and 6), before calls become asynchronous by default (LLP 1172.005 E4).
3. **One schema and one table of what each host supports** (LLP 1172.013 step 4; LLP 1172.008 step 2; LLP 1172.010 E12).
4. **Completions typed by session, then one session type** (LLP 1172.017 steps 3 and 7).
5. **The routes table, with typed links and derived loading** (LLP 1172.007 steps 1, 11 and 13).
6. **Rules computed once, then the platform's own controls** (LLP 1172.001 steps 8 and 7). In exact3 the computed facts are the scene's from M1 (LLP 1177 §2 item 4).
7. **Explicit landing, then the closed synchronous set** (LLP 1172.005 E4). In exact2 a list's rescue leaves the set once fill revisions are bounded, the fill keeps up and a physical 120 Hz run is read (LLP 1172.002 step 8). exact3's set never holds it: above the fill's reach main shows a placeholder (LLP 1172.002 E8).

### 6.3 The authoring track: what an agent pays to build

Held to §2's three bars for building. None of it waits on a phone.

1. **The agent benchmark restarted, with repeated runs and a token split** (LLP 1172.010 step 0; LLP 1172.025 step 0).
2. **One table of operations with one result envelope, and one diagnostic record with structured fixes** (LLP 1172.025 steps 2 and 3). exact3 starts from them at M0.
3. **Contract's census and budgets, and one admission table** (LLP 1172.013 steps 1 and 4), which change no authored line.
4. **Setup that proves readiness by doing, and build outputs private to each loop** (LLP 1172.010 steps 3 and 2).
5. **The dev loop and the update client on Android** (LLP 1172.010 step 8; LLP 1172.014 step 1).

## 7. How we know

- **Two benches, one each for ranking and deciding.** Instructions retired over the benchmark's scroll phases and journey on the simulator, in rotation with the base, rank a change (LLP 1171 §5's method). A run on the iPhone 12, as the benchmark measures, decides it. Available field reports accompany the decision (§2).
- **exact2's current build has not been measured on the iPhone 12.** Every exact2 number in §2 is at `fc149195`. That run is the bar track's step 1 (§6.1), taken during exact3's M0 on the oldest phone available (LLP 1177 §5).
- **A gap budget, after that run.** For each metric of §2: the measured residual against the remaining steps at their low estimates. It is an input to exact3's M2 (LLP 1177 §5).
- **The cost per row, as attribution.** Exact's total cost per row entered, summed over every thread (encode, decode, wakes, lookups, retain and release, the apply), on the shop benchmark's grid and the phone (LLP 1172.001 E10). It attributes M2's comparison between exact2 and exact3.
- **Each sub-LLP's measures** say when each of its properties holds: on the iPhone 12, in rotation, with its field measure beside it where one exists.

## 8. Not proposed

- **Rebuilding everything at once.** LLP 1177 rebuilds the core; the breadth (the other hosts, delivery, packages) is ported after M2, in the platform order.
- **Rust in place of Swift for the platform.** The scene is Rust (§4); Swift keeps the views, controls, chrome, text input, gestures and Swift-only system APIs. Nothing measured traces the gap to Swift as a language.
- **An empty first commit.** It moves L1 and shows nothing sooner.
- **Running the engine on main** (§4).

## 9. Open questions

1. **Which phone is the oldest supported**, for P8? The benchmark's is the iPhone 12; Exact's deployment target may allow older.
2. **Android in the speed bar.** Android is outside the bar for now, with an Android baseline of Exact alone recorded. Its dev loop and update client come first, as authoring work (LLP 1172.010 step 8, LLP 1172.014 step 1). When it joins the bar, the shop benchmark runs there and judges the painted reader.
