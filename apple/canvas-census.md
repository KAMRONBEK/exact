# Caltrain Home canvas census

On iOS the map is the only Canvas 2D drawing. The sky and departure cards
come from `apps/caltrain/surfaces.ios.contract`. The sky layers gradients
behind the scroll view. The deck stacks up to seven departure buttons
and brings the selected card to the front. Neither view needs a child texture.

Install the [pinned simulator runtime](tool/simulator-pin.json) in Xcode
and run this check from the repository root. It saves the iPhone views
before and after changing the material and selecting a departure. It
then releases the phone and starts an iPad on the same runtime. Moving
the pointer onto Palo Alto, clicking the secondary button and moving
away must set and clear the highlight without opening the station.

```sh
EXACT_CALTRAIN_PICTURES="$PWD/target/caltrain-pictures" cargo test -p exact-session-ios --lib -- --ignored --nocapture --test-threads=1 --exact resident_tests::caltrain::resident_caltrain_home_remaining_coverage
```

## Canvas workload with GPU composition

| Canvas | Drawer and operation counts | Frame driver | Size and inputs |
|---|---|---|---|
| Sky (`glass`, on by default) | GPU module. Zero Canvas 2D calls. Each frame clears and draws two full-screen triangles in two passes. The compose shader has 11 texture sample sites: five for the sky, five for current children and one for previous children. | Requests another frame after every render. The frame clock drives the sky and material animation, and a changed child texture can start a 320 ms crossfade after 100 ms of quiet. | Fills the covered viewport. The sky pass uses one quarter of each dimension, at least one pixel. The composition uses the full surface. Reads material, a seed from the selected station, the frame clock, and current and previous child textures. |
| Line map (`map`) | App data crate, called at runtime. One `clearRect`, up to two fill-style sets and up to two `fillRect` calls. An empty line only clears. The second fill draws the next northbound train when both the station and departure are present. Zero path, stroke, transform, image or text calls. | The app's one-second timer updates `nowMs`, which changes the surface arguments. The drawer returns false and requests no animation frame. | Width 100%, height 15em, transparent drawing over a styled card. Reads frame width and height, ordered station IDs, selected ID, northbound departure times, `nowMs` and the authored 16 or 24 point em. Station names and dots are ordinary children. |
| Deck (`stack`, off by default) | GPU module. Zero Canvas 2D calls. One clear per pass and one six-vertex quad per visible, textured card. The fragment shader has one texture sample site. | A change of inputs or children updates targets. Frames integrate the card poses against the frame clock and continue while unsettled. | Width 100%, height 460 points. Reads the board (IDs and departure times), focused ID, open flag, `nowMs`, frame dimensions, and one captured child texture and geometry per card. |

Counts come from the app's Contract, the map drawer and the pinned GPU module's
two render functions and shaders. Text is presented by the children of the
three surfaces. There is no app-supplied image read by a Canvas 2D operation.
