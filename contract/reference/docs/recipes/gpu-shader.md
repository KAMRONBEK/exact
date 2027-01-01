<!-- Published on exact.expo.dev. Keep contributor notes, LLPs, and checklists in README.md or issues/. -->

# Recipe: a fragment shader in WGSL

Animate fog behind your controls from one WGSL file, and change its resolution
without moving them.

**Targets** Web, Android, iOS, macOS

```contract
use shader, ShaderState from "@exact/shader"

component App:
  resource fx = exactSurface("fog") as shape ShaderState
  state scale = 0.5
  action resize:
    scale = scale == 1 ? 0.5 : 1
  view:
    column width="100%":
      canvas id="fog"
        surface=shader(src="assets/fog.wgsl", renderScale=scale, brightness=0.5)
        width="100%"
        height=240
        background-color="#20262e"
        aria-hidden=true
      button (scale == 1 ? "Half size" : "Full size") press=resize
      if fx.error != "":
        text fx.error role="alert"
```

```json app.json
{
  "app": { "id": "com.example.fog", "name": "Fog" },
  "packages": ["@exact/shader"]
}
```

```wgsl assets/fog.wgsl
struct Uniforms {
    resolution: vec2f,
    brightness: f32,
}
@group(0) @binding(0) var<uniform> u: Uniforms;

@fragment
fn main(@builtin(position) pixel: vec4f) -> @location(0) vec4f {
    let uv = pixel.xy / u.resolution;
    let drift = sin(uv.x * 6.0) * sin(uv.y * 4.0);
    return vec4f(vec3f(0.5 + 0.5 * drift) * u.brightness, 1.0);
}
```

Write one `@fragment` entry that returns `@location(0) vec4f`. The build reads
the file and refuses a shader or an argument that does not fit, at the canvas's
line in the Contract file.

## Pass values

Declare a uniform struct at `@group(0) @binding(0)`. The canvas fills in these
members when the struct has them:

| Member | Value |
|---|---|
| `time: f32` | Seconds the shader has run. |
| `resolution: vec2f` | The picture's size in pixels. |
| `devicePixelRatio: f32` | The picture's pixels for each pixel of the page's layout. |

Pass every other member by name beside `src`. An `f32`, `i32` or `u32` takes a
number, and a `vec2f`, `vec3f` or `vec4f` takes a list, as in
`tint=[0.2, 0.4, 0.9]`. A value can come from state. The canvas draws again when
it changes.

## Choose the resolution and speed

| Argument | Value | Without it |
|---|---|---|
| `renderScale` | Above 0 and at most 1. At `0.5` the shader draws a quarter of the pixels and the canvas stretches the picture. | `1` |
| `maxFps` | The most frames in a second while `time` runs, a whole number. `0` follows the display. | `0` |
| `playbackRate` | Seconds that `time` gains in each second, 0 or more. `time` goes on from the value it has reached. | `1` |
| `alphaMode` | `"opaque"` ignores the alpha you return. `"premultiplied"` shows the page through it. | `"opaque"` |

`resolution` and `devicePixelRatio` describe the smaller picture, so
`pixel.xy / u.resolution` works at every scale.

To animate the fog, add `time: f32,` to `Uniforms` and
use `sin(uv.x * 6.0 + u.time) * sin(uv.y * 4.0 - u.time * 0.7)` for `drift`.
Add `maxFps=30, playbackRate=rate` beside `renderScale` and declare
`state rate = 1`. Set `rate = 3` in an action to triple the speed. Multiplying
`u.time` by a changing uniform makes the picture jump.

For a soft edge, set `alphaMode="premultiplied"` and return color that is
already multiplied by its alpha: `vec4f(color * a, a)`.

The build refuses a value out of range when it can work the value out. One that
is known only while the app runs leaves the last good one in place, and
`fx.error` names the argument.

## When it draws

A shader without `time` draws once, and again when a value or the canvas's size
changes. A shader with `time` stops while the canvas is out of view, the page is
hidden, or `playbackRate` is 0. It goes on from the same `time`. With reduced
motion, or *Remove animations* on Android, `time` stands still.

Give each canvas an `id` and read its state with
`exactSurface("fog") as shape ShaderState`. `ready` is true once the canvas has
drawn. `error` says why it cannot draw. A canvas whose state you read cannot be
in a `for`, or in a component that you use twice. A canvas without an `id` is
`"shader"`. In a browser without [WebGPU](https://www.w3.org/TR/webgpu/), or on an
Android device without Vulkan 1.1, the canvas shows its `background-color` and
sets `error`.

The canvas takes no input of its own. Put buttons and text inside it to lay
them over the picture. A shader with textures, several passes or compute needs a
[game canvas](../../../../game/GUIDE.md).

On Android, a page can show four shader canvases at a time, and a further one
sets `error`. The build refuses a shader canvas in a dialog or a sheet, beside a
game from `worlds`, or in an app with signed updates. A build on Windows refuses
every shader canvas.

Standalone iOS and macOS apps without signed updates can draw up to four
shader canvases. The build compiles the WGSL to Metal. The clock pauses when
the app becomes inactive or the user turns on Reduce Motion. The app
can also use `copyText` and compiled app code such as `app.c`. On iOS, the
build refuses a `template` beside a shader canvas.

Linux and Windows apps refuse `@exact/shader` when you check the app.
