surfaces: ios, macos, web
agent: Antigravity (Gemini)
task: Finish the remaining safe-area screens, standalone fixtures, headless tests and smoke leg, and verify them across simulators, Safari and macOS.

### Rough

`contract build` refuses a standalone fixture under `fixtures/` that imports a helper from `../safe-areas/` (`contract-use-path`: a relative use may not leave the fixture's directory). Adding a self-contained `fixtures/readouts.contract` beside the fixtures avoided the path restriction (about ten minutes).

`exactGeometry("window")` in a standalone document returns unavailable because the session root omits `windowMap` (`SessionUpdateIOS.swift`); reading `"board"` instead works and reports the window-space aspect-fit rectangle.

On `panes`, a `UISplitArrangement` vertical split collapsed its `.secondary` pane to zero on the first pass when `secondary.height.minimum` was left at its default, which then covered the pane whole before its intrinsic size could be measured. Setting `secondary.height.minimum = .absolute(44)` with `.preferred = .intrinsic`, giving the primary pane `width="100%" height="100%"`, and ignoring the container band on the arrangement host let the bottom pane settle cleanly at 234 -> 284 -> 234 on the closed Duo (about twenty minutes). On the open Duo's wide inner panel, UIKit's vertical `UISplitArrangement` still hides `.secondary` (matching `ArrangementSizingIOSTests`).

Two host discrepancies surfaced during verification and were queued in `QUEUE.md` instead of worked around: a top-layer `<dialog>` that paints its own surface leaves its safe-area observations `"unavailable"` because `DialogSheets` reports a containing block while returning `nil` from `ownerUpdate(for:)`; and `navigationExtendedLayout="none"` neither re-lays out a shown route when toggled nor lays out a freshly pushed route below the bar (the `PresentationMount` view collapses to 58 pt tall).

On iOS 27.0 (iPhone 18 Pro), partial-detent sheets (`300` and `medium`) carry a 0.96x visual scale transform, so `exactNativeChain`'s window-converted `frame` reads 4% smaller than the owner-space frame `exactGeometry` returns, while the content root's own owner-space dimensions (`402x300` and `402x435.7`) stay exact. Also on 18 Pro, the large-title top band (`152` pt) exceeded the `feedback` screen's initial 120 pt line-one spacer, so the unsettled chip stayed inside the band and settled until the spacer grew to 220 pt.

### Lean in

Running the same authored `.test.contract` files across the closed Duo, open Duo, iPhone 18 Pro and web caught real cross-device differences (`chrome.verticalBarEdge` unavailable before iOS 27.1, 18 Pro's taller large-title bar, and web container units resolving against the small viewport until D17 lands) without duplicating assertions.

Headless `duo_lab.rs` tests execute in under a second once the wrapper path sits inside `apps/duo-lab/`, making it fast to check fold segments, session-band overlays and `observed-max` hero tracking against the kernel directly.

### Needed

- vertical split arrangement with intrinsic secondary pane: by hand (element hatch in `ArrangementOptions.swift` using `UIArrangementViewController` on iOS 27.1)
- embedder safe-area injection: provided (`DuoLabEmbeddedIOSTests` via `ExactView` inside a UIKit controller)
- geometry readouts in logic: provided (`exactGeometry`, `exactNativeChain`, `exactSafeAreaUnsettled`)

### Checkpoints

- editing app.contract: smooth
- iOS build: smooth
- macOS build: smooth
- web build: smooth
- driving the app (`scripts/agent.mjs` on iOS, macOS and web): smooth
- headless tests (`cargo test -p contract --test it -- duo_lab`): smooth
