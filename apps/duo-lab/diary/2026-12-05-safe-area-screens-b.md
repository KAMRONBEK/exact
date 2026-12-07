surfaces: ios, web
agent: Claude Code (Claude Opus 5.5)
task: Add the second half of Duo Lab's safe-area screens (LLP 1123 §"Duo Lab"): the keyboard, layout, reach, scroll, target, margin, geometry, native-view, feedback and browser screens, and the aspect-fit, overscan and resizes-visual fixtures, each stating what it expects beside its readouts.

### Rough

A screen that reads a geometry fact could not be built in an app with a TypeScript data module: the generated seam asked `app.ts` to answer `exactGeometry` and `exactNativeChain`, which the runner answers, and tsc failed the bake. The seam now leaves the geometry facts out, as it leaves out the runner's own sources.

The type checker held each geometry fact to one signature for the whole app, so a screen could not read a box in the window's space (two arguments) beside another read in the owner's (one argument), nor declare a smaller shape for a box it reads less of. LLP 1123 D6 makes both the reader's choice; the checker now gives each reader its own signature, as it does for `exactViewport()`.

`lower-list-beside-fixed` named every `-exact-safe-area-bar` beside a route's list, though the recipe offers the bar as the way to have a list scroll under a row. It now leaves a declared bar alone.

A conditional class that chooses among styles setting different properties fails with "takes a number or a string; this expression is `option<?>`" at the style's line. Each style has to set every property any of them sets. The message does not say so.

`-exact-additional-safe-area` takes no computed list and has no per-edge longhand, so a screen that switches it between values does so with one conditional class per value.

The bake refuses a geometry shape whose keyboard field `docked` is not an `option`; the message names the field and the fix, which was enough.

### Lean in

A screen that prints its readouts beside the values it expects, with a verdict line of its own, makes one authored test serve every device: the test reads "as expected", and the screen works out what that means from the native chain's raw insets (UIKit's `safeAreaInsets` for the route) and a probe box that takes the whole band.

`contract::compile_path_source` compiles a wrapper beside the screens, so the headless tests in `duo_lab.rs` lay out the same screen files the app imports, without fixtures that copy them.

`at "/safe-areas/<screen>"` starts an authored test on a screen, with no taps through the list.

### Needed

- a geometry fact for a scroller's adjusted content inset (`scroll`), which the scroll-policies screen expects: not yet
- the keyboard's tracking state per edge (`near`, `away`), which the keyboard-tracking screen expects: not yet

### Checkpoints

- writing the screens and fixtures: smooth after the three compiler fixes above
- the headless tests in `duo_lab.rs`: smooth
