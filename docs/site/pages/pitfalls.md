# Pitfalls

Each entry starts with what you see, then gives the cause and the fix. Most of these apps pass `exact check`, so look here when an app builds but does something you didn't expect. For an error or a warning with an ID, run `exact explain <id>` or look it up in the [compiler diagnostics](../../@main/contract/reference/DIAGNOSTICS.md).

- [Layout](#layout): titles, photos, overlays and safe areas
- [Lists and scrolling](#lists-and-scrolling): row state, scrolling to a row and lists on the web
- [Native presentation and navigation (iOS)](#native-presentation-and-navigation-ios): the navigation bar, Back and sheets
- [Actions](#actions): timers, failed actions and child state
- [Input](#input): dialogs, Enter, text fields and keys
- [Drag handles](#drag-handles): photos that don't move or spring back
- [Access hatches](#access-hatches): UIKit code behind an element
- [Websites](#websites): what the static web build refuses
- [Driving and testing](#driving-and-testing): what a test can't see
- [Building](#building): builds that take too long or too much memory

For a Rust game, see [Game pitfalls](game-pitfalls.md). To bring an app from another platform, see [Port a mobile app](porting.md).

## Layout

### A long title pushes its neighbour off the row

A flex item is at least as wide as its content. With `flex=1` on a `column`, a title inside it that can't wrap keeps its full width and moves the time past the edge. Add `min-width=0` to the `column`.

```contract
component App:
  view:
    row width="100%" gap=8:
      column flex=1 min-width=0:
        text "A long title that ends in an ellipsis" white-space="nowrap" overflow="hidden" text-overflow="ellipsis"
      text "12:00"
```

### A photo squeezes out the column beside it

An `image` with no size takes the size of its file, so a photo 900 pixels wide makes its column at least that wide. Give the image a size, set `min-width=0` on its column and let `object-fit` crop it.

```contract
component App:
  view:
    row width="100%" height=160 gap=8:
      column flex=1 min-width=0:
        image "https://example.com/photo.jpg" alt="The lake at dawn" width="100%" height="100%" object-fit="cover"
      column flex=1:
        text "The lake at dawn"
```

The same happens downwards. In a `column` with a fixed height, a child with `flex=1` stays at least as tall as the photo in it, even if the photo has `height="100%"`. Set `min-height=0` on that child to keep the caption in view.

```contract
component App:
  view:
    column width=300 height=300:
      column flex=1 min-height=0:
        image "https://example.com/portrait.jpg" alt="The lake at dawn" width="100%" height="100%" object-fit="cover"
      text "The lake at dawn"
```

`exact test` doesn't decode images, so `expect layout` can pass while the photo covers the row on a phone.

### Icons in a row have different heights

A `symbol:` image with no size is about as tall as its text. In a native app a few tall symbols, such as `symbol:share`, stick out by a few points and push the label below them down. Give every symbol in the row the same `width` and `height`.

### A background hides the text in front of it

An element with `position="absolute"` is drawn above siblings that have no `position`, even siblings that come later in the file. Set `position="relative"` on the text.

```contract
component App:
  view:
    box position="relative" height=80:
      box position="absolute" inset=0 background-color="-exact-system-orange"
      text "Sale ends today" position="relative"
```

### An overlay covers the whole screen

`position="absolute"` with `inset=0` fills the nearest ancestor that has a `position`. When no ancestor has one, that is the whole screen. Set `position="relative"` on the card or row that the overlay belongs to.

### An element with `flex=0` is as narrow as its longest word

`flex=0` starts from a size of zero, as in CSS, so `width=120` has no effect and a button that reads “Copy result” puts each word on its own line. With `flex="none"` the element keeps its `width`, or the width of its text when it has none.

### A full-width box is wider than its parent

Padding is added to a `width` of `100%`. A box with `padding=20` is 340 wide in a parent of 300. So is a text field, and a button with its own background or border, but a native button includes its padding. Add `box-sizing="border-box"`. The compiler warns with `lower-width-padding`.

### A scroll area doesn't scroll

A `scroll` directly inside a bounded `column` scrolls on its own. When a flex wrapper `column` sits between the bounded container and the `scroll` (such as a screen component's root `column` with `flex=1`), that wrapper is at least as tall as its content and stops the `scroll` from scrolling. Add `min-height=0` to the wrapper `column`. The compiler warns about this layout with `lower-scroll-grows`.

### A safe-area inset is zero inside a route

On iOS and Android, the default `viewport-fit="auto"` lays out routes inside the safe area, also with `navigationBar="none"`. Omit extra padding on an ordinary route. `env(safe-area-inset-top)` is 0 there on Android. On iOS it can still measure the window, as in an app with tabs, and as padding it then leaves the gap twice. If a page needs the inset, read `var(--exact-safe-area-inset-top)`, which is 0 where the route has already cleared it. To draw behind the bars and read the [window insets](styles.md#safe-areas-and-layout-regions) with `env()`, set `viewport-fit="cover"` on the root element. `env()` measures the window, so it leaves out the navigation bar that a route's `header` makes. To start a route's content below that bar, write `padding-top="var(--exact-safe-area-inset-top)"` on the route.

On native hosts, `var(--exact-safe-area-inset-top)` measures the remaining overlap at this box. It reads zero if the route has already cleared the bar, the box is below the safe edge or a `scroll` above it has taken the inset. To supply your own top padding, set `-exact-safe-area-ignore="container top"` on the route. The web ignores this setting and inherits the inset from the document unless a box overrides it. The `top`, `right`, `bottom`, `left` and margins of an absolute box measure the overlap of its containing block instead, so `bottom="calc(12px + var(--exact-safe-area-inset-bottom, 0px))"` keeps a floating button 12 points above the home indicator. In a test, `prefer safe-area "47 0 34 0"` sets the top inset to 47 and the bottom to 34.

For a feed that scrolls under a floating bar and the status bar, put `-exact-safe-area-ignore="container top"` on the [document scroller](navigation.md#going-back) itself. This lets the feed add the window inset once with `env(safe-area-inset-top)`, even inside a horizontal carousel.

```contract
component App:
  view:
    main viewport-fit="cover" width="100%" height="100%":
      header position="relative" z-index=2 background-color="transparent"
        padding-top="var(--exact-safe-area-inset-top)"
        margin-bottom="calc(-64px - var(--exact-safe-area-inset-top))"
        view margin="8px 12px" height=48 border-radius=24 background-color="#FF000080"
      scroll document width="100%" height="100dvh" position="relative"
        -exact-safe-area-ignore="container top"
        column width="100%" min-height="100dvh"
          padding-top="calc(env(safe-area-inset-top) + 64px)"
          view height=280 background-color="#00CC88"
          view height=1400 background-color="#1166FF"
```

The bar and its two 8px margins take 64px. The negative margin lets the scroller start at the top of the window. The first row starts below the bar and scrolls under it. Keep the header transparent and paint only the bar. In mobile Safari a full-width background touching the top edge can also colour the status bar.

## Lists and scrolling

### A row's state moves to another row

A `for` keeps each row's state by its `key`. If the key is the row's position, removing the first row gives its state to the row that takes its place. Use a value that stays with the record, such as its ID. The compiler warns with `lower-key-position`.

```contract
component App:
  state items: string[8] = ["Milk", "Eggs", "Bread"]
  action removeFirst:
    items = items.slice(1)
  view:
    column:
      button "Remove the first" press=removeFirst
      for item in items key=item:
        Item(name=item)

component Item(name: string):
  state likes = 0
  action like:
    likes = likes + 1
  view:
    button `${name}: ${likes}` press=like
```

### "Back to top" works only once

`scrollTop=y` moves the scroller when `y` changes. After the person scrolls by hand, `y` is still 0, so setting it to 0 again does nothing. Call `scrollIntoView` in the action, which moves the scroller every time.

### Scrolling to a row does nothing

A virtualized list draws only the rows near the screen, so `scrollIntoView("row-80")` finds no element when row 80 isn't drawn. Pass the list's `id` and the row's key.

```contract
component App:
  state rows: number[200] = range(200)
  action jump:
    scrollIntoView("rows", 80)
  action top:
    scrollIntoView("rows", 0)
  view:
    column:
      button "Go to row 80" press=jump
      button "Back to top" press=top
      list id="rows" virtualized=true height=300:
        for r in rows key=r:
          row height=48:
            text `Row ${r}`
```

### A list row's `delete` passes on iOS and fails on the web

The web, Linux and Windows refuse `delete` on a row or a [card](interactions.md#let-people-swipe-a-card-to-delete-it). For an app that ships to those hosts, give each one a Delete button. [Long and grouped lists](interactions.md#long-and-grouped-lists) shows what each host draws.

### Rows in a closed dialog still use memory

A closed `dialog` keeps its content, so a `for` inside it makes every row before anyone opens it. Put the rows under an `if` on a state that the opening action sets, and clear the state in the dialog's `close` action.

## Native presentation and navigation (iOS)

### The navigation bar has no title

Place the `header` first inside the element with the route's `navigationKey`. A document `head` can precede it. With a banner above the `header`, the bar shows the Back button alone and the title is drawn in the page. The app compiles without a warning. Put the banner after the `header`.

```contract
routes nav:
  home "/":
    note "/note"
  notfound render=build

component App:
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=`${top(nav).id}` navigate=follow width="100%" height="100%":
      for e in stack(nav) key=e.id:
        if e.name == "home":
          column navigationKey=`${e.id}` position="absolute" inset=0:
            header:
              text "Notes" role="heading" aria-level=1
            link "Open the note" href=path("note")
        if e.name == "note":
          column navigationKey=`${e.id}` position="absolute" inset=0:
            header:
              text "Shopping" role="heading" aria-level=2
            text "You are offline" role="status"
            text "Milk, eggs"
```

If the `header` is inside another `column`, the bar loses its title in the same way. The compiler reports that case with `lower-header-nested`.

To turn both mistakes into errors, write `header requires="navigation-bar":`. If something comes before the `header` in its route or is around it, `exact check` then refuses the app with `lower-route-bar`, and the message says what is in the way. See [what a header becomes](navigation.md#what-a-header-becomes).

### Two screens are drawn on top of each other

The root names the screen on top with ``navigationKey=`${top(nav).id}` ``, and each screen needs its own entry's ID to match it. A fixed key such as `navigationKey="note"` never matches. iOS then draws the new screen over the bar and the content of the one below. Use `` `${e.id}` `` for each screen in `stack(nav)`. The compiler warns with `lower-navigation-key`.

An `outlet` gives each screen its key. Leave `navigationKey` off its screens. The key of the root on a screen of an `outlet` is refused (`syntax-outlet-key`), because every tab would claim to be the open one.

### Buttons push the title out of the bar

With four buttons in the `header`, an iPhone draws all four and leaves out the title. Keep the main action in the bar and move the others to a [menu](interactions.md#dialogs-menus-and-sheets).

### Back ignores the Cancel button

`navigationBack` takes the `id` of a control, not the name of an action or a `testId`. The control must also be in the active route or outside every route. Otherwise Back falls back to the root's `navigate` handler, or to the router's Back, and skips your action. While the control is disabled, Back does nothing and the page stays open. Give the button the ID, as in `button id="close" press=cancel`, and write `navigationBack="close"` on the root. The compiler warns when no element has that ID (`lower-navigation-back-id`).

### A box with `role="dialog"` doesn't open as a sheet

`role="dialog"` or `role="alertdialog"` on a `box` or `column` is only a label: the element is drawn in place with no iOS sheet, no Escape to close it, and no focus kept inside it. For a form or editor, use a route with `modal`. For a confirmation of text and buttons, use `dialog role="alertdialog"` opened with `showModal`. The compiler warns with `lower-dialog-role`.

### `replace` leaves the first screen open

Unless you declare [peer paths](navigation.md#change-a-filter-or-section) for a tab, `replace` with another route changes nothing at the root. The compiler warns with `lower-replace-root`. [Give the first route a guard](#reset-still-shows-back) that opens the other route.

### `reset` still shows Back

In an app without `tab` lines, the first route in the table is the bottom of every stack. `reset(nav, "/done")` opens `done` on top of it, so `depth(nav)` is 2 and iOS shows a Back button, in an empty bar if the screen has no header. For a sign-in or onboarding screen with no way back, give the first route a guard that refuses it for now:

```contract
routes nav:
  home "/" Home:
    when welcomed else redirect welcome
  welcome "/welcome" Welcome
  notfound render=build

component App:
  state welcomed = false persist
  provide:
    finish
  action finish:
    welcomed = true
    nav = reset(nav, "/")
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=`${top(nav).id}` navigate=follow width="100%" height="100%":
      outlet

component Home:
  view:
    h1 "Home"

component Welcome:
  inject:
    finish: action()
  view:
    column gap=8 padding=16:
      h1 "Welcome"
      button "Start" press=finish testId="start"
```

While `welcomed` is false, `welcome` has no Back button and `home` draws nothing. [A sign-in](sign-in.md#show-screens-only-to-signed-in-people) works the same way.

## Actions

### The app shows the wrong component

Exact opens the first component in the file. If you put a helper above `App`, the app opens with just the helper on screen, and tests fail to find controls in `App`. Move the root component above the helper. The compiler warns with `lower-unshown-app` when nothing shows `App`, or a component of another name that uses the first one.

### A counter of elapsed time stands still

`performanceNow()` in a `derive` or a view is read again only when something else changes. Passing time changes nothing by itself. Store the time in state from a timer.

```contract
component App:
  state seconds = 0
  task beat mount:
    every(1000, tick)
  action tick:
    seconds = seconds + 1
  view:
    text `${seconds} s`
```

`every(1000, tick)` first runs after one second, not when the screen opens. Set the starting value in the state's declaration. See [Timers](contract.md#timers) for tasks that stop and start.

### A press changes nothing

When an action fails partway, Exact undoes every write it made and keeps the state from before the press. Two causes compile without an error. One is a number that isn't finite, such as the result of `0 / 0`. The other is more than 65,536 list steps in one action, or in a derive that its writes change. Check a divisor before you divide, and give a list a maximum length, as in `state items: Item[256] = []`. [Evaluation limits](contract.md#evaluation-limits) explains the count.

### A list updates on the web and not on a phone or a Mac

With many rows, a page that works on the web can keep its old rows on iOS, macOS, Android, Linux or Windows, or show the message meant for a failed request. One evaluation there may take at most 65,536 list steps, and a refused update also makes `failed(x)` true for the resource whose reply caused it. `exact check` names the place in a `lower-termination-bound` warning, and a development page on the web prints `IterationLimit` in the browser console. When a reply passes the limit, `exact test` warns once for each value, with its line. The iOS development host and Android log it with `IterationLimit` in the message: press `l` in `exact dev ios`, or run `adb logcat -s Exact:W`. `exact dev macos` prints it in the terminal. A released app says nothing to the person or to you. [Evaluation limits](contract.md#evaluation-limits) shows how to write it with fewer steps.

### A child component starts again when it comes back

A child's state belongs to its place in the view. When an `if` hides the child and shows it again, the engine starts its state from the declared values. A child that declares a [`task`](contract.md#timers) keeps its state, and the static web build can keep it for any child. If a value must survive that, keep it in the screen that holds the child and pass it down. Keep a form's text in [the form's own screen](forms.md) and not in the root, where the next person finds it. If a value must start again, set it in the action that shows the child.

## Input

### Save works but the dialog stays open

The Save button below stores the name and clears the draft. Clearing the draft also disables the button, and a disabled button's `command="close"` doesn't run. Close the dialog from the action.

```contract
component App:
  state draft = ""
  state saved = ""
  action edit(v: string):
    draft = v
  action save:
    if draft != "":
      saved = draft
      draft = ""
      close("rename")
  view:
    column:
      button "Rename" command="show-modal" commandfor="rename"
      if saved != "":
        text `Saved as ${saved}`
      dialog id="rename" aria-label="Rename":
        input value=draft input=edit submit=save aria-label="Name"
        button "Save" press=save disabled=(draft == "")
        button "Cancel" commandfor="rename" command="close"
```

### Enter in a dialog doesn't save

Enter in a text field runs the field's `submit` action. It doesn't press the Save button beside it. Give the field the same action as the button, as `submit=save` does above, and check the value in the action because Enter runs it even when the button is disabled.

### A value updates only after leaving the field

`change` on a text field runs when the person commits the text, such as by leaving the field. Use `input` for a value that must follow each key, such as a search. `exact test` hides this mistake because its `type` step runs `change` at once.

### A key or a hold does nothing on a phone

A software keyboard sends no `keydown` from a field on Android, and only a hardware keyboard sends one on iOS. iOS does not accept `pointerdown`. Give every action a button and treat keys as shortcuts. For a hold, use `longpress`, or [`pointerdown` on Android](interactions.md#track-one-hold). [Interactions across hosts](interactions.md#gestures-and-pointer-events) lists the events that each host sends.

## Drag handles

### The photo doesn't move

A handle is only as large as its content. If its child has a `height` of `100%`, the handle's own height is 0 and no touch can land on it. Give the element that has `transformDragFor` a `width` and a `height`.

```contract
component Photo:
  state x = 0
  state y = 0
  state zoom = 1
  state clipWidth = 0
  action measure(cw: number, ch: number, pw: number, ph: number):
    clipWidth = cw
  action place(nx: number, ny: number, scale: number, vx: number, vy: number, vscale: number):
    x = nx
    y = ny
    zoom = scale
  view:
    column width="100%" height=240 overflow="hidden" padding=0 border-width=0:
      column id="photo" width="100%" height="100%" box-sizing="border-box" padding=0 border-width=0:
        translate=`${x}px ${y}px`
        scale=zoom
        column transformDragFor="photo" transformgeometry=measure transformrelease=place touch-action="none" width="100%" height="100%" aria-label="Move the photo":
          box width="100%" height="100%" background-color="AccentColor"
```

### The photo springs back when released

During the drag, the host moves the photo itself. On release, it returns to the values in state. Save `x`, `y` and the scale in the `transformrelease` action, as `place` does above. If you leave one out, that value goes back.

### Dragging one photo moves them all

Rows that share one `x` and `y` move together after a release. Keep each photo's position in its own state, and mount `transformDragFor` only for the active photo (for example, in a detail view or on one selected row). When several targets mount `transformDragFor` handles at once, the compiler warns with `lower-transform-drag-owners` because only the first valid target owns the drag and other targets' handles can stay inactive.

### A second finger on another handle does nothing

A photo follows one handle at a time. While a finger holds one of its handles, the others do nothing until that finger lifts.

### A drag passes the Android check and fails the iOS check

Give the target a unique literal `id` that matches `transformDragFor`. If no ancestor matches, two ancestors share the ID or the ID is built from a value such as ``id=`photo-${name}` ``, `exact check ios` and `exact check web` refuse the handle while `exact check android` and `exact check macos` pass. The web also checks for duplicate IDs outside the chain of ancestors.

Try the gesture on each host. macOS accepts the handle but doesn't deliver the drag, and Linux refuses this example. See [Drag handles](motion.md#drag-handles).

## Access hatches

A hatch gives your Swift code the UIKit view behind a Contract element. You mark the element with `hatch="glow"`, list the word under [`hatches` in `app.json`](../../@main/contract/reference/APP-JSON.md) and handle it in `modules/apple/`.

```contract
component App:
  view:
    main padding=24:
      box hatch="glow" data-tint="orange" padding=16:
        text "Glow"
```

```json app.json
{
  "app": { "id": "org.example.glow", "name": "Glow" },
  "hatches": { "glow": ["ios"] },
  "data": ["tint"]
}
```

```swift
import UIKit

let exactModule: ExactModule.Type = Glow.self

final class Glow: ExactModule, ExactHatchProvider {
  func updateHatch(_ name: String, view: UIView, data: [String: String]) {
    guard name == "glow" else { return }
    let color: UIColor = data["tint"] == "orange" ? .orange : .systemBlue
    view.backgroundColor = color
    view.layer.shadowColor = color.cgColor
    view.layer.shadowOpacity = 0.8
    view.layer.shadowRadius = 12
  }

  func endHatch(_ name: String, view: UIView) {
    guard name == "glow" else { return }
    view.backgroundColor = nil
    view.layer.shadowOpacity = 0
  }
}
```

### The hatch does nothing

If no Swift file is in `modules/apple/`, or if `updateHatch` skips `name`, the app draws the plain element and reports no error. If a Swift file is present and `exactModule` doesn't conform to `ExactHatchProvider`, iOS refuses the hatch at run time. A `hatch` word used in Contract without an entry under `hatches` in `app.json` fails the build with `bake-undeclared-hatch`. Every hatch word goes to your one `exactModule` class, so check `name` before changing the view.

### The web refuses a hatch that works on iOS

`"hatches": ["glow"]` claims an adapter on every host, and the web and Linux refuse the app because they have none. List only the hosts that handle the word, as in `{ "glow": ["ios"] }`. The other hosts then draw the element as written.

### `exact dev ios` refuses the Swift file

The `exact dev ios` of an installed toolchain reports `dev.refused` because the prebuilt development host can't load Swift files from `modules/apple/`. Install the CLI from an Exact checkout on a Mac with Xcode, and `exact dev ios` [links the whole app](platforms/ios.md#link-the-whole-app-from-a-checkout) with your hatch. In the app folder, `exact build ios --sdk simulator` (or `exact build ios --sdk device --unsigned` to sign separately) also [links the whole app](platforms/ios.md#build-the-app) when you leave out `--host-pack` and `--profile app-drop`.

No iOS build accepts a hatch with Swift in `modules/apple/` in an app that uses a collection, draws a canvas from its `data/` crate or declares `worlds`.

### A change to the view stays after the hatch ends

`updateHatch` runs again each time the element's data changes, and `endHatch` runs when the element loses the hatch or leaves the screen. Exact doesn't undo your changes to the view. Write `updateHatch` so that running it twice has the same result as once, and reverse each change in `endHatch`.

## Websites

### Buttons made by a loop are refused

`web.repeated-active-site` names a button or a changing text in a `for` loop on a site that lists its pages in `web.url_states`. The script of such a page can't distinguish the rows. Write each button out, and move a text that is the same in each row out of the loop. Other sites accept both.

### Markdown shows its `##` and `**`

On a page with `web_live_markdown`, one link in a changing `text` with `markup="markdown"` leaves the whole text as it was written, while native apps format it. To format such a text, add `markdown-links` to the `data` list of `app.json` and write `data-markdown-links="true"` on the `text`. The console of a development page names this cause.

If only the end of a long text shows its source, the text is over the limit of 64 KiB of UTF-8, where a curly quote or a dash takes three bytes. See [Preview a selected Markdown document](../../@main/web/DATA.md#preview-a-selected-markdown-document).

### A route has no page

Add `render=build` to each route with a fixed path so the web build writes its HTML file. If you declare a `notfound` route, it also needs `render=build`. If you omit the route, Exact writes a default 404 page.

```contract
routes nav:
  home "/" Home render=build
  about "/about" About render=build
  notfound render=build

component App:
  view:
    main navigationKey=`${top(nav).id}`:
      outlet

component Home:
  view:
    link "About" href=path("about")

component About:
  view:
    text "About us"
```

## Driving and testing

### A layout test passes and the screen looks wrong

`exact test` has no host. It measures text in a monospace font and gives an image no size, so text wraps at different places and a photo takes no space. Use `expect layout` for sizes that your styles set, and look at the screen on each host for the rest.

### `exact check` passes and a control is missing

`exact check` without a host checks the language and the hosts that `app.json` names under `host`. If the check passes, it lists any hosts that it left out. One of those can still refuse a control, as Android does with `input type="color"`.

Name each host you ship, as in `"host": {"web": {}, "linux": {}}`, or check one with `exact check linux`. Then compare your controls with [Which control each host draws](controls.md#which-control-each-host-draws).

### A browser test reports `unknown`

`exact test web` accepts only some steps:

- **At launch:** `at`, `size`, `epoch`, `time-zone`, `locale`, `stored NAME JSON`, `before data`, and `prefer` with `prefers-color-scheme`, `prefers-reduced-motion`, `pointer` or `permission.notifications`.
- **After launch:** `tap` in every form but `mediasession` and `midi`, `scroll`, `type`, `pick`, `burst`, `back`, `answer events` for a stream in `event_streams`, `answer socket`, `answer fetch`, `fail fetch`, `pass fetch`, `answer call`, `fail call`, the `defer` and `release` steps for sends, fetches and calls, `clock data`, `clock settle`, `clock +MS`, `resize`, `reload`, `expect fetch`, `expect request`, `expect no requests`, `expect text`, `expect tree`, `expect state`, `expect sent`, `expect layout`, `remember layout`, `expect name`, `expect focused`, `expect enabled`, `expect disabled`, `expect refusal`, `expect no failures` and screenshot comparisons.

It checks the whole case before opening a browser. If any step is unsupported, such as `rotate` or an `emit` in a `burst`, the case is `unknown` and no steps run. A `stored` line also makes the case `unknown` in an app with web sign-in. `answer events` or `expect sent` for a stream of a local module or a standard package also makes the case `unknown`, because the browser runs the module itself and counts only mutation sends. Run that test with plain `exact test`. See [Run a file in a browser](testing.md#run-a-file-in-a-browser).

### A resource stays pending in a test

`exact test` sends no HTTP requests. Put `answer fetch` before the request it should match. For a resource that loads at launch, put the rule above the first test. If you use `before data` to check the loading screen, follow that check with `clock data` to deliver the reply. A rule added after the request affects only future requests. See [Answer requests](testing.md#answer-requests).

## Building

### A build is slow or runs out of memory

If a long chain of `derive` declarations in a child hits `syntax-derive-depth`, compute the chain in the root component and pass the result as a prop. This also works when a web style reports too many alternatives for a chain of optional values. Apply the fallback once, where the child needs a number.

```contract
component App:
  state shop = false
  derive preferred = shop ? some(120) : none
  derive tabWidth = (preferred ?? 0) > 160 ? some(160) : preferred
  action toggle:
    shop = !shop
  view:
    column:
      button "Toggle" press=toggle
      Tab(size=tabWidth ?? 80)

component Tab(size: number):
  view:
    view width=size height=10
```

Exact copies a component into each place that calls it when the calls can't share one body. A component that draws its `children` in two branches puts them in two places, and ten of those around each other put the innermost view in 1,024 places. The type check can hold such a view once for all its places. When at least half of the calls are such repeats, the passes that choose which components share a body do the same. A plan needs a copy for each place where the components can't share a body.

When a view starts with an `if` or a `match`, Exact normally needs four uses to share the body. One call in a fill can count several times when the wrapper draws it in different arms. Each arm or case can hold one direct component call, one supported element or nothing. A `with style` around an arm’s call prevents sharing. Here four calls share one `Panel` body without an extra `column` around the `if`. Press a counter and only its own count changes.

```contract
component App:
  state wide = true
  action flip:
    wide = !wide
  view:
    column:
      button "Flip" press=flip
      Panel(wide=wide)
      Panel(wide=!wide)
      Panel(wide=wide)
      Panel(wide=!wide)

component Panel(wide: bool):
  view:
    if wide:
      Counter(label="Wide")
    else:
      Counter(label="Narrow")

component Counter(label: string):
  state taps = 0
  action tap:
    taps = taps + 1
  view:
    column:
      button press=tap appearance="none":
        text `${label} ${taps}`
```

An arm can also hold one element or be empty. Calls that need their parent's placement, such as a call in a popover, can still expand separately. Run `contract check app.contract --progress` and look for `nodes`, `definitions` and `component_uses` on the line with `"ended":"lower"`.

The type check and those passes still copy `children` into each place in cases such as these:

- The places can show at the same time, as two `children` in one `column` do.
- A `for` stands between the place and the `if` or `match`.
- The root runs a `resource` or a `task` from `children`, and a `match` chooses between the places. Some `if` conditions also require separate copies, as described below.
- The app declares a `collection`.

The passes that choose which components share a body also copy `children` that contain a `resource`, a `mutation` or a `task`, or that call `localId`.

On a page with more than 8,192 elements and regions, the type check also reads calls of one component once when their arguments are equal. If the calls pass `children`, these must come from the same lines of the source and read equal values. To get that for a control that you repeat, write its `children` in a component:

```contract
component App
  state saved = false
  action save
    saved = true
  view
    column
      SaveButton(name="photo", save=save)
      SaveButton(name="photo", save=save)
      text (saved ? "Saved" : "Not saved")

component SaveButton(name: string, save: action)
  view
    Tap(label=`Save ${name}`, go=save)
      row gap=8
        text "Save"
        text name

component Tap(label: string, go: action)
  slot
  view
    button appearance="none" press=go aria-label=label
      children
```

On a large page, both calls of `SaveButton` are read once. If you write `Tap` and the row under it at two places in `App`, each is read on its own.

The type check still copies a call whose component contains an `id`, a `resource`, a `mutation`, a `task`, a `report`, a `button` without an `appearance`, an `aria-level` without a `role` or a status read of a prop such as `pending(data)`, directly, in its `children` or in a component that it calls. A `resource` that only reads `exactPage()`, `exactViewport()` or `exactTime()`, without a `when`, does not count. If a small component that you repeat loads data, load it once in the screen and pass the value.

To stop a compile before a machine or job runs out of memory, set either or both limits. Leave room below the external limit.

```sh
contract check app.contract --max-sites 400000 --json
contract build app.contract --max-memory 8GiB -o out.plan
exact build web --max-memory 8GiB
exact dev web --max-sites 400000 --max-memory 8GiB
```

Both limits are off by default. A third always applies: a value that a component receives can hold at most 4,194,304 expressions. To share them across builds, add `"compiler": {"maxSites": 400000, "maxMemory": "8GiB"}` to `app.json`. Each command-line flag overrides its own setting.

- `--max-sites` limits one expansion at a time. Use the `sites` count from `--progress`. A shared component can serve many calls with one body. A repeated `children` fill counts at each placement. The count starts over for the next expansion.
- `--max-memory` takes a positive whole number of bytes, optionally followed by `B`, `KiB`, `MiB` or `GiB`. It measures the compiler process on the machine running the build. On macOS it reads physical footprint, which can differ from the RSS in `--progress`. On Linux it reads resident memory and on Windows private bytes. Exact samples during expansion, on each selection pass and during lowering. Memory can cross the limit between samples. A reading can be unavailable, and other processes have their own memory use. Keep the external guard.

A `compile-budget` error leaves the previous plan untouched. In `exact dev`, the terminal shows the error and the last good page stays open. Save a smaller edit to try again. With `--json`, the diagnostic's `budget` gives the phase, the latest selection pass (zero before selection), the metric, observed value, limit and unit, and up to five components with the most call sites so far. If a large value caused it, `related` lists the values it was built from in order, each with its place and the number of expressions it holds. A value that grows by a fixed amount is fine. Where each holds at least twice the one before, [put the condition around the whole record](contract.md#provide-and-inject).

Use `--costs` to find out which calls share a body and how much space each component takes in the plan.

```sh
contract build app.contract --target web --costs costs.jsonl --json -o out.plan
contract check app.contract --costs costs.jsonl
exact dev web --costs costs.jsonl
```

Choose a separate file for the report. Each build replaces it, including on a save in `exact dev`. The file contains one JSON object per line. The first gives `version` 1. The compiler writes its decisions before lowering and replaces them if it selects a different plan. Until a `total` line appears, the decisions are provisional. The file leaves `--json` output alone.

Match `component` declarations to `call` sites by `id`. Both give the name, file, line and column. The counts `shared` and `copied` describe calls in the compiled bodies. One line can account for several calls if its parent is copied or has a body for each placement. A `mixed` component shares some calls and has copies elsewhere. Start with the largest copies and follow the `reason` and `blocker` on each call.

- For `single-use`, a copy avoids the cost of a separate body. For `insufficient-context-uses`, too few calls have the same placement. Leave these alone unless many copies come from a parent.
- For `literal-input`, check the named attribute and argument. For example, if all the widths are in pixels, try a `number` input and pass `width=8` in place of a string such as `width="8px"`.
- For `repeated-id` on the web, the call gives its element a literal `id` that another element also has, and an action such as `focus("search")` names an element by a literal `id`. Each of these calls keeps its own copy so that the action finds the element in its own row or page. Give each element a different `id`, or leave it out where nothing needs it. In a loop over `stack(nav)` every literal `id` counts as repeated, because two visits of one screen can be open together. An `id` from an `inject`, a `data` constant or a condition on a prop can equal any literal, so beside one each call with such an `id` or a literal one is a copy. Calls without an `id` share.
- For `tainted`, something around the call changes how its component is laid out or drawn, so the call needs its own copy. `blocker` names the nearest such element with its file and line, and its `attribute` where one causes it. An `attribute` without a line is one that the element lacks: a `list` without `listStyle="none"` and a `button` without `appearance="none"` have the look of the platform. Set it if you draw that look yourself. Otherwise leave the copy, or write the component once inside a `for` over the data. A `blocker` of kind `call` is a component that puts its `children` in such a place. Without a `blocker`, the call has no element around it in the page.
- For `forwarded-root-placement`, the view of the component is only a call, or a choice with a call in an arm, and the call stands directly in the popover or the paragraph that `blocker` names. Put a `column` or a `row` around it there.
- For `missing-a11y-template`, the element in `blocker` has `a11y-merge=true` and the compiler cannot build its label from a shared body, for example because the component has a button or state.
- For `ambiguous-use-span`, one line of the source stands in several kinds of place, such as inside and outside an `a11y-merge=true`. The most frequent kind shares, and these calls are the others.
- For `children-own-state`, the `children` of the call hold a copied component with its own state, or work such as a `mutation`. That state belongs to the place that draws it. If that component can share its body, this call can too.
- For `disallowed-view-root`, the view of the component has several nodes, or starts with one that a shared body cannot start with, such as a `for` or an `input`. `blocker` gives the first node. Put the view in one `column` or `row`. A choice shares as it is when each arm holds one element other than an `svg`, one call or nothing.
- For `has-host-or-ambient-decls`, the named declaration needs its caller's scope. Keep the declaration where it belongs. If most of the cost is in a repeated view, try putting that view in a child that takes its data as arguments.
- For `nested-dag-pruned`, follow the child in `blocker` and its own `reason`. A child may share at a direct call even when its parent must be copied. A `local-provider` can change an injected value by caller. With `provider-not-state`, the root provider cannot supply a matching state slot. If the dependency is local, try passing the value explicitly.

A call inside a copied component is looked at on its own, in each copy. Its `blocker` is then an element around the copy, which can be in another file. If the copies have different causes, `reason` and `blocker` give the most frequent one, and `causes` lists each with its number of `calls`.

Here `Panel` only forwards to `Core`. The two calls in the `column` share both bodies. The call in the `list` copies both, and the report names that `list` and its missing `listStyle` for `Panel` and for `Core`. With `list listStyle="none":` all three share.

```contract
component App:
  view:
    column:
      Panel(label="Mail"):
        text "3 new"
      Panel(label="Files"):
        text "12 files"
      list:
        Panel(label="Trash"):
          text "Empty"

component Panel(label: string):
  slot
  view:
    Core(label=label):
      children

component Core(label: string):
  slot
  view:
    row gap=8:
      text label
      children
```

In this app the `Field` in each row has the id that `find` names, so it is a copy with the reason `repeated-id`. The other two share a body.

```contract
component App:
  action find:
    focus("search")
  view:
    column:
      for panel in ["Mail", "Files"] key=panel:
        column:
          button `Find in ${panel}` press=find
          Field(label=panel, id="search")
      Field(label="Name")
      Field(label="City")

component Field(label: string, id: string = ""):
  view:
    column:
      text label
      input id=id aria-label=label
```

Each `size` line gives the nodes and bytes stored for a root, shared body or set of copies. Shared bodies count once. Their `bytes` include `call_bytes` for call records and arguments. The terminal summary can charge the same code at several uses. Here, code and arguments shared between components, pooled strings, headers and other common data go in `overhead`. So does all the code of a large app in `exact dev` for a native host, which stores repeated code once. Add the `bytes` of all `size` lines and `overhead` to get the size of the encoded plan in `total`.

Add `--progress` to see how far a build gets:

```sh
contract build app.contract --target web --dev --json -o output.plan --progress 2> progress.txt
```

`contract check` takes the flag too. The compiler writes each line to stderr as it works, so if you stop the build, the file still has the lines up to that point:

```text
EXACT_FRAMING_PROGRESS {"provisional":true,"phase":"check","unexpanded":0,"routes":257,"screens":257,"arms":2,"rss_mib":59}
EXACT_FRAMING_PROGRESS {"provisional":true,"ended":"check","ms":94,"nodes":100,"instances":10,"resources":7,"rss_mib":72}
```

- `phase` is written when a phase begins and `ended` when it ends. A `phase` without its `ended` was still running.
- `ms` is how long the phase took, and `rss_mib` is the memory of the whole process at that line, in MiB. Windows leaves out `rss_mib`. macOS starts `ps` to read it for each line, so a phase that writes several lines takes a little longer there.
- `routes` counts the rows of `routes`, and `screens` counts those that open a component. `arms` is how many copies of screens the `outlet` holds. Routes that open one screen in the same way share an arm.
- `nodes`, `instances` and `resources` are the size of the view that the compiler holds after a phase. After `check`, `children` that several branches share count once in `nodes`, and so does what equal calls share. After `lower`, every copy in the plan counts.

The phases come in this order. `inputs` and `select` run inside `admit`, and `apart` runs inside `warnings`. A phase can be missing or come more than once.

| Phase | Work |
| --- | --- |
| `load` | Reads the files. |
| `check` | Copies every component into its calls and checks the types. Branches share one copy of `children` where they can. On a large page, so do equal calls. |
| `analyze` | Checks the rules that need the whole app. |
| `evaluate` | Runs asserts and lists the pages of `pages=`. |
| `rewrite` | Changes the view for `chrome`, `a11y-merge` or a `var(--token)` that a component passes on. |
| `admit` | Decides which components share one body. |
| `inputs` | Checks the values that each call passes. |
| `select` | Leaves out the shared bodies and reuses unchanged children from the checked view. In a pass with `"places":0`, branches share one copy of `children` where they can. One with `"places":1` gives every place its own copy, for the plan. |
| `lower` | Writes the plan. |
| `warnings` | Looks for warnings in the full view. `kept` is how many nodes of the last `select` stay in memory for the compile after `prune`. It is 0 when there are more than 16,384. |
| `apart` | Copies the calls that share a warning about an argument, so that each place gets its own. |
| `prune` | Leaves out branches that a constant rules out, and compiles again. |
| `finish` | Checks the plan against `app.json` and the host and builds the source map. |
| `svg_images` | Finds bundled SVG files that images can display. The source map records each path once. |
| `typescript` | Checks and bundles `app.ts`. |
| `encode` | Writes the files. |
| `selected` | Compiles the app for one platform when that waits for the whole app. It contains the phases from `check` to `finish`. |

If `select` runs more than once, compare `retained` and `reused`. A pass with `"reused":1` keeps the previous root and checks the shared bodies again. For example, a card may now contain its status label inline while the page still calls the same card. A change to which calls the page keeps requires a fresh root.

A file extension in a text filter can bring up `svg_images` inside `finish`. This app reports `"trace":0` because it has no image to trace.

```contract
fn suffix() -> string = ".svg"

component App:
  view:
    text suffix()
```

With `"trace":1`, look for `expanded` inside `svg_images` to see how many sites the search holds. It follows image arguments and assignments, so a path can come from a button that changes a picture. The ending line gives the number of distinct `paths` found. A trace can find zero paths, for example when the image URL comes from a server.

To include the web publisher, run this in the app directory.

```sh
EXACT_FRAMING_CENSUS=progress exact dev web --once --no-interactive 2> progress.txt
grep '"boundary":"web_publish"' progress.txt
```

If a constant removes a branch, the publisher first checks the full plan for errors. Those `web_prepare` lines have `"check_only":1`. To see the memory of both steps, run this.

```sh
grep -E '"phase":"web_prepare"|"ended":"web_views"' progress.txt
```

On a large site, you can start fixing errors while the check runs. In a terminal, `exact check web` shows the number found so far and the latest error. Use `--progress` to keep a record on standard error, even with `--json`.

```sh
exact check web --progress 2> progress.txt
grep -E '"finding"|"web_recheck"' progress.txt
grep '"web_views"' progress.txt
```

The first pair of `web_views` lines measures the release projection. If it passes, the check also tries the development build. Compare `views` and `ms` on the ending lines. For memory, compare `rss_mib` at entry and exit. If `peak_rss_mib` is already high at entry, look earlier in the log for the first phase that reached that peak.

Each `finding` gives the error ID and message. Look for `file` and `line` when the error has a source location. A page error also names the first `page` that reported it. A width the publisher cannot compute can appear before it checks any page. The `exact dev web` command above writes the same records when you set `EXACT_FRAMING_CENSUS=progress`.

One run names the mistakes of every page, whatever `--jobs` is, and every missing image. Each page is checked even if an earlier one has an error. An error that stops a page hides the later errors of that page until you fix it.

These errors are provisional. A second check can clear an error that depends on state inside a constant condition such as `if true`, for example a colour that reads the first item of a list in state. The `web_recheck` phase starts with the pages that had errors and stops if one still fails. When the second check passes, the terminal clears the notice and the ending record has `"cleared":1`. Use the command's final result to tell whether the app passed.

In most apps the check keeps no pages, so `bytes` on its `web_views` line is small however many pages there are. The publisher counts the bytes of the documents at this step. A script shared by several routes can still be waiting to be split into modules, outside those documents. The check keeps its pages if the app uses server-driven screens. In a release it also keeps them if the build splits a page or a client shell into regions or modules, or if a page can start its script at the first input. The `web_publish` line follows that check, after the build releases the full plan and its source locations. Here `nodes` counts the final plan and `kept` counts the view nodes in parsed files saved for the next edit, at most 16,384.

`rss_mib` includes pages that the compiler has freed but the allocator still holds. A phase can start with a high reading and need little of that memory. For plans over 16,384 nodes, `exact check web` and the build ask the allocator on macOS and Linux with glibc to return unused pages before the publisher starts work. To see when the process sets a new high, follow `peak_rss_mib`.

```sh
EXACT_FRAMING_CENSUS=progress exact check web 2> progress.txt
grep -E '"(phase|ended)":' progress.txt | grep -oE '"(phase|ended)":"[a-z_]+"|"peak_rss_mib":[0-9]+' | paste - -
```

Each row has the start or the end of a phase and the peak so far. If the peak is the same at both ends of `apart`, an earlier phase set it.

Compare `live_bytes` with `footprint_bytes` on that line. The first counts memory the allocator still has in use across the process. The second is the physical footprint on macOS, or the process's share of resident and swapped pages on Linux. A large gap can include freed space on pages that still hold live data. These fields appear only where the host supplies both measurements. If memory grows after this line, look at `web_prepare`, `web_views`, `web_regions`, `web_documents` and `web_assets` to see which step is running.

A line with `components` and `fills` tells what multiplies. For four `Frame`s around each other that each draw `children` in two branches, `check` writes this:

```text
EXACT_FRAMING_PROGRESS {"provisional":true,"expanded":"App","sites":78,"held":15,"instances":32,"components":[{"name":"Counter","instances":16},{"name":"Frame","instances":15}],"fills":[{"source_id":0,"line":9,"col":15,"copies":15},{"source_id":0,"line":8,"col":13,"copies":7},{"source_id":0,"line":7,"col":11,"copies":3},{"source_id":0,"line":6,"col":9,"copies":1}],"rss_mib":57}
```

`sites` counts the places on the page and `held` those with nodes of their own. `components` has the components with the most places, and `fills` the lines that were drawn most often. If `sites` is far more than your source has, later phases can need that many copies. A line with `site_product`, before `check`, names the nested calls that multiply.

When `held` is much smaller than `sites`, several branches share the same content. The compiler checks its types once where the names and types in scope agree. It also checks each shared style input once. A plan can still grow with `sites` because each branch can mount its own state and actions. Compare `nodes` after `check` and after `lower` to see the difference.

When `held` is close to `sites`, most places already need their own nodes. Compare `rss_mib` at the end of `check`, `select` and `lower`. The same children can count toward `nodes` in both `check` and `select` while taking space only once. For example, if one row gets a merged label, the text in a sibling row can still use the checked nodes.

When only the padding changes and the content should keep its state, put the condition on the column. This keeps one place for the button in the plan.

```contract
component App:
  state wide = false
  action toggle:
    wide = !wide
  view:
    Frame(wide=wide):
      button press=toggle:
        text "Change padding"

component Frame(wide: bool):
  slot
  view:
    column padding=(wide ? 24 : 12):
      children
```

When each call chooses a layout, you can keep a separate class for each look. Here the first pass expands the Help link once, under `Small`. The compiler still checks the other classes at the lines where you wrote them. On the progress line, `sites` counts the link in every arm and `held` counts it once.

```contract
style Small:
  padding=4
style Wide:
  padding=12
style Standard:
  padding=8

component App:
  view:
    column:
      Tabs(variant="scrollable", compact=true):
        link href="/help":
          text "Help"

component Tabs(variant: string, compact: bool):
  slot
  view:
    if variant == "scrollable" && compact:
      view class=Small:
        children
    elif variant == "scrollable":
      view class=Wide:
        children
    else:
      view class=Standard:
        children
```

When the two controls do different jobs, let each call say which one it needs. Here the first call draws a button and the second draws a link. Even in an app with `routes`, the first pass can expand each label once and still check the link’s destination.

```contract
component App:
  state count = 0
  action tap:
    count = count + 1
  view:
    column:
      text count.toString()
      Control(href=none, onPress=tap):
        text "Add one"
      Control(href=some("/help"), onPress=tap):
        text "Help"

component Control(href: string?, onPress: action()):
  slot
  view:
    if href != none:
      link href=(href ?? "/"):
        children
    else:
      button press=onPress:
        children
```

The label can also be a component, with parameters or state of its own. Its view is expanded once for each call of `Control`, even when a third component forwards `children` to it:

```contract
component App:
  state count = 0
  action tap:
    count = count + 1
  view:
    column:
      text count.toString()
      Toolbar(mode="icon"):
        button press=tap:
          Label(name="Add one")

component Toolbar(mode: string):
  slot
  view:
    Look(mode=mode):
      children

component Look(mode: string):
  slot
  view:
    if mode == "text":
      row gap=4:
        children
    elif mode == "icon":
      row gap=8:
        children
    else:
      column gap=12:
        children

component Label(name: string):
  view:
    text name
```

The label can also load data, send a `mutation`, run a `task` or call `localId`. The type check expands this badge once for both arms, and the app still makes a request for the arm that shows:

```contract
type Inbox = {
  unread: number,
}
source inbox(name: string) -> Inbox:
  url "https://example.com/inbox/{name}"

component App:
  view:
    column:
      Frame(compact=true):
        Badge(name="home")

component Frame(compact: bool):
  slot
  view:
    if compact:
      row gap=4:
        children
    else:
      column gap=12:
        children

component Badge(name: string):
  resource inbox = inbox(name) as shape Inbox
  view:
    text `${inbox.unread} unread`
```

When the root runs a `resource` or a `task` for a child, it needs to know which arm is showing. The type check can share the child if the `if` conditions around both places read the same names and call no functions. The later place must also repeat each `==` or `!=` comparison between names at the first place. A `match` requires a separate check in each arm. These restrictions do not apply to a task that runs in its own component instance, such as a timer in a keyed row.

A label that contains another such wrapper is expanded once for the arms with a box and once for those with a link or a button, because the inner wrapper follows different rules in each.

When each arm of an `if` draws the unnamed slot once with `children`, look for `branches` on the line with `fills`. It lists the branches that still make the most copies. Each entry names the wrapper, points to its `if` and counts its `callers`. A call inside a repeated fill counts once at each place the fill appears, even when those places share nodes. The `settled` count tells you how many calls supply values that decide the condition. The `kept` count tells you how many can show either arm as the app runs or still needed a copy for each arm in this pass. A call can count in both groups. A branch with zero `kept` drops out of the list. If callers already know which control they need, two components with one `children` each can save those copies. Keep the branch when the control needs to change at runtime.

For other constant branches, the compiler checks both arms first. At `prune` it releases the full view and action bodies before expanding the chosen arm. A second `lower` after `prune` builds the smaller candidate. An error in the other arm still stops the build.

A build for one platform compiles the app twice if the app has conditions on `exactPage().platform`: the whole app, and the app for that platform. The two run at the same time while the view is small, and the lines of the second then have `"program":"selected"`. When the view has more than 16,384 nodes, with `children` counted in every branch that draws them, the second waits until the first has given its memory back. It also waits under `--max-sites`, `--max-memory` or their `app.json` settings. The `nodes` after `check` can be far fewer, because they count such `children` once. Its lines then stand between the `phase` and the `ended` of `selected`.
