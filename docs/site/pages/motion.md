# Motion and gestures

A style value is the target, and motion says how the view reaches it. `transition` animates a change from one value to the next, `keyframes` play a sequence of values, and `gesture` lets a finger move a view directly.

In the host tables (which leave out Windows, where `exact check` refuses all motion), "Yes" means the host plays it, "Refused" means `exact check` refuses it, and "Not yet" means that `exact check` accepts it but the host does not play it yet. [Contract elements and styles on the web](../../@main/web/ELEMENTS-AND-STYLES.md) lists what the web prints for each style.

## Animate a change with `transition`

`transition` takes the CSS shorthand: a property, a duration, an easing and an optional delay, with a comma between entries. When `picked` changes, the box fades and grows to its new values over 200 ms.

```contract
component Card:
  state picked = false
  action toggle:
    picked = !picked
  view:
    column padding=16 gap=12:
      button "Pick" press=toggle
      box width=80 height=80 border-radius=12 background-color="AccentColor"
        opacity=(picked ? 1 : 0.4)
        scale=(picked ? 1.2 : 1)
        transition="opacity 200ms ease, scale 200ms ease"
```

- **Properties:** `translate`, `scale`, `rotate`, `opacity`, `color`, `background-color`, `border-color` and each side, `-exact-tint-color`, `box-shadow`, a numeric `height`, and the SVG properties `fill`, `stroke`, `stroke-dashoffset`, `r`, `cx`, `cy`, `x`, `y`, `rx`, `ry` and `d`. Layout properties such as `width`, `margin` and `gap` are refused with `lower-attr-value`: use `-exact-layout-transition` for them.
- **Easings:** `linear`, `ease`, `ease-in`, `ease-out`, `ease-in-out`, `step-start`, `step-end`, `cubic-bezier()`, `steps()`, `linear()` and `-exact-spring()`.
- A node takes at most 8 transitions, each with its own duration, easing and delay. Interrupting and reversing one follow the CSS Transitions rules.
- A bound value, such as `transition=(still ? "none" : "opacity 200ms ease")`, turns a transition on and off. If `exact check android` reports `style-binding.computed`, use a literal transition list.
- Duration and easing tokens from `app.forma` can stand in for durations and easings here and in `animation` (see [Design tokens with Forma](forma.md)).

| Transition | Web | iOS | macOS | Android | Linux |
| --- | --- | --- | --- | --- | --- |
| `scale` | Yes | Yes | Yes | Yes | Refused |
| `opacity` | Yes | Yes | Yes | Yes | Refused |
| `background-color` | Yes | Yes | Yes | Not yet | Refused |
| `translate` | Yes | Yes | Yes | Yes | Refused |
| `height` | Yes | Yes | Refused | Not yet | Refused |
| A bound `rotate` | Yes | Yes | Without `scale` or `translate` | Yes | Refused |
| `color`, `box-shadow` | Yes | Refused | Refused | Not yet | Refused |
| `steps()` or `linear()` easing | Yes | Refused | Refused | Not yet | Refused |

