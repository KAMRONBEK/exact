# Develop and build for Windows

The Windows host is an alpha. It shows an app in a native window on 64-bit x86 Windows 11. Check an app for Windows on any computer, then run and build it on Windows.

## Check an app for Windows

`exact check windows` works on any computer. It reports everything the host cannot show yet, with the line in your app:

```sh
exact check windows
```

For example, a column that should scroll produces this message.

```text
Windows scrolls only a `scroll` or a list. Use one in place of `overflow` on this element.
```

The build and the window apply the same check, so an app that passes opens.

## Install the tools

On Windows x64, install [Git](https://git-scm.com), [rustup](https://rustup.rs/), [Bun](https://bun.com/) and the [Visual Studio C++ build tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/). Follow [Install Exact](../start.md#install-exact). The `exact` command looks beside itself for three programs, one of which it copies into each app. Install them from the clone.

```sh
cargo install --locked --path host/windows/app --bin exact-windows-plain
cargo install --locked --path host/windows/app --bin exact-windows-standard --features standard
cargo install --locked --path host/windows/app --bin exact-windows-script --features script
```

The last one runs `app.ts`. Building it needs LLVM's `clang-cl`, with `CC_x86_64_pc_windows_msvc=clang-cl` set, and your app needs the [TypeScript tools](../start.md#typescript-tools). Skip it if your apps have no `app.ts`: `exact setup` then names it as missing, and other apps still build.

Building an app copies one of these programs and compiles nothing in C++ or Rust, unless the app [calls Win32](#call-win32) itself.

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

Add `--release` to also write a zip of the folder. The program is not signed, so Windows can warn people who download it. There is no installer or automatic update yet.

## Build Hello from source

`apps/hello` in the checkout that built your CLI is an exception. There, on Windows x64 with MSVC and the Windows SDK, `exact build windows` compiles one executable that holds the app. Start in the root of the checkout.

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

One page covers all displays, at one scale. The check refuses `width`, `height`, `minWidth` and `minHeight` beside `overlay`. An overlay shows no menu bar.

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

A click on the icon runs `press`. A right click opens the menu that `popovertarget` names, and so does a click when the button has no `press`. The menu holds buttons and `hr` lines, and shows `disabled` and `aria-checked`. Its last row ends the app. It reads **Exit**, or in another language the word that Windows uses for closing a window. To write your own, leave it out with `-exact-menu-remove="status-quit"` on the root view and add a button that calls `close()`.

The icon is the button's first `image` or `svg`. A `symbol:` image takes the color of the taskbar's text. Pointing at the icon shows the button's `title`, or its label when it has none.

While the app has an icon, closing the window hides it, without `keepRunning`. Opening the app again brings its window forward. Windows may keep a new icon behind the arrow of the notification area, and only the person can move it out.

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

## What Windows shows

| Area | Runs | Refused by the check |
| --- | --- | --- |
| Text | Headings, paragraphs with mixed styles, links, lists, `sans-serif`, `serif` and `monospace`, spacing, underline and line limits | `text-transform`, named fonts |
| Layout | Columns, rows, grids, `scroll`, long lists, sticky headers and scroll snapping | Scrolling by `overflow` on any other element |
| Fields | Text, search, email, telephone, URL, number and password fields, any number of them | `textarea`, and date, time, file and color inputs |
| Controls | Buttons, checkboxes, switches, sliders, `select` and progress bars | Radio buttons |
| Pictures | Packaged PNG, JPEG and static WebP, pictures over HTTP, [HEIC and AVIF photos](#show-heic-and-avif-photos), `symbol:` icons and static SVG | Animated vectors |
| Motion | | Animations, transitions, `box-shadow`, `text-shadow` and `filter` |
| Dialogs | `dialog`, alerts, `showModal(id)` and `close(id)` | Popovers, except the menu of an [icon](#put-an-icon-in-the-notification-area) |
| Commands | `copyText`, `openURL`, `saveFile` with text, `setScheme`, `focus`, `blur`, `scrollIntoView`, `close()` and `hideWindow()` | `scrollIntoView` with a row number, `openWindow` and other host commands |
| Facts | `exactTime()`, `exactViewport()` and `exactPage()`, whose `platform` is `"windows"` | `exactDelivery()` |
| Logic | Actions, routes, [TypeScript functions](../typescript.md) and the app's [own Rust](#call-win32) | Native views, `@exact/` packages and canvas drawing |

A field's Enter key, input method and undo work as in other Windows programs. Links to web addresses open in the person's browser. The window follows the system's light or dark setting until the app calls `setScheme`. The system's text size enlarges the whole page, and a contrast theme replaces the app's colors with the person's. A `progress` without a value is a still ring. Screen readers can read the page and use its controls through UI Automation.

## Show HEIC and AVIF photos

An `image` can show a HEIC or AVIF still from the web, or one that the app's [own Rust](#call-win32) saved. Windows decodes it with extensions from the Microsoft Store: the HEIF Image Extensions, and the HEVC Video Extensions for HEIC or the AV1 Video Extension for AVIF.

Not every computer has them. Without them the image's place stays empty and its `error` action runs, so the page can show another picture or a text there. Screen readers still read the `alt`. The rest of the app goes on, and `exact dev windows` prints one line with the reason and the extensions.

A photo from the web can have 8 MiB and 16 megapixels, and Windows reduces its longer side to 1024 pixels. The check refuses a HEIC or AVIF in the app's package, because it cannot know what the person has installed. Package a JPEG, PNG or WebP.

## Data

- **Small values.** A root `state` with `persist` keeps its value between launches.
- **HTTP.** A `source` can `GET`, and `POST` or `PATCH` with a JSON body, over HTTPS or to `127.0.0.1` and `[::1]`. A page loads its data with `GET`, or with a `POST` whose `query` argument is a GraphQL query written in the resource. Custom headers and paths on your own server are refused. Windows never sends a write twice. If the app stops before the answer arrives, the next launch says that the last change may not have been saved.
- **Sample rows.** `local` under `host.windows` in `app.json` serves an address from a file in the app and keeps the person's edits, as [Notes](https://github.com/expo/exact/blob/main/apps/notes/app.json) does.
- **Collections.** An app with a `collection` is refused.

An app that saves anything needs an `app.id` in `app.json`. A built app keeps its data in `%LOCALAPPDATA%\Exact\apps\<app.id>`, and `exact dev windows` keeps separate data in `%LOCALAPPDATA%\Exact\dev\<app.id>`. Opening an app that saves data a second time brings its window forward.

## Call Win32

An app can call Windows itself from a [module of its own](../../../@main/modules/AUTHORING.md). Declare the module's functions in `modules/<name>/module.contract`, and list `local/<name>` under `packages` in `app.json`.

```contract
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

Functions run on a thread of their own, one at a time, so a slow one does not stop the window. Check `cancelled()` on the context in a long one. Save files under the context's `data_dir()`. An app with a module runs one copy at a time, so two copies never write there. A function can take and return text, numbers and booleans, or return a record of them. The app's `app.json` lists what the module may use under `grants`, which on Windows can be `clipboard.write` and `device` lines.

A page can show a picture that the module saved. Let the function answer the file's address, `app:/data/modules/<name>/<file>`, and use it as the source of an `image`. The file can be a PNG, a JPEG, a still WebP or a [HEIC or AVIF photo](#show-heic-and-avif-photos) of up to 32 MiB, 16 megapixels and 8192 pixels on a side, which is enough for a display of 3840 by 2160. Finish writing the file before you answer, and give each new picture a new name, because the page does not notice a change under the same name. A file that is missing or too large runs the image's `error` action, and `exact dev windows` prints the reason.

A function declared as a `stream` reports values at any time, for example `stream presses: number latest-value`. It also receives a `Sender` and returns at once, and a thread of its own calls `send`. The page opens the stream as a resource, and a `task` with `change` acts on its values. `send` fails after the page has closed the stream, and `on_close` can wake a thread that waits for something else.

- `lossless(n)`: `send` waits while the page has `n` values to take.
- `loss-tolerant(n)`: `send` does not wait. When `n` values are waiting, the oldest gives way to the new one.
- `latest-value`: keeps only the newest value for the page.

The stream ends when the last sender is dropped, and the resource keeps the last value. The [shortcut module](#hear-a-shortcut-in-any-program) is a complete example.

`exact check windows` reads the declaration on any computer. `exact build windows` and `exact dev windows` compile the file, so they need the tools that [install Exact](#install-the-tools): Rust, the C++ build tools and, for an app that also has an `app.ts`, `clang-cl`. The build names what is missing. The first build compiles the Windows host and takes several minutes. An app without a module needs none of this.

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

These examples draw text with DirectWrite. To build Sheet, Chat or Local Chat, follow the [Windows TypeScript build setup](https://github.com/expo/exact/blob/main/host/windows/README.md#calculate-a-table) for the pinned tools (`EXACT_TS_TOOLS_DIR`) and LLVM's `clang-cl` (`CC_x86_64_pc_windows_msvc=clang-cl`). In these examples HTTP reaches only `127.0.0.1`.

The [Windows notes](https://github.com/expo/exact/blob/main/host/windows/README.md) describe each feature, a separate forms runner with native text fields and how to write a host for your own app.

## Before you ship

Try the app on the oldest computer you support. Windows draws with the CPU, so a very large window full of text costs more there. The host has been tried on Windows 11 x64 only. Arm computers, Windows 10 and signed delivery are still being qualified. Direct3D 12 is [out of scope for the beta](index.md#not-in-the-beta).
