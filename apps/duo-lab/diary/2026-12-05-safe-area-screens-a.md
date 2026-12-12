surfaces: ios, web
agent: Claude Code (Claude Opus 5.5)
task: Add a tab of screens that each state the layout values they expect and print the values they read, with a test per screen.

### Rough

The first build with a screen that reads `exactGeometry` in a child component failed in `tsc`: the generated
`Sources` type asked `app.ts` to answer `exactGeometry` and `exactNativeChain`, which the runner answers itself. The
runner's list of the sources it owns (`RUNNER_OWNED_SOURCES`) lacked the geometry facts, so every app with an `app.ts`
that reads one failed to build. The fix adds them to that list (about twenty minutes, most of it a cold rebuild).

A shape named `Geometry` is refused (`type-duplicate-shape`: the compiler declares it); the readout shapes take other
names.

`navigationDetent="300 medium large"` is refused: a point height and `medium` cross on some screen. The detents screen
shows a 300-point detent and `large`.

`navigationSizing="fitted"` stays out (`rules/DEFERRED.md`); the fitted sheet uses the `fit-content` detent, which
shares its transaction.

An edit to one screen while the authored tests of the others ran made the build stale, and the driver refused every
later test until the edit was undone; the build is checked per run, so edits wait for the runs to end.

A horizontal carousel beside a vertical scroller is warned (`lower-list-beside-fixed`), and a carousel inside the
vertical scroller would not reach under the strip, since a scroller takes the side band as its own inset; the carousel
screen keeps its readouts in a box that does not scroll.

### Lean in

`at "/safe-areas/<screen>"` in an authored test opens the app on the screen with no taps.
`exactGeometry` and `exactNativeChain` let a screen print its own band, frames and observations and compare them, so
one test reads the same verdicts on every device and pose.

### Needed

- geometry readouts in logic: provided (`exactGeometry`, `exactNativeChain`, `exactSafeAreaUnsettled`)

### Checkpoints

- editing app.contract: smooth
- iOS build: rough (see Rough)
- the authored tests on the closed iPhone Duo simulator: smooth
