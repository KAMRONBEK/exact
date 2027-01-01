# LLP 1194: Fail-closed verification harnesses, honest receipts, scene edge geometry, and build/test ergonomics

**Type:** RFC
**Status:** Draft, 2026-11-25
**Systems:** `explore-engine/`, `session/`, `session/verify/`, `toolchain/`, `engine/api/`, `scene/`, `apple/`, `apple/inputs/`, `apple/tool/`, `web/`, `cli/`, `loop/`
**Governs:** `explore-engine/tests/support/findings.rs`, `session/host/tests/conformance/src/lib.rs`, `session/src/state.rs`, `session/verify/api/src/lib.rs`, `toolchain/src/qualification.rs`, `apple/inputs/`, `apple/swift/Dialogs.swift`, `apple/tests/swift/SceneChecks.swift`
**Related:** LLP 1172 (P1, P7, P9, P10, P12, P13, P14, P16, P17, P19), LLP 1172.001, LLP 1172.005, LLP 1172.010, LLP 1172.015, LLP 1172.020, LLP 1172.021, LLP 1172.024, LLP 1172.024.000, LLP 1172.025, LLP 1172.025.000, LLP 1177, LLP 1177.004, LLP 1177.010, LLP 1177.012, LLP 1177.024, LLP 1185, LLP 1185.000, LLP 1185.005, LLP 1197 (D2, D7), LLP 1191, LLP 1192, LLP 1193, LLP 1115

## Properties

| Id | Statement | Check | Status |
|---|---|---|---|
| `1194/seeded-fault-verifiers` | Every verification harness (`explore-engine`, host conformance, hostless `Until::Presented`, hourly qualification, `SceneChecks.swift`, and iOS test helpers) carries negative seeded-fault tests proving it fails loudly on skipped laws, undeclared refusals, missing witnesses, partial required-unit coverage, or bypassed hit-tests (D1). | — | unmeasured |
| `1194/honest-verify-receipts` | `session/verify` separates orthogonal `execution` (`0 defects` / `failed`) from `coverage` (`complete` / `incomplete`), exiting 0 only when no claim in the invoked scope is false or unknown and never printing `verified`/`passed`/`clean` with unknowns (D2). | — | unmeasured |
| `1194/ax-join-and-ambient-mask` | Test steps address controls through in-process `Snapshot` with real hit-testing while outside platform accessibility verifies transient targets on their presented revision before removal and live elements at every named state under ambient-chrome masking (D2). | — | unmeasured |
| `1194/scene-edges-and-folds` | Host viewport observations (`InsetViewport`) and a read-only scene side table carry window safe areas, docked keyboard occlusion, hinge segments, and content-owner bounds with one writer per fact for `edge` and `fold` checks (D3). | — | unmeasured |
| `1194/recipe-keyed-caches-and-preflight` | Native/web caches key by complete build recipe including trust/link-unit mode (separating unsigned compile caches from signed packaging), an under-1 s offline preflight precedes compiles, and `A2a` provenance caps RAM at 1,024 entries and disk at 16 MiB with typed `ProvenanceExpired` after eviction (D3). | — | unmeasured |
| `1194/real-app-test-steps` | Contract test steps (`contract/syntax` + `session/src/test_driver.rs`) and CLI verbs (`cli/tables/operations.toml`) support scroll-to-tap, auth fixtures, expected 4xx read refusals, disambiguated concurrent HTTP answers (`matching <expr>` / `nth`), background/resume, and timed hold-drags with zero silent turn-budget refusals (D3). | — | unmeasured |

## Summary

Code audits of exact3's fresh verification crates and empirical evidence from exact2 (`LLP 1177.004`, `LLP 1185.005`) expose three gaps to close before M2:

