# Develop and build for Windows

The Windows host is an alpha. It shows an app in a native window on Windows 11 on x64 and Arm. Check an app for Windows on any computer, then run and build it on Windows.

## Check an app for Windows

`exact check windows` works on any computer. It reports everything the host cannot show yet, with the line in your app:

```sh
exact check windows
```

For example, a shadow around a box produces this message.

```text
Windows does not draw the style `box-shadow` yet.
```

The build and the window apply the same check, so an app that passes opens.

## Run tests for Windows

Run the hostless tests alongside the Windows check on Windows, macOS or Linux.

```sh
exact check windows --strict
exact test --strict
exact test --target windows --strict
```

The first test run uses your shared files. The [Windows target](../testing.md#run-the-tests-as-another-platform) loads the Windows versions of your files and sets `exactPage().platform` to `"windows"`. Neither run opens a window.

On Windows x64 or Arm, `exact test windows` runs each test without `on`, or with `windows` in its list, in a real window on a private desktop, which does not appear on your screen. It reports tests for other hosts and tests with unsupported steps as `unknown` before opening a window. See [Run the tests](../testing.md#run-the-tests) for examples of taps, typing, key presses, drags and screenshot comparisons.

The command compiles a test program for every app. Install Rust and the C++ build tools, and keep the Exact clone, as [Install the tools](#install-the-tools) describes.

## Install the tools

On Windows x64 or Arm, install [Git](https://git-scm.com), [rustup](https://rustup.rs/), [Bun](https://bun.com/) and the [Visual Studio C++ build tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/). On Arm, select the ARM64 build tools in the Visual Studio installer. Follow [Install Exact](../start.md#install-exact). The `exact` command looks beside itself for seven programs, one of which it copies into each app. Install them from the clone in a new PowerShell window. Set the flag below so each program includes the Visual C++ runtime. Close that window after installation to keep the setting local to these builds.

```powershell
$env:CARGO_ENCODED_RUSTFLAGS = "-Ctarget-feature=+crt-static"
cargo install --locked --path host/windows/app --bin exact-windows-plain
cargo install --locked --path host/windows/app --bin exact-windows-standard --features standard
cargo install --locked --path host/windows/app --bin exact-windows-script --features script
cargo install --locked --path host/windows/app --bin exact-windows-web --features web
cargo install --locked --path host/windows/app --bin exact-windows-streams --features streams
cargo install --locked --path host/windows/app --bin exact-windows-sockets --features sockets
cargo install --locked --path host/windows/app --bin exact-windows-video --features video
```

`exact-windows-web` shows an [`iframe`](#show-an-html-document), and `exact-windows-streams` also [follows a declared stream](../../../@main/web/DATA.md#follow-a-declared-stream). `exact-windows-sockets` also [opens a WebSocket](../../../@main/contract/reference/docs/recipes/socket-ticket.md). `exact-windows-video` also [plays video](#play-part-of-a-video). All four run `app.ts`, as `exact-windows-script` does. These five need LLVM’s `clang-cl` and the [TypeScript tools](../start.md#typescript-tools). Before building them, set `CC_aarch64_pc_windows_msvc=clang-cl` on Arm or `CC_x86_64_pc_windows_msvc=clang-cl` on x64. Skip them if your apps have no `app.ts`, no `iframe`, no declared stream, no WebSocket and no video: `exact setup` then names them as missing, and other apps still build.

An app with [compiled app code](../compiled-app-code.md) (`app.rs`, `app.c`, `app.cpp`, `app.zig`, `app.blood`, `app.swift`, or, on x64 only, `app.kt`) uses one of four compiled-code runners and places `exact_app_code.dll` (and, for `app.swift`, the Swift runtime DLLs) beside it, unless the app also needs a compiled host program below. Install them from the clone in the same PowerShell window (the two `script` runners also need the `clang-cl` setting above):

```powershell
cargo install --locked --path host/windows/app --bin exact-windows-app-code --features app-code
cargo install --locked --path host/windows/app --bin exact-windows-app-code-http --features app-code-http
cargo install --locked --path host/windows/app --bin exact-windows-script-app-code --features script-app-code
cargo install --locked --path host/windows/app --bin exact-windows-script-app-code-http --features script-app-code-http
```

Building most apps copies one of these programs and compiles nothing in C++ or Rust. These apps compile a program of their own on your computer:

- An app with [compiled app code](../compiled-app-code.md) (`app.rs`, `app.c`, `app.cpp`, `app.zig`, `app.blood`, `app.swift` except as a single-file `.exe`, or, on x64 only, `app.kt`) that also uses host services (timers, life, secrets, files, or background work), an `iframe`, declared streams, `pictureCache`, declared sounds, a custom sidebar, `share`, pull to refresh, native modules, a GPU canvas, Rust query crates, `"renderer": "uniform"`, or a single-file `.exe` release below.
- An app that [answers resources and mutations in Rust](../rust-data.md#live-queries). Use the same checkout for the CLI and both Exact dependencies.
- An app that uses a native module, such as one that [calls Win32](#call-win32) or pastes a picture with [`readImage`](../../../@main/modules/PACKAGES.md#paste-a-picture).
- An app with a [GPU canvas](../../../@main/contract/reference/docs/recipes/gpu-module.md), which also needs the `spirv-val` tool that its recipe names.
- An app that [keeps pictures between launches](#keep-pictures-that-need-a-token) with `pictureCache` and also has code of its own, a declared stream, an `iframe` or a video.
- An app that declares [`refresh` or `refreshing`](../interactions.md#pull-to-refresh) on a `scroll` or `list`.
- An app that [plays short sounds](#play-short-sounds) and also has code of its own, a declared stream, an `iframe` or a video.
- An app that sets `"renderer": "uniform"` in `app.json` to [draw with Exact's renderer](../../../@main/contract/reference/APP-JSON.md#draw-the-app-with-exacts-renderer).

They need Rust and the C++ build tools from the list above. An app that has an `app.ts` or a `video` also needs the `clang-cl` setting above. The build reads the source of the Windows host, so keep the clone that you installed `exact` from.

## Run the app

```sh
exact dev windows
```

The app opens in its own window and restarts after each valid change. After an error, the previous window stays open and the terminal shows the message. An app that saves data closes before its next copy opens, so that two copies never write the same files.

## Build the app

```sh
exact build windows
```

The build writes a folder, `target/exact-windows/build/<app.name>/`, with the app's program and an `app.exact` file that it needs beside it. Move the folder anywhere and open the program. It needs no installer. The first time it opens on a computer, Windows can scan it for up to a minute because it is unsigned. To replace a build that is running, close the app first.

Add `--release` to also write a zip of the folder. The build checks the program and its native libraries for Visual C++ runtime DLLs that the app would need on another computer. If it names an installed `exact-windows-*` program, [reinstall that program](#install-the-tools) with the static runtime flag. The program is not signed, so Windows can warn people who download it. There is no installer or automatic update yet.

For an app with compiled app code, a Rust surface, live Rust queries, a native module, declared sounds, pull to refresh or the uniform renderer, give `--out` an unused file name ending in `.exe` to share just the program. An app that uses `app.swift` cannot do this. It needs the Swift runtime DLLs beside its program, so the build refuses an `--out` name ending in `.exe`. Leave out `--out` or name a folder, then share the app’s folder or the zip that `--release` writes, as [Swift on Windows](../swift.md#where-it-runs) describes.

For example, from the meter app’s folder run

```powershell
exact build windows --release --out Meter.exe
.\Meter.exe --verify
```

This builds one unsigned executable instead of a folder and zip. It reads the app from memory. Windows loads native libraries from files, so the program caches its embedded DLLs under `%LOCALAPPDATA%\Exact\libraries` by SHA-256 and checks each copy before use. It restores damaged copies from the executable and refuses links and junctions in the cache. It needs no files beside it. You can delete the cache when the apps are closed.

## Build Hello from source

`apps/hello` in the checkout that built your CLI is an exception. There, on Windows with MSVC and the Windows SDK, `exact build windows` compiles one executable that holds the app. Start in the root of the checkout.

```powershell
cargo fetch --locked
cd apps/hello
exact build windows --plan --json
exact build windows
.\.exact\build\windows\Hello.exe
```

The plan checks the source and host. The build also checks that the executable can load its embedded plan. If that check fails, fix the reported error in `app.contract` and build again. The previous executable stays in place.

Copy just `Hello.exe` to try it elsewhere. This build is unsigned. Release builds of Hello and toolchains selected through `EXACT_TOOLCHAIN_ROOT` remain blocked.

## Set the window

In `app.json`, set the opening content size and the smallest size under `host.windows.window`. The defaults are 960 by 720, and 320 by 240.

```json
{
  "host": {
    "windows": {
      "window": { "width": 1100, "height": 760, "minWidth": 360, "minHeight": 420 }
    }
  }
}
```

The app opens where the person last left it, and maximized if they left it so. Its title is `app.name` until a `head` in the app sets another.

## Keep running without a window

An app ends when the person closes its window. Set `keepRunning` to hide the window instead:

```json
{
  "app": { "id": "com.example.capture", "name": "Capture" },
  "host": { "windows": { "window": { "keepRunning": true } } }
}
```

`hideWindow()` hides the window from an action. State, timers and requests go on while it is hidden, and `exactPage()` reads `visibilityState` as `"hidden"`.

A hidden window has no taskbar button. Opening the app again shows it, and so does `focus()` without an argument. `exactPage().restores` counts each return. Give the app a button that calls `close()`, which ends it.

An app with `keepRunning` or [an icon in the notification area](#put-an-icon-in-the-notification-area) also starts hidden when the program that starts it asks Windows for a hidden window (`SW_HIDE`). Opening the app again then shows the window. Without `keepRunning`, the window opens by itself if the first frame shows no icon.

The check refuses `hideWindow()` in an app that has neither `keepRunning` nor an icon in the notification area.

## Cover every display

For a tool that marks or measures the screen, open the window over all displays. It has no frame, stays above other windows and has no taskbar button:

```json
{
  "app": { "id": "com.example.capture", "name": "Capture" },
  "host": { "windows": { "window": { "kind": "overlay", "keepRunning": true } } }
}
```

The person sees the desktop wherever the page paints nothing. The window still takes every click, also there. Give the root a `background-color` to cover the desktop.

Nothing on the window closes it, so write a way out:

```text
button "Done" aria-keyshortcuts="Escape" press=leave
```

Here `leave` is an action that calls `hideWindow()`, or `close()` to end the app. Opening the app again, or `focus()` without an argument, shows the window over the displays that are connected then.

One page covers all displays, at one scale. The check refuses `width`, `height`, `minWidth` and `minHeight` beside `overlay`. An overlay shows no menu bar. The check also refuses an [`iframe`](#show-an-html-document) in an app with an overlay. To show a document, remove `kind` so that the window has a frame.

## Open another window

In an app with `routes`, `openWindow()` and a link with `target="_blank"` or `window="new"` open a page of the app in another window. Each window has its own page, history, state and title. Run this app, press **New window** and count in both:

```contract
routes nav:
  home "/" Home
  note "/note/:id" Note

component App:
  view:
    column:
      outlet

component Home:
  state count = 0
  action add:
    count = count + 1
  action another:
    openWindow(path("home"), reuse=false)
  view:
    column gap=12 padding=16:
      text `Count ${count}`
      button "Add" press=add
      button "New window" press=another
      link "Open note 1" href=path("note", "1") target="_blank"

component Note(id: string):
  action done:
    close()
  view:
    column gap=12 padding=16:
      text `Note ${id}`
      button "Done" press=done
```

**Done** closes only the note. The app ends with its last window. [Open more than one window](../windows.md) covers `reuse=`, a route's `window=`, and what the windows share. In such an app, a person can also [hold Control or press the middle button](../windows.md#open-a-window-from-a-link-on-linux-and-windows) on any link to a page.

If the app posts reminders, a click on a saved reminder goes to the oldest window still open. Try posting one from the first window, pressing **New window** and closing the first. The second window now receives the click. Under `exact dev`, a click belongs to the window that posted the reminder and does nothing once that window closes. A reminder whose time comes after that goes to the oldest open window too.

Background file transfers from compiled app code belong to the app. Start a download, open a second window and look up the same transfer ID there. You can follow it to completion even if you close the first window.

- Values with `persist`, the unfinished writes and the pictures kept on the computer belong to the app, so every window shares them.
- Each window opens at the size and place where the person last closed one in its place: the first, the second and so on.
- `exact test windows` drives one window. A test stops at the step that opens another and does not pass.

## Show a hint

Name an element in `interestfor` to show its text beside a button or link:

```contract
component App:
  state copies = 0
  action save:
    copies = copies + 1
  view:
    column gap=8:
      button "Save" press=save interestfor="save-tip" aria-describedby="save-tip"
      text "Saves a copy of the draft" id="save-tip" role="tooltip" popover="hint"
      text `Copies: ${copies}`
```

The hint opens when the pointer rests on the button or a key moves the focus to it. It closes when the pointer or the focus leaves, and on Escape, a press or a scroll. With `aria-describedby`, a screen reader reads it with the button.

Windows shows a tooltip in the system's font and colors, so the check refuses a picture or a control inside it. Give the hint a `width` to break a long text into lines, and a `position-area` such as `right` to choose its side.

The hint waits for 500 ms. Set other delays in `app.json`:

```json
{ "web_tooltips": { "hover_delay_ms": 300, "focus_delay_ms": 800 } }
```

## Open a menu from a button

For a system menu, give the popover `role="menu"` and name it in the button's `popovertarget`. The **Actions** button uses `popovertargetaction="show"`, so another press leaves the menu open. Omit the attribute or use `"toggle"` to close the menu on the next press. Leave the attribute off **More**, which opens a submenu. Use `"hide"` on **Save** to close the menu.

```contract
component App:
  state result = "ready"
  state pinned = false
  action save:
    result = "saved"
  action pin:
    pinned = !pinned
  view:
    column gap=12:
      row anchor-name="--field" gap=8:
        text "Report.pdf"
        button "Actions" popovertarget="actions" popovertargetaction="show"
      column id="actions" popover="auto" role="menu" position-anchor="--field":
        button "Save" press=save popovertarget="actions" popovertargetaction="hide"
        hr
        button "More" popovertarget="more"
        column id="more" popover="auto" role="menu":
          button "Pinned" press=pin aria-checked=pinned
      text result
```

The menu is the system's own, so it can reach past the window's edge and styles on it or its rows have no effect. Choosing a row runs its `press` once. Escape or a press outside closes the menu and runs nothing. The focus stays on the button, and a screen reader hears whether its menu is open.

The menu opens below the button. To put it below a larger box, as here, give the box an `anchor-name` and use the same `position-anchor` on the menu. If that box is gone, the menu opens at the button. It does not open while all its buttons are hidden, or while neither the box nor the button is in view. An open menu follows its anchor when the page moves. A literal `position-area`, such as `right` or `block-end span-inline-end`, chooses another side.

Point at **More** or select it and press Right or Enter. Left returns to the parent menu. Give **More** the submenu’s literal ID in `popovertarget` and put the `press` on the items inside it. A menu holds buttons with text or an `aria-label`, and `hr` lines. It shows `disabled` and `aria-checked`.

A button in the menu can also hold a `symbol:` image, which Windows draws beside the label. Write its source as a literal or a choice between literals, such as `image (pinned ? "symbol:star" : "symbol:add") alt=""`. In a menu on the page, the check refuses any other picture. Choosing a command closes the whole menu. An [icon in the notification area](#put-an-icon-in-the-notification-area) needs a separate menu with no submenus.

**Open a menu with a right click.** Name the menu in `contextPopover` on the element. A `contextmenu` action runs first, so it can note which item was clicked:

```contract
component App:
  state file = ""
  state result = "ready"
  action aim(name: string):
    file = name
  action remove:
    result = `removed ${file}`
  view:
    column gap=12:
      for name in ["report", "budget"] key=name:
        row tabindex=0 contextmenu=aim(name) contextPopover="actions" testId=name:
          text name
      column id="actions" popover="auto" role="menu":
        button "Remove" press=remove popovertarget="actions" popovertargetaction="hide"
      text result testId="result"
```

The menu opens at the pointer. A held finger does the same. The Menu key and Shift+F10 open it below the focused element, which needs the keyboard focus, as a `button`, a `link` or an element with a `tabindex` can have. If the action calls `preventDefault()`, the menu stays closed, though a web page still opens it. The element can lie inside another one: the closest action runs, and the closest `contextPopover` names the menu. An empty name opens none. `exact check windows` refuses a `contextPopover` that names a panel or the menu of an icon, and one on a text field, on a `text` inside another `text`, on or in a hint or a system menu, or on an icon in the notification area.

**Open a panel.** For a field, a link or a picture other than a button's `symbol:` image, leave off `role="menu"`. Here **Choose** opens a panel beside the whole start date row and leaves it open on another press. **Change** opens the same panel or closes it if either button opened it. **Done** closes it and the date stays on the page.

```contract
component App:
  state date = ""
  view:
    column gap=12:
      row anchor-name="--field" gap=8:
        text "Start date"
        button "Choose" popovertarget="calendar" popovertargetaction="show"
        button "Change" popovertarget="calendar" popovertargetaction="toggle"
      column id="calendar" popover="auto" position-anchor="--field" width="15rem" gap=8 padding=12:
        input bind=date aria-label="Date"
        link "Help" href="https://example.org"
        button "Done" popovertarget="calendar" popovertargetaction="hide"
      text date
```

The panel follows the named box, or the button when you omit `position-anchor`. It flips to the other side if it runs out of room and closes when its anchor leaves view. For a long list or a picture gallery, put a `scroll height="12rem"` inside the panel.

With `popover="auto"`, Escape or a press outside the panel closes it. With `popover="manual"`, both leave it open. **Change** toggles either kind, whichever button opened it. [Omitting `popovertargetaction`](../interactions.md#popovers) also means `toggle`. If focus is inside the panel when it closes, it returns to the button that opened it. If you’re typing in a field elsewhere on the page, focus stays there.

With several panels open, Escape closes the most recent automatic panel. That also closes any panels opened from inside it. A separate manual panel stays open while its anchor remains in view.

**Open a panel from an action.** Call `showPopover` with the ID of the panel. `source` is the ID of the element to open it beside, which can be a button, a text or a box. On iOS, that `id` must be constant and outside any `for` or `if`. Here **Details** opens one panel beside either file.

```contract
component App:
  state file = ""
  state open = false
  action inspect(name: string):
    file = name
    showPopover("info", source=name)
  action done:
    hidePopover("info")
  action changed(e: ToggleEvent):
    open = e.newState == "open"
  view:
    column gap=12:
      row gap=12:
        for name in ["report", "budget"] key=name:
          column id=name gap=8:
            text name
            button "Details" press=inspect(name) testId=`details-${name}`
      column id="info" popover="auto" toggle=changed width="15rem" gap=8 padding=12:
        text `About ${file}` testId="about"
        button "Done" press=done testId="done"
      text (open ? "Details are open" : "Details are closed") testId="state"
```

A second call with another `source` moves the open panel there. To point at a part of the source, such as a word in a picture, add [`sourceRect`](../interactions.md#popovers). Without a `source` or a `position-anchor`, the panel opens in the middle of the window. `togglePopover` opens a closed panel and closes an open one. These commands also open a menu with `role="menu"`, but not the menu of an icon in the notification area.

`toggle` runs when the panel opens and when it closes, also after Escape or a press outside. It does not run when the panel moves. If focus is inside the panel when it closes, it returns to what had it before the panel opened.

**Hear that a dialog opened.** A `dialog` runs `close` when it closes. Add `popover` and it also runs `toggle`, whether `showModal` or `showPopover` opens it. When a modal dialog closes, `close` runs first. If one action opens the dialog and closes it again, `toggle` does not run.

```contract
component App:
  state state = "Closed"
  action ask:
    showModal("rename")
  action done:
    close("rename")
  action changed(e: ToggleEvent):
    state = (e.newState == "open" ? "Open" : "Closed")
  view:
    column gap=12:
      button "Rename" press=ask
      dialog id="rename" popover="auto" aria-label="Rename" toggle=changed:
        button "Done" press=done
      text state
```

### Offer names at the caret

Pass `selectionStart` and `selectionEnd` to `showPopover` to open a panel at words in an `input` or a `textarea`. Equal offsets point at the caret between two letters. Type `@` at the end of this note to choose a person:

```contract
component App:
  state note = "Lunch with "
  action write(v: string):
    note = v
    if v.endsWith("@"):
      showPopover("people", source="note", selectionStart=v.length, selectionEnd=v.length)
    else:
      hidePopover("people")
  action mention(name: string):
    note = note + name + " "
    hidePopover("people")
  view:
    column gap=12 padding=12:
      textarea id="note" value=note input=write aria-label="Note" height=90
      column id="people" popover="manual" padding=8 gap=4:
        for name in ["Ana", "Sam"] key=name:
          button name press=mention(name) retainFocus=true
```

`retainFocus` keeps the caret in the note while a person presses a name. The panel stands at the first line of the range that shows and follows it as the field or the page scrolls. It closes when the range scrolls out of view or the text no longer has it. Call `showPopover` again in `input` to move it with the text.

The offsets count UTF-16 units, as [on the other platforms](../interactions.md#popovers). Password, search and color inputs, fields with `markup` and fields with `atoms` are refused.

## Add a menu bar

Write `-exact-menu` on a button to repeat it in the window's menu bar:

```contract
component App:
  state draft = ""
  state saved = ""
  action edit(value: string):
    draft = value
  action save:
    saved = draft
  action discard:
    draft = saved
  view:
    column gap=8:
      input value=draft input=edit aria-label="Note"
      button "Save" -exact-menu="file" aria-keyshortcuts="Mod+S" press=save
      button "Discard" -exact-menu="file separator" disabled=(draft == saved) press=discard
      text `Saved: ${saved}`
```

The values are `file`, `app`, `edit`, `view`, `go`, `window`, `help`, `about` and `menu(Title)` for a menu of your own. `app` puts the button in File and `about` puts it in Help. `separator` draws a line above it. The row shows the button's label, its `disabled` and `aria-checked` state and its shortcut.

In an app with a text field, Edit also has Undo, Redo, Cut, Copy, Paste and Select All for the focused field. Alt and F10 move to the bar, and Windows underlines a letter of each row to choose it by.

`aria-keyshortcuts` also works on a button without `-exact-menu`. Write `Mod` for Ctrl. Windows keeps the Windows key and F10, and Alt with a letter opens a menu.

The check refuses a shortcut if every chord in it uses `Meta`, `F10`, or `Alt` without an arrow key. Include a chord that Windows sends to the app, such as `Mod+S`. Alt with an arrow key, as in `aria-keyshortcuts="Alt+ArrowLeft"`, works while no text field has the focus.

The titles of the standard menus and the field's commands are in English. The bar is light in a dark window too.

## Put an icon in the notification area

Write `-exact-menu="status"` on a button to show it beside the taskbar's clock instead of in the page:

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

A click on the icon runs `press`. A right click opens the menu that `popovertarget` names, and so does a click when the button has no `press`. The menu holds buttons and `hr` lines, and shows `disabled` and `aria-checked`. A `symbol:` image in a button shows beside its label. The menu's last row ends the app. It reads **Exit**, or in another language the word that Windows uses for closing a window. To write your own, leave it out with `-exact-menu-remove="status-quit"` on the root view and add a button that calls `close()`.

The icon is the button's first `image` or `svg`. A `symbol:` image takes the color of the taskbar's text. Pointing at the icon shows the button's `title`, or its label when it has none.

While the app has an icon, closing the window hides it, without `keepRunning`. Opening the app again brings its window forward. Windows may keep a new icon behind the arrow of the notification area, and only the person can move it out.

To add **Start at login**, run `exact module install login-item`. Import
`loginItem`, `LoginItem` and `setLoginItem` from `"@exact/login-item"`. Read
`resource login = loginItem() as shape LoginItem` and bind the menu row's
`aria-checked` to `login.enabled` once `current(login)` is true. From the
row's press action, send `setLoginItem(enabled=!login.enabled)`.

Windows starts the registered executable with its tray window hidden.
Wait for `current(login)` and check `!login.launchedAtLogin` before starting
work such as a screen capture. Changing the setting leaves the launch reason
alone. Opening an already running app brings its window forward.

The setting tracks registration for this user and executable. Turn it off
before moving the executable. Windows can also block a registered app in
**Settings → Apps → Startup**. Call `openLoginItemSettings()` to open that page.

## Show a reminder

`scheduleLocal` from `@exact/notifications` shows a Windows notification, called a toast. Add the package and its grant to `app.json`:

```json
{
  "app": { "id": "com.example.notes", "name": "Notes" },
  "packages": ["@exact/notifications"],
  "grants": ["notifications.deliver"]
}
```

```contract
use scheduleLocal, cancelLocal, ReminderAction, notificationclick, NotificationEvent from "@exact/notifications"
routes nav:
  home "/":
    note "/notes/:id"
component App:
  state latest = ""
  action receive(e: NotificationEvent):
    latest = `${e.id} ${e.action} ${e.reply}`
  action ask:
    scheduleLocal(id="note-42", title="Any edits?", actions=[ReminderAction(action="edit", title="Edit", placeholder=some("Your note"), textInputButtonTitle=some("Send"))])
  action remind:
    scheduleLocal(id="note-42", title="Review the draft", body="It is due today", tapUrl="/notes/42")
  action clear:
    cancelLocal(id="note-42")
  view:
    column gap=8 notificationclick=receive:
      text latest
      if top(nav).name == "note":
        text `Note ${top(nav).params.id}`
      button "Remind me" press=remind
      button "Ask for edits" press=ask
      button "Clear" press=clear
```

The toast appears when the call runs. A second call with the same `id` replaces it, and `cancelLocal` removes it. A click brings the running app forward, even when [the window is hidden](#keep-running-without-a-window). The app listens for clicks on its last 128 toasts.

**Remind me** posts a toast that opens `/notes/42`. If the app no longer has that page, the start page opens. A reminder with `tapUrl` skips `notificationclick`.

**Ask for edits** posts a toast with a text field. Type `Shorten the title` and press **Send** to see `note-42 edit Shorten the title` in the app. Clicking the toast body leaves `e.action` and `e.reply` empty. For a button without a field, set both `placeholder` and `textInputButtonTitle` to `none`. Write up to four buttons in Contract and omit `tapUrl` when using them.

To try a click after exit, run `exact build windows` and open the built `Notes.exe`. Press **Ask for edits**, close the app, then press **Win+N** and send the reply from Notification Center. Windows starts Notes and the first frame shows the reply. Try **Remind me** the same way to open Note 42. Replacing or cancelling a reminder retires the old click.

### Remind at a set time

Pass `at` for one time or `daily` for every day. This app reminds in an hour, and every morning until the person stops it:

```contract
use scheduleLocal, cancelLocal from "@exact/notifications"
component App:
  resource time = exactTime()
  action soon:
    scheduleLocal(id="tea", title="Drink some tea", at=time.epochAtZero + performanceNow() + 3600000)
  action everyMorning:
    scheduleLocal(id="walk", title="Go for a walk", daily="08:30")
  action stop:
    cancelLocal(id="walk")
  view:
    column gap=8:
      button "In an hour" press=soon
      button "Every morning" press=everyMorning
      button "Stop" press=stop
```

- While the app runs, it shows the toast itself, and a click works as above.
- After the app has closed, [Windows shows the toast](https://learn.microsoft.com/en-us/windows/apps/develop/notifications/app-notifications/app-notifications-scheduled) five seconds after its time. A click starts the built app. It opens the page in `tapUrl` or runs the root’s `notificationclick` handler, just like an immediate reminder.
- Windows drops a toast if the computer was off for more than five minutes after its time. The app shows it at its next start, one with `daily` once.
- If the computer slept through the time while the app was closed, the app cannot tell whether Windows showed the toast. It does not show it again unless the person has signed in since.
- `daily` follows the clock of the computer through daylight saving time and a new time zone. While the app is closed, Windows keeps the instants it was given, so a new time zone counts from the next start.
- Windows gets the next 30 days of a `daily` reminder at each start and after each day that the app runs. After 30 days without a start, the toasts stop.
- Deleting the app's folder does not stop the toasts that Windows holds. Offer a button that cancels them, as above.

[Remind at a set time](../../../@main/modules/PACKAGES.md#remind-at-a-set-time) lists the rules of every host.

### Registration and permission

**Portable apps.** The first post registers the sender's name, icon and click handler under `HKEY_CURRENT_USER\Software\Classes\AppUserModelId\<app.id>`. Windows finds the program through the corresponding `CLSID` key. If you move the folder or single executable, post again from the new location.

Before deleting this example, cancel any scheduled reminders, close the app and run `Start-Process .\Notes.exe -ArgumentList '--unregister-toasts' -Wait` in PowerShell to remove both registrations, the saved clicks and the toast icon. If the command names another copy that you already deleted, post a reminder from the remaining copy, close it and run the command again.

Development uses `<app.id>-dev` and hears clicks only while the app runs.

**MSIX packages.** If you package the build yourself, put the executable at the package root. Run `.\Notes.exe --toast-manifest | Out-String` in PowerShell and add the resulting `Extensions` element to the app's `Application` in `AppxManifest.xml`. If it already has an `Extensions` element, merge the two children and their namespace declarations. Windows registers the [toast activator and COM server](https://learn.microsoft.com/en-us/windows/apps/windows-app-sdk/migrate-to-windows-app-sdk/guides/toast-notifications) on install and removes them on uninstall.

Windows asks for no permission. If the person turns the app's notifications off in **Settings → System → Notifications**, no toast appears. To tell them, read the choice and read it again when they come back to the window:

```contract
use scheduleLocal, notificationStatus, NotificationStatus from "@exact/notifications"
type Page = { hasFocus: bool }
component App:
  resource page = exactPage() as shape Page
  resource permission = notificationStatus() as shape NotificationStatus
  action checkAgain:
    refresh permission
  action remind:
    scheduleLocal(id="note-42", title="Review the draft")
  task returned when page.hasFocus key=page.hasFocus:
    change(checkAgain)
  view:
    column gap=8:
      if permission.state == "denied":
        text "Turn on notifications for this app in Settings to get reminders."
      button "Remind me" press=remind
```

`permission.state` is `"granted"` or `"denied"`, never `"prompt"`. The same code runs on [the other hosts](../../../@main/modules/PACKAGES.md#exactnotifications), where the answer can also be `"prompt"`.

You can also call `scheduleLocal` with `id`, `title` and optional `body`, and `cancelLocal` with `id`, from `app.ts`. `exact test --target windows` shows no toast.

The build compiles the program on your computer, so it needs the tools that [an app's own module](#call-win32) needs.

For a count of unread notes, import `setAppBadge` and `clearAppBadge` from the same package in Contract. Call `setAppBadge(count=12)` to [show the number on the taskbar button](../../../@main/modules/PACKAGES.md#show-a-number-on-the-apps-icon). A count of zero or `clearAppBadge()` removes it. These calls use the same grant and need no toast or sender registration.

## Share text, a link or a file

`share` opens the share panel of Windows over the app's window, so a person can send a page to a nearby computer, a mail program or another app. `send outcome = share(…)` tells the page how it ended:

```contract
component App:
  mutation outcome as shape string
  action send:
    send outcome = share(title="Trip plan", text="Two days on foot", url="https://example.com/trip")
  view:
    column gap=8 padding=16:
      button "Share" press=send disabled=pending(outcome)
      if failed(outcome):
        text "The plan was not shared. Try again."
      elif outcome == some("completed"):
        text "Shared."
      elif outcome == some("handoff"):
        text "Passed to the other app."
```

- `"completed"`: the other app says that it has finished.
- `"cancelled"`: the person closed the panel.
- `"handoff"`: the person chose an app, came back to the window, and Windows did not say how it ended.
- `failed(outcome)`: nothing was shared. The panel is already open, the window is behind another one, a file is missing, or this Windows has no panel. The app's log says which.

Windows shows a title above what you share. Without `title=` it is the title of the window. An address that is no web page, such as `mailto:`, reaches the other app as text.

To share a file, save it under `app:/data/`, set an `app.id` and add `"grants": ["fs.read app:/data"]` to `app.json`. Then pass its path, as in `share(files=["app:/data/trip.csv"])`. [Open a link and share](../../../@main/modules/BUILTINS.md#open-a-link-and-share) has the limits and the `canShareFiles` field. Windows shares no picture of an element (`files=["#card"]`) and takes no `preview=`.

An app that calls `share` gets a program of its own, so the build needs the tools that [an app's own module](#call-win32) needs. `exact test --target windows` opens no panel.

## Hear a shortcut in any program

A shortcut in `aria-keyshortcuts` works while the app's window has the focus. The `global-shortcuts` module hears one while the person works in another program. Install it from the app's folder:

```sh
exact module install global-shortcuts
```

Add `"device.global-shortcuts"` to `grants` in `app.json`, and open the shortcut as a resource:

```contract
use GlobalShortcut, globalShortcut from "local/global-shortcuts"

component App:
  resource show = globalShortcut(keys="Control+Shift+F9") as shape GlobalShortcut
  task follow key=show.presses:
    change(pressed)
  action pressed:
    if show.presses > 0:
      focus()
  view:
    text (show.reason == "" ? "Press Ctrl+Shift+F9 in any program" : "Those keys are not free")
```

`presses` counts the presses, and the task runs an action when the count grows. A key that is held down counts once, and releases are not reported. The app has the keys while the resource is open, and a `when` gate opens and closes it. Combine it with [an icon](#put-an-icon-in-the-notification-area) or `keepRunning`, so that the app also hears the keys without a window.

Write the keys as in `aria-keyshortcuts`, with `Mod` or `Control` for Ctrl and `Meta` for the Windows key. No other program hears them while the app has them, so a key that people type or move with needs Ctrl, Alt or the Windows key. If the app cannot have the keys, `registered` is `false` and `reason` says why:

| `reason` | Meaning |
| --- | --- |
| `taken` | Another program, or another resource of the app, has them. |
| `reserved` | Print Screen alone opens the screen capture of Windows. The person can turn that off in Settings under Accessibility, Keyboard. |
| `unsupported` | They are not a shortcut that Windows accepts. |

The module is a Rust file in your app, so the build needs the tools that [an app's own module](#call-win32) needs.

## Take a picture of every display

The `screen-capture` module takes a still of all displays at one moment, when your app asks. Together with an [overlay](#cover-every-display) and a [shortcut](#hear-a-shortcut-in-any-program), it can freeze the screen for a color picker, a ruler or a screenshot tool. Install both modules from the app's folder:

```sh
exact module install global-shortcuts
exact module install screen-capture
```

Add both grants to `app.json`, and make the window an overlay that outlives its closing:

```json
{
  "app": { "id": "com.example.capture", "name": "Capture" },
  "grants": ["device.global-shortcuts", "device.screen-capture"],
  "host": { "windows": { "window": { "kind": "overlay", "keepRunning": true } } },
  "packages": ["local/global-shortcuts", "local/screen-capture"]
}
```

This page takes the stills when the person presses Ctrl+Shift+F9, lays each one over its display and names the pixel under a press:

```contract
use GlobalShortcut, globalShortcut from "local/global-shortcuts"
use Snapshot, captureScreens, releaseScreens from "local/screen-capture"

type Size = { width: number }
type Page = { visibilityState: string }

component App:
  state picked = "Press a pixel"
  resource keys = globalShortcut(keys="Control+Shift+F9") as shape GlobalShortcut
  resource window = exactViewport() as shape Size
  resource page = exactPage() as shape Page
  mutation released as shape bool then dismiss on failed(e):
    hideWindow()
  mutation taken as shape Snapshot then show
    on failed(e):
      focus()
  task follow key=keys.presses:
    change(pressed)
  action pressed:
    // While the window is open, it would be in the picture.
    if keys.presses > 0 && page.visibilityState == "hidden":
      send taken = captureScreens()
  action show:
    picked = "Press a pixel"
    focus()
  action pick(left: number, top: number, size: number, e: MouseEvent):
    picked = `Pixel ${left + floor(e.offsetX * size + 0.5)}, ${top + floor(e.offsetY * size + 0.5)}`
  action leave:
    send released = releaseScreens()
  action dismiss:
    hideWindow()
  view:
    column position="absolute" inset=0:
      if failed(taken):
        text "Windows gave no picture"
      else:
        match taken:
          some(all):
            // The display's pixels in one pixel of the page.
            let size = all.width / window.width
            for d in all.displays key=d.image:
              button position="absolute" left=((d.left - all.left) / size) top=((d.top - all.top) / size) press=pick(d.left, d.top, size):
                image `${d.image}` width=(d.width / size) height=(d.height / size) alt="A display"
            text `Pointer ${all.pointerX}, ${all.pointerY}`
            text picked
          none:
            text (keys.registered ? "Press Done. Then press Ctrl+Shift+F9 at any time." : "Ctrl+Shift+F9 is not free")
      button "Done" aria-keyshortcuts="Escape" press=leave
```

In [a Windows test](../testing.md), give `captureScreens()` a PNG with `answer call "captureScreens" with {"image":"display.png"}` as the first step. Without a picture the call fails. The test program never captures your desktop.

`captureScreens()` answers after it has saved a PNG for each display, and the overlay opens then. `left`, `top`, `width` and `height` are pixels of the display, also in the snapshot around all of them. A display to the left of or above the primary one has negative values. `scale` is the display's scale in Windows, such as 1.5, and the primary display comes first.

To read the pixels in a Windows Rust canvas, add `"fs.read app:/data/modules/screen-capture"` to the grants in `app.json`. Pass the address with `canvas surface=editor(source=d.image)` and declare `Arg::string("source")` in the drawer’s `ARGS`. In `Surface::args`, open the PNG while the snapshot is live.

```rust
let file = cx.open_granted_file(args.string("source")?)?;
let input = std::io::BufReader::new(file);
```

Pass `input` to your PNG decoder. The file is read-only. Drop the decoder when you have the pixels so that its handle won’t keep the file alive after `releaseScreens()`.

The overlay uses one scale for all displays. Divide the snapshot width in pixels by the window width in layout units to get that scale. DirectWrite uses whole layout cells for hit testing. The `pointerdown`, `pointermove`, `pointerup` and `press` events report fractional offsets. Finish a drag with the offsets from `pointerup` because the pointer can travel beyond the last move. The bitmap renderer scales coordinates by the displayed frame size. Multiply each offset by the scale and round to the nearest pixel before adding the display origin. At 150% scale, offsets of 0 and ⅔ in the same layout cell identify pixels 0 and 1.

### Save an existing screenshot

To save an existing PNG without opening a picker, run `exact module install screenshots`. In `app.json`, give the app permission to read the source and create files in Screenshots. For this example, set `"grants": ["fs.read app:/data/shot.png", "fs.write screenshots:/"]`. Write `fs.write screenshots:/` exactly as shown, with one space. The file must already exist in the app’s data folder.

```contract
use saveScreenshot from "local/screenshots"

component App:
  mutation result as shape string
  action save:
    send result = saveScreenshot(path="app:/data/shot.png", destination="screenshots:/Shot.png")
  view:
    column:
      button "Save" press=save disabled=pending(result)
      if failed(result):
        text "Save failed"
      else:
        text (result ?? "")
```

Windows supplies the current Screenshots folder on each save, including when it points to OneDrive. Give `destination` a single file name after `screenshots:/`. The result is `"saved"` for a new file or `"exists"` if the name was taken. The first file stays intact. Other errors fail the mutation.

### Mark a region

With [`pointerdown`, `pointermove` and `pointerup`](../interactions.md#track-one-hold), a selection can follow the mouse. Here `Region` is a layer that can lie over the stills above. It also gets the moves outside its box, until the person lets go:

```contract
component App:
  view:
    Region(size=1)

component Region(size: number):
  state held = false
  state left = 0
  state top = 0
  state x = 0
  state y = 0
  action start(e: PointerEvent):
    held = true
    left = e.offsetX
    top = e.offsetY
    x = e.offsetX
    y = e.offsetY
  action pull(e: PointerEvent):
    if held:
      x = e.offsetX
      y = e.offsetY
  action finish(e: PointerEvent):
    held = false
    x = e.offsetX
    y = e.offsetY
  view:
    let wide = max(left, x) - min(left, x)
    let tall = max(top, y) - min(top, y)
    box position="absolute" inset=0 pointerdown=start pointermove=pull pointerup=finish:
      box position="absolute" left=min(left, x) top=min(top, y) width=wide height=tall background-color="#3366ff55"
      text `${floor(wide * size)} by ${floor(tall * size)} pixels`
```

In the page above, add `Region` below `App`, and put `Region(size=size)` after the loop over the displays. The layer takes the press in place of the stills, so make each `button` a `box` without `press`. A region starts at `all.left + floor(min(left, x) * size)` and `all.top + floor(min(top, y) * size)` in the pixels of all displays.

Set `cursor="crosshair"` on the selection layer. If the same box can move a selection, use `cursor=(moving ? "move" : "crosshair")` with a boolean state named `moving`. Use `ns-resize` on the top and bottom edges, `ew-resize` on the sides, `nwse-resize` on the top left and bottom right corners, and `nesw-resize` on the other two corners. A handle with only a cursor leaves the drag to the layer underneath. Set `cursor="default"` on the toolbar to restore the arrow.

### What is in the picture

The picture shows what the displays show, without the pointer. Hide your own window first, as the page does. A window that [protects its content](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwindowdisplayaffinity), as some video players and password managers do, is black or missing. On an HDR display the colors are those Windows gives to programs without HDR. An `image` shows a still of 3840 by 2160. It can show a larger one of up to 16 megapixels if the PNG is at most 32 MiB, and none of 7680 by 4320.

Call `releaseScreens()` on cancel or after a successful copy or save. It closes the module's handles to the last capture without taking a picture. It returns true if it held any stills and false otherwise. Done and Escape wait for the call to finish and hide the window even if the call fails. If saving fails, skip the call so the person can retry.

Windows deletes each PNG in the app's folder under `%LOCALAPPDATA%` when its last handle closes. The next `captureScreens()` call or process exit also closes the handles, even if capture fails or the app crashes. After a power loss, the next capture cleans up any remaining files.

### How long it takes

On a small Windows 11 desktop computer, the page called the module 33 ms after the shortcut. Windows then copies the screen, and the picture is fixed. Microsoft publishes no time for this copy, and it depends on the graphics card and the number of pixels. Saving comes after it: a still of 3840 by 2160 took 105 ms with windows and text, and 470 ms with a photo over the whole display. The person sees the overlay after that.

To time the copy on your own displays, run this in Windows PowerShell. It copies the screen five times, keeps no picture and prints only the milliseconds:

```powershell
Add-Type -AssemblyName System.Drawing, System.Windows.Forms
Add-Type -Namespace Win -Name Dpi -MemberDefinition '[DllImport("user32.dll")] public static extern bool SetProcessDPIAware();'
[void][Win.Dpi]::SetProcessDPIAware()
$all = [Windows.Forms.SystemInformation]::VirtualScreen
$copy = New-Object Drawing.Bitmap $all.Width, $all.Height
$to = [Drawing.Graphics]::FromImage($copy)
1..5 | ForEach-Object { (Measure-Command { $to.CopyFromScreen($all.Location, [Drawing.Point]::Empty, $all.Size) }).TotalMilliseconds }
$to.Dispose(); $copy.Dispose()
```

## What Windows shows

| Area | Runs | Refused by the check |
| --- | --- | --- |
| Text | Headings, paragraphs with mixed styles, inline links, `press` and `hover`, lists, `sans-serif`, `serif` and `monospace`, [bundled fonts](../styles.md#bundled-fonts), spacing, underline, line limits, [`truncationchange`](../styles.md#offer-the-full-text-when-a-label-is-cut) and `text-transform` | A `font-family` that starts with a font the app does not bundle |
| Layout | Columns, rows, grids, `scroll`, long lists with `reachstart` and `reachend`, sticky headers, scroll snapping with [`scroll-snap-stop`](../interactions.md#rest-on-a-card-or-a-page), and the events [`scroll`, `scrollend`](../interactions.md#scrolling), [`scrollsnapchange`](../interactions.md#know-which-card-a-scroll-rests-on), [`refresh`](../interactions.md#pull-to-refresh), which F5 sends too, and [`resize`](../contract-grammar.md#scrolling-and-layout) | A scrolling `overflow` that changes with state |
| Fields | Text, search, email, telephone, URL, number and password fields and `textarea` with optional `rows`, [a hint with its own colour and size](../styles.md#parts), [`markup="markdown"` and a formatting toolbar](../controls.md#show-a-long-value-on-several-lines), and [`paste`](../contract-grammar.md#clipboard) with plain and formatted text | `field-sizing="content"` in a `textarea`, `markup` on `text`, and date and time inputs |
| Files | `input type="file"` with `accept`, `multiple` and `webkitdirectory`, and [`showPicker`](../controls.md#which-control-each-host-draws) with the `id` of a file input, a `color` input or a `select`. [Files, text and links from other apps](../interactions.md#take-files-text-and-links-on-windows) with `dropAccept`, `drop`, `dragenter`, `dragover` and `dragleave` | Drag sources, `dropReject`, and `showPicker` with the `id` of a `color` input or a `select` with a literal `display="none"` |
| Controls | Buttons, checkboxes, radio buttons, switches, sliders, `select`, `input type="color"`, progress bars, and `details` with a `summary`, `open` and `toggle` | `details` missing `open` or `toggle` |
| Pointer | `press` (use `stopPropagation()` to keep a press or key from reaching an enclosing control), [`hover` with a boolean and an optional `PointerEvent` or `HoverEvent`](../interactions.md#place-a-card-beside-the-hovered-element), and [`pointerdown`, `pointermove`, `pointerup` and `pointercancel`](../interactions.md#track-one-hold) from the mouse, [`contextmenu`](../interactions.md#open-a-menu-at-the-pointer), and [`pan`, `panrelease` and `pancancel`](../interactions.md#drag-a-divider) with a literal `touch-action` | `wheel`, `gesture`, `-exact-pan-start`, `dblclick`, `longpress` and the swipes |
| Pictures | Packaged PNG, JPEG and static WebP, other packaged formats with a Rust decoder, pictures over HTTP, [JPEG photos up to 64 megapixels](#show-large-photos), [HEIC and AVIF photos](#show-heic-and-avif-photos), `symbol:` icons, and SVG whose [shapes follow data](../motion.md#animate-a-drawing) | Animated vectors |
| Video | [MP4 and HLS](#play-part-of-a-video), posters, playback of a part or a list of cuts, loops, `fastSeek`, and the events `play`, `playing`, `pause`, `seeked`, `ended`, `error`, `timeupdate`, `durationchange` and `ratechange` | Built-in controls and a separate `audio` element |
| Documents | [`iframe`](#show-an-html-document) with an HTML file of the app, a `data:text/html` source or a [web page](#show-a-web-page), `reload`, `navigate`, `traverseHistory`, `stopLoading`, the [events of a web page](../contract-grammar.md#frames-and-canvases), and [messages](#exchange-messages-with-a-document) between a document's scripts and the app | The events of a web page on a document of the app, except `navigate` with `sandbox=""` |
| Motion | `translate`, `rotate`, [`scale`](../motion.md#animate-a-change-with-transition), a 2D `transform` list and `transform-origin`. [`transition` and `keyframes`](#move-an-awning) play these transforms, [`visibility`](../motion.md#hide-a-panel-after-it-has-closed), `opacity` and `background-color`, also on exit. | Transitions and `keyframes` of other properties, `-exact-layout-transition`, `sharedElement`, 3D transforms, and `box-shadow`, `text-shadow` and `filter` without the [uniform renderer](#before-you-ship) |
| Dialogs | `dialog`, alerts, `showModal(id)`, `close(id)`, [hints](#show-a-hint), [panels, menus and submenus](#open-a-menu-from-a-button) from a button or with `showPopover`, `togglePopover` and `hidePopover`, their `toggle`, menus that `contextPopover` names, and menus of [icons](#put-an-icon-in-the-notification-area) | Submenus of an icon, and fields, links and pictures other than a `symbol:` image in a button inside a system menu of the page |
| Commands | `copyText`, `openURL`, `saveFile` with text, [`showFile`](../../../@main/modules/BUILTINS.md#show-a-file) from a press, `setScheme`, [`setMode`](../forma.md#app-modes), [`setDial`](../forma.md#let-a-person-change-a-dial), [`setLocale`](../contract.md#translated-text), [`setSelectionRange` and `setRangeText`](../contract-grammar.md#focus-and-selection), `motion(id, then=action)`, `motion(transition="none")`, `focus`, `blur`, `scrollIntoView` with an `id` or with [the key of a row](../pitfalls.md#scrolling-to-a-row-does-nothing), `scrollBy`, `close()`, `hideWindow()`, `exitFullscreen()` and [`requestFullscreen()`](../windows.md#show-the-window-full-screen) for the window, and [`openWindow`](#open-another-window) | `then=` in `scrollIntoView` and `setSelectionRange` with `then=` |
| Facts | `exactTime()`, `exactViewport()`, `exactPage()` (whose `platform` is `"windows"`), `exactFrames()` (`updates` and `late` are both `0`), `exactGeometry()` for `scroll.visibleKeys` alone, and `exactSurface()` in an app with a Rust `canvas` | `exactDelivery()`, `exactCanvasPerformance()`, `exactSurface()` without a Rust `canvas`, other `exactGeometry()` fields, and `prefersReducedResourceUsage` in `exactViewport()` |
| Keys | [`keydown`, `keyup` and `keycapture`](../interactions.md#keyboard), [`focusin` and `focusout`](../contract-grammar.md#focus) from text fields, `aria-keyshortcuts`, [`tabindex`](../accessibility.md#focus), and the arrows in [toolbars and grids](../controls.md#toolbars-and-grids) and in [radio groups, listboxes and trees](../controls.md#tabs-and-segmented-choices) | `keydown`, `keyup` and `keycapture` on an element that cannot have the focus, such as a picture or plain text without `tabindex` |
| Canvas | A `canvas` whose Rust drawer is listed under [`surfaces`](../../../@main/contract/reference/APP-JSON.md#packages-and-modules) in `app.json`, with `color(…)` arguments, `postMessage`, `message`, `error`, `exactSurface()`, literal `touch-action` (`auto`, `none`, `pan-x` or `pan-y`), `inputmode` (`"text"` or `"none"`), and [saving a PNG](../contract-grammar.md#save-a-picture-of-a-canvas) with `captureScreenshot` and `capture` | A bare `canvas`, a game under `worlds`, `@exact/shader`, a `canvas` in a transformed box, and `captureScreenshot` or `capture` without a Rust surface |
| Logic | Actions, routes, [TypeScript functions](../typescript.md), which can [send a request](../typescript.md#what-a-function-can-use) in a mutation, and the app's [own Rust](#call-win32), including [GPU canvases](../../../@main/contract/reference/docs/recipes/gpu-module.md). From standard packages, a Contract action can [copy text, HTML or a link](../../../@main/modules/PACKAGES.md#copy-html-or-an-address), [paste text at the selection](../../../@main/modules/PACKAGES.md#exactclipboard) with `readText` and `setRangeText`, follow `clipboardKinds` or call [`writeImage`](../../../@main/modules/PACKAGES.md#copy-a-picture-by-its-address), a button press can call [`readImage`](../../../@main/modules/PACKAGES.md#paste-a-picture), [`scheduleLocal` and `cancelLocal`](#show-a-reminder) show and remove a reminder, [`notificationStatus` and `requestNotificationPermission`](../../../@main/modules/PACKAGES.md#exactnotifications) tell whether the app may show one, and Contract actions can set and clear the taskbar count with `setAppBadge` and `clearAppBadge`. Apps can use [`@exact/login-item`](../../../@main/modules/PACKAGES.md#exactlogin-item) and [`@exact/app-icon`](../../../@main/modules/PACKAGES.md#exactapp-icon), whose `setAppIcon` passes the check but always fails. | Native views and other `@exact/` package operations |

### Move an awning

To hang an awning from its top edge, set the origin there. The stretch and shear leave that edge in place and move the bottom edge about 4.4 pixels to the left. This one sways as the window opens, and then leans when a person presses the button.

```contract
keyframes awningSway:
  0% transform="skewX(-3deg) scaleY(1.06)"
  35% transform="skewX(2deg) scaleY(1)"
  65% transform="skewX(-1deg) scaleY(1)"
  100% transform="skewX(0deg) scaleY(1)"

component App:
  state leans = false
  action lean:
    leans = !leans
  view:
    column align-items="start" gap=24 padding=24:
      box animation="awningSway 1500ms ease-out" transform-origin="50% 0":
        box width=200 height=80 background-color="AccentColor" transform=(leans ? "skewX(-3deg) scaleY(1.06)" : "none") transform-origin="50% 0" transition="transform 300ms ease"
      button "Lean" press=lean
```

A change in the middle of a transition turns around from what the window shows. Write `transition` and `animation` as a literal or a choice of literals. With Animation effects off in the system's settings, the window shows the end at once. A window at rest draws no frames.

Give a message `-exact-exit-animation` to fade it out. Its picture, including icons and images, stays over its siblings. The message leaves the layout and the accessibility tree at once and takes no more input. Press Toggle again during the fade and the message [fades back in from there](../motion.md#bring-an-element-back-during-its-exit). Hiding the container or closing its dialog ends the fade. In a popover, put the exit on a message inside it. Windows draws the popover itself in a separate layer and refuses an exit on it.

```contract
keyframes leave:
  to opacity=0 translate="0px -12px"

component App:
  state shown = true
  action toggle:
    shown = !shown
  view:
    column padding=16 gap=8:
      button "Toggle" press=toggle
      if shown:
        text "Update ready" -exact-exit-animation="leave 200ms ease-in both"
```

The transform moves text, pictures, vectors, children and clips together. Presses and hover follow the drawn shape. For `translate` and `transform-origin`, use a literal or a choice of literals such as `translate=(open ? "12px 0" : "0 0")`. For a conditional rotation, test a boolean or compare a number in state, as in `rotate=(open ? 45 : 0)`. To turn inline text, transform the box around the paragraph. Keep text fields, sliders, `iframe`, `canvas`, `video`, scroll views, lists and sticky or fixed boxes outside a box that transforms or plays an exit. For a dialog, transform a box inside it. A `dialog` itself can play `opacity` and `background-color` when it has a literal `background-color` that is not transparent.

A field's Enter key, input method and undo work as in other Windows programs. Links to web addresses open in the person's browser. The window follows the system's light or dark setting until the app calls `setScheme`. The system's text size enlarges the whole page, and a contrast theme replaces the app's colors with the person's. A [run-time dial](../forma.md#let-a-person-change-a-dial) recolors text, fills, borders, drawings, tinted pictures, text fields and buttons. Screen readers can read the page and use its controls through UI Automation.

Click a file input or focus it and press Enter or Space to open the system **Open** dialog. Windows reads `accept` each time to build the **Matching files** filter. Try choosing two pictures, then press **Choose CSV instead** and press the file button again. You can switch to **All files** in the dialog, so check the contents before importing.

```contract
component Import:
  state types = "image/*"
  state names = ""
  state problem = ""
  action csv:
    types = ".csv, text/csv"
  action picked(files: Picked[]):
    names = files.slice(0, 64).map(f => f.name).join(", ")
    problem = ""
  action failed(message: string):
    problem = message
  view:
    column:
      button "Choose CSV instead" press=csv testId="csv"
      input type="file" accept=types multiple change=picked error=failed aria-label="Import files" testId="files"
      text names
      text problem
```

To open the dialog from your own button or menu, give the input an `id` and [call `showPicker`](../controls.md#which-control-each-host-draws). A `keydown` action can call it too. The dialog opens only while the window is in front. A choice in the menu of a [notification area icon](#put-an-icon-in-the-notification-area) brings the window back first, also when it was hidden or minimized.

Choosing files counts as a press, so `input` and `change` can call `copyText` or `openURL`. If the copy fails, `error` can use the same press. Cancelling or failing to open the dialog gives no press. You can move to a text field during the copy. Switching to another window ends the press, even if you switch back.

Cancel keeps the previous selection. If any copy fails, only `error` runs. Choose up to 64 files at once. The window keeps up to 10,000 files or 512 MiB in all. To [send a file](../typescript.md#send-an-app-file), use the `path` of its [`Picked` record](../contract-grammar.md#records-and-lists) in the same window. A file input can also [take a whole folder](#choose-a-folder).

A `progress` bar reports its percentage to screen readers. Without a value, it shows a still ring and reports no percentage.

### Keep pictures that need a token

If a picture needs a token, [declare a source that answers `Image`](../contract.md#show-a-picture-that-needs-a-header). The resource holds the picture in memory. To reuse a thumbnail across launches and token changes, set `host.windows.pictureCache` as in that example. The app can also write to its server, follow a stream and answer resources from its own code. For example, this library shows a name from `app.rs`, keeps its thumbnails and sends a like.

```contract
source thumb(id: string, token: string) -> Image:
  url "https://photos.example.com/api/{id}/thumb"
  header "Authorization" "Bearer {token}"

source like(id: string) -> number:
  url "https://photos.example.com/api/likes"
  method "POST"
  body json

component App:
  state userId = "one"
  state token = "demo"
  state shown = ["a1", "a2", "a3"]
  resource title = library() as shape string else empty()
  resource pictures = thumb(id, token) for id in shown
  mutation liked as shape number
  action love(id: string):
    send liked = like(id)
  action leave:
    userId = ""
    token = ""
    shown = []
  view:
    column:
      text title
      for id, i in shown key=id:
        button aria-label=`Like ${id}` press=love(id):
          image (pictures.at(i)?.src ?? "") alt=id width=120 height=120
      button "Sign out" press=leave
```

```rust
// app.rs
use exact_app::Error;

#[derive(Default)]
struct App;

exact_app::export!(App: library);

impl App {
    async fn library(&self) -> Result<String, Error> {
        Ok("Photos".into())
    }
}
```

```json
{
  "app": { "id": "org.example.photos", "name": "Photos" },
  "host": {
    "windows": { "pictureCache": { "account": "userId", "sources": ["thumb"] } }
  }
}
```

An app with code of its own, a native module, a declared stream, an `iframe` or a video compiles a program with the store, as [Install the tools](#install-the-tools) describes. For any other app, install the ready-made one from the clone. `exact setup` does not ask for it.

```powershell
$env:CARGO_ENCODED_RUSTFLAGS = "-Ctarget-feature=+crt-static"
cargo install --locked --path host/windows/app --bin exact-windows-picture-cache --features picture-cache
```

The store keeps only what the sources in `pictureCache` download. A picture that your Rust or TypeScript fetches is yours to save. `exact check windows` refuses `pictureCache` beside `local` under `host.windows`, because sample rows answer every source and nothing is downloaded.

For a file you manage yourself, [save the reply to an app file](../typescript.md#save-a-reply-to-an-app-file) from a mutation in `app.ts`. Set a unique `app.id` in `app.json` so the files belong to this app. Give the function a grant for the server and one for the folder.

```ts
import { fetch } from "exact:http";

export const grants = `net.fetch https://photos.example.com
fs.write app:/data/photos`;

export function cover(token: string): string {
  const reply = fetch("https://photos.example.com/thumbs/1", {
    headers: { Authorization: "Bearer " + token },
    exactBodyTo: "app:/data/photos/7/1.png"
  });
  if (!reply.exactBodyTo) throw new Error("Could not load the cover");
  return reply.exactBodyTo.path;
}
```

Show the returned path in an `image`. Here `7` identifies the account. Give each account and picture version its own path, since changing a file under the same name does not update a visible picture. When the token changes, keep showing the same path. Each call downloads the file again. Remove the picture from the page on sign-out. The file stays on disk.

## Play short sounds

An app plays its [declared sounds](../contract-grammar.md#theme-font-sound-and-other-resources) in its window. With `at=`, two sounds keep their distance to the sample:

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

Install the ready-made program with the player from the clone. `exact setup` does not ask for it. An app without a sound gets a program without the player.

```powershell
$env:CARGO_ENCODED_RUSTFLAGS = "-Ctarget-feature=+crt-static"
cargo install --locked --path host/windows/app --bin exact-windows-sounds --features sounds
```

An app with code of its own, a native module, a declared stream, an `iframe` or a video compiles a program with the player, as [Install the tools](#install-the-tools) describes.

- `exact build windows` puts the WAV files into `app.exact`, or into the program itself when `--out` names an `.exe`. Together they can have at most 64 MiB.
- The output holds about 40 ms of sound, so a press is heard a little more than 40 ms after it. To play on a beat, set `at` further ahead than that.
- Sounds play on the default output of Windows, at the volume that the person set for the app. When the default changes or is unplugged, they go on at the new one.
- The first sound opens the output, which closes 5 seconds after the last one. Without an output the sound is lost, and the next press looks for one again.
- A minimized or hidden window goes on playing. Closing the window ends its sounds.

## Play part of a video

You can bundle MP4 files in `assets/`, together at most 64 MiB. Windows needs a decoder for them. For example, use H.264. Write the path on the `video`. Give it a width and height. The app can also show an `image` or an `svg`, and copy and paste pictures with [`writeImage` and `readImage`](../../../@main/modules/PACKAGES.md#paste-a-picture). A box with a transform cannot hold the video.

```contract
component App:
  state start = 0
  state stop = 2.5
  state status = "Starting"
  action started(seconds: number):
    status = "Playing"
  action stopped:
    status = "Paused"
  action wave:
    start = 2.5
    stop = 4
  view:
    column:
      image "assets/badge.png" alt="" width=24 height=24
      video "assets/character.mp4" muted=true autoplay=true startTime=start endTime=stop loop=true playing=started pause=stopped width=240 height=320
      text status
      button "Wave" press=wave
```

Put a PNG named `badge.png` beside the movie. The player sends `play` when it starts or resumes. Once a frame arrives, `playing` gives the position in seconds. Use `pause` to update your controls when playback stops and `seeked` to clear a seek indicator. A loop or a move to the next part sends no `seeked`.

The first 2.5 seconds repeat until you press Wave. The current pass finishes, then the next part plays from 2.5 seconds up to, but excluding, 4 seconds. It repeats until you choose another part. The app receives `ended` when a part finishes without repeating. To change parts immediately, give the video an `id` and call `fastSeek` with that id and a time inside the new part.

To play several parts of one bundled MP4, give `-exact-video-cuts` a list of start and end times in seconds. Windows prepares the picture and sound together. Use a path under `assets/` or a choice of such paths. Leave out `startTime`, `endTime` and `loop`.

Try this with [the four-second numbered video](../../../@main/web/tests/fixtures/video-part/assets/numbers.mp4) saved as `assets/numbers.mp4`.

```contract
component App:
  state second = 0
  state ends = 0
  action tick(at: number):
    second = at
  action count:
    ends = ends + 1
  action jump:
    fastSeek("clip", 2.5)
  view:
    column:
      video "assets/numbers.mp4" id="clip" -exact-video-cuts="1:2,3:3.5" autoplay=true timeupdate=tick ended=count width=256 height=64
      text `Second ${second}, cuts played ${ends}`
      button "Skip to the second cut" press=jump
```

The player shows frames 30–59 and 90–104. Each cut sends its exclusive end through `timeupdate`, then sends `ended`. Positions stay in seconds of the file. The jump to 2.5 lands at 3, and `durationchange` reports 4. A seek to 3.5 or later holds frame 104. To edit the preview, [bind the list to a string](linux.md#preview-a-list-of-cuts). A new list starts at `currentTime` or at its first cut.

For a feed, give each video an HTTPS address for an MP4 or an HLS playlist ending in `.m3u8`. Write it directly, keep it in state or read it from data. Here the feed, videos and covers share a server. Replace the feed address with one that returns an array of clips.

```contract
type Clip = { id: string, url: string, cover: string }

source feed() -> Clip[]:
  url "https://example.com/feed.json"

component App:
  resource clips = feed()
  view:
    list virtualized=true height=720 estimated-item-height=360:
      for clip in clips key=clip.id:
        video clip.url poster=clip.cover -exact-video-start="best" autoplay=true muted=true playsinline=true width=640 height=360 object-fit="cover"
```

If the videos come from another server, put a grant such as `"net.fetch https://cdn.example.com"` in the `grants` array in `app.json`. The check applies to the address you give the player. Windows follows redirects and resolves the entries in a playlist. A video address from data that lacks permission sends `error`, as does a movie the player cannot open.

A `video` can stand in an `if`, a `for`, a route or a component. This page shows a preview only after a press:

```contract
component App:
  state open = false
  action toggle:
    open = !open
  view:
    column:
      button (open ? "Close preview" : "Open preview") press=toggle
      if open:
        Preview(name="assets/preview.mp4")

component Preview(name: string):
  view:
    video name autoplay=true muted=true loop=true width=320 height=180
```

When a video leaves the page, its player and its last picture go with it. When it comes back, it starts from the beginning.

Up to four visible videos have players at once, the first four on the page. The others show their `poster` until a player is available. If the page has several videos, one that scrolls out of view or becomes fully transparent stops, and it starts from the beginning when it returns. A video that is alone on the page plays on out of view. Changing `src` cancels the old load. While `src` is empty, nothing plays and no `error` runs. Use `durationchange` for the length in seconds and `timeupdate` for the current position.

On an unmetered connection, `-exact-video-start="best"` asks Windows to start with the largest HLS rendition that fits the box in screen pixels. With `object-fit="cover"`, one dimension can extend beyond the box. If none fits, the player starts with the smallest. Give each rendition a `RESOLUTION` and `BANDWIDTH`. For a master larger than 128 KiB or a metered connection, Windows chooses the start. It can change quality during playback.

The next video with `-exact-video-start="best"` in the same window starts at the largest rendition that both fits its box and needs at most 80% of the best rate of the last four segments, if they came in the last 30 seconds. In the feed above, after a segment that came at 2 Mbit/s, a clip with 360p at 0.9 Mbit/s and 1080p at 6 Mbit/s starts at 360p, also in a large box. If no rendition that fits needs so little, it starts at the cheapest of them. The app compares `AVERAGE-BANDWIDTH` if the playlist has it, and `BANDWIDTH` otherwise. A clip that is already loading keeps its start.

With or without the attribute, and on a metered connection too, the app asks Windows to go no higher than the smallest rendition that fills the box in screen pixels, because a larger one looks no sharper there. The limit follows the box when it changes. With `object-fit="none"` there is no limit, because each rendition shows at its own size. A master larger than 128 KiB has no limit either.

## Choose a folder

With `webkitdirectory=true` the button opens the system's folder dialog. `change` receives every file in the folder and its subfolders that `accept` takes:

```contract
component Album:
  state count = 0
  state photos = ""
  state problem = ""
  action picked(files: Picked[]):
    count = files.length
    photos = files.slice(0, 20).map(f => f.relativePath).join(", ")
    problem = ""
  action failed(message: string):
    problem = message == "too-many-files" ? "Choose a folder with at most 10,000 photos." : "Could not read the folder."
  view:
    column:
      input type="file" webkitdirectory=true accept="image/*" change=picked error=failed aria-label="Import album" testId="album"
      text `${count} ${count == 1 ? "photo" : "photos"}`
      text photos
      text problem
```

Windows skips symbolic links and junctions, so nothing outside the folder is read. It also skips a file that the person may not read or that another program has locked. Choose a folder inside a drive: a whole drive such as `D:\` has no name for `relativePath` to begin with and fails with `"copy-failed"`.

A file that is only in the cloud, for example in OneDrive, counts as part of the folder. Windows downloads each one that matches `accept` when the app copies it, so a large folder can take a while. If a download fails, the app gets no files and `error` receives `"copy-failed"`.

## Show large photos

An `image` can show a JPEG straight from a phone or a camera. Nothing needs to be set. The window decodes a picture when it is in the view or less than one view away, into the pixels that its box shows, and decodes it again when the box grows. The layout keeps the size of the original, and the photo is turned as the camera recorded. A PNG or a WebP with an EXIF orientation is turned too.

A network picture downloads when the page mounts it. Its `load` action runs once the file is there, also for a picture that waits for the view to be decoded. The window keeps up to 64 MiB of the downloaded files, so it can decode them later and show more detail as a box grows. It drops the oldest file first and downloads that again when it needs it.

| Picture | Largest file | Most pixels |
| --- | --- | --- |
| Baseline JPEG, the usual kind, in color or gray | 32 MiB | 64 megapixels |
| Progressive or CMYK JPEG, PNG and static WebP | 8 MiB | 4 megapixels |

The files of an app's package share 16 MiB. A picture above 4 megapixels uses at most 8 megapixels in the window, so a larger box stretches it. A picture that [a module saved](#call-win32) has limits of its own.

Give the address that the picture's server documents, also when it redirects, as many image services do:

```contract
component App:
  view:
    main:
      image "https://picsum.photos/id/237/600/400" alt="A black puppy" width=300 height=200
```

Windows follows up to five redirects, to any server but only over HTTPS. With one more, or one that does not lead to HTTPS, the picture fails and `exact dev windows` prints `redirect-admission` with the reason. A [source that answers `Image`](../contract.md#show-a-picture-that-needs-a-header) follows no redirect, so its header reaches no other server.

When a picture cannot be shown, its place stays empty and its `error` action runs once. If the picture exceeds a limit in the table, the action's `string` parameter names that limit, and `exact dev windows` prints the same reason. If the reply could not be read, the parameter is `error`.

```contract
component App:
  state problem = ""
  action failed(reason: string):
    problem = reason
  view:
    column:
      image "https://example.com/IMG_0001.jpg" width="100%" height=400 object-fit="contain" alt="The lake at dawn" error=failed
      if problem != "":
        text problem
```

## Show HEIC and AVIF photos

An `image` can show a HEIC or AVIF still from the web, or one that the app's [own Rust](#call-win32) saved. Windows decodes it with extensions from the Microsoft Store: the HEIF Image Extensions, and the HEVC Video Extensions for HEIC or the AV1 Video Extension for AVIF.

An app with a [Rust decoder](#use-a-rust-crate) can also show these photos without the extensions and open photos from the package, a file input or a [`source` that returns an `Image`](../contract.md#show-a-picture-that-needs-a-header). If neither decoder can read the file, the image's place stays empty and its `error` action runs, so the page can show another picture or a text there. Screen readers still read the `alt`. The rest of the app goes on, and `exact dev windows` prints one line with the reason and the extensions.

A photo from the web or the package can have 8 MiB and 16 megapixels. The Windows codec reduces its longer side to 1024 pixels. For packaged formats other than JPEG, PNG and WebP, `exact check windows` looks for a Rust provider and checks the header of a HEIC or AVIF. Only `exact build windows` can verify that a compiled provider exports `IMAGE_DECODER`. Your decoder decides which formats it accepts at run time. The clipboard still requires PNG, JPEG or WebP for `writeImage`.

## Show an HTML document

An `iframe` shows an HTML file from the app's folder, such as its terms or a help page.

```contract
component App:
  state ready = false
  action loaded:
    ready = true
  view:
    column gap=12:
      text (ready ? "Terms of use" : "Opening the terms")
      iframe src="pages/terms.html" sandbox="" load=loaded width=480 aria-label="Terms of use"
```

With `sandbox=""` the document runs no script. It loads nothing from the web, and its links lead only to places in it. To open a link in the browser, [take it with `navigate=`](../contract-grammar.md#frames-and-canvases). The action also learns [when a form is sent](../contract-grammar.md#know-when-a-form-in-a-message-is-sent). The file can have 1 MB, with its styles and with pictures as `data:` addresses. Without a `height`, the `iframe` is as tall as its document. `load` runs once for each document.

The check refuses `opacity`, keyframes of it, `padding` and `border-radius` on an `iframe`. Put it in a box that has them. While the pointer is over a document, the mouse wheel scrolls the document and not the page, and an open dialog hides the document behind it.

Tab goes into a document and, past its last link, on to the next control of the page. While a document has the keyboard, the app's [shortcuts](#add-a-menu-bar) with Ctrl or a function key work. Escape, keys that type, and Ctrl with A, C, V, X, Y or Z, also with Shift, belong to the document.

The document appears through the Microsoft Edge WebView2 Runtime. Windows 11 has it. If a computer does not, the place of the `iframe` says so and names [the download](https://developer.microsoft.com/microsoft-edge/webview2), and the rest of the app works.

### Exchange messages with a document

With `sandbox="allow-scripts"` and a `message` or `navigate` handler, a document runs its own scripts. With `message`, it can send the app a text. The app sends it one with `postMessage`.

```contract
component App:
  state count = 0
  action moved(data: string):
    let next = data == "move" ? count + 1 : count
    count = next
    postMessage(`Moves: ${next}`, "board")
  view:
    column gap=12:
      iframe src="pages/board.html" id="board" sandbox="allow-scripts" message=moved width=480 aria-label="Board"
      text `Moves: ${count}`
```

`pages/board.html` can be as follows.

```html
<button onclick="parent.postMessage('move', '*')">Move</button>
<p id="score"></p>
<script>
  addEventListener("message", event => {
    if (event.source === window) return;
    score.textContent = event.data;
  });
  parent.postMessage("ready", "*");
</script>
```

The document has no page above it, so `parent` is its own window, and it hears what it sends itself. `event.source === window` tells its own messages from those of the app.

- A message to the app is a string of at most 4096 bytes in UTF-8. The app gets up to 64 of them in a second for each document. Others are lost.
- `postMessage` in Contract names the `id` of one `iframe`. Up to 64 posts wait for documents that are still loading. A post to an `iframe` that is not on the page, or that has `sandbox=""`, is lost.
- `close` runs once, when the document calls `window.close()` or its process ends. No message follows it.
- A new `src` ends the messages of the old document. The posts of the same action go to the new one.

`reload("board")` opens the document again, as it was at first. `load` runs again too.

To open the links of such a document in the browser, [take them with `navigate=`](../contract-grammar.md#frames-and-canvases).

The scripts can use nothing outside the document: no network, no other file, no saved data, no `alert`, no new window and no permission such as the camera. Put scripts and pictures into the HTML file itself.

### Show a web page

An `iframe` can show a page of the web.

```contract
component App:
  state loaded = false
  action ready:
    loaded = true
  action again:
    loaded = false
    reload("status")
  view:
    column gap=12:
      iframe "https://status.example.com/" id="status" sandbox="allow-scripts" load=ready width=600 height=400 aria-label="Service status"
      button "Reload" press=again
      if !loaded:
        text "Loading"
```

- The address starts with `https://`. The app names it, or each one that it can choose from. An address that the app gets from elsewhere, such as from a server, shows as unavailable.
- `sandbox="allow-scripts"` runs the scripts of the page and `sandbox=""` keeps them off. A web page exchanges no messages with the app.
- Give the `iframe` a `width` and a `height`. The page scrolls inside it.
- A person can follow links to other pages in the same place, unless [the app decides](../contract-grammar.md#decide-where-a-web-page-goes). `load` runs for each page that has loaded. A new window, a download, an `alert`, another program and a permission such as the camera are refused. So is a server's question for a password or a certificate that the browser itself would ask.
- If a page fails, the browser's own error page says why and `load` does not run. `reload(id)` loads the page again that is there now. With `ignoreCache=true` it also asks the server again for what the browser has kept.
- `navigate("status", address)` goes to any `http://` or `https://` address, such as one that the person typed, or to `about:blank`. The page stays as it is when the address is of another kind. `traverseHistory("status", -1)` goes back a page and `1` goes forward, if there is one. `stopLoading("status")` stops a page that is on its way. A new `src` starts with an empty history.
- `currententrychange`, `navigatesuccess`, `navigateerror` and `navigate` tell the app where the page is, its title, whether it can go back or forward, why it failed and which link the person follows. [Frames and canvases](../contract-grammar.md#frames-and-canvases) shows the page of a browser tab with them. The page cannot tell that the app listens. The app gets each address whole, with what its query carries.
- Cookies and other data of the pages stay in the app's folder on this computer, so the app needs an `app.id` in `app.json`.

If the process of a page or a document ends, the place of the `iframe` says that it stopped working. `reload(id)` or a new `src` starts it again.

## Data

- **Small values.** A root `state` or a run-time dial with `persist` keeps its value between launches.
- **HTTP.** A `source` can `GET`, and `POST` or `PATCH` with a JSON body, over HTTPS or to `127.0.0.1` and `[::1]`. A page loads its data with `GET`, or with a [`POST` that only reads](../contract.md#read-a-resource). A request to `127.0.0.1` or `[::1]` can [name the app to a local service](linux.md#name-your-app-to-a-local-service). A page's `GET` can also send `header "Authorization" "Bearer {token}"` with a `token: string` argument. The window supplies `Accept` and follows no redirects. Windows refuses `{secret:…}`, extra headers on `POST` and `PATCH`, and paths relative to the serving origin. Windows never sends a write twice. If the app stops before the answer arrives, the next launch says that the last change may not have been saved.
- **Sample rows.** `local` under `host.windows` in `app.json` serves an address from a file in the app and keeps the person's edits, as [Notes](https://github.com/expo/exact/blob/main/apps/notes/app.json) does.
- **Collections.** An app with a `collection` is refused.

An app that saves anything needs an `app.id` in `app.json`. A built app keeps its data in `%LOCALAPPDATA%\Exact\apps\<app.id>`, and `exact dev windows` keeps separate data in `%LOCALAPPDATA%\Exact\dev\<app.id>`. Opening an app that saves data a second time brings its window forward.

## Call Win32

An app can call Windows itself from a [module of its own](../../../@main/modules/AUTHORING.md). Declare the module's functions in `modules/<name>/module.contract`, and list `local/<name>` under `packages` in `app.json`.

```text
module:
  async computerName() -> string
```

Write them for Windows in one file, `modules/<name>/windows/lib.rs`. The build generates `super::api` from the declaration. It has the trait to implement, a type for the arguments of each function, and `windows_sys`, which is the [windows-sys](https://docs.rs/windows-sys) crate.

```rust
use super::api::windows_sys::Win32::System::SystemInformation::{
    ComputerNamePhysicalDnsHostname, GetComputerNameExW,
};
use super::api::{ComputerNameArgs, Context, Operations};

#[derive(Default)]
pub struct Provider;

impl Operations for Provider {
    fn computer_name(&mut self, _: &Context, _: ComputerNameArgs) -> Result<String, String> {
        let mut name = [0u16; 256];
        let mut length = name.len() as u32;
        let kind = ComputerNamePhysicalDnsHostname;
        let ok = unsafe { GetComputerNameExW(kind, name.as_mut_ptr(), &mut length) };
        if ok == 0 {
            return Err("Windows did not give a name.".into());
        }
        Ok(String::from_utf16_lossy(&name[..length as usize]))
    }
}
```

In the page, write `use computerName from "local/<name>"` and call it from an action. To fill a resource, declare the function with `read` instead of `async`. The page then asks again when an argument changes.

Functions run on a thread of their own, one at a time, so a slow one does not stop the window. Check `cancelled()` on the context in a long one. Save files under the context's `data_dir()`. An app with a module runs one copy at a time, so two copies never write there. A function can take text, numbers and booleans. It can return one of them or a record, and a record can hold lists, optional values and other records. The app's `app.json` lists what the module may use under `grants`, which on Windows can be `clipboard.write` and `device` lines.

A page can show a picture that the module saved. Let the function answer the file's address, `app:/data/modules/<name>/<file>`, and use it as the source of an `image`. The file can be a PNG, a JPEG, a still WebP or a [HEIC or AVIF photo](#show-heic-and-avif-photos) of up to 32 MiB, 16 megapixels and 8192 pixels on a side, which is enough for a display of 3840 by 2160. A baseline JPEG can have [64 megapixels](#show-large-photos). Finish writing the file before you answer, and give each new picture a new name, because the page does not notice a change under the same name. A file that is missing or too large runs the image's `error` action, and `exact dev windows` prints the reason.

A function declared as a `stream` reports values at any time, for example `stream presses: number latest-value`. It also receives a `Sender` and returns at once, and a thread of its own calls `send`. The page opens the stream as a resource, and a `task` with `change` acts on its values. `send` fails after the page has closed the stream, and `on_close` can wake a thread that waits for something else.

- `lossless(n)`: `send` waits while the page has `n` values to take.
- `loss-tolerant(n)`: `send` does not wait. When `n` values are waiting, the oldest gives way to the new one.
- `latest-value`: keeps only the newest value for the page.

The stream ends when the last sender is dropped, and the resource keeps the last value. The [shortcut module](#hear-a-shortcut-in-any-program) is a complete example.

`exact check windows` reads the declaration on any computer. `exact build windows` and `exact dev windows` compile the file, so they need Rust, the C++ build tools and, for some apps, `clang-cl`, as [Install the tools](#install-the-tools) explains. The build names what is missing. The first build compiles the Windows host and takes several minutes.

## Use a Rust crate

A module can use crates when its provider is in `modules/<name>/rust/` instead of `windows/`. It answers `async` and `read` functions and [sends streams](../../../@main/modules/AUTHORING.md#send-a-stream-from-rust) on iOS, macOS, Android, Linux and Windows. [The same provider also runs on the web](../../../@main/modules/AUTHORING.md#run-a-provider-in-rust-on-the-web) if the module's `web/index.ts` has the line `export * from "exact:rust";`. It has no threads, clock, files or network connection there, but its calls can [send a stream](../../../@main/modules/AUTHORING.md#add-a-stream).

A Rust provider can decode a saved photo when Windows lacks the [extensions from the Microsoft Store](#show-heic-and-avif-photos). This example copies an sRGB HEIC to the module's folder and returns its address. For an encrypted library, write the decrypted bytes there instead. Delete each copy when the viewer no longer needs it. In `app.json`, list `local/photo` under `packages` and give the app an `app.id`. Then declare the function in `modules/photo/module.contract`.

```contract modules/photo/module.contract
module:
  read picture(path: string) -> string
```

Write it in `modules/photo/rust/lib.rs`. The guard lets the same file compile on the other hosts. Windows and Linux call the decoder. On the web, [one line in the module's `web` folder](../../../@main/modules/AUTHORING.md#use-the-rust-decoder-on-the-web) uses it, and a script there answers `picture`.

```rust
use super::api::{Context, Operations, PictureArgs};
use std::fs;

#[derive(Default)]
pub struct Provider {
    saved: u32,
}

impl Operations for Provider {
    fn picture(&mut self, context: &Context, args: PictureArgs) -> Result<String, String> {
        self.saved += 1;
        let name = format!("{}.heic", self.saved);
        let folder = context.data_dir()?;
        fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        fs::copy(args.path, folder.join(&name)).map_err(|e| e.to_string())?;
        Ok(format!("app:/data/modules/photo/{name}"))
    }

    #[cfg(any(target_os = "linux", target_os = "windows", target_family = "wasm"))]
    const IMAGE_DECODER: Option<super::api::picture::ImageDecoder> = Some(|file, _target| {
        use super::api::picture::Srgb;
        use heic_rs::{DecodeOptions, PixelLayout, decode};

        if !matches!(file.get(4..12)?, b"ftypheic" | b"ftypheix" | b"ftypmif1" | b"ftypmiaf") {
            return None;
        }
        let options = DecodeOptions::default()
            .with_layout(PixelLayout::Rgba8)
            .with_transforms(true)
            .with_max_pixels(Some(16 << 20));
        Some(decode(file, &options).map_err(|e| e.to_string()).map(|image| Srgb {
            natural: (image.width, image.height),
            width: image.width,
            height: image.height,
            rgba: image.data,
        }))
    });
}
```

Name the crates in `modules/photo/rust/Cargo.toml`. Then run `cargo generate-lockfile` in that folder and check in the `Cargo.lock`, which the build needs.

```toml
[package]
name = "photo"
version = "0.1.0"
edition = "2024"

[lib]
path = "lib.rs"

[dependencies]
heic-rs = "0.2"

[workspace]
```

The page asks for the picture and shows the file that the module saved.

```contract
use picture from "local/photo"

component App:
  resource shown = picture(path="C:/Users/me/Pictures/IMG_0001.heic") as shape string
  view:
    main:
      if failed(shown):
        text "This photo cannot be shown"
      elif pending(shown):
        text "Opening the photo"
      else:
        image shown alt="The lake at dawn"
```

Give each picture a new name. The page caches pictures by address. Two images of the same address share one decode. For a file under `app:/data/modules/photo/`, the built-in readers and Windows codecs go first. Only `photo` can then try its own `IMAGE_DECODER`. The provider can read up to 32 MiB, or 8 MiB for HEIC and AVIF. Both original and decoded sizes must fit 16 megapixels and 8192 pixels on each side.

Return `None` for another format or `Some(Err(reason))` for a damaged photo. If the first decode fails, the image's `error` action gets the reason. If the decoder refuses a larger size later, the viewer keeps the smaller picture. Windows logs the reason and the action does not run. Return upright pixels in row order from the top left, four bytes per pixel in RGBA order with straight alpha. Convert wide-gamut colours to sRGB first.

This crate decodes the whole photo. A decoder that can reduce it as it reads can use `_target`, the box in device pixels. The worker asks for 2048 by 2048 while the size is unknown. Give the original upright size in `natural` and the decoded size in `width` and `height`. When the box grows beyond the requested and returned sizes, the worker asks again if the original has more detail.

The same provider can open a photo directly from the server, the package or a file input. Keep the `picture` resource above so the app includes the provider. Add this state and action to the component, then put the images and file input inside its `main`.

```text
  state shot = ""
  action picked(files: Picked[]):
    shot = files.at(0)?.path ?? ""
```

```text
      image "https://photos.example/IMG_0002.heic" width=400 height=300 alt="On the server"
      image "assets/photo.heic" width=40 height=30 alt="In the package"
      input type="file" change=picked aria-label="Open"
      if shot != "":
        image shot width=400 height=300 alt="Selection"
```

Use the path in the same window. A worker asks the decoders in module name order, up to 8 MiB per file. The first answer wins. If all return `None`, Windows tries its codec. PNG, JPEG and WebP stay with the built-in readers. A chosen baseline JPEG can be up to 32 MiB. See [large photo limits](#show-large-photos). [Linux](linux.md#show-heic-and-avif-photos) tries the installed codec first. For a provider without this callback, save a PNG and return its address instead.

The decoders also read what a [`source` that returns an `Image`](../contract.md#show-a-picture-that-needs-a-header) answers, for example a photo behind a token. The worker calls the decoder twice: first with a target of 1 by 1, for the `width` and `height` of the resource, and then with the size of the box. If it answers an error, the resource fails with the code `error` and `exact dev windows` prints the reason.

The [`heic-rs`](https://crates.io/crates/heic-rs) crate is written in Rust and has the MIT or the Apache-2.0 license. Exact does not include it. Read the license of every crate that you ship.

`exact build windows` puts the provider in a DLL beside the app's program. Share the whole folder or the zip file that `--release` writes. With `--release --out App.exe`, share just `App.exe`. With `--release`, File Explorer shows `app.version` and the largest square PNG in `icons` of `app.json` on the program.

An installer can check a copy before it replaces an older version. Run the app's program with `--verify`. It opens no window and calls no provider. If a provider's DLL or `app.exact` is missing, or a DLL is not the one from the build, it prints the reason to standard error and ends with exit code 1. A complete copy gives 0. Signing a DLL after the build changes the file, so `--verify` then refuses it. `exact build windows --release` runs the same check on the finished program and makes no zip file or `App.exe` if it fails.

### Open a dialog over the app's window

A dialog of Windows needs the window that it belongs to. On Windows, `context.app_window()` gives the provider the `HWND` of the app's window, or `None` if the app has none. This provider asks a question with version 0.62 of the [`windows`](https://crates.io/crates/windows) crate and its feature `Win32_UI_WindowsAndMessaging`. The module declares `async ask() -> boolean`.

```rust
use super::api::{AskArgs, Context, Operations};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{IDYES, MB_YESNO, MessageBoxW};
use windows::core::w;

#[derive(Default)]
pub struct Provider;

impl Operations for Provider {
    fn ask(&mut self, context: &Context, _: AskArgs) -> Result<bool, String> {
        let window = context.app_window().ok_or("the app has no window")?;
        let (text, title) = (w!("Start the recording?"), w!("Clips"));
        let answer = unsafe { MessageBoxW(Some(HWND(window)), text, title, MB_YESNO) };
        Ok(answer == IDYES)
    }
}
```

The person cannot use the page until the question is answered, and the module's other calls wait too. A provider for several systems keeps such a call behind `#[cfg(windows)]`.

## Build an app with its own Windows host

These five apps build their own executables with the `exact-windows` crate. Each embeds its plan, enables the Cargo features it needs and supplies its own functions. To try Files, run these commands from the root of the clone on Windows.

```powershell
cargo build --release -p exact-windows --features files --bin exact-files
.\target\release\exact-files.exe
```

| Example | Feature | Binary | What it adds |
| --- | --- | --- | --- |
| Files | `files` | `exact-files` | A folder picker, a text filter, picture previews and `copyText` |
| Player | `player` | `exact-player` | WAV, MP3 and MP4 playback, sliders and Windows media controls |
| Sheet | `sheet` | `exact-sheet` | Text fields, TypeScript functions, saving a text file and a warning before closing unsaved work |
| Chat | `chat` | `exact-chat` | A text field, TypeScript functions and pictures inside the conversation |
| Local Chat | `local-chat` | `exact-local-chat` | HTTP requests to a model server on the same computer |

These examples draw text with DirectWrite. To build Sheet, Chat or Local Chat, follow the [Windows TypeScript build setup](https://github.com/expo/exact/blob/main/host/windows/README.md#calculate-a-table) for the pinned tools (`EXACT_TS_TOOLS_DIR`) and LLVM's `clang-cl` (use the [compiler setting for your processor](#install-the-tools)). In these examples HTTP reaches only `127.0.0.1`.

The [Windows notes](https://github.com/expo/exact/blob/main/host/windows/README.md) describe each feature, a separate forms runner with native text fields and how to write a host for your own app.

## Before you ship

Try the app on the oldest computer you support. By default, Windows draws the page with the CPU, so a very large window full of text costs more there.

An app that sets `"renderer": "uniform"` in `app.json` draws its page with Direct3D 11 instead, on the GPU or, when no suitable GPU driver is available, on the CPU. The host still paints text fields and other form controls with the CPU.

On the boxes, buttons and text that it draws, the uniform renderer shows these [state styles](../styles.md#states). A `transition` eases the `background-color`, the `opacity` and the `scale` that they set, and any other change shows at once:

- `:hover` and `:focus-visible` draw `background-color`, `color`, `border-color`, `opacity` and `scale`, on the element or a named child (`#name:`). `exact check windows` accepts `box-shadow` and `outline`, but they draw nothing.
- `:active` draws `background-color`, `opacity` and `scale`. `exact check windows` refuses `color`, `cursor` and `#name:` there.
- In a Windows contrast theme, the system's colours replace the page's, and those that these states set. Their `opacity` still applies. Gradients, `box-shadow` and `text-shadow` are not drawn, and a button with a background gets an edge.

It also draws what `exact check windows` refuses in other apps: gradients in the [`background-image`](../styles.md#layer-gradients-behind-a-container) of a box, `box-shadow`, [`text-shadow`, `-webkit-text-stroke` and `drop-shadow()`](../styles.md#cast-a-shadow-from-text-or-artwork), `blur()`, and `dashed` and `dotted` borders. The host paints the box of a text field, a checkbox and each other control except a button. Put these styles on a box around such a control.

The host has been tried on Windows 11 on x64 and Arm. Windows 10 and signed delivery are still being qualified. Windows does not [show a game in an app](index.md#not-there-yet) yet.
