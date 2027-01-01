<!-- Published on exact.expo.dev. Keep contributor notes, LLPs, and checklists in README.md or issues/. -->

# Host a game on the web

A game's page is a directory of static files: `index.html`, the host and
worker scripts, and the game as WebAssembly. The game runs in a worker and
draws through WebGPU to a canvas that you can put on any page. Before you
start, describe the page in `page.mjs` as in [A page](../GUIDE.md#14-a-page).

## Build and publish the page

From the game's directory, build and check both releases:

```sh
./game ship
```

`./game ship` runs the game's tests, compares its native and WebAssembly runs,
then builds the stable release and the pinned nightly release in that order.
To build just one, run `./game ship --toolchain nightly` or
`./game ship --toolchain stable`. Either choice keeps the tests, replay proof,
byte budget and any requested browser check for that release. It leaves the
other release's byte record alone.

If stable exceeds its byte budget, try the pinned nightly toolchain. It uses
a smaller standard library. Each build replaces the files in the output
directory. Publish only the directory printed after a successful command,
`web/dist` unless `page.mjs` sets `dist`.

Upload that directory to a static host. Two things depend on the host:

- **HTTPS.** Browsers offer WebGPU only to secure pages. `http://localhost`
  also counts as secure.
- **The WebAssembly type.** Serve `.wasm` files as `application/wasm`. The
  browser refuses to compile them from another type, and the page reports
  `the game's module did not compile`.

The scripts find each other by relative URL, so the directory also works under
a path such as `/play/`. A build needs at least 15 GiB free on each volume it
writes to.

## Open the game from a page

`open` takes a canvas and starts the game in it. In a page with its own HTML,
import it from the built `host.mjs`:

```js
import { open } from './host.mjs';

const canvas = document.querySelector('canvas');
try {
  const game = await open(canvas, {
    maxPixelRatio: 2,
    onError: reason => showMessage(reason),
  });
} catch (error) {
  showMessage(error.message);
}
```

`open` rejects when the game cannot start, for example with `WebGPU
unavailable`. `onError` receives a failure after that. Without it, the reason
goes to the console. These options belong to the page:

| Option | Use |
| --- | --- |
| `maxPixelRatio` | Limits the device pixel ratio the game draws at |
| `renderScale` | Multiplies that ratio. More than 0, up to 4 |
| `resume` | Opens a saved world for play when `page.mjs` declares `resume: true` |
| `onError(reason)` | Receives a failure after the game has started |
| `onPublish(name, value)`, `onMessage(name, value)` | Receive the game's publications and messages on a [bridge page](#describe-the-hud-to-the-page) |
| `keyTarget` | The element whose keys the game hears, on a bridge or device page |
| `startWorker(url)` | On a page with `embed`, starts a worker of the game and returns it. Use it when the game’s files are on another origin, where `new Worker(url)` fails |
| `touch(contact)` | Maps [touch contacts](#add-touch-controls) to controls |
| `onPointerLockLost(reason)` | Runs when a page with captured look loses the pointer |

Aside from internal host options (such as `held` and `allowFallback`), other
options reach the `start` function in `page.mjs`, which turns them into the
game's arguments.

The returned handle controls the running game asynchronously. `await
game.suspend(true)` stops its clock and sound, and `await game.suspend(false)`
resumes them. `await game.renderScale({ renderScale: 0.5 })` changes the
resolution without a restart. `await game.save()` and `await game.load(bytes)`
read and replace the world (on a page with `away` in `page.mjs`, `save()`
returns `{ bytes, wall }` and `load()` requires that pair), and `await
game.close()` ends the session. The game also stops while the page is hidden.

If your app manages save slots, add `resume: true` to the page description
in `page.mjs` and rebuild. A build without that declaration ignores the
`resume` option and starts its usual world. Choose either `resume` or `store`
so only one source selects the starting world. Pass the value from `game.save()` when
opening the selected slot. A byte array or `Uint8Array` works. For a page
with `away`, pass the whole `{ bytes, wall }` pair.

```js
const game = await open(canvas, { resume: selectedSave });
```

The first frame shows the saved world. The session releases saved controls
before accepting new input or running a tick. Omit `resume` to start fresh.
For replay, `game.load(bytes)` keeps its usual input behavior.

If the save is refused, `open` rejects before drawing and leaves your bytes
intact. Show `error.message` and let the player choose another slot. Use a
fresh canvas for the next attempt because the worker already took control
of the first one.

## Share the keyboard with the page

Pass the element around the canvas and its controls as `keyTarget` on a bridge
or device page. A movement key stays down across a click on a HUD button.
Focusing a text field, an editable region or a select releases the game's
keys. A button held through `game.press` keeps its action down.

Put a modal dialog outside that element. When `showModal()` moves focus into
the dialog, the game releases its inputs, and keys in the dialog stay there.
With `document.body` as the target, those keys would still reach the game.

To reserve a browser shortcut, stop its `keydown` on the way to the game. This
example leaves Alt+Left for the browser's history even when the game binds
`ArrowLeft`. Let `keyup` through, so a key pressed before Alt can still end its
action.

```js
const keyTarget = document.querySelector('#game-keys');
keyTarget.addEventListener('keydown', event => {
  if (event.altKey && event.code === 'ArrowLeft') event.stopPropagation();
}, { capture: true });
const game = await open(canvas, { keyTarget });
```

## Add touch controls

A page can turn several fingers into held actions and look motion at once. On
a page with `devices: true`, add the export beside the device rules:

```rust
exact_game_web::export_devices!(bindings(), motion);
exact_game_web::export_virtual_controls!();
```

`export_devices!(bindings(), pointer)`, which adds the wheel, works too. The
build refuses the export without one of the two. Bind `PointerMotion` to your
look axis, and set `touch-action: none` on the canvas so the browser leaves
drags to the game.

Then pass a synchronous `touch` function to `open`. This one leaves the left
side to the game's own stick, turns in the middle and puts two buttons on the
right:

```js
const game = await open(canvas, {
  touch({ startX, startY, width, height, dx, dy }) {
    if (startX < width * 0.4) return null;
    if (startX < width * 0.8) return { motion: [dx, dy] };
    return { actions: [startY < height / 2 ? 'jump' : 'act'] };
  },
});
```

The page calls `touch` when a finger goes down and each time it moves. The
argument holds the pointer `id`, the position `x` and `y`, the start point,
the canvas size and the travel since the last call, all in CSS pixels relative
to the canvas.

- **`null` on down** leaves that finger to the game's single pointer. Every
  other finger belongs to `touch` until it lifts or the browser cancels it.
- **`actions`** is the finger's complete list of held actions. Return it on
  every call. For a directional pad, choose names from the signs of
  `x - startX` and `y - startY`. A bridge page accepts only the actions its
  schema declares. An action stays down while another finger, a page button or
  a key holds it.
- **`motion`** adds travel to the same sum as captured mouse motion and needs
  no pointer capture. The binding applies its scale.

Losing focus, suspending the game or loading another world forgets every
finger. A new touch starts a new contact.

To give the game itself every finger, each as a contact it can follow, see
[multi-touch input](TWO-FINGER.md#every-finger-on-ios-android-and-the-web).

## Read a shake of the phone

A page can let a shake press an action. On a page with `devices: true`, add
the export beside the device rules, then name `Shake` in the bindings:

```rust
exact_game_web::export_devices!(bindings());
exact_game_web::export_shake!();
```

```rust
bindings.bind_action(Player(0), "roll", "Space")?;
bindings.bind_action(Player(0), "roll", "Shake")?;
```

One shake presses `roll` once, however many swings it has. The next counts
after the phone has been still for half a second. A page without the export
refuses bindings that name `Shake`.

Safari gives a page no motion until the player allows it, and it asks only
during a press. Call `allowShake()` first thing in a button's click handler:

```js
shakeButton.onclick = async () => {
  const answer = await game.allowShake();
  shakeButton.hidden = answer === 'granted';
  if (answer !== 'granted') showMessage('Use the Roll button instead.');
};
```

| Answer | Meaning |
| --- | --- |
| `'granted'` | The page may read motion, and shakes count from now on |
| `'denied'` | The player refused, or closed the question without an answer |
| `'unavailable'` | The device has no motion sensor, or the page is not secure |

A browser that does not ask also gives an answer, so the same button works
everywhere. You may call it from a settings screen, before a binding names
`Shake` or while the game is suspended. The answer can take a second, while
the page looks for a sensor. Keep a key or a button for the action, because
the player may refuse and most computers have no sensor.

Apart from that look, the page reads motion only while a binding names `Shake`
and the game is in front. A game in an `<iframe>` of another origin also needs
`allow="accelerometer; gyroscope"` on that frame.

### Ask from an app written in Contract

An app that [mounts the built game](../../web/AUTHORING.md#mount-a-built-game)
asks with a mutation. Name the sensor and the game's canvas as literals, and
send first thing in the action of a press:

```contract
component App:
  mutation answer as shape string
  action roll:
    postMessage("roll", "world")
  action allow:
    send answer = requestPermission("accelerometer", "world")
  view:
    column:
      canvas surface=world() width="100%" height=400
      button "Roll" press=roll
      button "Shake to roll" press=allow disabled=pending(answer)
      if (answer ?? "") == "denied":
        text "Shake is off because motion was not allowed."
      if (answer ?? "") == "unavailable":
        text "This device has no motion sensor."
```

On iOS and Android, name the game under `worlds` in `app.json`. The same
call checks for an accelerometer without asking the player or starting a
listener. It answers `"granted"` if the device has one
and `"unavailable"` otherwise. Only a browser can answer `"denied"`. Keep the
Roll button available in all three cases.

macOS and Linux always answer `"unavailable"`, so the call needs no test of the
platform. Their hosts refuse the `Shake` binding itself:
[add it only for the targets that take it](../GUIDE.md#4-input). On Linux, a
game that the toolchain provides fills the window, so put the buttons inside its
canvas. An app that [brings its own game](../GUIDE.md#in-an-app-on-linux) cannot
send this request on Linux. Windows does not
show games. In an app for Windows as well, put the canvas and its buttons under
one `if page.platform != "windows":`, where `page` is `exactPage()`. A game that the
Linux toolchain provides cannot use that guard.

Except on Linux, the mutation fails if the game is not ready or its canvas
leaves before the answer. On Linux the answer does not wait for the game.

If `app.ts` exports a function named `requestPermission`, rename it. A `send`
with `"accelerometer"` first uses the built-in operation.

For the web, grant the sensor in `app.json`. Give the reason in
`strings/en.json` as `{"purpose.motion": "Shake the phone to roll the dice."}`.

```json
{
  "app": {"id": "com.example.dice", "name": "Dice"},
  "web_worlds": {"world": {"dir": "worlds/dice"}},
  "grants": ["device.motion purpose.motion"]
}
```

With the grant, the page's
[`Permissions-Policy`](https://www.w3.org/TR/permissions-policy/) lets the page
and frames of its own origin read motion. Without it, the policy turns motion
off, and `exact check web` names the line to add. `web/serve/serve.mjs` sends
the policy. On another server, send the `permissions_policy` that the build
reports with each HTML page.

## Load a model into a running world

A page can show a model that nobody baked, such as an upload in a previewer. The
game reserves a named place, and the app loads a model into it, replaces it or
empties it while the world runs. The model is a file that your server converted, or
[a `.glb` that the page converts](#take-a-glb-that-a-person-chooses). The
[model preview](../fixtures/model-preview/src/lib.rs) is a whole game that does
only this.

**In the game,** reserve the [room for each place](SPATIAL.md#load-an-upload-into-a-running-renderer)
and export the places beside `export!`:

```rust,ignore
pub const STAGE: Model = Model::named("stage");

pub fn places(session: &mut GameSession) -> Result<Uploads, Refusal> {
    session.reserve(|renderer| {
        let own = catalogue::write(0, [0; 2], &[], &[]);
        let assets = ModelAssets::new(Shelf::default(), &own)?.reserve(LateModels {
            places: vec![STAGE],
            vertices: 60_000,
            triangles: 100_000,
            parts: 16,
            colour_layers: [2, 2, 2, 0],
            data_layers: [3, 3, 3, 0],
            ..LateModels::default()
        })?;
        let mut solids = Solids::new();
        solids.models(assets.clone());
        renderer.add(solids);
        Ok(assets)
    })
}

exact_game_web::export!(Preview);
exact_game_web::export_models!(places);
```

The world draws the place with `ModelLook::of(STAGE)`. For models that move, use
`Solids::animated_models` and return its `AnimationState`. A game with a baked
catalogue reserves the places where it adds its models. If its `Arrives` type
`Models` keeps a clone of the `ModelAssets`, `places` returns
`session.arrives(|models: &mut Models| Uploads::new(models.assets.clone()))`.

**On a server,** convert the upload to one file with `exact-game-glb`:

```rust,ignore
let model = exact_game_glb::convert(&upload, "uploads/fox.glb", 60, &Budget::default())?;
std::fs::write("fox.model", model.bundle()?)?;
```

The file holds the shapes, pictures and joint motion. `Converted::clips`, which
has each animation's length and events, is for the game's rules and is not in it.
The pictures are RGBA8, so reserve their layers with `reserve`: `bundle` refuses
a model that `convert_encoded` compressed.

**In an app written in Contract,** name the game's canvas as a literal, then the
place and the URL of the converted file:

```contract
component App:
  mutation shown as shape bool
  action open(url: string):
    send shown = loadModel("world", "stage", url)
  action clear:
    send shown = unloadModel("world", "stage")
  view:
    column:
      canvas surface=world() width=320 height=320 aria-label="Preview"
      button "Fox" press=open("/uploads/fox.model") disabled=pending(shown)
      button "Clear" press=clear
      text match failure(shown) { case some(why) => why.message, case none => "" }
```

`shown` becomes `true` once a frame with the model has been drawn, and `false`
once the place is empty. If the file does not arrive, the model is too large for
its place, or a later request took the place, the mutation fails and
`failure(shown)` says why, for example `the model needs 70000 vertices, and its
place has 60000`. A model that is refused leaves the old one in place. A hidden
page draws no frame, so a request there waits until the page is visible.

The page fetches the URL, so it can also be the `blob:` URL of a file that the
page made. A file on another origin needs that server's
[CORS headers](https://fetch.spec.whatwg.org/#http-cors-protocol).

An app's own source or module named `loadModel` or `unloadModel` keeps its
meaning. A function that only `app.ts` exports cannot have that name and a
literal first argument.

On iOS, macOS and Android, name the game under `worlds` in `app.json`.
Give `loadModel` a direct HTTPS URL
for the converted model. A relative path such as `/uploads/fox.model` fails.
Set `models = true` under `[package.metadata.exact.world]` in the game's
`Cargo.toml`. On Android, export `places`. See the
[native setup and example](SPATIAL.md#load-an-upload-into-a-running-renderer)
for each host. On Linux the page [names the provided animated
preview](SPATIAL.md#load-an-upload-into-a-running-renderer) and gives
`loadModel` a converted model at the same kind of address.

`exact check` refuses the calls for tvOS and Windows. If only the web
version of your app loads models, put the `send` under
`if page.platform == "web":`, where `page` is `exactPage()`.

**From a page's own script,** the handle that `mount` or `open` returns has
`loadModel(place, bytes)` and `unloadModel(place)`. Each promise settles as the
mutation does. A load resolves to the [model's
animations](#offer-the-animations-of-a-model), such as
`[{ name: 'Walk', duration: 0.7 }]`.

A lost device needs nothing from the app: the world keeps every loaded model in
ordinary memory and writes it to the new device before the next frame. A page
whose game does not call `export_models!` has none of this code.

### Offer the animations of a model

An app can list the animations of the model it loaded and let a person choose
one. Declare the mutation as `shape LoadedModel` in place of `shape bool`:

| Record | Fields |
|---|---|
| `LoadedModel` | `shown: bool`, `clips: ModelClip[]` |
| `ModelClip` | `name: string`, `duration: number` (seconds at the game's tick rate) |

```contract
type Play = { name: string, duration: number }

component App:
  mutation model as shape LoadedModel then begin
  action open(url: string):
    send model = loadModel("world", "stage", url)
  action begin(loaded: LoadedModel):
    match first(loaded.clips)
      case some(clip):
        play(clip)
      case none:
        postMessage("rest", "world")
  action play(clip: ModelClip):
    sendGameMessage("world", "play", Play(name=clip.name, duration=clip.duration))
  view:
    column:
      canvas surface=world() width=320 height=320 aria-label="Preview"
      button "Fox" press=open("/uploads/fox.model") disabled=pending(model)
      for clip in (model?.clips ?? []) key=clip.name:
        button `${clip.name}, ${clip.duration.toFixed(2)} s` press=play(clip)
      text match failure(model) { case some(why) => why.message, case none => "" }
```

The list comes with the answer that says the model is drawn, in the order of the
file. It is empty for a model with no animations and after `unloadModel`. A load
that is refused leaves the old model in place, and its list too.
[iOS, macOS and Android](SPATIAL.md#load-an-upload-into-a-running-renderer)
return the same list for a converted bundle at a direct HTTPS URL.
Only the web runs `sendGameMessage`, so in an app for other hosts put that call
under `if page.platform == "web":`.

The game plays the one that the app names. The [animated
preview](../fixtures/model-preview/animated/src/lib.rs) is a whole game for this
app. It reserves its place with `Solids::animated_models`, takes the `play`
message, and gives the model's look an `Animate` of that name and length:

```rust,ignore
let clip = Clip::build(&name, (duration * hz + 0.5) as u32).finish()?;
let library = Library::new(vec![clip], vec![])?;
let mut playing = Playing::new(library.id(&name)?, Mode::Loop);
playing.seek(ticks_played << 16);
let animate = Animate(FrameClips::read(&library, Playback::Playing(&playing)));
```

Both values must be those that `loadModel` answered. The look keeps its rest pose
when the model has no animation of that name and length, so choose again after
each load.

### Take a GLB that a person chooses

The page can convert a `.glb` itself, so a person sees their model without an
upload. Add `glb` to the game's `page.mjs` and build the game again:

```js
glb: { large_pictures: 'shrink' },
```

`loadModel` then takes a `.glb` wherever it takes a converted file. In an app
written in Contract, add `"modules": ["app-sources"]` to `app.json` and return an
address for each chosen file from `app.ts`:

```ts
export function pickFiles(files: File[]) {
  return files.map(file => ({
    path: URL.createObjectURL(file), name: file.name, type: file.type, size: file.size,
  }));
}
```

```contract
component App:
  mutation shown as shape bool
  action chosen(files: Picked[]):
    match first(files)
      case some(file):
        send shown = loadModel("world", "stage", file.path)
      case none:
        send shown = unloadModel("world", "stage")
  view:
    column:
      canvas surface=world() width=320 height=320 aria-label="Preview"
      input type="file" accept=".glb" change=chosen aria-label="Choose a model"
      if pending(shown):
        text "Loading…"
      text match failure(shown) { case some(why) => why.message, case none => "" }
```

The conversion runs in a worker of its own, so the page and the world go on. A
later `loadModel` or `unloadModel` for the same place ends it. The page fetches
the converter, about 155 KB after Brotli, with the first `.glb`. A page without
`glb` has none of this.

The file must hold everything it uses. PNG, JPEG and KTX2 pictures inside it are
read. A model with joints, animations or morph targets needs a place that [draws
moving models](#load-a-model-into-a-running-world), and the app can [offer its
animations](#offer-the-animations-of-a-model). Draco and Meshopt compression are
refused. A file that is damaged, too large or not a GLB fails the mutation in
words, and the old model stays:

```text
GLB declared length differs from its bytes; fix: export glTF triangles with
embedded geometry, then embed PNG, JPEG or KTX2 images or use relative PNG files
```

`glb: true` takes these limits, and an object changes the ones it names:

| Limit | Default | What it bounds |
|---|---|---|
| `file_bytes` | 64 MiB | The file |
| `seconds` | 30 | The conversion, from when the converter has loaded |
| `large_pictures` | `'refuse'` | What happens to a picture over `picture_side` or `picture_bytes`: `'refuse'` or `'shrink'` |
| `picture_side`, `triangles` and the others | | The fields of [`Budget`](SPATIAL.md#convert-a-creators-glb-while-the-game-runs), with its defaults |

The build refuses a name that is no limit. To keep 2K maps, write
`picture_side: 2048` and reserve layers in the fourth number of `colour_layers`
and `data_layers`.

## Include extra files

The build writes the game's HTML as `index.html` and does not follow links or
imports. List each extra file in `page.mjs`, including the files that a script
or stylesheet loads:

```js
html: 'web/index.html',
files: ['web/theme.css', 'web/app.mjs', 'web/extra.js'],
```

Paths start beside `page.mjs`, and a leading `./` is optional. The build copies
each file to the same relative path in the output directory and counts its
bytes toward the page's size limit. A path may pass through a linked directory
if the file itself stays in the game's directory. Here `index.html` links to
`./web/theme.css` and loads `./web/app.mjs`, which imports `./extra.js`. To
check the list, serve only the output directory and open the page.

## Load pixels before registering a producer

A custom producer may need the original pixels to build a hit mask or texture
for the first frame. Set `presentation` in `page.mjs` to a worker module.
List the files it fetches in `files`. The build includes the module itself.

```js
presentation: 'web/load.mjs',
files: ['web/sheet.rgba'],
```

The worker calls the module's default export as it starts compiling Wasm and
requesting the adapter. In `web/load.mjs`, resolve paths against the page
directory and pass the worker's abort signal to each fetch.

```js
export default async function load(base, signal) {
  const response = await fetch(new URL('web/sheet.rgba', base), { signal });
  if (!response.ok) throw Error(`sheet.rgba returned HTTP ${response.status}`);
  return new Uint8Array(await response.arrayBuffer());
}
```

Keep the module self-contained. Return one nonempty `Uint8Array` in the format
your producer expects. Pair it with a function in the game's crate.

```rust
fn prepare(r: &mut exact_game_web::Adding<'_>, rgba: Vec<u8>) -> Result<(), &'static str> {
    if rgba.len() != 3 * 3 * 4 {
        return Err("supply a 3 by 3 RGBA sheet");
    }
    r.add(Masked::from_rgba(rgba));
    Ok(())
}
exact_game_web::export!(TheGame, presentation = prepare);
```

[The complete example](../web/fixture/tests/presentation.rs) builds a bit
mask from alpha and gives the pixels to a sprite atlas. The function owns
the bytes once per session, after device capabilities are known and before
`WebGame::producers`. Validate the bytes before adding producers. A rejected
load or an `Err` stops startup before the ordinary producers or world run.
A reload starts a new loader. Saves and world hashes exclude these bytes.
Keep anything a tick needs in simulation content.

## Check the release in Chromium

A native window can accept a shader that a browser rejects. For example, WGSL
in a browser requires parentheses when `&&` and `||` mix, as in
`(a && b) || c`. Ask `ship` to draw the first frame in Chromium:

```sh
./game ship --webgpu hardware   # Require a hardware adapter
./game ship --webgpu software   # Use SwiftShader, for example on CPU-only CI
```

To check only the pinned nightly page on a hardware adapter, run
`./game ship --toolchain nightly --webgpu hardware`.

Both adapter checks need full Chromium. The check uses the browser that the engine's
Playwright version pins, or the executable that `CHROME` names. A missing
browser or adapter fails the check. Plain `./game ship` starts no browser and
reports that WebGPU was unchecked.

The check opens each release on a bare canvas with the defaults in `page.mjs`,
holds the clock and draws once. A shader error stops the shipment and prints
the line, the column and an excerpt of the WGSL. On success, the build report
has two values:

- `webgpu.adapter` records the requested mode (`hardware` or `software`).
- `webgpu.digest` is a SHA-256 hash of the GPU commands and data of that draw.
  Two games can share a digest and still look different if they uploaded
  different textures at startup.

The check covers one frame. Look at your own HTML, later scenes and pipelines
that the game creates on demand yourself. Software rendering does not show
that a device supports the game or runs it fast enough.

A launcher that adds `--disable-gpu` can lose the device, so leave Chromium's
GPU process on in software mode.

## Prepare lazy pipelines before they are drawn

The first draw of a new effect can wait for the browser to compile a lazy
pipeline. A game can ask the worker to compile one producer's lazy pipelines
early. Put this beside `exact_game_web::export!`:

```rust
exact_game_web::export_pipeline_warmup!("weather", "cloud_vs");
```

The first argument is the producer's name, as it gives it to
`Registrar::name`. The second is the vertex entry to compile first. The
producer's remaining lazy default pipelines (those registered with `.lazy()`)
follow in registration order. Alternate pass variants still compile when drawn,
and a name that matches no producer does nothing.

The worker starts after the first playing frame and compiles at most two
pipelines at a time. A real draw goes first. If an early compile fails, the
draw tries again and reports its own error. Holding the clock or suspending
the game pauses new work, and a lost device drops it.

Choose a producer that is likely to draw soon, because an unused pipeline still
costs GPU memory and compile time. A page without the export carries none of
this code.

## Set the volume

A game that plays sound calls `exact_game_web_sound::export!(sounds())` beside
`export!`. The page then loads the mixer, `mixer.wasm`, and its audio scripts.
Browsers start audio only after the player presses a key or the pointer, so
sounds before that are dropped.

`game.volume` sets the `'master'` output level to an integer from 0 (mute) to
1000 (the default):

```js
await game.volume('master', 350);
```

You can call it before the first press, while the clock is held or while the
game is suspended. A live change during playback ramps over five milliseconds
and includes sounds that are already playing; a suspended or unstarted output
applies the new level from its first sample. Muting keeps the game's voices
running, while suspending stops them. Other bus names remain settings for the
game. On a page with a `store` in `page.mjs`, the level survives a reload.

The volume belongs to the player, not the world. It never changes a tick, a
save or a recorded hash. In a native window, call `World::volume` with
`exact_game_audio::BusId::MASTER.0`, or use `AudioRenderNode::set_master_volume`
on a mobile output.

## Describe the HUD to the page

`examples/schema.rs` in the game's crate prints the schema that the page is
built from. For a page without a bridge, it calls
`exact_game_web::schema::print::<TheGame>(SEED)`. If the game calls
`exact_game_web::export_bridge!()`, list the same declarations it publishes its
HUD with:

```rust
use my_game::{TheGame, ACTIONS, HUD, SEED};

fn main() {
    exact_game_web::schema::Bridge::new(&ACTIONS)
        .publication(HUD)
        .print::<TheGame>(SEED);
}
```

`HUD` is a publication such as
`pub const HUD: Publication<[u32; 8]> = Publication::named("route");`. `ACTIONS`
lists the names the page can press and release. Pass `&[]` for none. Keyboard
bindings stay in `page.mjs`.

For each message the page sends, add `.message_in(TOPIC)` before `.print`. For
each event it receives, add `.message_out(TOPIC)`. For an embedded bridge or
a page that receives events, put `exact_game_web::export_messages!()` beside
`exact_game_web::export_bridge!()`. An embedding app attaches its listener at
startup even when the game declares no outgoing events. Declare a topic with
`Publication::<Payload>::named("topic")`. The
[counter example](../fixtures/bridge/examples/schema.rs) uses both.

The packet layout comes from the Rust types:

- `Vec` holds up to 256 items and `String` up to 4,096 UTF-8 bytes. `Seq` and
  `Str` keep the capacity you declare.
- Use an enum instead of `Option<Option<T>>`.
- A variant's `name` key identifies it, so give its fields other names.
- Names are unique within each table.

## Animate with a still camera

The live clock can rest once nothing needs a new frame. If the waves on a lake
freeze when the player lets go of a key, the producer that draws them has to
ask for frames. Changing a saved counter or publishing a value does not.

In the producer's `register`, call `r.deadline()` beside its looks and
pipelines. Keep a `moving` flag that `sync` updates, and say how long each view
needs frames:

```rust
fn until(&self, _: ViewId) -> Option<Tick> {
    self.moving.then_some(Tick(u64::MAX))
}
```

`Tick(u64::MAX)` keeps the unpaused game drawing. For an effect that ends,
return its last tick. For a view without motion, return `None`. `Tick` and
`ViewId` come from `exact_game_core`.

To check it, leave the camera still under the live clock and compare two
frames without sending input.

## Measure the frame rate

Set `frameRate: true` in `page.mjs` to count how often the worker submits a
picture. Development pages always offer the listener.

```js
const counter = document.querySelector('#rate');
await game.onFrame(({ frames, fps }) => {
  counter.textContent = `${fps.toFixed(1)} fps over ${frames} intervals`;
});
```

The listener runs after at least 500 ms of pictures. `frames` counts the
intervals between them and `fps` divides that count by the elapsed seconds. A
resting game submits nothing, so the listener stays quiet. Holding or
suspending the game starts a new sample. Call `await game.onFrame(null)` to
stop measuring.

On a development page, the sample also has `progress`. Its `ticks` counts the
simulation ticks completed over `spanMs` milliseconds, including turns that
drew nothing. `progress.ticks * 1000 / progress.spanMs` gives the tick rate,
which is measured separately from `fps`. If the game rests during a sample,
`progress` covers only the turns after the rest, while `fps` still includes the
resting time. `progress` is null without two different clock readings to
compare.