1. **Verifiers that fail open in the current tree:**
   - `explore-engine/tests/support/findings.rs:146-159` skips all model-law replay whenever a schedule contains `Sync(Press)` (because `explore-runner/src/adapter.rs:230-232` rejects the shared press-equivalence probe's `Resume` input), while `explore-engine/src/lib.rs:36-37,218-227` ignores `PressMode` on `Host`.
   - `session/host/tests/conformance/src/lib.rs:769-771` calls `conform_with(..., None)` and returns `report.failures` alone, discarding `report.refused`/`report.unreached` and skipping platform-path witness verification.
   - `session/src/state.rs:1204-1226` auto-acknowledges revisions inside hostless `Until::Presented` even after `Op::Refuse`, without updating `seen.presented` or journaling `TakeRevision`/`Acknowledge`.
   - `session/verify/api/src/lib.rs:325-328` formats headline `"verified"` whenever `falsified == 0`, even when `unknown > 0` (violating `LLP 1172.024 V13`).
   - `toolchain/src/qualification.rs:68-75,118-138` already checks `exit_code`, `host_os`/`host_arch`, and `record_sha256` (with `publish.rs:341`), but checks only `!units.is_empty()` with no independent required-unit manifest, no multi-platform/capability-scope aggregation (`LLP 1197 D7`), and no per-command artifact digests.
   - `apple/tool/tests/alerts/Checks.swift:11` and `apple/tool/tests/accessibility/Checks.swift:58,94` invoke `sendActions` without `hitTest` (unlike `navigation/Checks.swift:18` and `apple/development/Input.swift:4-6`), and `apple/tests/swift/SceneChecks.swift:207` skips rounded-corner verification whenever any border side is transparent — even a 0-width side.
   - `apple/inputs/captured.rs:385` and `apple/inputs/entries.rs:35` both hardcode `generation: 1`, and `apple/swift/Dialogs.swift:27,336-350` maintains a shadow `presentedOrder` array that desyncs on cascading UIKit dismissals.
2. **Shipping-engine refusals ahead of Lean `V3`:** 29 awaited `EXACT_TXN_STRICT=1` assertions (`LLP 1177.012`) and 7 web `releaseDialogs` rollback observations (`LLP 1172.024.000`) remain open while Lean `V3` proofs are planned.
3. **Platform-polish and authoring ergonomics:** In exact2's benchmark (`LLP 1177.004`), 357 platform-presentation tells outnumbered 101 functional bugs 3.5 to 1. exact3 already has `SafeAreaInsets`/`InsetViewport` (`engine/api/src/lib.rs:495-512`), content-owner modeling (`kernel/src/kernel/owner.rs`), `ViewportFit` (`scene/tables/scene.json:2267`), and `apple/ratchets.toml` (`applier_lines = 4309`; `apple/swift` total 6,085 lines), but lacks unified content-owner edge/keyboard/fold geometry, complete recipe-keyed build caches, <1 s offline preflight, bounded `A2a` provenance memory, and full real-app `exact test` steps (`LLP 1185.005 D4`).

This RFC specifies three buildable decisions (**D1–D3**) to make every verifier fail-closed, restore receipt honesty, and land high-value geometry and build/test ergonomics.

## 1. Decisions (D1–D3)

### D1. Fail-closed verification harnesses with mandatory seeded-fault gates and structural bug fixes

#### Design

1. **Mandatory seeded-fault negative self-tests on all six verification harnesses (`LLP 1177.010 W1, W6`):**
   - **`explore-engine/` (`tests/support/findings.rs:146-159`, `src/lib.rs:36-37,218-227`):** Store and honor `PressMode` (refusing `Sync(Press)` under `PressMode::Posted`). Run all model laws that do NOT require unavailable `Resume`, explicitly recording press-equivalence as skipped with `explore-runner/src/adapter.rs:230-232`'s reason. Seed a `PressMode` desync inside a `Sync(Press)` schedule and assert the reduced law set fails loudly.
   - **`session/host/tests/conformance/src/lib.rs:769-771`:** Surface `report.refused` and `report.unreached` honestly to callers (never failing an honest partial host for a declared unsupported verb per `:32-38`). Fail on: (a) an undeclared refusal, (b) a declared refusal that still performed its effect, (c) an `unreached` step whose verb was NOT refused, or (d) a platform host with `witness: None`. Seed all four cases.
   - **`session/src/state.rs:1204-1226`:** Under hostless `Until::Presented`, never auto-acknowledge after `Op::Refuse`; on accepted presentation, update `seen.presented` from the presented revision and journal `TakeRevision` + `Acknowledge` in `self.between` identically to `State::handle` (`:446`). Seed an unacked revision + `Op::Refuse` and assert `Until::Presented` stays unheld.
   - **`toolchain/src/qualification.rs:53-76,118-138` & `publish.rs:341`:** Preserve existing `exit_code`, `host_os`/`host_arch`, and `record_sha256` checks. Close the **three real gaps**: (1) validate `units` against an independent required-unit manifest derived from `loop/tables/units.toml` + declared host capabilities, (2) aggregate evidence by `(revision, artifact, capability_scope)` across required platforms (including `LLP 1197 D7`'s separate MSVC, interactive-desktop, and hardware-GPU classes, preserving unavailable legs explicitly), and (3) require per-command artifact digests where commands emit artifacts. Seed a proper-subset unit list and missing target platform through `qualify()` and assert refusal.
   - **Apple test helpers & `SceneChecks.swift`:** Update `apple/tool/tests/alerts/Checks.swift:11` and `apple/tool/tests/accessibility/Checks.swift:58,94` to verify real `host.hitTest` reachability before invoking actions (matching `navigation/Checks.swift:18` and `apple/development/Input.swift:4-6`), seeded with an opaque front overlay covering a button's center. Update `apple/tests/swift/SceneChecks.swift:207` to run the rounded-corner probe whenever a corner radius > 0 and active sides (width > 0) are opaque (never skipping due to transparent 0-width sides), seeded with an unrounded corner.
   - **Throttling symmetry check (owned by S1):** Any performance harness using CPU throttling MUST assert symmetric throttling across main thread and Web Workers and verify simulator accessibility defaults are reset before launch timings.
2. **Close shipping-engine refusals before Lean `V3` proofs (`LLP 1185.005 D3`):**
   - Pause `LLP 1172.024` step 6 (async device-world Lean `V3` proofs) until: (1) all **29 `EXACT_TXN_STRICT=1`** assertions pass on `engine/interim` (`LLP 1177.012`), (2) web `releaseDialogs` restores all 7 DOM/focus/selection/count observations on `InvalidStateError` (`LLP 1172.024.000`), (3) `explore-engine` exercises emitted web bytes in addition to `engine/interim`, and (4) `LLP 1172.024.000 §4`'s distinguishing-valuation differential checks run in the hourly lane.
3. **Eliminate recurring structural audit classes at the boundary:**
   - **Stamp presented revision generation in `apple/inputs/` (`captured.rs:385` AND `entries.rs:35`):** Leave C-ABI `Target` (`scene/tables/scene.json:2560`) unchanged; have both `exact_clock_shown_scrolled` and `exact_session_scrolled` stamp the presented revision header's generation (matching the sibling image entry and `engine/host` `Target::new`) with zero hardcoded `generation: 1` literals. Add a list-plus-dialog regression test where generation ≥ 2.
   - **Single source of truth for modal stacks (`apple/swift/Dialogs.swift:27,336-350`):** Delete shadow `presentedOrder` arrays; derive presentation order directly from UIKit's `presentedViewController` chain reconciled with scene revision targets.
   - **Exact empty-field & IME composition receipt rule (`scene/src/walk.rs:348`, `scene/src/receipts.rs:206-211`, `engine/host/src/lib.rs`, `scene/src/producer.rs`):** Keep an empty field as an **absent text row** (preserving scene bytes). While `composing` holds a node, the receipt overlay inserts a text row if absent and writes the retained composition string; an empty observation leaves the retained composition string intact (leaving native marked-text capture in `apple/swift/Field.swift`).

---

### D2. Honest `verify` receipts (`LLP 1172.024 V4, V13`, `LLP 1172.025.000 §1.1`) and revision-scoped AX join (`LLP 1172.015 E4`)

#### Design

1. **Total orthogonal `execution × coverage` receipts (fixing `session/verify/api/src/lib.rs:325-328`):**
   - **Never report top-level `verified`, `passed`, or `clean` when any in-scope claim or platform leg is `unknown` or `not-run`.**
   - Split every receipt (JSON, human headline, and `cli/tables/operations.toml:1731` docs) into two total, orthogonal fields preserving all five `LLP 1172.024 V13` evidence kinds (`verdict` becomes the composite display of both):
     - **`execution`:** `0 defects` (zero false claims and zero unmodeled refusals on checked traces) vs. `failed` (one or more false claims or unmodeled refusals).
     - **`coverage`:** **`complete`** (every in-scope obligation has adequate V13 evidence — **whether held OR falsified**) vs. **`incomplete`** (one or more in-scope obligations remain `unknown` or `not-run`, enumerating every unknown/not-run obligation explicitly).
   - **`not-proven` is a limit of the analysis, not an open obligation.** A claim is `unknown` while something the author can do may settle it: set a missing bound, answer a request, walk deeper. A claim is `not-proven` when the analysis cannot decide it and no edit of the app removes the reason. There are three cases. Termination with a route `outlet` is `not-proven`, because an `outlet` keeps every visit and takes no limit. If the app's own code also takes every visit, as a loop over `stack(nav)` does, the author can cap that loop and the claim stays `unknown`. `native-calls` and `protocol-coverage` are `not-proven`, because the walk runs no native code and an app has no way to supply a model of a module (LLP 1196 D4). Authored tests cover the replies with `answer call`. A property of `app.test.contract` with a `never refuses`, `command` or `expect state` form is `not-proven` if its other lines hold, because only `contract verify` evaluates these forms. The same form inside a component is `unknown`, because `contract verify` does not read it there and the author can move it. A fault in the analysis stays `unknown` too, because it is to be reported and repaired. A `not-proven` claim carries its `reason` and no evidence, and it is never counted as held. The headline gives its number after the three counts, such as `verified (hostless): 6 held, 0 false, 0 unknown, 1 not proven`. It does not make coverage incomplete: a check that no edit can pass tells the author nothing about the app.
   - **Exit status law (upholding `LLP 1172.025.000 §1.1`):** Exit `0` **only** when `execution == 0 defects` AND `coverage == complete` for the invoked scope (claims outside the invoked scope are omitted from that invocation's scope). A `not-proven` claim alone does not change the exit status. Any authored `unknown`, any in-scope unknown termination claim, or any in-scope `fold: not-run (runtime absent)` exits **nonzero** until a foldable host signs it off. Seed all four `(0 defects | failed) × (complete | incomplete)` combinations plus out-of-domain and over-budget faults.
   - **Reduce `T[N]` annotation noise honestly (preserving the 45 existing `T[N]` checks):** Automatically reuse `LLP 1192 D2`'s declared `resident` collection row bounds as static upper bounds; keep runtime step/node/memory meters as the hard safety boundary; report unbounded loops as targeted `advisories` while keeping `coverage: incomplete` unless explicitly bound-declared or proved.
2. **Revision-scoped AX join with ambient-chrome masking (amending `LLP 1172.015 E4` & `LLP 1172.021 E1`):**
   - Ordinary test and drive steps address controls via fast in-process `Snapshot` (test id, view id, label, or `role:name` per `LLP 1172.025.000 §3`), verified by real hit-testing (D1).
   - Associate every addressed target (including test-id selections) with its **presented revision** and resolved `(identity, role, name)`. When an action can dismiss or navigate away from a transient control (such as a modal button), verify that target in the outside platform AX tree **on its presented revision before the action removes it** (caching outside-AX evidence strictly for that revision); verify live elements at every named state and test end. Any missing outside-AX entry or unavailable AX runtime is a failure finding. Seed a disappearing control whose in-process identity exists while its outside-AX entry is absent.
   - Add explicit **ambient-chrome masking** (system status-bar clock, signal/battery indicators, blinking caret) and settling windows to `LLP 1172.021 E1` bracketed visual reads.

---

### D3. Coordinated safe-area/fold scene geometry, recipe-keyed caches, preflight, and real-app `exact test` steps

#### Design

1. **Safe-area, keyboard, and fold geometry (one writer per fact, P12 — extending existing seams):**
   - Build directly on existing seams — `SafeAreaInsets` / `InsetViewport::resize_with_insets` (`engine/api/src/lib.rs:495-512`), `kernel/src/kernel/owner.rs`, `ViewportFit` (`scene/tables/scene.json:2267`), `apple/swift/Navigation.swift:36`, and `web/src/viewport-posture.js` — with strict ownership and coordinate-space rules so native hosts never double-apply safe areas:
     - **Host → Engine (extended `InsetViewport`, layout points, stamped with host viewport revision):** reports window `SafeAreaInsets`, docked keyboard occlusion rect/inset (`resizes-content` default), and active hinge/viewport segments (`Vec<Rect>`).
     - **Engine → Scene (independent read-only type-erased side table under `LLP 1185.000 D1`, 0 B when unused, ≤ 2 KiB when used):** emits per-content-owner bounds, effective local safe-area reach (reconciled with `ViewportFit` and `Navigation.swift:36`), and declarative `arrangement` (`split` / `overlay`) strictly for host layout/indicator alignment and `verify` inspection.
   - Add **`edge`** (control or text ≥ 2 pt outside its owner's safe area and unreachable by scrolling, explicitly excluding intentional full-bleed backgrounds/media and clipped-in-scrollport items) and **`fold`** (non-scrolling interactive control intersecting an active hinge segment) checks to `verify ios`. When a foldable simulator runtime is absent on a runner, record `fold: not-run (runtime absent)`: a non-foldable scope invocation omits `fold` and can pass its scope, while a full multi-pose qualification invocation includes `fold`, reports `coverage: incomplete`, and exits nonzero until a foldable hourly host signs it off.
2. **Complete recipe-keyed build caches, <1 s offline preflight, and bounded `A2a` provenance memory:**
   - **Complete build-recipe cache keys:** Generalize `apple/tool/src/build/prebuilt.rs:268-430`'s input hashing across every native, Swift, Rust, web-module, and resident-host cache: key by `(toolchain_digest, source_inputs_digest, recipe_digest, target, sdk)` where `recipe_digest` explicitly includes compiler/rust/swift flags, `--cfg`/feature selection, deployment target, generated registry linkage, and **`LLP 1193 D3` production vs. development link-unit mode**. Separate unsigned compile caches from signed packaging caches, and add negative cache-miss tests for each security- or ABI-relevant discriminator (never keying by app name or checkout path).
   - **Under-1 s offline preflight (`cli/tables/operations.toml`):** Before invoking Rust, Swift, or Gradle compilers, validate `app.contract`, signing identity validity/trust, provisioning profiles/entitlements, SDK/simulator readiness, `AppIcon`, `PrivacyInfo.xcprivacy`, capability envelope bounds, and mixed-build prerequisites; never silently select unoptimized debug binaries over optimized toolchain binaries.
   - **Bounded `A2a` abandoned-ticket provenance memory (amending `LLP 1172.025 A2a`):** Cap in-memory abandoned-ticket provenance at a fixed ring of **1,024 entries**, spilling older records to an on-disk ring journal capped at **16 MiB** (FIFO rotation). Once an entry rotates past the 16 MiB disk cap, **`why <old_ticket>@<gen>` returns a typed `ProvenanceExpired { cap_bytes: 16_777_216 }` answer**, while **refusal of obsolete capabilities (`StaleGeneration`) stays enforced unconditionally** by monotonic generation high-water marks independent of retained explanatory records. Seed an overflow run exceeding 16 MiB verifying constant RAM, typed `ProvenanceExpired` for the oldest evicted reference, and continued `StaleGeneration` refusal.
3. **Real-app `exact test` steps and CLI verbs (`LLP 1172.025 A4`, `LLP 1172.025.000`):**
   - Enter interactive CLI verbs/flags (`exact dev`, `exact share`, preflight) through `cli/tables/operations.toml` (P17). Enter authored test steps through **`contract/syntax::Step` + `session/src/test_driver/lines.rs`**, reusing **`LLP 1191 S5a`'s unified expression grammar** for `expect` and `matching <expr>`:
     - `scroll` / scroll-to-tap inside scroll containers,
     - `authorize` OAuth/session auth fixtures in tests and drives,
     - `expect refusal` on read resources (4xx/5xx) as well as mutations,
     - Concurrent HTTP `answer`: support both **`answer <target> matching <expr> from <file>`** (preferred order-independent form) and positional **`answer <target> nth N from <file>`**; refuse ambiguous unqualified `answer` loudly naming all in-flight requests and recording the resolved request identity for replay,
     - App background/resume lifecycle steps and timed hold-then-drag gestures with real platform timestamps,
     - `expect rect` / `edge` / `fold` assertions and live Canvas 2D screenshot capture,
     - Zero silent failures: turn-budget overruns emit structured diagnostics naming the slow source and budget knob.

## 2. Implementation order and ceilings (`LLP 1177.010`)

Every slice begins with failing checks and seeded faults (W1/W6):

| Slice | Deliverable | Primary crates & W2 ceiling | Exit gate & W10 numeric count law |
|---|---|---|---|
| **S1** | Seeded-fault negative tests across all 6 verification harnesses (`explore-engine`, `conformance` 4 failure classes, `state.rs` `Until::Presented` + `seen.presented`/journal, `qualification.rs` required-unit/platform/digest checks, Apple `Checks.swift` `hitTest`, `SceneChecks.swift` corner probe) + throttling-symmetry check | `explore-engine/`, `session/`, `toolchain/`, `apple/` (≤ 600 lines) | All 6 seeded-fault suites fail before and pass after; honest partial conformance host passes; zero partial-unit qualifications admitted |
| **S2** | 29 `EXACT_TXN_STRICT=1` assertions (`engine/interim`) + 7 web `releaseDialogs` rollback assertions + presented-header generation in `apple/inputs/{captured,entries}.rs` (`Target` unchanged) + `Dialogs.swift` UIKit reconciliation + empty-field/composing receipt rule | `engine/interim/`, `web/`, `apple/`, `scene/` (net negative in `Dialogs.swift`) | 29/29 strict txn assertions pass; 7/7 web dialog rollback assertions pass; list+dialog generation ≥ 2 test green; zero hardcoded `generation: 1` |
| **S3** | Total orthogonal `verify` receipts (`execution × coverage`, fixing `session/verify/api/src/lib.rs:325-328` + `operations.toml:1731`) + revision-scoped AX join & ambient masking (`E4`/`E1`) + bounded `A2a` RAM (1,024) / disk (16 MiB) ring with `ProvenanceExpired` | `session/verify/`, `session/`, `cli/` (≤ 450 lines) | All 4 `execution × coverage` combinations seeded; disappearing-control AX seed caught; W10 (1,000 vs. 8,000 restores, 8×, plus >16 MiB overflow): in-memory ring ≤ 1,024 entries, disk ≤ 16 MiB, evicted `why` returns `ProvenanceExpired` while `StaleGeneration` holds |
| **S4** | Extended `InsetViewport` + independent read-only `scene.json` side table (≤ 2 KiB when used, 0 B when unused) + `verify ios` `edge`/`fold` checks | `engine/api/`, `scene/`, `apple/`, `session/verify/` (≤ 500 lines) | Probe screens catch `edge` and `fold` faults with 0 false positives on bleed/scrolling lists; missing foldable runtime marks `fold: not-run` and exits nonzero on full multi-pose scope |
| **S5** | Complete `recipe_digest` cache audit + <1 s offline preflight + real-app `exact test` steps (`contract/syntax` + `session/src/test_driver.rs`, after `LLP 1191 S5a`) + CLI rows (`operations.toml`) | `cli/`, `toolchain/`, `apple/tool/`, `contract/`, `session/` | Multi-worktree parallel build + trust-mode flip tests show 0 cache collisions; bad signing fails in < 1 s; ambiguous `answer` refuses loudly; `matching <expr>` parity green |

## 3. Amendments and cross-RFC couplings

- **Relationship to `LLP 1185.005`:** Turns `LLP 1185.005` D1/D3/D4 into concrete verification, geometry, and DX contracts.
- **Sibling amendments (landed with each governing slice):**
  - `LLP 1172.024 V13` & `LLP 1172.025.000 §1.1`: splits receipt into orthogonal `execution` (`0 defects`/`failed`) and `coverage` (`complete`/`incomplete`), exiting 0 only when no claim in the invoked scope is false or unknown.
  - `LLP 1172.015 E4` & `LLP 1172.021 E1`: revision-scoped outside-AX join for transient controls + named-state AX checkpoints + ambient-chrome masking.
  - `LLP 1172.025 A2a`: replaces uncapped lifetime retention with 1,024 RAM ring + 16 MiB disk ring + typed `ProvenanceExpired` after eviction while preserving `StaleGeneration` refusal.
- **Cross-RFC couplings:**
  - `LLP 1191 S5a`: S5's `matching <expr>` and `expect` reuse `1191 S5a`'s unified expression pipeline.
  - `LLP 1192 D2`: `resident` collection row bounds feed `verify` termination bounds automatically.
  - `LLP 1193 D1, D3`: multi-platform qualification receipts bind into `trust/` `targets` `qualification_sha256`; cache `recipe_digest` includes `1193 D3` production/dev link-unit mode; all seeded-fault switches live inside development link units.

## 4. Not proposed

- Replacing `scene/focus/src/order.rs` (`LLP 1177.024`'s order-statistic index stays; structural `(i64, Path, Key)` tie-breaking and `O(log(P+1))` W10 bound are preserved).
- Changing Exact Studio's `LLP 1172.020 §2.3–2.4` checked commit/undo pipeline inside this RFC (deferred to a dedicated `LLP 1172.020` amendment after its `E1` real-brief comparison on Notes and M2 shop runs).
- Removing the hostless explorer or executable protocol models (`model/`, `explore/`, `store/faults`).
- Re-introducing a separate agent-only CLI or second documentation tree (`LLP 1172.025 A4, A6`).
- Building Lean `V3` async device-world proofs before S1 and S2 close shipping-engine and verifier defects.

## 5. Open questions

1. **Foldable hourly lane capacity:** Which hourly lane host in the fleet will carry the foldable simulator runtime so multi-pose `fold` qualification reaches `coverage: complete` before M2 sign-off?
2. **Required-unit manifest snapshot:** Should `toolchain/src/qualification.rs` hash a committed `loop/tables/units.toml` snapshot into the pack record so older revisions always qualify against their own declared unit set?
