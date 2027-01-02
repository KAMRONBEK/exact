# Develop and build for Linux

The Linux host is an alpha. It shows an app in a window on Wayland or X11, for Linux on x86-64 only. Check an app for Linux on any computer, then run and build it on Linux.

## Check an app for Linux

`exact check linux` works on any computer and reports what the alpha cannot show:

```sh
exact check linux
```

For example, `input type="radio"` produces this message.

```text
unsupported Linux control type
```

For one choice among several, use a [`select`](../controls.md#switches-pickers-and-radio-buttons). An [`:active` look](../styles.md#states) can set `background-color`, `opacity` and `scale`. Linux refuses `color` and `cursor` there.

- Linux draws solid borders. The style of a border can change between `solid` and `none`, also in a shorthand such as `border=(on ? "1px solid red" : "2px solid blue")`. Compute the width and the colour freely.
- The mouse pointer is the desktop's own. `cursor` can be `auto`, `default` or `pointer`, and none of them changes it. A button keeps the arrow.
- In an app without a split route, `navigationSplit` can only be `"none"`.

The presenters below support text fields, buttons, progress bars, selects, checkboxes, switches, sliders and date, time, color and file inputs. See [forms and events](../interactions.md) for examples.

In a `textarea` with `markup="markdown"`, the marks that begin a block, such as `#`, `>` and `- [ ]`, stay visible in gray, and so do code fences. The marks inside a line, such as `**`, show only while the caret or the selection is in that paragraph.

## Install the tools

On Linux x86-64, install a C compiler, `pkg-config` and the GTK 4.14 or later development files. On Ubuntu 24.04, run the following command.

```sh
sudo apt install build-essential pkg-config libgtk-4-dev
```

Follow [Install Exact](../start.md#install-exact). The `exact` command looks beside itself for programs called presenters, which show the app. Install the core presenters from the clone.

```sh
cargo install --locked --profile linux --path host/linux --features local,sends,commands,script-http,wayland-desktop --bins
```

The `linux` profile keeps the presenters small, and compiles for speed what a page waits for while it opens. The `wayland-desktop` feature lets a [plain app draw its own window](#run-and-build-the-app) and adds about 2 MB to every app you build. Leave it out if your apps open in GTK windows.

`exact setup` then reports `linux ready`. Until then it reports `linux unavailable` and names the presenter it is missing, such as `exact-linux-desktop`. On a computer other than Linux x86-64, it reports that Linux builds need one.

Some apps need more presenters. Add a feature for each of these that your apps have:

| Your app has | Feature |
| --- | --- |
| [A collection](../data.md) | `origin` |
| [An account](../sign-in.md) | `account`, which needs `libsecret-1-dev` |
| A document store | `documents` |
| Live activities | `activities`, or `activity-queries` with queries in Rust |
| Server regions | `region-provider` |

This command installs the presenters for collections and accounts beside the core ones:

```sh
cargo install --locked --profile linux --path host/linux --features local,sends,commands,script-http,origin,account,wayland-desktop --bins
```

`exact dev linux` and `exact build linux` name the presenter that is missing, or the feature that an installed one lacks.

An app whose TypeScript [shares state across calls](../typescript.md#keep-a-client-on-linux) with `dataActor` needs a presenter that you install by itself, and another one if it has a collection, a document store or signed updates.

An app with [compiled app code](../compiled-app-code.md) uses an installed presenter unless it uses host services (timers, life, secrets, files, or background work), native modules or packages that run Rust on Linux (such as `local/<slug>`, `@exact/clipboard`, or `@exact/notifications`), `host.linux.drawing`, signed updates, `dataActor`, collections, accounts, documents, live activities, Rust query crates, optional window parts, or `"renderer": "uniform"` (in which case `exact build linux` compiles its window directly). Install the compiled-code presenters from the clone:

```sh
cargo install --locked --profile linux --path host/linux --features desktop-app-code,desktop-app-code-http,desktop-script-app-code,desktop-script-app-code-http --bin exact-linux-app-code --bin exact-linux-app-code-http --bin exact-linux-script-app-code --bin exact-linux-script-app-code-http
```

An app with [`"renderer": "uniform"`](../../../@main/contract/reference/APP-JSON.md#draw-the-app-with-exacts-renderer) uses no presenter. Each build compiles the app's window with the parts that the app needs, so skip the installs of presenters on this page. Install the development files that they name, such as those of GStreamer for a video.

Such an app can also use styles that `exact check linux` refuses in other apps, on boxes, texts, pictures and buttons: `dashed` and `dotted` borders, `box-shadow`, [`text-shadow`, `-webkit-text-stroke` and `drop-shadow()`](../styles.md#cast-a-shadow-from-text-or-artwork), [`blur()`](../styles.md#blur-a-picture) and, on boxes, [gradients](../styles.md#layer-gradients-behind-a-container). GTK draws text fields and other form controls, which refuse them.

An app with [translations](../contract.md#translated-text), `exactTime()` or a countdown needs these two presenters.

```sh
cargo install --locked --profile linux --path host/linux --features commands,wall-clock --bin exact-linux-timed-facts --bin exact-linux-timed-commands
```

If it also makes requests or has sample rows, it needs core presenters with the `wall-clock` feature. Install them again with it:

```sh
cargo install --locked --profile linux --path host/linux --features local,sends,commands,script-http,wall-clock,wayland-desktop --bins
```

Requests and sample rows do not work beside `exactDelivery()` on Linux. An app that reads `exactDelivery()` together with [`exactPage()`](../../../@main/modules/BUILTINS.md), or that has a status item, needs `exact-linux-timed-commands` too.

An app with [drag and drop](../interactions.md#drag-and-drop) needs presenters with the `transfers` feature. An app with `dataActor` adds it to [its own presenter](../typescript.md#keep-a-client-on-linux). For the others, install the core presenters again with it:

```sh
cargo install --locked --profile linux --path host/linux --features local,sends,commands,script-http,transfers,wayland-desktop --bins
```

An app that reads [`orientationType` or `orientationAngle`](../../../@main/modules/BUILTINS.md) needs presenters with the `orientation` feature, which adds up to 170 KB to every app you build. Install the core presenters again with it:

```sh
cargo install --locked --profile linux --path host/linux --features local,sends,commands,script-http,orientation,wayland-desktop --bins
```

An app with [pull to refresh](../interactions.md#pull-to-refresh) needs presenters with the `gtk-refresh` feature. Install the core presenters again with it:

```sh
cargo install --locked --profile linux --path host/linux --features local,sends,commands,script-http,gtk-refresh,wayland-desktop --bins
```

An app that [opens a popover from an action](#open-a-panel-from-an-action), hears `toggle` on one or uses `popovertargetaction="show"` or `"toggle"` needs presenters with the `popover-commands` feature. Install the core presenters again with it:

```sh
cargo install --locked --profile linux --path host/linux --features local,sends,commands,script-http,popover-commands,wayland-desktop --bins
```

An app that [follows a declared stream](../../../@main/web/DATA.md#follow-a-declared-stream) needs presenters with the `event-streams` feature. For a [WebSocket](../../../@main/contract/reference/docs/recipes/socket-ticket.md), write `socket-streams` in its place, which reads both. Install the core presenters again with it:

```sh
cargo install --locked --profile linux --path host/linux --features local,sends,commands,script-http,event-streams,wayland-desktop --bins
```

The feature enlarges every app you build. Leave it out if none of your apps declares a stream. For an app with an account, add `account` to the features. Its stream can [send the sign-in credential](../../../@main/web/DATA.md#follow-a-declared-stream).

An app with an `app.ts` also needs the [TypeScript tools](../start.md#typescript-tools).

## Run and build the app

```sh
exact dev linux
exact build linux
```

`exact dev linux` opens the app and restarts it after each valid change. `exact build linux` writes the app to `target/exact-linux/build/` under the current directory and prints the command that runs it: an executable named `app`, with the app's `app.exact` beside it.

Add `--release` to also write a Debian package, `<app.id>_<version>_amd64.deb`, with `libgtk-4-1` 4.14 or later and `libc6` 2.39 or later as its base dependencies (optional features such as symbols, camera, accounts, Vulkan or updates add extra packages). Pass `--version` with a dotted numeric version to set the `.deb` version; `--build-number` also needs `--release` and is only accepted when the app reads `exactDelivery.buildNumber`.

On Wayland, an app built with the `wayland-desktop` presenters draws its own window when it uses only boxes, text, pictures, vertical scrolling, plain text fields and buttons that set `appearance` to `none`. This keeps long lists and window resizing smooth. Every other app, and any app on X11 or in `exact dev linux`, opens in a GTK window.

An app also opens in GTK if it has a field without a background color, a button without `appearance="none"`, a `symbol:` picture outside a paragraph, an `:active` look or `-exact-press-opacity`. A `:hover` or `:focus-visible` look does the same, unless it sets only `box-shadow` or `outline`. To compare the two windows, start a built app with `EXACT_WAYLAND=gtk`, which always uses GTK.

A built or installed app keeps its data, including root state declared with `persist`, in `exact/apps/<app.id>` under `$XDG_DATA_HOME` (or `$HOME/.local/share` when that is unset), and `exact dev linux` keeps a separate directory at `exact/dev/<app.id>`.

To [save a small value](../data.md#save-a-small-value) with `persist`, set `app.id` in `app.json`. If the window title warns that settings won’t be saved, use the first copy you opened. If only one copy is open, check the error in the terminal. Set `XDG_DATA_HOME` or `HOME` to an absolute path and make sure the app can open its private settings directory.

Collections, canvas drawers, game trials and signed updates use separate runners that start with the declared value on each launch. With a collection, a language chosen with [`setLocale`](../contract.md#translated-text) lasts for the session. Canvas drawers, game trials and signed updates refuse that command.

An app with [a canvas that its own Rust and shaders draw](../../../../contract/reference/docs/recipes/gpu-module.md#build-for-linux) needs presenters with the `surfaces` feature. `exact build linux` then writes `surface.so` beside `app`; keep the two together. The same feature shows [a game of your own](../../../@main/game/GUIDE.md#in-an-app-on-linux), which you name under `worlds` in `app.json`. If the page [loads models into that game](../../../@main/game/guide/SPATIAL.md#load-an-upload-into-a-running-renderer), install the presenters with `surface-models` in place of `surfaces`.

## Play short sounds

An app plays its [declared sounds](../contract-grammar.md#theme-font-sound-and-other-resources) in a window. With `at=`, two sounds keep their distance to the sample:

```contract
sound "assets/kick.wav"
sound "assets/snare.wav"

component App:
  action hit:
    playSound("assets/kick.wav", group="drums")
  action bar:
    playSound("assets/kick.wav", at=performanceNow() + 100)
    playSound("assets/snare.wav", at=performanceNow() + 600)
  view:
    column padding=16 gap=12:
      button "Kick" press=hit
      button "One bar" press=bar
```

The app needs presenters with the `sounds` feature, which need the development files of GStreamer. Install the core presenters again with it:

```sh
sudo apt install libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev
cargo install --locked --profile linux --path host/linux --features local,sends,commands,script-http,sounds,wayland-desktop --bins
```

Every app that you build with these presenters then needs the GStreamer libraries, also one without a sound, and its `.deb` installs them.

If your apps also play videos, name both `sounds` and `videos`. For an app with [a collection](../data.md) or an account, add the features that [a video needs](#play-a-video) there.

- To hear an app from `exact dev linux` or `exact build linux`, install `gstreamer1.0-plugins-base` and `gstreamer1.0-plugins-good`. The `.deb` of an app with a sound installs them too. `exact build linux` copies the sounds beside `app`, so keep them together.
- The output holds 40 ms of sound, so a press is heard a little more than 40 ms after it. To play on a beat, set `at` further ahead than that.
- The first sound opens the output, which closes 5 seconds after the last one. Without an output the sound is lost, and the next press looks for one again.
- In an app with an account, signing in, signing out and locking end every sound.
- An app with [signed updates](#signed-updates), a game or a drawing of its own Rust plays no declared sounds, and `exact check linux` refuses them there.

## Play a video

A window plays the `.mp4`, `.m4v`, `.mov` and `.webm` files of the app, [streams and files from the web](#play-a-stream), and [the addresses in a feed](#play-a-feed). This one keeps two moves of a character in one file. Press Wave, and the wave starts on the frame after the last one of the waiting move:

```contract
component App:
  state from = 0
  state to = 2.5
  state repeats = true
  action idle:
    from = 0
    to = 2.5
    repeats = true
  action wave:
    from = 2.5
    to = 5
    repeats = false
  view:
    column:
      video "assets/character.mp4" muted=true autoplay=true startTime=from endTime=to loop=repeats ended=idle width=240 height=320
      button "Wave" press=wave
```

[Play video and audio](../../../@main/modules/BUILTINS.md#play-video-and-audio) explains the parts of a file. On Linux:

- Write `src` as a file below `assets/`, an `https` address, or a choice of these. For tests, `http://127.0.0.1` and `http://[::1]` work too. `exact build linux` copies the files beside `app`, so keep them together.
- `playbackRate` goes from 0.25 to 4, and the sound keeps its pitch. `poster` takes what the `src` of an `image` takes, except a `symbol:`.
- `exact check linux` refuses `ratechange` and every `controls` value except the literal `false`. Put Play, Pause and the speed on buttons that change `paused` and `playbackRate`.
- A video hears `play`, `playing`, `pause`, `ended`, `error`, `timeupdate` and `durationchange`. `fastSeek` and `currentTime` move it.
- An app with a game or a drawing of its own Rust plays no video.
- [`-exact-video-cuts`](#preview-a-list-of-cuts) joins several parts of one file.

The app needs presenters with the `videos` feature, which need the development files of GStreamer. Install the core presenters again with it:

```sh
sudo apt install libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev
cargo install --locked --profile linux --path host/linux --features local,sends,commands,script-http,videos,wayland-desktop --bins
```

For an app with [a collection](../data.md), add `origin` to the features, and for one with an account add `account`. For an app with live activities add `activities`, or `activity-queries` if it also has queries in Rust. For one with server regions add `region-provider`. An app with [signed updates](#signed-updates) opens in the update presenter, which needs `videos` too. This app keeps a row for each wave, and the video plays on while the row is saved:

```contract
type Move = { id: string, name: string }
collection moves: Move key id origin:
  order (id)

component App:
  state from = 0
  state to = 2.5
  state repeats = true
  action idle:
    from = 0
    to = 2.5
    repeats = true
  action wave:
    from = 2.5
    to = 5
    repeats = false
    write moves.add(Move(name="Wave"))
  view:
    column:
      video "assets/character.mp4" muted=true autoplay=true startTime=from endTime=to loop=repeats ended=idle width=240 height=320
      button "Wave" press=wave
      list virtualized=true height=200 estimated-item-height=24:
        for move in moves:
          text move.name height=24
```

An app with native modules or `copyText` needs no other presenter. `exact build linux` compiles its window, and adds the video player only if the app has a video. The computer that builds such an app needs the development files above.

Every app that you build with presenters that have `videos` needs the GStreamer libraries, and its `.deb` installs them. The `.deb` of an app with a video also installs what plays H.264 and VP9. `exact build linux --release --plan` does not run the presenters, so its `debian_depends` leaves out the libraries that only they link. The result of the build itself has the whole list. To run the app in another way, install these packages:

```sh
sudo apt install gstreamer1.0-plugins-base gstreamer1.0-plugins-good gstreamer1.0-libav
```

Without `gstreamer1.0-libav`, GStreamer can choose OpenH264, which leaves out the last frame of a part. `ended` then comes half a second late.

### Preview a list of cuts

`-exact-video-cuts` plays several parts of one file as if they were one film, with no gap in the picture or the sound. This preview plays seconds 1–5 and 7–10. Trim shortens the second cut, and the new preview goes on close to where the old one was:

```contract
component App:
  state cuts = "1:5,7:10"
  state at = 0
  state from = 0
  action tick(second: number):
    at = second
  action trim:
    from = at
    cuts = "1:5,7:9"
  view:
    column:
      video "assets/character.mp4" -exact-video-cuts=cuts currentTime=from autoplay=true timeupdate=tick width=320 height=180
      button "Trim" press=trim
      text `${at} s`
```

[Play video and audio](../../../@main/modules/BUILTINS.md#play-video-and-audio) has the rules for a list. On Linux the video must be a file of the app, written as a literal `src` or a choice of literals. `exact check linux` refuses a web address or a file named by data.

### Play a stream

Give the video an `https` address. An HLS stream starts at the rendition that its playlist lists first. To start at the sharpest one that fits the box, add `-exact-video-start="best"`:

```contract
component App:
  view:
    video "https://example.com/clip/master.m3u8" -exact-video-start="best" autoplay=true muted=true loop=true width=640 height=360 object-fit="contain"
```

After the start, the player measures the connection and can switch to another rendition. With or without the attribute, it goes no higher than the smallest rendition that fills the box in screen pixels, because a larger one looks no sharper there. With `object-fit="none"` there is no limit, because each rendition shows at its own size. The limit follows the box, so it rises when the video grows with a window that fills the screen.

The next video with `-exact-video-start="best"` in the same window starts at the largest rendition that both fits its box and needs at most 80% of the best rate of the last four segments, if they came in the last 30 seconds. After a transfer at 2 Mbit/s, a playlist with 360p at 0.9 Mbit/s and 1080p at 6 Mbit/s starts at 360p, also in a large box. The player uses `AVERAGE-BANDWIDTH` if the playlist has it, and `BANDWIDTH` otherwise. It measures a segment when another one follows, so a stream of a single segment tells the next video nothing.

If the data runs out, the picture stops until more has come, and `playing` runs again. A repeat or a new part of a web video loads that part first, so the picture can rest for a moment there and `playing` runs each time.

The `.deb` of such an app also installs `gstreamer1.0-plugins-bad`, which reads the segments of most streams. To run the app in another way, install that package too.

### Play a feed

An address can also come from data. It must be on a server that the app reads with a `fetch` or a `source`, as the address of a picture from data must. This app plays a clip after a click and offers double speed:

```contract
type Clip = { id: string, title: string, url: string, cover: string }

source feed() -> Clip[]:
  url "https://example.com/feed.json"

component App:
  state current = ""
  state speed = 1
  resource clips = feed()
  action play(id: string):
    current = id
  action stop:
    current = ""
  action faster:
    speed = speed == 1 ? 2 : 1
  view:
    column:
      button `Speed ${speed}×` press=faster
      list virtualized=true height=600 estimated-item-height=240:
        for clip in clips key=clip.id:
          column height=240:
            video clip.url poster=clip.cover -exact-video-start="best" paused=(current != clip.id) playbackRate=speed ended=stop width=320 height=180 object-fit="cover"
            button clip.title press=play(clip.id)
```

The poster shows until the clip plays or moves, and stays if the clip cannot play. A row that leaves the list stops its player. If the row returns, its clip starts again.

For an address on another server, the window shows the poster, runs the action of `error`, and prints the address. If your clips are on a server of their own, such as a CDN, the app also has to read something there with a `resource`. A `source` that nothing reads does not count. The rule covers the address in the data. A redirect or a playlist can lead to other servers.

## Open a panel from a button

A popover without `role="menu"` is a panel. It can hold fields, lists, pictures and buttons. Here **Choose** opens one beside the whole start date row:

```contract
component App:
  state date = "none"
  state note = ""
  action pick(day: string):
    date = day
  view:
    column padding=16 gap=12 align-items="flex-start":
      row anchor-name="--field" gap=8 align-items="center":
        text `Start date: ${date}`
        button "Choose" popovertarget="calendar" testId="choose"
      column id="calendar" popover="auto" role="dialog" aria-label="Pick a date" position-anchor="--field" width=240 gap=8 padding=12:
        input bind=note autofocus=true aria-label="Note" placeholder="Note"
        scroll height=120:
          column gap=4:
            for day in ["1 October", "2 October", "3 October", "4 October"] key=day:
              button day press=pick(day) popovertarget="calendar" popovertargetaction="hide" flex-shrink=0 testId=day
        button "Done" popovertarget="calendar" popovertargetaction="hide"
```

The panel stands below the box that `position-anchor` names, or below the button if you leave that out. Set `position-area`, such as `"right span-bottom"`, for another side. A panel without room on its side flips to the opposite one. It follows its anchor as the page scrolls, and closes once the anchor is out of view.

| `popover` | What closes the panel |
| --- | --- |
| `auto` | Escape, a press outside, a button that names it, or another `auto` panel |
| `manual` | A button that names it |

[Any button that names the panel](../interactions.md#popovers) closes it, also when another button or an action opened it. A button with `popovertargetaction="show"` leaves it open.

A panel, a menu or a [context menu](../interactions.md#a-menu-on-selectable-text) can open from inside a panel, and Escape closes the last one that opened. Tab goes from the button into the panel, and then on through the page. A field with `autofocus=true` takes the focus as the panel opens. If the focus is in the panel when it closes, it returns to the button. A panel in a `dialog` closes with the dialog.

Without a background of its own, the panel has the light or dark one of the desktop. Give it a `role` such as `"dialog"` and an `aria-label` for screen readers.

- Give the panel an `id`, and write `popover` and `role` as literals.
- An app with live activities, server regions or a game has no panels. Neither has one with [signed updates](#signed-updates), unless it also has `dataActor` or [compiled app code](../compiled-app-code.md) such as `app.rs`.
- An app with [live Rust queries](../rust-data.md#live-queries) needs presenters that you install with the `context-menus` Cargo feature.

### Open a panel from an action

Call `showPopover` with the `id` of the panel. `source` is the `id` of the element to open it beside, which can be a button, a text or a box. Here **Next** opens one panel beside each step in turn, and the page hears when it closes:

```contract
component App:
  state place = "inbox"
  state touring = false
  action next:
    let after = place == "inbox" ? "search" : place == "search" ? "archive" : "inbox"
    let to = touring ? after : place
    place = to
    showPopover("tour", source=to)
  action stop:
    hidePopover("tour")
  action told(e: ToggleEvent):
    touring = e.newState == "open"
  view:
    column padding=16 gap=12 align-items="flex-start":
      button (touring ? "Next" : "Start") press=next testId="next"
      row gap=16:
        for name in ["inbox", "search", "archive"] key=name:
          text name id=name
      column id="tour" popover="manual" toggle=told padding=12 gap=8 testId="tour":
        text `This is ${place}` testId="here"
        button "Stop" press=stop testId="stop"
```

- `showPopover` on an open panel moves it to the new source. `hidePopover` closes it, and `togglePopover` opens or closes it.
- Without `source`, the panel stands in the middle of the window. A `position-anchor` on the panel comes before both.
- The panel closes when its source is out of view. To open one beside something further down, call `scrollIntoView` for the source first, in the same action.
- `toggle` runs when a panel or a menu opens and when it closes, also after Escape or a press outside. It does not run when the panel moves.
- If the focus is in the panel when it closes, it returns to what had it before the panel opened.
- `popovertargetaction="show"` on a button opens the panel and leaves an open one alone. `"toggle"` is the same as no `popovertargetaction`.
- A row of a [collection](../data.md) can be the source. The panel stays beside the row when other rows arrive, and closes when the row leaves the list or scrolls out of view.
- `sourceRect` and the text offsets do not work on Linux.

Install [presenters with the `popover-commands` feature](#install-the-tools) for such an app. For one with a collection, add `origin` to the features. `exact dev` and `exact build` name the feature if it is missing.

## Put an icon in the panel

Write `-exact-menu="status"` on a button to show it as an icon in the desktop's panel instead of in the page:

```contract
component App:
  state muted = false
  action show:
    focus()
  action done:
    hideWindow()
  action mute:
    muted = !muted
  view:
    column:
      button -exact-menu="status" aria-label="Utility" title="Utility is running" popovertarget="tools" press=show:
        image "symbol:star"
      column id="tools" popover="auto" role="menu":
        button press=mute popovertarget="tools" popovertargetaction="hide" aria-checked=muted:
          text "Mute"
        hr
        button press=show popovertarget="tools" popovertargetaction="hide":
          text "Open"
      button press=done:
        text "Done"
```

A click on the icon runs `press`. A right click opens the menu that `popovertarget` names, and so does a click when the button has no `press`. The menu holds buttons and `hr` lines, and shows `disabled` and `aria-checked`. Its last row, **Quit**, ends the app. To write your own, leave it out with `-exact-menu-remove="status-quit"` on the root view and add a button that calls `close()`. It closes the window that has the icon, and the app ends when its last window closes. The panel decides how a click opens the menu and whether it shows the `title` as a tooltip.

The icon is the button's first `image` or `svg`. A symbol such as `star-fill`, `search` or `settings` comes from the desktop's icon theme. Other symbols and an `svg` with `currentColor` are black on a light desktop, and white on a dark one and on GNOME.

While a panel shows the icon, closing the window hides it and `hideWindow()` works. KDE Plasma, Cinnamon and Xfce show such icons, and Ubuntu's GNOME does too. GNOME on other systems needs the [AppIndicator extension](https://extensions.gnome.org/extension/615/appindicator-support/). On a desktop that shows no icon, closing the window ends the app, `hideWindow()` leaves the window open and prints the reason in the terminal, and the rest of the app works. If the panel stops while the window is hidden, the window comes back. Keep the menu's actions in the page as well, because some people never see the icon.

A person who opens the app again gets the window that is already open, also when it is hidden. The new process then ends. If the app is already running, a launch with `--url` is refused. This holds for each built executable by itself, and not in `exact dev linux`.

To show that something waits, call [`setAppBadge`](../../../@main/modules/PACKAGES.md#show-a-number-on-the-apps-icon). The panel then marks the icon with the number until you call `clearAppBadge()`.

The item belongs to the window that the launch opens, and only that window can hide. In an app with an account, the icon changes to that of the next screen when a person signs in or out or the account locks, and a hidden window shows itself then. An app with a Rust drawing, live activities, server regions or a game cannot have a status item on Linux. Neither can one with signed updates, unless it also has `dataActor` or compiled app code.

An app with a status item needs presenters with the `tray` feature. Install the core presenters again with it:

```sh
cargo install --locked --profile linux --path host/linux --features local,sends,commands,script-http,tray,wayland-desktop --bins
```

For an app with a collection, add `origin` to the features, and for one with an account add `account`. For an app with [live Rust queries](../rust-data.md#live-queries), install `exact-linux-query-commands` with it. An app with Rust packages needs no other presenter, because `exact build` compiles its window and links the item.

It adds about 85 KB to every app you build that opens a window with commands. Leave it out if none of your apps has a status item.

## Open at login

Run `exact module install login-item` in the app directory. This app offers the setting in the menu of its panel icon:

```contract
use loginItem, setLoginItem, openLoginItemSettings, LoginItem from "@exact/login-item"

component App:
  resource login = loginItem() as shape LoginItem
  mutation saved as shape LoginItem
  mutation opened as shape bool
  action show:
    focus()
  action toggle:
    send saved = setLoginItem(enabled=!login.enabled)
  action settings:
    send opened = openLoginItemSettings()
  view:
    column:
      button -exact-menu="status" aria-label="Utility" title="Utility is running" popovertarget="tools" press=show:
        image "symbol:star"
      column id="tools" popover="auto" role="menu":
        if current(login):
          button press=toggle popovertarget="tools" popovertargetaction="hide" aria-checked=login.enabled:
            text "Open at login"
      if current(login) && login.launchedAtLogin:
        text "Started with your session"
      if failed(saved):
        button "Startup settings" press=settings
```

`setLoginItem` needs a press, in the window or in the menu of the icon. It writes `autostart/<app id>.desktop` in `$XDG_CONFIG_HOME`, which is `.config` in the home folder by default. This [XDG Autostart](https://specifications.freedesktop.org/autostart-spec/latest/) entry starts the executable that is running. `login.enabled` follows the file, so it also changes when the person turns the app off in the desktop's settings.

- `login.launchedAtLogin` stays true for as long as an app that the login started runs.
- After the app is removed, the desktop skips its entry. If you move the executable, turn the setting on again.
- If another copy of the app with the same id opens at login, the stream and `setLoginItem` fail. Turn the setting off in that copy first.
- `openLoginItemSettings()` opens the list of startup apps on GNOME, KDE Plasma, Cinnamon, MATE and Xfce. It fails if the desktop has no such program, for example on a GNOME without Tweaks.
- In a Flatpak, `setLoginItem` asks the [Background portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Background.html). It fails if the portal refuses. The sandbox hides the desktop's own settings, so `login.enabled` then shows what the app set last.

At login, an app with an [icon in the panel](#put-an-icon-in-the-panel) starts without its window. A click on the icon opens it if `press` calls `focus()`, as in the example, and so does opening the app again. Until then, state and timers go on, and `exactPage()` reads `visibilityState` as `"hidden"`. The window opens by itself in two cases:

- The first frame has no icon. Do not put the button in an `if` that waits for data.
- No panel shows the icon within 10 seconds, for example on a GNOME without the extension.

An app without an icon opens its window at login.

An app with a [collection](../data.md) offers the setting in the same way, also with an account or `app.ts`. The setting belongs to the installed app, so it stays when a person signs out. Beside it, such an app cannot read `exactPage()`, show remote images, or use native views and modules other than these:

- With a collection that stays on the device, the clipboard and reminders. The app can [open more windows](#show-a-collection-in-several-windows). It cannot send network requests.
- With a collection that belongs to an account, the clipboard without `readImage`. The app has one window. The app can [send requests with its token](../sign-in.md#requests-of-a-linux-app-with-sign-in) and follow [declared streams](../../../@main/web/DATA.md#follow-a-declared-stream).

If the collection belongs to an account, the sign-in screen opens at login for a person who is signed out, unless that screen has an icon too.

## Show a reminder

`scheduleLocal` from `@exact/notifications` shows a notification of the desktop. Add the package and its grant to `app.json`:

```json
{
  "app": { "id": "com.example.plants", "name": "Plants" },
  "packages": ["@exact/notifications"],
  "grants": ["notifications.deliver"]
}
```

```contract
use scheduleLocal, cancelLocal, ReminderAction, notificationclick, NotificationEvent from "@exact/notifications"
component App:
  resource time = exactTime()
  state answer = "No answer yet"
  action ask:
    scheduleLocal(id="water", title="Water the plants", actions=[ReminderAction(action="done", title="Done", placeholder=none, textInputButtonTitle=none), ReminderAction(action="later", title="In an hour", placeholder=none, textInputButtonTitle=none)])
  action everyMorning:
    scheduleLocal(id="morning", title="Look at the plants", daily="08:30")
  action stop:
    cancelLocal(id="morning")
  action answered(e: NotificationEvent):
    answer = `${e.id} ${e.action}`
    if e.action == "later":
      scheduleLocal(id="water", title="Water the plants", at=time.epochAtZero + performanceNow() + 3600000)
  view:
    column gap=8 notificationclick=answered:
      text answer
      button "Ask now" press=ask
      button "Every morning" press=everyMorning
      button "Stop" press=stop
```

Press **Ask now**, then **Done** in the notification, and the window shows `water done`. A click beside the buttons leaves `e.action` empty.

No Linux service keeps a schedule for an app. The app keeps its reminders with `at` or `daily` itself, in `modules/notifications/reminders.json` in its data folder:

- While the app runs, also with its window hidden, each reminder shows at its time. After the computer wakes from sleep, it can take a minute.
- A reminder that came due while the app was closed shows when the app next starts. One with `daily` shows once, however many days have passed.
- To show reminders without the person opening the app, offer to [open it at login](#open-at-login) and [keep it in the panel](#put-an-icon-in-the-panel).
- `daily` follows the clock of the computer through daylight saving time and a new time zone. If clocks skip the time, the reminder comes as much later as they go forward.

[Local reminders](../../../@main/modules/PACKAGES.md#remind-at-a-set-time) lists the rules of every host and what a click does [after exit](../../../@main/modules/PACKAGES.md#hear-a-reminder-tap).

### Show reminders from several windows

The windows of an app share its reminders. Here each window can post the reminder or take it back, whichever of them posted it:

```contract
use scheduleLocal, cancelLocal, notificationclick, NotificationEvent from "@exact/notifications"
routes nav:
  home "/"
component App:
  state answer = "No answer yet"
  action ask:
    scheduleLocal(id="water", title="Water the plants")
  action stop:
    cancelLocal(id="water")
  action another:
    openWindow(path("home"), reuse=false)
  action answered(e: NotificationEvent):
    answer = `${e.id} was clicked`
  view:
    column gap=8 notificationclick=answered:
      text answer
      button "Ask now" press=ask
      button "Stop" press=stop
      button "New window" press=another
```

A click on the notification brings forward the window that the person used last, and only that window runs `answered`. A reminder stays when the window that set it closes, and one with `at` or `daily` shows at its time while any window is open.

## Show a collection in several windows

The windows of an app share its [local collection](../data.md#keep-records-in-a-collection), unless a route of the app has a [guard](../contract-grammar.md#routes). Such an app needs presenters with the `collection-windows` feature. Install the core presenters again with it:

```sh
cargo install --locked --profile linux --path host/linux --features local,sends,commands,script-http,origin,collection-windows,wayland-desktop --bins
```

If the app's `app.ts` [keeps a client](../typescript.md#keep-a-client-on-linux) with `dataActor`, install its presenter with the same feature:

```sh
cargo install --locked --profile linux --path host/linux --features origin,script-actor,collection-windows --bin exact-linux-origin-script-actor
```

An app with native modules, the clipboard or [compiled app code](../compiled-app-code.md) needs no other presenter, because `exact build` compiles its window. Leave the feature out if none of your apps opens a second window over a collection.

Save this as `app.contract`, with an `app.id` in `app.json`, and run `exact dev linux`:

```contract
routes nav:
  shelf "/"
type Book = {
  id: string,
  title: string,
}
collection books: Book key id origin:
  order (id)
component Books:
  state draft = ""
  action edit(text: string):
    draft = text
  action add:
    write books.add(Book(title=draft))
    draft = ""
  action another:
    openWindow(path("shelf"), reuse=false)
  view:
    column gap=8:
      input value=draft input=edit submit=add aria-label="Title"
      button "Add" press=add
      button "New window" press=another
      list virtualized=true height=300 estimated-item-height=32:
        for book in books:
          row height=32:
            text book.title
```

Press New window and add a book in either window. Both lists show it once it is saved. Each window keeps its own draft and its own place in the app.

- Edits are saved one at a time, and those of one window in the order it made them. Two windows can show the same record, so change it with [`set`](../data.md#change-records), which leaves the other fields as another window saved them.
- A window that closes saves its edits first. The last one closes the store.
- If the store fails, every window shows it: [`failed(books)`](../data.md#read-records) becomes true.
- Each window runs its own copy of `app.ts`, [compiled app code](../compiled-app-code.md) and [modules](../windows.md#use-native-modules-in-several-windows).
- `exact check linux` refuses `openWindow` in an app with an account, and in one with a collection and a route guard, because a sign-out reaches only the window that asks for it.

## Show a sidebar

An app that puts [its own controls in a sidebar](../navigation.md#tabs) with `aside toolbarPlacement="sidebar"` needs presenters with the `custom-sidebar` feature. Install the core presenters again with it:

```sh
cargo install --locked --profile linux --path host/linux --features local,sends,commands,script-http,custom-sidebar,wayland-desktop --bins
```

An app with native modules, `copyText` or [compiled app code](../compiled-app-code.md) needs no other presenter, because `exact build` compiles its window. Leave the feature out if none of your apps has such a sidebar.

## Start a command-line tool

An app can run a program that is installed on the computer, such as `git`, and show its output line by line. Install the `process` module and [name the programs in `app.json`](../../../@main/modules/AUTHORING.md#run-a-command-line-tool).

## Show a page in an iframe

An `iframe` shows an HTML file of the app, a `data:text/html` source or a page of the web between the native elements.

```contract
component App:
  state said = "Nothing yet"
  action heard(text: string):
    said = text
  action greet:
    postMessage("Hello", "deck")
  action again:
    reload("status")
  view:
    column:
      iframe src="/deck/index.html" id="deck" sandbox="allow-scripts" message=heard width="100%"
      text said
      button "Greet" press=greet
      iframe src="https://status.example.com/" id="status" sandbox="allow-scripts" width="100%" height=300
      button "Load again" press=again
```

- A document of the app needs `sandbox=""`, or `sandbox="allow-scripts"` with a `message` or `navigate` action. Without a `height`, the `iframe` is as tall as its document. The document loads nothing from the web. All HTML files together can have 4 MB.
- A document sends a text to the app with `parent.postMessage(text, "*")`. A text from `postMessage` in the app arrives as a `message` event in the document. `close` runs once, when the document calls `window.close()` or its process ends, and no message follows it. The limits are those [on Windows](windows.md#exchange-messages-with-a-document).
- A page of the web needs an `https://` address. It runs scripts only with `allow-scripts`. Give the `iframe` a `height`.
- `load` runs once each time the page has loaded. It does not run for a page that the server answers with an error, such as 404.
- A page of the web stays on its own site, which is the first one that answers, until the app takes it to another one. Its server can send the `iframe` on to another `https://` address, and not to an `http://` one. A link that the person presses and that leads elsewhere opens in their browser, also from a document of the app. With `navigate=` on a document of the app, the action gets the link instead, and [decides what it does](../contract-grammar.md#frames-and-canvases). It also learns [when a form is sent](../contract-grammar.md#know-when-a-form-in-a-message-is-sent). To choose the pages that a web page can open, also on other sites, [decide in its `navigate` action](../contract-grammar.md#decide-where-a-web-page-goes). A page saves no file and reads no file of the computer.
- `openURL(url)` opens a web, `mailto:` or `tel:` address outside the app. Call it in an action that a press, Enter in a field, a choice or a link with `navigate=` runs. From any other action it does nothing. It also works in an app without an `iframe`, except one with a collection, an account, live activities, signed updates without `dataActor` or compiled app code, server regions or a game. The check refuses it there. Use a link with `href`, which opens the browser. Without an `iframe`, the call needs presenters with the `web-links` feature: add it to the features in the command below, in place of `reader`. An app with a native module, reminders or `copyText` needs no other presenter, because `exact build` compiles its window.
- In `openURL(url, id)`, the `id` names the element that receives `opened` or `failed`. Linux cannot report that result, so `exact check linux` refuses the two-argument call. For a Help button, call `openURL("https://photos.example.com/help")`. To [open a route in another window of your app](../windows.md), use `openWindow(path("help"))` or `link "Help" href="/help" window="new"` with a route named `help`.
- A page of the web sends a form only with `allow-forms` in its `sandbox`, and only to its own site. With `allow-popups`, a link with `target="_blank"` and a `window.open` that the person asked for open in their browser. The page gets no access to that window.
- All pages of the app share one private session, which ends with the app. To keep the cookies and storage of a web page, add `allow-same-origin` to its `sandbox` and set `app.id` in `app.json`.
- Tab goes to each link and field of the page and then out of it, also with `sandbox=""`. Enter opens a link. The wheel scrolls the app while the pointer is over a document that shows in full.

An app can move a page of the web and follow where it goes, as the page of a browser tab:

- `navigate("status", address)` goes to any `http://` or `https://` address, or to `about:blank`. The page then stays on the site that answers. If the address fails, or is of another kind, the page and its history stay as they are.
- `traverseHistory("status", -1)` goes back a page and `1` goes forward, if there is one. `stopLoading("status")` stops a page that is on its way. A new `src` starts with an empty history.
- `currententrychange`, `navigatesuccess`, `navigateerror` and `navigate` tell the app where the page is, its title, whether it can go back or forward, why it failed and which link the person follows. [Frames and canvases](../contract-grammar.md#frames-and-canvases) has an example. The page cannot tell that the app listens. The app gets each address whole, with what its query carries.

The check refuses these commands in an app whose `iframe` elements show only its own documents, and refuses these events, except `navigate`, on such a document. An app with a collection, an account, Rust packages or queries, live activities, `exactDelivery()`, signed updates, server regions or a game cannot have an `iframe` on Linux.

An app with an `iframe` needs presenters with the `reader` feature. Install the core presenters again with it:

```sh
cargo install --locked --profile linux --path host/linux --features local,sends,commands,script-http,reader,wayland-desktop --bins
```

Pages appear through WebKitGTK, which the app opens with its first `iframe`. A `.deb` of the app installs it. To run the app in another way, install these packages:

| System | Packages |
| --- | --- |
| Debian 13, Ubuntu 24.04 or later | `libwebkitgtk-6.0-4 bubblewrap xdg-dbus-proxy` |
| Fedora | `webkitgtk6.0` |

If WebKitGTK is not installed, the place of the `iframe` names the package, the terminal prints the same line once, and the rest of the app works.

WebKitGTK runs pages in a sandbox. Ubuntu 24.04 lets a program start one only with an AppArmor profile. The `.deb` installs a profile for its app. Without one, as in an app that you copy to a folder or run with `exact dev linux`, the place of the `iframe` says that the system stops the sandbox, and shows no page. To allow it, save this as `/etc/apparmor.d/notes`, with the path of your app:

```text
abi <abi/4.0>,
include <tunables/global>

profile notes /opt/notes/app flags=(unconfined) {
  userns,
}
```

Then load it, and open the app again:

```sh
sudo apparmor_parser -r /etc/apparmor.d/notes
```

A new build is in a new folder. For the builds of a project in the folder `notes` of your home folder, write the path `@{HOME}/notes/target/exact-linux/*/*/app`. The profile restricts nothing, and other programs keep the rule of the system.

## Name your app to a local service

A service on the same computer can require a header, so that an ordinary web page cannot use it. Give the app's request the `X-Exact-Loopback-Client` header:

```contract
source inbox() -> string:
  url "http://127.0.0.1:4100/inbox"
  header "X-Exact-Loopback-Client" "mail-reader"

component App:
  resource letters = inbox() as shape string
  view:
    text letters
```

Linux and Windows send it with `GET`, `POST` and `PATCH`, only to `http://127.0.0.1` or `http://[::1]`. The value is fixed text of up to 64 letters, digits, dots, hyphens and underscores. `exact check` refuses it at any other address.

The service must refuse a request without the header, allow no other site to send it through CORS, and check that `Host` is its own address. The header is no password: any program on the computer can send it.

For a [page read](../contract.md#read-a-resource) over HTTPS or loopback HTTP, a `GET` can also send headers such as `header "Authorization" "Bearer {token}"`. Declare `token: string` on the source and pass the token when you call it. The window supplies `Accept` and follows no redirects. `exact check` refuses `{secret:…}` on an ordinary read and refuses these extra headers with `POST` and `PATCH`.

## Draw an app into your own program's picture

A Rust program can draw an app's pictures into a frame of its own, for example to lay graphics over live video. The `frames` feature of the `exact-linux` crate gives it the pixels in memory, with a clear background. No window, display server or GPU is needed.

```rust
use exact_linux::frames::{Frames, Size};
use std::time::Duration;

let app = contract::compile(source).map_err(|error| error.to_string())?;
let mut frames = Frames::open(app, Size { width: 1920, height: 1080, scale: 1.0 })?;
frames.advance(Duration::from_millis(20))?;
let frame = frames.frame();
```

`frame.pixels` holds premultiplied BGRA in rows of `frame.stride` bytes, and what the app does not paint is clear. `frame.damage` is the rectangle that changed since the last call, or `None`. The app's clock moves only with `advance`, so the same steps give the same bytes on one computer. `frames.surround` sets what the app finds around it: the time of day, the time zone, dark or light, and reduced motion.

The CPU draws the picture. A program that composites on a GPU uploads it to a texture of its own. With a 900 by 140 pixel caption over a clear 1920 by 1080 frame, a step in which one number changes takes about 0.7 ms on one core of a laptop processor, and a step in which nothing changes takes less than 0.01 ms.

Frames show boxes, text, images, buttons, boxes that scroll up and down, and dialogs, and animate `opacity`, `translate`, `scale`, `rotate` and `background-color`. A ticker moves smoothly between pixels. `Frames::open` refuses an app that needs more, and names what to remove. [The host's README](https://github.com/expo/exact/blob/main/host/linux/README.md#draw-an-app-into-your-own-frame) has a complete program and the rest of the interface: surroundings, presses, scrolling, keys, routes, actions, images and data.

The round corners of a box blend into your picture. When someone presses a link to another site, `frames.take_links()` gives your program its address to open. A link to one of the app's routes goes there in the frame.

## Open an app's window from your own program

A Rust program can open an app in a window of its own process, for example beside the local service that the app reads. It chooses the first size of the window and the folder of the app's fonts.

```rust
use exact_linux::desktop::{present_providers, Embedded, LaunchUrl};

present_providers(Embedded {
    bundle: include_bytes!(concat!(env!("OUT_DIR"), "/app.exact")),
    identity: *include_bytes!(concat!(env!("OUT_DIR"), "/app.sha256")),
    release: include_bytes!(concat!(env!("OUT_DIR"), "/release.json")),
    packages: vec![],
    factories: &[],
    entry: LaunchUrl::default(),
    folder: "/usr/share/notes".as_ref(),
    size: Some((900, 640)),
})?;
```

The call returns when the window closes. The app must use `copyText`, `writeText` or a native module, and can have web sources. [The host's README](https://github.com/expo/exact/blob/main/host/linux/README.md#open-an-apps-window-from-your-own-program) has the build script that packs the app and the features to select.

## Show large photos

An `image` can show a JPEG straight from a phone or a camera, from the web, from the app's package or from a file that the person chose. Nothing needs to be set. Linux reads it at 1/2, 1/4 or 1/8 of its size, the smallest that still covers the box on the display, and reads it again when the box grows. The layout keeps the size of the original, and the photo is turned as the camera recorded. A file name such as `IMG_0001.JPG` can keep its case, and records that the camera appended to the photo do no harm. A PNG or a WebP with an EXIF orientation is turned too. As in a browser, a PNG needs its EXIF data before its pixels.

| Picture | Largest file | Most pixels |
| --- | --- | --- |
| Baseline JPEG, the usual kind, in color or gray | 32 MiB | 64 megapixels |
| Progressive or CMYK JPEG, PNG and static WebP | 8 MiB | 4 megapixels |

A picture above 4 megapixels uses at most 8 megapixels in the window, so a larger box stretches it. The build reduces a photo in the app's package to at most 4 megapixels, and all packaged pictures share 16 MiB and 8 megapixels.

With the default renderer, Linux also reduces a PNG, a WebP or a smaller JPEG from the web or from a file that the person chose, when it has at least twice the pixels of its box along each side. A long page can then show many photos. Linux reads the picture again when the box outgrows the reduced one. [A picture that a module saved](#show-a-picture-that-a-module-saved) follows the same rule, and that section says when Linux keeps every pixel.

When a picture cannot be shown, its `error` action runs once. If the picture exceeds a limit, the action's `string` parameter names that limit. `exact dev linux` prints the same reason, except for the limit that all pictures in a window share. If the file or the reply could not be read, the parameter is `error`.

Give the address that the picture's server documents, also when it redirects, as many image services do:

```contract
component App:
  view:
    main:
      image "https://picsum.photos/id/237/600/400" alt="A black puppy" width=300 height=200
```

Linux follows up to five redirects, to any server but only over HTTPS. With one more, or one that does not lead to HTTPS, the picture fails and `exact dev linux` prints `redirect-admission` with the reason. A [source that answers `Image`](../contract.md#show-a-picture-that-needs-a-header) follows no redirect, so its header reaches no other server.

If a picture needs a token, [declare a source that answers `Image`](../contract.md#show-a-picture-that-needs-a-header).

## Keep pictures between launches

Without `pictureCache`, a [source that answers `Image`](../contract.md#show-a-picture-that-needs-a-header) asks the server again on each launch. With it, the app reads each picture that it has already fetched from a file. A new token does not matter, and signing out deletes the files. This app shows a grid of thumbnails behind a header, and a press on "Like" sends a POST.

```contract
source thumb(id: string, token: string) -> Image:
  url "https://photos.example.com/api/{id}/thumb"
  header "Authorization" "Bearer {token}"

source like(id: string) -> bool:
  url "https://photos.example.com/api/{id}/like"
  method "POST"

component App:
  state userId = "one"
  state token = "demo"
  state menu = false
  derive shown = userId == "" ? [] : ["a1", "a2", "a3", "a4"]
  resource pictures = thumb(id, token) for id in shown
  mutation liked as shape bool
  action likeFirst:
    send liked = like("a1")
  action openMenu:
    menu = true
  action help:
    openURL("https://photos.example.com/help")
  action leave:
    userId = ""
    token = ""
  view:
    column gap=12:
      row gap=8 contextmenu=openMenu opacity=(menu ? 0.6 : 1) transition="opacity 200ms":
        text "Photos"
        button "Like" press=likeFirst
        button "Help" press=help
        button "Sign out" press=leave
      row gap=8 flex-wrap="wrap":
        for id, i in shown key=id:
          image (pictures.at(i)?.src ?? "") alt=id width=120 height=120
```

```json
{
  "app": { "id": "org.example.photos", "name": "Photos" },
  "host": {
    "linux": { "pictureCache": { "account": "userId", "sources": ["thumb"] } }
  }
}
```

[The settings](../contract.md#show-a-picture-that-needs-a-header) say which sources can be kept, for how long and for whom. The store needs presenters with the `picture-cache` feature. Install the core presenters again with it. `web-links` runs `openURL`.

```sh
cargo install --locked --profile linux --path host/linux --features local,sends,commands,script-http,web-links,picture-cache,wayland-desktop --bins
```

An app whose [answers come from Rust](../rust-data.md#live-queries) needs its own presenter. If it also sends with POST, write `sends` for `reads`.

```sh
cargo install --locked --profile linux --path host/linux --features query-clock,commands,reads,web-links,picture-cache --bin exact-linux-query-commands
```

An app that [signs in](../sign-in.md) with an account partition leaves out `account`, and needs `account` among the features. Its sources send `{secret:…}` in `Authorization`.

`exact check linux` refuses `pictureCache` in an app with sample rows, a collection or an `app.ts` without sign-in, compiled app code, native modules, the clipboard, live activities, `exactDelivery()`, signed updates, server regions or a game.

## Show a picture that a module saved

A function of a [native module](../../../@main/modules/AUTHORING.md) can save a picture under its context's `data_dir()` and answer the address `app:/data/modules/<name>/<file>`. Declare the function with `read`:

```contract modules/snapshots/module.contract
module:
  read still(number: number) -> string
```

Use the answer as the source of an `image`:

```contract
use still from "local/snapshots"

component App:
  resource shot = still(number=1) as shape string else empty()
  view:
    main:
      if shot != "":
        image shot alt="Camera still"
```

The file can be a PNG, a JPEG or a still WebP of up to 32 MiB, 16 megapixels and 8192 pixels on a side, or a [HEIC or AVIF photo](#show-heic-and-avif-photos) within the limits of a packaged one. A baseline JPEG can have [64 megapixels](#show-large-photos).

With the default renderer, Linux reduces a PNG, JPEG or WebP that has at least twice the pixels of its box along each side, and reads it again when the box outgrows the reduced one. It keeps every pixel while the box has no size, with `object-fit="none"`, and where a gesture, an animation or a `scale` above 1 can show the picture larger.

A baseline JPEG above 4 megapixels, 8192 pixels on a side or 8 MiB is [reduced as it is read](#show-large-photos), to 1/8 of its size while the box has no size. In the other cases above it keeps every pixel up to 16 megapixels and 8192 pixels on a side, and a larger one keeps at most 8 megapixels. A HEIC or AVIF photo that the computer decodes is reduced only to [its own limit](#show-heic-and-avif-photos), whatever its box.

With that renderer, the pictures in a window share 256 MiB of decoded pixels, which is 64 megapixels, and one that gives way to another counts until the other is there. A new picture that does not fit runs its `error` action.

Finish writing the file before you answer, and give each new picture a new name, because the page does not notice a change under the same name. When a file is missing or too large, the `error` action runs and `exact dev linux` prints the reason.

**Use your own decoder on Linux.** If the computer cannot read a format, the Rust provider can decode the original file directly. For example, a photo library can save a decrypted HEIC under `data_dir()` and return its address. Linux tries the installed codec first. The module can then use a crate to read the photo without writing a second file as PNG. The same decoder reads [pictures from the web, from the package and from chosen files](#show-heic-and-avif-photos).

Here is a small format to try with the page above. Every file contains the three bytes `DOT` and describes a blue picture of 4000 by 3000 pixels. Put this in `modules/snapshots/rust/lib.rs` and set the image’s `width=100 height=100`.

```rust
use super::api::{Context, Operations, StillArgs};

#[derive(Default)]
pub struct Provider;

impl Operations for Provider {
    fn still(&mut self, context: &Context, _: StillArgs) -> Result<String, String> {
        let dir = context.data_dir()?;
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        std::fs::write(dir.join("blue.dot"), b"DOT").map_err(|e| e.to_string())?;
        Ok("app:/data/modules/snapshots/blue.dot".into())
    }

    #[cfg(any(target_os = "linux", target_os = "windows", target_family = "wasm"))]
    const IMAGE_DECODER: Option<super::api::picture::ImageDecoder> = Some(|file, (width, height)| {
        use super::api::picture::Srgb;
        if file != b"DOT" {
            return None;
        }
        let width = width.clamp(1, 4000);
        let height = height.clamp(1, 3000);
        let rgba = [0, 0, 255, 255].repeat((width * height) as usize);
        Some(Ok(Srgb { natural: (4000, 3000), width, height, rgba }))
    });
}
```

Linux and [Windows](windows.md#use-a-rust-crate) have `IMAGE_DECODER` and `api::picture`. The `#[cfg]` lets the same `rust/lib.rs` compile for the app's other platforms. On the web, [one line in the module's `web` folder](../../../@main/modules/AUTHORING.md#use-the-rust-decoder-on-the-web) uses this decoder.

The first picture that needs the decoder loads the module's library, also before the page has called the module. A file under a module's folder goes only to that module. Return `None` for an unknown signature and `Some(Err(reason))` for a damaged still. The image’s `error` action gets the reason. A panic, a wrong buffer length or a library that does not load also runs the `error` action.

The target is the box in device pixels, or `u32::MAX` on both axes for original size. It is 2048 on both axes while the page does not know the box yet, as with `height="auto"`, and always with the uniform renderer. A decoder can return fewer pixels than the target. When the box outgrows the target and the original has more pixels, the worker asks again. Return the whole upright picture, with four bytes per pixel in RGBA order, straight alpha and sRGB colour, top row first. Give the original upright dimensions in `natural` so that fit and layout use the right proportions. Two images of the same address share one result. The example uses 40,000 bytes of the window’s pixel budget.

## Show HEIC and AVIF photos

An `image` can show a HEIC or AVIF still from the web, from the app's package or from a file that the person chose in a file input. GTK decodes it with what is installed on the computer.

| System | HEIC | AVIF |
| --- | --- | --- |
| Debian 13, Ubuntu 24.04 or later | `heif-gdk-pixbuf` and `libheif-plugin-libde265` | `heif-gdk-pixbuf` |
| Fedora 43 or later | `libheif-freeworld` from [RPM Fusion](https://rpmfusion.org/Configuration) | Included |

Not every computer has them, but an app can bring a decoder of its own, as described below. Without either, the image's place stays empty and its `error` action runs, so the page can show another picture or a text there. Screen readers still read the `alt`. The rest of the app goes on, and `exact dev linux` prints one line with the reason and the packages. A `.deb` with such a photo in the app's package recommends the two Debian packages, and `apt` installs them with the app by default.

A photo can have 8 MiB and 16 megapixels. When the computer decodes it, its longer side is reduced to 1024 pixels, or to 2048 pixels when it comes from the app's package. A decoder of the app gets [the size of the box](#show-a-picture-that-a-module-saved) instead. The place on the page keeps the proportions and the size of the original. To show a photo on every computer, package a JPEG, PNG or WebP.

**Read these photos with a decoder of the app.** Set [`IMAGE_DECODER`](#show-a-picture-that-a-module-saved) in the Rust provider of a module whose function the page uses. Linux then asks it for each photo that the computer cannot read. The page names the photo as usual:

```contract
use still from "local/snapshots"

component App:
  resource shot = still(number=1) as shape string else empty()
  view:
    main:
      image "https://photos.example/IMG_0001.heic" alt="The lake at dawn" width=100 height=100
      image "assets/boat.heic" alt="A boat" width=100 height=100
      if shot != "":
        image shot alt="Camera still" width=100 height=100
```

- **Other formats.** The decoder also gets a picture from the web, or a chosen file, in a format that Linux does not know, such as JPEG XL. It never gets a PNG, a JPEG or a WebP, even a damaged one. The app's package takes only PNG, JPEG, WebP, SVG, HEIC and AVIF files.
- **Declared sources.** The decoder also reads the pictures of a [`source` that returns an `Image`](../contract.md#show-a-picture-that-needs-a-header), as in the example below. It gets each one twice: first with a target of 1 by 1, for the `width` and `height` of the resource, and then with the size of the box. A decoder that can make a small picture quickly should do so. If it answers an error, the resource fails with the code `error` and `exact dev linux` prints the reason.
- **Limits.** A picture from the web, a declared source, the package or a chosen file can have 8 MiB, and one that the module saved 32 MiB. A HEIC or AVIF photo can have at most 8 MiB from any source. The original and the decoded picture can each have 16 megapixels and 8192 pixels on a side.
- **More than one decoder.** Linux asks the modules in the alphabetical order of their names until one answers something other than `None`. So one module can read HEIC and another JPEG XL. If two read the same format, the first name wins, also when it answers an error.

This page sends a token with its request for the photo. The same decoder reads the answer:

```contract
use still from "local/snapshots"

source photo(id: string, token: string) -> Image:
  url "https://photos.example/{id}"
  header "Authorization" "Bearer {token}"

component App:
  state token = "demo"
  resource shot = still(number=1) as shape string else empty()
  resource lake = photo("IMG_0001.heic", token)
  view:
    main:
      if failed(lake):
        text "This photo cannot be shown"
      elif !pending(lake):
        image lake.src alt="The lake at dawn" width=100 height=100
        text `${lake.width} by ${lake.height} pixels`
      if shot != "":
        image shot alt="Camera still" width=100 height=100
```

## Signed updates

Place the release operator's [`delivery.json`](../../../@main/toolchain/guides/app.md#opt-a-build-into-signed-updates) in the app directory. For the first build, match `domain` to `app.id`, set `target` to `"linux"` and omit `embedded_bundle_id`. Use runtime ABI 1, the current plan format, schema version 1 and empty grants and linked capabilities. A [variant](../../../@main/contract/reference/APP-JSON.md#install-a-development-build-beside-the-app) takes updates only with a file of its own, such as `delivery.dev.json`.

For an ordinary GTK app that uses no compiled app code, run this command from the clone to install the update presenter beside `exact`. The presenter requires `signed-live`, `signed-network` and `orientation` even for next-launch updates, because an update can use more than the first release. The first two enable `signed-updates` automatically. An app that uses compiled app code links its own presenter and does not need this binary.

```sh
cargo install --locked --profile linux --path host/linux --bin exact-linux-updates --features signed-live,signed-network,orientation
```

Choose one mode under `host.linux.updates` in `app.json`. In `nextLaunch` mode, the app uses a verified update the next time it starts.

```json
{
  "host": {
    "linux": {
      "updates": { "mode": "nextLaunch" }
    }
  }
}
```

In `live` mode, the app can check for an update with `deliveryCheck()` and switch to it in the open window with `deliveryActivate()`. This configuration works with the [`exactDelivery()` example](../../../@main/modules/BUILTINS.md#read-the-apps-release), which has no root state.

```json
{
  "host": {
    "linux": {
      "buildNumber": "1",
      "updates": {
        "mode": "live",
        "slots": {}
      }
    }
  }
}
```

To carry state across live updates, map each transferable root `state` name to a unique, nonblank ID of at most 128 UTF-8 bytes, such as `"slots": { "filter": "filter.v1" }`. Keep the ID stable while the value has the same meaning.

To play [a video](#play-a-video), install the update presenter with `videos` as well:

```sh
cargo install --locked --profile linux --path host/linux --bin exact-linux-updates --features signed-live,signed-network,orientation,videos
```

This app plays a clip and then offers the update that it has found:

```contract
type Release = { staged: bool }

component App:
  resource release = exactDelivery() as shape Release
  state watched = false
  action finish:
    watched = true
    deliveryCheck()
  action again:
    fastSeek("tour", 0)
  action update:
    deliveryActivate()
  view:
    column gap=12:
      video "assets/tour.mp4" id="tour" autoplay=true muted=true ended=finish width=320 height=180
      if watched:
        button "Watch again" press=again
      if release.staged:
        button "Update now" press=update
```

Use live mode with `"slots": { "watched": "tour.watched.v1" }`. After the update the videos of the page start from the beginning.

### Decorations beside updates or activities

To colour ranges of a field with [`decorations`](../contract-grammar.md#decorations), install the update presenter with `field-decorations`:

```sh
cargo install --locked --profile linux --path host/linux --bin exact-linux-updates --features signed-live,signed-network,orientation,field-decorations
```

An app with live activities opens in `exact-linux-activities`, or in `exact-linux-activity-queries` if it also has queries in Rust. This command installs both:

```sh
cargo install --locked --profile linux --path host/linux --bin exact-linux-activities --bin exact-linux-activity-queries --features activity-queries,field-decorations
```

For [pull to refresh](../interactions.md#pull-to-refresh) in such an app, add `gtk-refresh` to the features of the same command.

A drawing app builds its own presenter, so it needs no other feature.

This editor keeps its comment green and italic while a person types in front of it, and through an update:

```contract
type Release = { staged: bool }
decoration comment color="#15803d" font-style="italic"

component App:
  resource release = exactDelivery() as shape Release
  state draft = "let x = 1;\n// note"
  derive start = draft.indexOf("//")
  derive marks = TextDecorations(value=draft, spans=start < 0 ? [] : [TextDecorationSpan(name="comment", start=start, end=draft.length)])
  action edit(value: string):
    draft = value
  action check:
    deliveryCheck()
  action update:
    deliveryActivate()
  view:
    column gap=12:
      textarea value=draft input=edit decorations=marks font-family="monospace" height=120 aria-label="Source"
      button "Check for an update" press=check
      if release.staged:
        button "Update now" press=update
```

Use live mode with `"slots": { "draft": "editor.draft.v1" }`, so that the update keeps the text. An installed app whose presenter lacks the feature keeps its release when an update adds `decorations`. Install a new build first.

### Files that an update brings

An update brings no video files. It can play each clip that the installed app has, and any `https` address. If an update names a clip that is not installed, the app keeps its release and [`exactDelivery()`](../../../@main/modules/BUILTINS.md#read-the-apps-release) reports `incompatible`. To add or change a clip, install a new build, and give a changed clip a new name so that no update expects the old one. In live mode a video has no `poster`, as the page has no pictures.

An update brings no font files. A live update can use the installed [`font` declarations](../styles.md#bundled-fonts) in other lists of families, and its text has them as soon as it shows. To add a font file, install a new build. A drawing app with other fonts or lists of families shows them at its next start.

Linux updates exclude collections, document stores, `app.ibc` and the canvases that `surfaces` in `app.json` names. A Linux drawing app cannot have an `app.ts`, and an ordinary GTK app cannot have a Rust query worker.

In `nextLaunch` mode, an ordinary GTK app can use [compiled app code](../rust.md), such as `app.rs`, with or without an `app.ts`. It can also have an `app.ts` with [`dataActor`](../typescript.md#keep-a-client-on-linux). Any other app, and each app in `live` mode, must be a self-contained Contract app without an `app.ts`.

Live mode requires `exactDelivery()` and allows optional `exactViewport()` reads. The allowed commands are `deliveryCheck()`, `deliveryActivate()`, `setScheme(scheme)`, `setMode(axis, value)` and `fastSeek(id, second)`. A live update keeps the scheme, and each [mode](../forma.md) that the new release still declares. Linux drawing apps build their own presenter, keep `"slots": {}` in live mode and can also call `reload()`.

Run `exact check linux` on any computer. On Linux x86-64 with GTK 4, inspect the plan with `exact build linux --release --plan --json`, then run `exact build linux --release`. Save the build's copy of `delivery.json` for [checking and staging updates](../../../@main/toolchain/guides/app.md#check-one-pair-of-updates). It identifies the installed presenter and embedded app.