- macOS animates `scale` only when the box keeps its size.
- macOS turns a box about its center. `exact check macos` refuses a list that names `rotate` with `scale` or `translate`, or gives `rotate` a spring (`value.style.transition`). Put the other motion on a box around the one that turns. A box that changes size through `-exact-layout-transition` during its turn can leave its center until both end.
- Android plays `opacity`, `rotate`, `scale` and `translate` transitions. A property such as `color` or an easing such as `steps()` prevents the whole list from playing. A box with a `gesture`, or a photo moved by `transformDragFor`, moves on the gesture's spring instead.
- Android moves native text fields with a sliding or scaling panel. You can keep typing during the transition.
- On Android, a box fading to zero stops accepting new touches at once. Video and native views take their final opacity immediately, even inside a fading box. They appear or disappear as soon as the value changes, including during a delay. A separate panel fading in over a video hides it only when the panel becomes opaque.
- `exact check android` refuses a transition that names `opacity`, `rotate` or `translate` but cannot play (`host.android.transition.<property>`). The last entry that matches each property wins, including `all`. For example, `transition="opacity 1s, opacity 0s"` passes on a box with a `gesture` because the change is immediate.
- Linux plays only a literal `height` transition on a [sheet](#resize-a-sheet).

## Springs

`-exact-spring(stiffness, damping, mass)` is an easing for `transition`, as in `transition="scale -exact-spring(180, 12, 1)"`. With no arguments it uses `100, 10, 1`. Otherwise, give all three: stiffness and mass above 0, and damping of 0 or more.

- A spring takes no duration: its stiffness, damping and mass decide how long it runs, until its displacement and speed are both below 0.001 or 10 seconds pass. `scale 300ms -exact-spring()` is refused with `lower-attr-value`. To delay a spring, write `0s` and then the delay: `opacity 0s -exact-spring() 200ms`.
- `animation` refuses a spring (`lower-attr-value`), and `-exact-layout-transition` takes one.
- The web turns a spring into CSS `linear()` stops, and refuses a curve that needs more than 8,192 segments. iOS and macOS run a `CASpringAnimation`. Android runs springs on `opacity`, `rotate`, `scale`, `translate` and layout transitions. Linux refuses them.

## Play a sequence with `keyframes`

A `keyframes` block lists steps: `from`, `to`, a percentage, or a list such as `0%, 100%`, each followed by styles and an optional `animation-timing-function`. `animation` plays it with the CSS shorthand, such as `pulse 1.6s ease-in-out 200ms 3 alternate both`. A bound choice with `"none"` starts and stops it.

```contract
keyframes breathe:
  0%, 100% opacity=1
  50% opacity=0.4

component Save:
  state saving = true
  action toggle:
    saving = !saving
  view:
    column padding=16 gap=12:
      button "Save" press=toggle
      text "Saving" animation=(saving ? "breathe 1.6s ease-in-out infinite" : "none")
```

- In a web keyframe, `scale="0.4 0.55"` scales width to 40% and height to 55%. One number scales both axes. Use one number on native hosts and outside keyframes.
- A node takes at most 8 animations, and a rule at most 32 keyframes. A computed value, such as a delay worked out from a row's index, is refused on every host.
- Android accepts keyframes and exit animations in checks and builds. It shows the resting styles without playing those effects. `exact check android` warns at each `animation` and `-exact-exit-animation`, except with `--strict`. To animate a change of `opacity`, `rotate`, `scale` or `translate` there, use `transition`. macOS shows the resting style for press feedback (`:active` or `-exact-press-opacity`).
- The web prints CSS `@keyframes` that the browser runs, so a page with only constant animations can ship no JavaScript. iOS animates `opacity`, `translate`, `scale`, `rotate` and `background-color` tracks. macOS plays `opacity`, `translate`, `scale` and planar `rotate` tracks. Scale keyframes on macOS use the layer center. A view with a static scale of zero stays hidden. On macOS, do not run a `scale` transition or a layout transition on a view while its `scale` keyframes play: both move the layer, and the view can leave its center. A `rotate` transition there hides the `translate`, `scale` and `rotate` keyframes that already play on the same view until the turn ends. Linux refuses an app that declares any `keyframes`.

Android check and build point to `animation` or `-exact-exit-animation` if the product cannot read every possible value. For a fixed delay, write `animation="wiggle 5000ms ease-in-out 1200ms infinite"`. To vary the delay, choose between complete strings as in the Save example.

### Animation clocks

An animation runs on the document's clock. On the web, `animation-timeline="scroll()"` ties it to the scroll position instead. iOS can follow a [named scroller](#follow-one-scroller-or-one-element). macOS, Android and Linux refuse `animation-timeline`.

```contract
keyframes slide:
  from translate="-100% 0"
  to translate="0 0"

component App:
  view:
    column(height=2000):
      text(
        "Slides in as you scroll",
        position="sticky",
        top=16,
        animation="slide 1s linear both",
        animation-timeline="scroll()"
      )
```

Write a duration, such as `1s`, even though the scroll position sets the pace. Without one the animation has no length, so the text shows its final position and never moves.

### Follow one scroller or one element

`scroll()` follows the nearest scroller around the animated element. To follow another one, give that scroller a name with `scroll-timeline` and use the name as the `animation-timeline`. This bar fills as the article scrolls:

```contract
keyframes fill:
  from translate="-100% 0"
  to translate="0 0"

style Progress:
  animation="fill 1s linear both"
  animation-timeline="--article"
  @media (prefers-reduced-motion: reduce):
    animation="none"

component App:
  view:
    column height=400 timeline-scope="--article":
      view height=4 overflow="hidden":
        view class=Progress height=4 background-color="AccentColor"
      scroll flex=1 min-height=0 scroll-timeline="--article block":
        for n in range(40) key=n.toString():
          text `Paragraph ${n}` padding=12
```

| Attribute | Goes on | Meaning |
| --- | --- | --- |
| `scroll-timeline="--name block"` | A scroller | Names its scroll position. `block` is the direction that text flows down the page, and `inline` the other one. |
| `view-timeline="--name block 20px"` | An element inside a scroller | Names its trip through the visible area. The optional inset shrinks that area at both ends. |
| `timeline-scope="--name"` | A parent of both | Lets an element outside the scroller use the name |
| `animation-timeline` | The animated element | `scroll()`, `view()`, a `--name`, or `auto` for the document's clock |
| `animation-range` | The animated element | The part of the trip to play over, such as `entry` or `0% 50%` |

`animation-timeline="view()"` follows the element itself as it crosses the visible area, with no name.

- iOS accepts `scroll-timeline`, `timeline-scope`, `animation-timeline="--name"` and an `animation-range` in pixels or percentages, such as `0px 16px`. It ignores a range name such as `entry`, and refuses `view-timeline`, `scroll()` and `view()`. macOS, Android and Linux refuse all of them.
- A name that nothing declares passes the check, and the animation never moves.
- Keyframes on a timeline can change `opacity`, `translate`, `scale`, `rotate`, colours and `box-shadow`, but not a size (`lower-timeline-row`). That is why the bar slides into view rather than growing wider.
- An `infinite` animation cannot follow a timeline (`lower-timeline-endless`).
- The browser does not stop the motion for a person who asks for less. Turn it off as `Progress` does. With Reduce Motion on, iOS finishes the animation at once: the element keeps the last keyframe with `forwards` or `both`, and its own style otherwise.

On the other hosts, store the offset from a [`scroll` event](interactions.md#scrolling) in state and style from it, or keep a header in view with `position="sticky"`. Both work on every host. The web needs a choice between fixed values there, such as `opacity=(stuck ? 1 : 0)`.

### Clocks that no host plays yet

Contract has two ways to name a clock of your own. `contract build` accepts both, and no host plays them:

- `use Activity from "exact:motion"` brings in a shared clock for loading indicators, so that they keep the same beat.
- `timeline Beat` at the top of a file declares your own.

`exact check` refuses `animation-timeline=Activity` and `animation-timeline=Beat` on every host. Leave out `animation-timeline` to play the animation on the document's clock.

## Exit and layout animations

`-exact-exit-animation` names a `keyframes` rule to play when an `if` branch or a `for` row is removed. The element leaves the layout at once and takes no more input. The animation must end: `infinite` or `paused` is refused with `lower-exit-endless`. `-exact-layout-transition` takes a duration and an easing, or a spring. When a state change moves a box or changes its size, the box animates to its new place and size, and its children take their final layout at once.

```contract
keyframes leave:
  to opacity=0

component Banner:
  state shown = true
  action toggle:
    shown = !shown
  view:
    column padding=16 gap=8:
      button "Toggle" press=toggle
      if shown:
        text "Update ready" -exact-exit-animation="leave 200ms ease-in both"
      box width=48 height=48 background-color="AccentColor"
        margin-left=(shown ? 0 : 100)
        -exact-layout-transition="320ms ease"
```

| Style | Web | iOS | macOS | Android | Linux |
| --- | --- | --- | --- | --- | --- |
| `-exact-exit-animation` | Yes | Yes | Yes | Not yet | Refused |
| `-exact-layout-transition` | Not yet | Yes | Yes | Yes | Refused |

- On the web, the banner fades while the box moves into its place immediately. `exact check web` warns about the layout transition (`web.motion-ignored`).
- macOS supports the same tracks on entry and exit. iOS skips an exit animation under Reduce Motion, when the view is not in a window, and when the element is in a screen that is closing or under an alert.
- Android plays a layout transition on a `view`, `box`, `row` or `column`, and on a `text`, `image` or `button` with no children. It refuses it elsewhere, such as on a `scroll`, a box with `overflow="auto"` or `"scroll"`, an `input` or a `dialog`, with `value.style.layout_transition`. For an element that scrolls or an `input`, put it on a `view` around the element. `sharedElement` passes `exact check` on iOS, macOS and Android, but no host animates it yet.

### Shrink a departing box on the web

The call pill takes the place of the composer immediately. The composer, including its text and button, shrinks from 300 × 80 to 120 × 44 as it fades. With reduced motion enabled, the browser skips the fade and scale.

```contract
keyframes shrink:
  from scale=1 opacity=1
  to scale="0.4 0.55" opacity=0

component App:
  state calling = false
  action start:
    calling = true
  view:
    column:
      button "Call" press=start
      if calling:
        box width=120 height=44:
          text "In call"
      else:
        row width=300 height=80 -exact-exit-animation="shrink 200ms linear both":
          text "Draft"
          button "Send" press=start
```

Use a finite `-exact-exit-animation` inside a nested `if`, on a keyed `for` row, on a routed page or in an embedded view. The browser plays the same keyframe properties on entry and exit, including `opacity`, `translate`, `rotate`, `scale`, `background-color` and `box-shadow`.

If a parent and child leave together, only the outermost exit plays. A page transition takes precedence over exits on the departing page.

An inert copy stays at the old position, outside the accessibility tree. Inside a `scroll` or `list`, it scrolls with the content and clips at the edges. If the row returns before the exit finishes, the copy disappears.

Keep the departing box and its parents free of transforms. Put video, canvas, embedded frames and custom views outside the box. A parent with a filter, mask, clip, opacity or `backgroundMaterial` can change how the copy looks. In these cases `exact check web` flags the exit with `web.motion-ignored` and the browser removes the element immediately.

### Close a dialog or a popover on the web

Put `-exact-exit-animation` on the `dialog` or the `popover` itself. No `if` is needed.

```contract
keyframes panel-out:
  to opacity=0 translate="0 12px"

component App:
  action open:
    showModal("panel")
  action dismiss:
    close("panel")
  view:
    column:
      button "Open" press=open
      dialog id="panel" aria-label="Details" closedby="any" -exact-exit-animation="panel-out 160ms ease-in both":
        text "Details"
        button "Done" press=dismiss
```

The exit plays after `close()`, Escape, an outside click and a button with `command="close"`. Until it ends, the dialog stays modal and takes no input. Then the browser closes it, sends one `close` and returns focus to the button that opened it. The backdrop fades with the dialog. `preventDefault()` in a `cancel` handler keeps the dialog open, and `showModal` during the exit keeps it too.

A popover closes at once: the app hears it, and input goes to the page below. Only its picture stays for the exit.

With reduced motion, both disappear immediately.

## Press feedback

An `:active` block with `scale` and a `transition` shrinks a button while it is held. `-exact-press-haptic` plays `selection`, `impact-light`, `impact-medium`, `impact-heavy`, `impact-soft` or `impact-rigid` as the press starts: iOS on touch-down, and the web with `navigator.vibrate`. The button uses `appearance="none"`, a bare box (see [controls](controls.md)). A `:hover` block on a native button is refused with `lower-state-target`.

```contract
component Counter:
  state n = 0
  action add:
    n = n + 1
  view:
    button appearance="none" press=add -exact-press-haptic="impact-light":
      transition="scale 120ms ease-out"
      :active:
        scale=0.97
      text `Added ${n}`
```

| Feedback | Web | iOS | macOS | Android | Linux |
| --- | --- | --- | --- | --- | --- |
| `:active` with `scale` | Yes | Yes | Not yet | Yes | Refused |
| `-exact-press-haptic` | Yes | Yes | Refused | Refused | Refused |
| `:hover` or `:focus-visible` with `scale` | Yes | Not yet | Not yet | Not yet | Not yet |

- iOS and Android play a press over 120 ms with an ease-out curve in each direction, whatever the `transition` says. The control keeps its resting touch area.
- On Android, a control with `:active` paint or `-exact-press-opacity` plays that in place of the default ripple. Inside a `scroll` or `list`, the press waits a moment so that a scroll does not set it off. A quick tap still reaches the full effect. A link inside a paragraph keeps the ripple, and so does a control with glass or an opaque gradient whose `:active` changes only the fill. A native view that draws on its own surface, such as a camera preview, neither scales nor fades with a pressed control around it. A `video` or `iframe` scales with the control and does not fade.

## Respect reduced motion

Read the person's preference from the `exactViewport()` resource and choose values from it. This view skips its entrance when the person asks for less motion.

```contract
keyframes rise:
  from opacity=0

type Media = {
  prefersReducedMotion: bool,
}

component Welcome:
  resource media = exactViewport() as shape Media
  derive still = media.prefersReducedMotion
  view:
    column padding=16 gap=8 animation=(still ? "none" : "rise 320ms ease-out both"):
      text "Welcome"
```

- **Web** reports the preference. Transitions and animations keep their timing, so switch them with the resource. `when env.reducedMotion:` in a `style` block also works on the web, and the other hosts refuse it with `resources.transient`.
- **iOS** reports Reduce Motion. With it on, transitions jump to their end, keyframes and exit animations are skipped, and press feedback is instant.
- **macOS** always reports `false` from `exactViewport()`. With Reduce motion on, transitions jump to their end and the host skips keyframe and exit playback. A finite animation with `forwards` or `both` fill keeps its final value.
- **Android** reports `true` when system animators are disabled. It checks at launch and on resume. On Android 13 and later, it also reports changes while the app is active. With Remove animations on, `opacity`, `scale`, `translate` and layout transitions jump to their end, and press feedback is instant.
- **Windows** always reports `false`, and refuses this example for its `keyframes`.
- **Linux** always reports `false`, and refuses this example for its `keyframes`. With GTK animations off, a sheet skips its settle.

## Locate a press

On the web, iOS, Android, macOS, Linux and Windows, a button's `press` action can read the release point and click count.

```contract
component Chart:
  state x = 0
  state y = 0
  action place(e: MouseEvent):
    if e.detail > 0:
      x = e.offsetX
      y = e.offsetY
  view:
    column:
      button press=place aria-label="Reading activity" width="15rem" height="8rem":
        text "Chart"
      text `${x}, ${y}`
```

The origin is the top left of the handler's padding box, just inside the border. Pressing the label still gives the button's point. On macOS, an inline link uses the box enclosing its visible text. The offsets are logical pixels before scrolling, translation, rotation and scale, including transforms on ancestors. For the viewport point use `clientX` and `clientY`.

The first mouse click gives `detail` 1 and a double click gives 2 on the second release. On Linux, a touch tap gives 1 and ends any mouse click sequence. A key or assistive activation such as TalkBack gives zero for both points and for `detail`. A tap at the origin has a positive count. A scroll that cancels the press sends nothing.

Use a button in the page for position-sensitive actions. On iOS and Android, `exact check` refuses reads of the offsets and `detail` on native alert buttons. On iOS this also applies to controls such as switches and toolbar items. On macOS, native toolbar, menu and status items and native alert buttons send no pointer sample. Without a sample, both points and `detail` are zero.

## Gestures

`gesture="..."` declares how a finger moves an element. The value is a literal string of clauses separated by `;`, and a combinator joins two clauses by their index, counting from 0. On an element with children, write `gesture` and its handlers as indented lines inside its block, as the [sheet](#resize-a-sheet) does. Release actions take numbers. A `dblclick` action can take a `TapEvent` or omit it.

```contract
component Photo:
  state x = 0
  state y = 0
  state zoom = 1
  action place(nx: number, ny: number, scale: number, vx: number, vy: number, vscale: number):
    x = nx
    y = ny
    zoom = scale
  action toggleZoom(e: TapEvent):
    if zoom == 1:
      x = x + (100 - e.offsetX) * 1.6
      y = y + (60 - e.offsetY) * 1.6
      zoom = 2.6
    else:
      x = 0
      y = 0
      zoom = 1
  view:
    column padding=16 overflow="hidden":
      box width=200 height=120 background-color="AccentColor"
        gesture="photo-transform(min-scale=1, max-scale=4); tap(taps=2); simultaneous(0, 1)"
        transformrelease=place
        dblclick=toggleZoom
        translate=`${x}px ${y}px`
        scale=zoom
```

On iOS, Android and the web, `e.offsetX` and `e.offsetY` give the final lift in logical pixels from the top left of the padding box of the element with `dblclick`, even when the finger lands on a child. The offsets account for scrolling and undo translation, rotation and scale. Linux reports the GTK widget coordinates, including the border. A lift just outside the box can give a negative offset. Use a literal `gesture` that includes `tap(taps=2)` so the compiler can check the pairing.

To keep the tapped point under the finger when zooming from 1× to 2.6×, add 1.6 times the distance from the tap to the centre to the current translation on each axis. On a 400-pixel-wide photo, `(200 - e.offsetX) * 1.6` moves the photo right by 160 at x = 100 and left by 160 at x = 300.

| Clause, with its defaults (times in seconds) | Handler | The action receives |
| --- | --- | --- |
| `swipe(right\|left\|both, knee=64, resistance=0.2, commit=…, scroll=directional)` | `swiperight`, `swipeleft` | Nothing |
| `detents(translate, d0, d1, ..., resistance=0.2, scroll=directional)` | `detentrelease` | Target, velocity |
| `detents(height, d0, d1, ...)`, `height-drag(min=0, max=600, detents=a b c, scroll=block)` | `heightrelease` | Height, velocity |
| `photo-transform(min-scale=1, max-scale=4, cx=0, cy=0, scroll=block)` | `transformrelease` | x, y, scale, and their three velocities |
| `tap(taps=1, slop=4, max-duration=0.35, gap=0.30)` | `dblclick`, with `taps` of 2 to 5 | An optional `TapEvent` |
| `long-press(duration=0.4, slop=10, scroll=block)` | `longpress` | Nothing |
| `pan(x\|y\|any, slop=4, pointers=1)` | `panrelease` | Horizontal and vertical velocity |
| `pinch(min-delta=0.05)`, `rotate(min-deg=5)` | None yet | |

On iOS and the web, a `long-press` on a button, or on an element inside one, takes the hold: `longpress` runs and the button's `press` does not. A shorter touch still presses the button. On the web, a gesture inside a button does not run when the button has a `gesture` of its own, so put the `long-press` on the button.

On Linux, put a sequence such as `gesture="long-press(duration=0.3); pan; sequence(0, 1)"` and the `longpress` handler on a container inside the button, such as a `column`. A hold there runs `longpress` without pressing the button, and a tap still presses it. Linux refuses a `gesture` on the button itself, and a `long-press` without the `pan` and `sequence(0, 1)`.

With `swipe(both, knee=64)`, the matching handler runs if you release the element at least 64 logical pixels to either side of its original position. On iOS, Android and the web, add `commit=110` to leave the element 110 logical pixels from that position in the direction of the swipe.

Omit `commit` to return to the starting position. On iOS, Android and the web, the element follows your finger. With reduced motion on, it jumps directly to its target on release or cancellation. Turning on reduced motion during a return finishes it immediately. The threshold stays the same. A 40-point swipe calls neither handler and a 90-point swipe calls one. Linux restores the starting position on release regardless of `commit`.

On iOS, Android, Linux and the web, a drag that starts on a button moves the element without pressing the button. The button can be inside the element or around it. On iOS and the web, a finger or mouse that moves less than 10 pixels can still press the button, and the release action also runs once the drag has begun (after 4 pixels, or the clause's `slop`). On iOS, a short flick that sends the element 10 points or more away does not press it, and a `swipe(...)` that does not commit does. On Android, a finger that moves past the system's touch slop presses nothing. On Linux, a drag or a swipe takes the press as soon as it begins.

On the web, iOS and Android, `swipe(...)` yields to system Back if the drag starts 20 logical pixels or less from the viewport's leading edge (left in left-to-right layouts, right in right-to-left layouts). Even on a left-to-right web page with no navigation stack, a drag from `x = 20` yields and one from `x = 21` can trigger the handler. Extend narrow swipe targets beyond that strip.

On a pushed iOS page, a horizontal drag that starts on the element beyond that strip swipes the element, even in a direction without a handler. From iOS 26, the same drag elsewhere on the page can go Back.

- **Combinators:** `simultaneous(i, j)`, `exclusive(i, j)`, `sequence(i, j)` (or `sequence(i, j, gap=0.25)`) and `require-failure(i, j)`. Without `gap`, `sequence(i, j)` unlocks `j` as soon as `i` begins, so `long-press(duration=0.35); pan; sequence(0, 1)` is a hold and then a drag without lifting. With `gap`, `j` unlocks after `i` ends and must start within `gap` seconds.
- **Scroll:** `scroll=` takes `yield`, `block`, `simultaneous`, `directional` or `handoff`, and sets how the gesture shares a touch with an enclosing scroll view.
- **Limits:** 16 detents in a clause, 16 touches at once, and `sequence` and `require-failure` chains at most 8 deep. On release, the host settles the element with its own spring (stiffness, damping, mass): 300, 32, 1 on iOS, 320, 34, 1 on Android and 280, 30, 1 on the web.

The web runs gestures in a WebAssembly runtime, `motion.wasm`. A release can supply the `web-motion` part. In a checkout, `exact check web` and web builds reuse a compatible runtime or build it offline with Cargo for `wasm32-unknown-unknown`. You can also set `EXACT_WEB_MOTION_WASM` to a matching `exact_web_motion.wasm`. See [Publish gestures](../../@main/web/AUTHORING.md#publish-gestures).

On iOS, gestures require a standalone app build. The shared Simulator host omits them. Android runs every clause with the system's touch slop. macOS does not deliver `gesture=` actions, but workspace rows receive `dblclick` without a position. macOS refuses `dblclick` handlers that take a `TapEvent`. For other controls, check `MouseEvent.detail` in a `press` action for a double click.

Linux accepts five literal shapes on a container, and refuses others with "Linux needs a supported literal gesture on each target": `photo-transform(...); tap(taps=2); simultaneous(0, 1)`, `long-press(...); pan; sequence(0, 1)`, a single `swipe(...)`, `height-drag(...)` with block scrolling, and `detents(translate, ..., scroll=handoff)`.

## Drag handles

### Resize a sheet

A handle is an element that drags an ancestor, the target, which has a literal `id` that the handle names. For a sheet, the target has a numeric `height` bound to state and `box-sizing="border-box"`. The handle has `heightDragFor` and `heightrelease`, whose action receives the height and its velocity.

```contract
component Sheet:
  state sheetPx = 200
  action release(height: number, velocity: number):
    sheetPx = height
  view:
    column padding=16:
      column id="sheet" height=sheetPx box-sizing="border-box" background-color="AccentColor":
        transition="height 250ms ease-out"
        column heightDragFor="sheet" heightrelease=release touch-action="none" aria-label="Resize the sheet":
          text "Drag to resize"
```

- **Web:** the drag starts after more than 4 px of mostly vertical movement, and a cancelled drag sends no release. The height settles with the target's own `transition`, timed or spring.
- **iOS:** a downward drag that starts in a list resizes the sheet once the list is at its top. `detents(..., scroll=handoff)` passes one touch between a list and a sheet.
- **Android** blocks scrolling during the drag. **macOS** refuses the `height` transition (`value.style.transition`) and does not deliver the drag yet. On **Linux**, the handle needs `touch-action="none"`, and the sheet takes at most one literal `height` transition, which plays on release.

### Move and zoom a photo

Put the moving element inside a clipping box, and a handle with `transformDragFor` inside the moving element. Both the clipping parent and the moving target must be plain views (`column` or `box`) with zero padding and zero border: the clipping parent sets `overflow="hidden"`, and the target sets `width="100%"`, `height="100%"` and `box-sizing="border-box"` (`lower-transform-drag-ineligible` warns when any of these are missing). The handle needs two actions: `transformgeometry` receives the clip's and the photo's width and height, on mount and on resize, and `transformrelease` receives x, y, scale and their three velocities. Without both, it is refused with `lower-transform-drag-handlers`.

```contract
component PhotoZoom:
  state x = 0
  state y = 0
  state zoom = 1
  state clipW = 0
  action measure(cw: number, ch: number, pw: number, ph: number):
    clipW = cw
  action place(nx: number, ny: number, scale: number, vx: number, vy: number, vscale: number):
    x = nx
    y = ny
    zoom = scale
  view:
    column width="100%" height=240 overflow="hidden" padding=0 border-width=0:
      column id="photo" width="100%" height="100%" box-sizing="border-box" padding=0 border-width=0:
        translate=`${x}px ${y}px`
        scale=zoom
        column transformDragFor="photo" transformgeometry=measure transformrelease=place touch-action="none" width="100%" height="100%" aria-label="Drag photo":
          box width="100%" height="100%" background-color="AccentColor"
```

On the web, omit `gesture` on the `transformDragFor` handle. Its drag recognizer ignores touches on elements with their own gestures.

For the release alone, put `gesture="photo-transform(...)"` on the moving element, as in [Gestures](#gestures). The web, iOS and Android deliver the drag, macOS does not deliver it yet, and Linux refuses it.

`touch-action` differs by host. The web prints every CSS value, and sets its own value on a gesture element or a drag handle. iOS takes `auto`, `none`, `pan-x` and `pan-y`, which choose the pans an enclosing scroll view can take, and refuses `manipulation` and `pinch-zoom` with `host.ios.node.N.style.touch_action`. On Android, `none`, `pan-x` and `pan-y` narrow the axes an enclosing scroll view can take from a finger, but not from a mouse wheel. macOS uses it to pick the axis of a `pan=` mouse drag. Linux takes only `none`, and only on a `heightDragFor` or `reorderFor` handle.

## Haptic patterns on iOS

On iOS, `apple.haptics` in `app.json` binds a cue to a [Core Haptics pattern](ios-haptics.md), an AHAP file under `haptics/`. The pattern plays wherever its cue plays: a `haptic` action, a press haptic, a gesture or a game. The other hosts ignore `apple.haptics`.

```json
{
  "name": "snap",
  "app": { "id": "org.example.snap", "name": "snap" },
  "apple": { "haptics": { "impact-rigid": "haptics/snap.ahap" } }
}
```

Gestures play cues on iOS: a swipe plays `impact-rigid` when it passes its knee, a drag plays `selection` at each detent, and a long press plays `impact-medium` as it begins. So this binding plays `snap.ahap` each time a `swipe(...)` gesture passes its knee. Android plays its own system haptics at these moments, and the web plays none.

The cue keys are `selection`, `impact`, `impact-light`, `impact-medium`, `impact-heavy`, `impact-soft`, `impact-rigid`, `success`, `warning` and `error`. `impact` means `impact-medium`, so bind only one of the two. `exact check ios` reports these problems under `apple.haptics`: a key that is not a cue, a path that is not a relative `.ahap` path under `haptics/` or that is a symlink, an app with no haptic action, press haptic, gesture or game to play its cues, and a malformed pattern.

A pattern is `Version` 1.0 with at least one event. Event types are `HapticTransient`, `HapticContinuous`, `AudioContinuous` and `AudioCustom`. A `HapticContinuous` event lasts more than 0 and at most 30 seconds, and `ParameterCurve` points are in time order. Trailing commas are allowed. iOS plays the UIKit feedback instead of the pattern on the Simulator, on hardware without haptics, when playback fails, and when 32 cues are already waiting. Patterns stop when the scene goes inactive.

## Refusals

| Id | Hosts | When |
| --- | --- | --- |
| `lower-attr-value` | All | A `transition` names a layout property, has more than 8 entries or gives a spring a duration, or an `animation` uses a spring. |
| `lower-gesture-spec` | All | A `gesture` string does not parse. |
| `lower-gesture-handler` | All | A gesture handler has no matching clause, such as `swiperight` on `swipe(left)`, or `pan=` sits beside `detents(...)`. |
| `web.static-required` | Web | An `animation-timeline` with a custom clock. A `dblclick`, `longpress`, `swipeleft`, `swiperight` or `detentrelease` handler without `gesture` on the same element. A `transformgeometry` handler without `transformDragFor` or with `gesture` on the handle. |
| `style.animation_timeline` | macOS, Android, Linux | `animation-timeline` with any value. |
| `value.style.animation_timeline` | iOS | `animation-timeline` with `scroll()` or `view()`. |
| `value.style.transition` | iOS, macOS | A transition property or easing the host does not animate. |
| `value.style.layout_transition` | Android | A layout transition on a `scroll`, a box whose `overflow` scrolls, a field, a video, a native view, a `dialog`, a popover or a `button` with children. |
| `host.android.animation` | Android | An animation needs a literal or a choice between complete literal strings. |
| `host.android.transition.<property>` | Android | A transition names `opacity`, `rotate` or `translate` but cannot play. |
| `value.style.press_haptic` | macOS, Android, Linux | `-exact-press-haptic`. |
| `style-binding.computed` | iOS, Android, Linux | A computed `animation` value on iOS, or a bound `transition` on Android and Linux. |
| `resources.transient` | iOS, macOS, Android, Linux | `when env.reducedMotion:` in a `style` block. |
| `host.macos.keyframe-animations` | macOS | An entry or exit animation uses an unsupported track, such as `background-color`. |

An id appears in the finding's message or in its `actual` field. Linux reports some refusals as plain messages, such as "unsupported Linux style Transition".
