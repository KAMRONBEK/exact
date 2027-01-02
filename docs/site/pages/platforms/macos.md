# Develop and build for macOS

Exact builds a native AppKit app for Macs with Apple silicon. `exact dev macos` runs it while you edit, and `exact build macos` writes an app bundle.

A slider can set [a run-time dial](../forma.md#let-a-person-change-a-dial) with `setDial("hue", value)`. Add `persist` to the dial in `app.forma` to open in the saved colours.

To [share a TypeScript client across calls](../typescript.md#share-typescript-state-across-calls), list its sources in `dataActor.sources`. Build from source without a host pack or `delivery.json`. Run `exact check macos --release` before `exact build macos --release`. Direct and Mac App Store releases require `wss://`. If you manage sign-in yourself, reset navigation whenever the user changes.

## Install the tools

On a Mac with Apple silicon, follow [Install Exact](../start.md#install-exact) and install Xcode. An app with an `app.ts` also needs the [TypeScript tools](../start.md#typescript-tools).

`exact setup` and `exact build macos` look for Xcode's macOS SDK in the selected developer directory. Run `xcode-select -p` to see which directory is active. If it prints `/Library/Developer/CommandLineTools`, setup reports `macos unavailable` and names that directory, even if Xcode is installed.

To select Xcode for one command, prefix it with `DEVELOPER_DIR`. Use the same prefix when you run `exact build macos`.

```sh
DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer exact setup
```

To make Xcode the system default, run the following command. A nonempty `DEVELOPER_DIR` overrides this default.

```sh
sudo xcode-select -s /Applications/Xcode.app
```

`exact setup` reports `macos ready` when it finds Xcode's macOS SDK in the selected directory.

## Run the app

```sh
exact dev macos
```

The first run can take a few minutes to compile a development host. Exact reuses a compatible host across apps, and a first `app.ts`, `copyText` or sound compiles nothing. An app that needs more than that host has, such as its own Swift, `store.rs`, `wakelock` or `overflow-wrap="anywhere"`, takes a few minutes once to compile another host, and the command names what the shared one lacks. After that, edits to Contract or `app.ts` take seconds. Run `exact why macos/publication` in the app directory to see what the last build reused.

The app opens in its own window and relaunches after each saved change to the app. Saving a file that the app is not built from, such as a script in its folder, leaves it running. For an app with [compiled app code](../compiled-app-code.md), edits limited to compiled code with unchanged exported sources and direct signatures recompile only `AppCode.dylib` and restart at the current screen; omit `--host-pack` for `exact build macos`. The keys from [Run the app](../start.md#run-the-app) work here too. Press `w` to serve the web build or `i` to add the iOS Simulator. From a second terminal in the same folder, commands such as `exact show macos` can [read the open Mac app](../testing.md#look-inside-the-mac-app).

To open one component with sample data, pass the exact name of a Contract `preview` from the app or one of its imports. From `apps/shop`, run `exact dev macos --preview "ProductCard · Regular"`. The window shows the sample card. Omitted action props do nothing. If an edit breaks the sample or changes its name, the last working window stays open until the selected name builds again.

To compare a row at different widths, add a preview of it as in this app and run `exact dev macos --preview "Long title"`.

```contract
component App:
  view:
    Row(title="Lunch")

component Row(title: string):
  view:
    column padding=16:
      text title

preview "Long title"(width=320, height=400, scheme="dark", text-scale=1.5):
  Row(title="Long title")
```

The window centres the row in a 320 × 400 point viewport with a visible edge. Save a different width, height, scheme or text scale to update the open preview. Large examples scale down to fit after layout. A scale of 1.5 sets the root font to 24 points. Omitted options follow the window, and the Mac’s settings stay unchanged.

Use `reduced-motion=true` to test a reduced motion media query. The `w` and `i` shortcuts still open the full app.

To compare a row one millisecond before its deadline and at the deadline, run `exact dev macos --preview "Before"` and then `exact dev macos --preview "Due"` with this app.

```contract
type Clock = { epochAtZero: number }

component ReviewRow:
  resource clock = exactTime() as shape Clock
  view:
    text (clock.epochAtZero + performanceNow() >= 1800000000000 ? "Due" : "Later")

component App:
  view:
    ReviewRow()

preview "Before"(now=1799999999999):
  ReviewRow()

preview "Due"(now=1800000000000):
  ReviewRow()
```

The first preview stays on “Later” and the second stays on “Due” across layout edits. `now` fixes the date in Unix milliseconds. Timers, animations and `performanceNow()` keep running. Changing `now` reopens the sample. Omit it to use the live clock.

Read `clock.epochAtZero + performanceNow()` together for the date. In a fixed preview, `epochAtZero` moves backward as elapsed time increases. Using it alone near midnight can show the previous day.

By default the development copy shares `$HOME/Library/Application Support/<app.id>` with the built app.

To try a migration, put a copy of the database in a separate folder. From the app directory, run `exact dev macos --data-dir "data copy"`. Before opening the database, have the Swift provider choose its folder in `init(context:)`.

```swift
let folder = context.developmentDataDirectory ?? installedFolder
let file = folder.appendingPathComponent("words.sqlite")
```

Writes to the copy don’t trigger a rebuild. Keep the folder separate from the app’s sources. Quit and run the same command to reopen the migrated copy. Exact checks that the folder exists and can be read and written before launching. A failed check stops the launch. If opening the copy fails, report the error and leave the installed database closed.

Only providers that use this URL change where they store files. The flag leaves settings, Origin and other providers alone. It requires a Mac launch, so omit `--once`. The property is `nil` in release builds and when you use neither `--data-dir` nor preview setup.

For a private [in-memory SQLite database](ios.md#seed-a-swift-preview), use `setup="words/threeWords:memory"`. Exact calls `threeWords(_ db: OpaquePointer)` in the app before it opens the provider. Use `context.previewDatabase` in that provider. Layout saves keep committed rows and pressing `r` restores the seed.

To start each preview with its own files, give it a Swift setup function. A provider that uses `context.developmentDataDirectory` can read and write those files as usual. For example, if `Words` reads a comma-separated file called `words`, declare two previews.

```text
preview "Three words"(setup="words/threeWords", width=320):
  Words()

preview "Empty"(setup="words/empty"):
  Words()
```

Put each function in its own file under the module’s `previews` folder. Exact compiles the selected file as a separate Swift program. It can import system libraries. It receives an empty folder and runs before the app opens any provider.

```swift modules/words/previews/threeWords.swift
import Foundation

func threeWords(_ folder: URL) throws {
  try "one,two,three".write(to: folder.appendingPathComponent("words"), atomically: true, encoding: .utf8)
}
```

```swift modules/words/previews/empty.swift
import Foundation

func empty(_ folder: URL) throws {
  try "".write(to: folder.appendingPathComponent("words"), atomically: true, encoding: .utf8)
}
```

Run `exact dev macos --preview "Three words"` and `exact dev macos --preview "Empty"` in separate terminals. Archive one word in the first window. If the component has a filter field, type `two` and put the caret after the `t`. Change only `width=320` to `width=1200` and save. The same window keeps the two remaining words, the filter text and the caret. You can also change the height, scheme, text scale or reduced motion this way.

A change to the component layout can reopen the window with the same two words. Press `r` in that terminal to run setup again in a fresh folder. The second window stays empty. If setup throws, the terminal shows the error and the previous window stays open.

The folder lasts until you quit the launcher. Omit `--data-dir` when using setup. The [iOS Simulator](ios.md#seed-a-swift-preview) can run the same setup functions. The hostless verifier checks the declaration without running Swift, and app builds omit the fixture files.

## Window and system version

In `app.json`, set `width` and `height` under `host.macos.window` to choose the main window's opening content size in points. The main window and windows opened by name share `minWidth` and `minHeight`, unless a named window's [entry in `named`](../windows.md#window-size-and-relaunch) sets its own. In this example, each window leaves at least 320 by 420 points for content below the title bar.

Buttons in a page's `header` go in the window's toolbar. If the first of them appears after the page has opened, the window keeps its size and the content gets shorter by the height of the toolbar. To keep the content still, show the buttons from the start and disable them until they apply.

The Mac host requires macOS 14.0 or later. Set `host.macos.minimumOS` to a later version if your app needs one. Omitting it targets macOS 14.0.

```json
{
  "host": {
    "macos": {
      "minimumOS": "14.0",
      "window": { "width": 402, "height": 700, "minWidth": 320, "minHeight": 420 }
    }
  }
}
```

Put an `Info.plist` key that a native SDK asks for in `host.macos.infoPlist`, as [on iOS](ios.md#set-a-key-that-an-sdk-asks-for).

By default, macOS allows plain HTTP to a loopback address, such as `http://127.0.0.1:3000`, and blocks it to other hosts. This applies to pictures, HTTP data sources, web views and native modules. To allow more, set one of these keys to `true` in `host.macos.appTransportSecurity`:

- `allowsLocalNetworking` permits local hosts.
- `allowsArbitraryLoadsInWebContent` permits any host, only in web views. You can combine it with `allowsLocalNetworking`.
- `allowsArbitraryLoads` lifts the block for the whole app and takes precedence over the other two.

The [`Browser` view](../../../@main/modules/PACKAGES.md#exactwebview) refuses an `http:` address in `src` with any of these keys, unless the host is `127.0.0.1`. To show another plain HTTP page, create a `WKWebView` in a [native view of your own](../../../@main/modules/AUTHORING.md#build-a-widget).

A plain HTTP request from `app.ts` to [a device on the local network](../typescript.md#talk-to-a-device-on-the-local-network) needs none of these keys. A request from `app.ts` to a public host needs HTTPS even with them.

### Ignore the click that activates the window

By default, a click on an enabled button in an inactive window activates the window and presses the button. To only activate the window, set `-exact-accepts-first-click=false` on the button. A click in the active window still presses it.

```contract
component App:
  state count = 0
  action grade:
    count = count + 1
  view:
    button "Good" press=grade -exact-accepts-first-click=false
```

- Put the button in the window's content. Native toolbar and alert buttons refuse the attribute.
- `exact check` refuses the attribute for any other host, whether you name it (as in `exact check ios`) or configure it under `host` in `app.json`. In an app that also ships there, put the Mac button under `if page.platform == "macos":`, with `page` from `exactPage()`, or in a [component file for macOS](../contract.md#use-another-file-on-one-platform).

### What a relaunch opens

When you relaunch a Mac app without a file or link, it normally opens only the main window. It opens centered at `width` by `height`. With [`host.macos.workspace`](#lay-out-a-window-with-panes-and-a-table), it remembers its position and size.

In a standalone app with [`restore` state](../data.md#keep-a-value-with-its-window), macOS can reopen the windows that were open when the app quit. With [Exact's sign-in](../sign-in.md#keep-records-per-account), each window gets its restored values back only if the same account is still signed in.

- The main window and each unnamed window, such as one opened with `openWindow` or `window="new"`, can return with their own position, size, route and restored values. This includes windows that share a [local collection](../windows.md#share-state-between-windows).
- If **Close windows when quitting an application** is on in System Settings, a normal quit leaves no windows to reopen.

After a normal quit, a [named window](../windows.md#window-size-and-relaunch), such as Settings, waits for the app to open it again. It remembers its position and size even without `restore`.

For a [signed update](../../../@main/toolchain/guides/app.md#sign-a-mac-update), a standalone app can call `relaunch()` when `exactDelivery()` reports `staged`. You can cancel while reviewing unsaved documents or when the app asks to quit. The current release keeps running and the update stays ready.

On approval, the app restores open windows with their positions, sizes, stacking order, focus and compatible saved state. Minimized windows stay minimized. The restart leaves full-screen mode off. Named windows other than Settings lose the address used to open them.

Opening files from Finder starts a standalone Mac app with one window per file. To use the same reader as your library, set the [`file_handlers` action](../../../@main/contract/reference/APP-JSON.md#macos-document-type) to the reader route, set `launch_handler.client_mode` to `navigate-new` and grant `fs.read doc:/`. A Swift provider with `requires fs.read` can call `try await self.context.readLaunchFile(context, offset: 0, count: 4096)` for the first 4 KiB of a read-only snapshot. A window opened from the library gets `nil`.

### Tell a quit from a closed window

A quit calls `destroy()` on the [Swift module](../../../@main/modules/AUTHORING.md#choose-the-public-interface) of each open window and then closes the windows, as if a person had closed each one. A module that remembers which windows were open has to tell the two apart.

Add the module's name to [`launch`](#give-each-window-one-subscription) in `app.json` and conform its launch type to `ExactQuitDelay`. The host calls `quitDelay()` once the quit can no longer be cancelled, before the first `destroy()`. Post a notification there, and return 0 to add no wait.

```swift modules/desk/apple/launch/DeskLaunch.swift
import Foundation

enum DeskLaunch: ExactQuitDelay {
  static func launch() throws -> () -> Void { {} }

  static func quitDelay() -> TimeInterval {
    NotificationCenter.default.post(name: Notification.Name("DeskWillQuit"), object: nil)
    return 0
  }
}
```

The module compiles apart from the launch type, so they share only the notification's name.

```swift modules/desk/macos/Desk.swift
import ExactAppModules
import Foundation

final class DeskModule: ExactModule {
  private var quitting = false

  required init(context: ExactModuleContext) {
    super.init(context: context)
    NotificationCenter.default.addObserver(
      self, selector: #selector(willQuit), name: Notification.Name("DeskWillQuit"), object: nil)
  }

  @objc private func willQuit() { quitting = true }

  override func destroy() {
    guard !quitting else { return }
    // A person closed this window. Forget it here.
  }
}
```

`NSApplication.willTerminateNotification` arrives between the two steps, too late for `destroy()` but before each window's `NSWindow.willCloseNotification`. Closing the last window also quits the app, and `quitDelay()` runs after that window has closed.

## Add commands to the menu bar

Put `-exact-menu` on a button to list it in the menu bar.

```contract
component App:
  state size = 17
  state copied = ""
  action larger:
    size = size + 1
  action copy(what: string):
    copied = what
  view:
    column gap=8:
      text "An article" font-size=size
      button "Larger Text" -exact-menu="view only" aria-keyshortcuts="Mod+Plus" disabled=(size == 24) press=larger
      button "Copy Link" -exact-menu="edit" aria-keyshortcuts="Mod+Shift+C" press=copy("link")
      button "Copy Clean Link" -exact-menu="edit alternate" aria-keyshortcuts="Mod+Alt+Shift+C" press=copy("clean link")
      text `Copied: ${copied}`
```

The menu item shows the button's label and shortcut and follows its `disabled` and `aria-checked`. It acts on the window in front. The values are `app`, `about`, `file`, `edit`, `view`, `go`, `window`, `help` and `menu(Title)` for a menu of your own. `separator` draws a line above the item.

To make a submenu, place the button that opens a `role="menu"` popover. Here Message lists Reply and Move to. The folder buttons need no placement. AppKit lists them under Move to and updates that submenu when `folders` changes.

```contract app.contract
type Folder = {
  id: string,
  name: string,
}

component App:
  state folders: Folder[] = [Folder(id="in", name="Inbox"), Folder(id="ar", name="Archive")]
  state moved = ""
  action move(id: string):
    moved = id
  view:
    column:
      button "Message" popovertarget="message-menu"
      column popover="auto" role="menu" id="message-menu":
        button "Reply" -exact-menu="menu(Message)" aria-keyshortcuts="Meta+R" press=move("reply")
        hr
        button "Move to" -exact-menu="separator menu(Message)" popovertarget="folders"
      column popover="auto" role="menu" id="folders":
        column role="group" aria-label="Folders":
          for f in folders key=f.id:
            button f.name aria-checked=(moved == f.id) press=move(f.id)
        hr
        button "Trash" aria-keyshortcuts="Meta+K" press=move("trash")
      text moved
```

The `separator` on Move to draws the line in Message. Inside the submenu, use `hr` for a line and `column role="group"` with `aria-label` for a section heading on macOS 14 and later. Press ⌘R to reply or ⌘K to move the message to Trash.

To put independent actions in a [submenu](../interactions.md#open-a-submenu), group their buttons in a named row, such as `row role="group" aria-label="Text size"`. In a route’s native header, the same row shows the buttons side by side until the window gets too narrow. Add `toolbarPlacement="menu"` to the header row to keep the menu at every width.

With `only`, the item takes the button's place. The window has no button, no gap for it and no Tab stop. To dim the item, set `disabled`. To remove it, put the button inside `if`. iOS, Android and the web draw the button, and Linux and Windows refuse the word. To write the button for the Mac alone, put it inside `if page.platform == "macos":`, with `page` from `exactPage()`.

With `alternate`, Option reveals the item in the place of the one above it. Write it directly after that button, in the same menu, with the same shortcut plus Alt. Both shortcuts work with the menu closed. When an editor or a standard command takes one shortcut, the menu hides both shortcut labels to keep the pair on one row. The other shortcut still works.

The standard menus are in the language of your app's [translated text](../contract.md#translated-text). With `strings/en.json` and `strings/ja.json`, the Edit menu reads 編集 for a person whose Mac is in Japanese, and System Settings lists both languages for your app. A choice with `setLocale` changes the menus at the next launch. Without strings tables, set `"lang": "ja"` in `app.json` for Japanese menus. Languages without a table in `host/macos/src/menu_titles.rs` use English menu titles.

### Choose when the app is in the Dock

For an app that lives in the menu bar, put `-exact-menu="status"` on a button and set `host.macos.activationPolicy` in `app.json`:

```json app.json
{
  "host": { "macos": { "activationPolicy": "automatic" } }
}
```

- `regular` is the default. The app has a Dock icon and the standard menus.
- `accessory` gives the app no Dock icon and no standard menus. `exact check macos` refuses it when `launch_handler.client_mode` selects `navigate-new`. Use `automatic` for an app that opens each document in a new window.
- `automatic` starts the app as an accessory. It becomes a regular app while an ordinary window is open, and an accessory again when no such window is left.
- An app whose collection has [`partition account`](../sign-in.md#keep-records-per-account) takes only `regular`. `exact check macos` refuses the other two.

With `accessory` or `automatic`, the main window starts hidden if the first page has an enabled status button. Call `focus()` in an action to show it. Without such a button, the window opens at launch. With `automatic`, a file opened from Finder always gets a visible reader window. Closing it ends that reader’s session.

With `automatic`, minimized windows, tabs and document windows count as open. Panels, popovers, sheets and a main window that is hidden behind its status item do not.

### Open at login

On macOS 13 and later, run `exact module install login-item` in the app directory. Use the setting in a standalone menu bar app without a helper, or in an app with a [collection](../data.md) or an account. If macOS needs approval, offer a button to open Login Items in System Settings.

```contract
use loginItem, setLoginItem, openLoginItemSettings, LoginItem from "@exact/login-item"

component App:
  resource login = loginItem() as shape LoginItem
  mutation saved as shape LoginItem
  mutation opened as shape bool
  action toggle:
    send saved = setLoginItem(enabled=!login.enabled)
  action settings:
    send opened = openLoginItemSettings()
  view:
    column:
      if current(login):
        text login.status
        button "Open at login" aria-checked=login.enabled press=toggle testId="toggle"
        if login.status == "requiresApproval":
          button "Review in System Settings" press=settings
```

When the app becomes active again, `login` reflects the person's choice in System Settings. Use `login.launchedAtLogin` to decide whether to show your usual startup content. A person can open the app by hand even when `login.enabled` is true.

The setting belongs to the Mac. It works before a person signs in, and signing out leaves it alone.

### Let people arrange the window's toolbar

Put one `row` with `role="toolbar"` and `toolbarPlacement="window"` directly under the root element of the app's view. A person can then rearrange, remove and add back its buttons. AppKit saves the order, the visible buttons and the display mode.

```contract
type Page = { platform: string }

component App:
  resource page = exactPage() as shape Page
  state last = "Nothing yet"
  action archive:
    last = "Archived"
  action share:
    last = "Shared"
  view:
    main:
      row id="mail" role=(page.platform == "macos" ? "toolbar" : "group") toolbarPlacement=(page.platform == "macos" ? "window" : "") aria-label="Message":
        button "Archive" id="archive" press=archive
        button "Share" id="share" press=share
      text last
```

- Give the row a literal `id` and each button its own. AppKit saves the arrangement under them, so keep them the same in later versions.
- Put only buttons with a `press` directly in the row, without an `if` or `for` around them. To hide a button for a while, set its `display`, as in `display=(last == "Archived" ? "none" : "flex")`.
- The default set in **Customize Toolbar** shows the toolbar that dragging it leaves on the current page, with its Back button, header actions and search. Those stay in place. A person can move or remove only the buttons of this row.
- Windows that show this row share the arrangement. Each window supplies its own titles, disabled buttons and actions.

Only macOS accepts `toolbarPlacement="window"`. The example uses `role="group"` on other hosts because iOS refuses a toolbar with an empty placement. For [one Tab stop and arrow keys](../controls.md#toolbars-and-grids) on iPad, use `role="toolbar"` and omit `toolbarPlacement`.

To give a viewer more room in full screen, set `host.macos.window.autoHideToolbar` to `true` in `app.json`. Enter full screen with the green button or `requestFullscreen()`. Move the pointer to the menu bar to reveal the same commands in the order you chose. Leaving full screen restores the toolbar’s previous visibility. A toolbar you hid stays hidden.

To start with text under the icons, put `value="both"` on the window toolbar row. Use `"icons"` for icons alone or `"labels"` for text alone. Omit `value` to keep the usual appearance. AppKit shows icons alone in a compact toolbar.

The choice in **Customize Toolbar** takes precedence the next time a window opens with the same row `id`. Use a different `id` for a toolbar with its own preferences.

The optional `change` handler receives the mode AppKit shows and each subsequent choice. If every button starts with `display="none"`, the first report waits for a visible button. While a modal dialog covers the window or the row is inactive, the toolbar holds the latest choice and reports it when the row becomes active again.

Keep `value` literal so a redraw leaves the choice alone. In a shared view, you can select the starting mode by platform with `value=(page.platform == "macos" ? "both" : "")` alongside the placement above.

```contract
component App:
  state mode = ""
  state archived = false
  action report(value: string):
    mode = value
  action archive:
    archived = true
  view:
    main:
      row role="toolbar" toolbarPlacement="window" id="study" value="both" change=report:
        button id="archive" disabled=archived press=archive display="flex" align-items="center" justify-content="center" gap=8:
          image "symbol:sf/archivebox" width=18 height=18
          text "Archive"
      text mode
```

On macOS, add `-exact-menu="view"` to the toolbar button to put the same command in the View menu. Bind `aria-pressed` on that button and `aria-expanded` on a section heading to the same value. Both buttons call the same action.

```contract app.contract
routes nav:
  inbox "/"

component App:
  state inspecting = false
  state query = ""
  state rows = range(20)
  action toggleInspector:
    inspecting = !inspecting
  action clear:
    query = ""
  view:
    main navigationKey=`${top(nav).id}` width="100%" height="100%":
      row role="toolbar" toolbarPlacement="window" id="mail":
        button "Clear" id="clear" press=clear
        button "Show Inspector" id="inspector" -exact-menu="view" aria-pressed=inspecting press=toggleInspector
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` position="absolute" inset=0:
          header:
            h2 "Mail"
            input type="search" bind=query aria-label="Find mail"
          list listStyle="inset-grouped" height=200:
            section:
              header:
                button "Inspector" aria-expanded=inspecting press=toggleInspector testId="disclosure"
              if inspecting:
                text "Message details" testId="details"
          text query testId="query"
          list virtualized=true listStyle="none" height=160 estimated-item-height=40:
            for i in rows key=`m${i}`:
              row height=40:
                text `Message ${i}`
```

Try **View > Show Inspector**, then close the section with its disclosure arrow. The toolbar button and the menu checkmark follow the section. If you remove Show Inspector from the toolbar, the View command still works. Put search in the page header so it keeps its text and caret when you restore the toolbar's default set.

## Lay out a window with panes and a table

Set `host.macos.workspace` in `app.json` for a window that shows a list beside an editor. AppKit then draws the dividers between the panes and saves their widths. The app also gets the menu commands below. Each value is the `testId` of an element in the view:

| Key | Names |
| --- | --- |
| `panes` | Two or more columns side by side, from left to right. |
| `dividers` | One `input type="range"` between each pair of panes. Bind it to the state that sets the width of the pane on its left, in points. |
| `rows` | The `scroll` that holds the list, or a `table` that is the only child of its `scroll`. |
| `documentTitle`, `documentField` | The text fields for the title and the body of the open item. |
| `unsavedIndicator` | Optional. An element that the view shows only while an edit is unsaved. The window then shows that it has changes and asks before it closes. |
| `saveButton` | Optional in standalone apps. Give the button a different `testId` from `unsavedIndicator`. Its compiled `press` action must contain exactly one `send` to an app source and no calls to other actions. |

```json app.json
{
  "name": "Notes",
  "app": { "name": "Notes", "id": "com.example.notes" },
  "host": {
    "macos": {
      "workspace": {
        "panes": ["list", "editor"],
        "dividers": ["list-width"],
        "rows": "notes",
        "documentTitle": "title",
        "documentField": "body"
      }
    }
  }
}
```

```contract
component App:
  state listWidth = 240
  state title = "Milk"
  state body = "Two litres"
  action open(name: string, note: string):
    title = name
    body = note
  view:
    row width="100%" height="100%":
      column testId="list" width=listWidth height="100%":
        input type="range" min=160 max=400 bind=listWidth width=1 height=1 aria-label="List width" testId="list-width"
        scroll testId="notes" flex=1 min-height=0:
          button "Milk" press=open("Milk", "Two litres") aria-pressed=(title == "Milk" ? "true" : "false")
          button "Bread" press=open("Bread", "Rye") aria-pressed=(title == "Bread" ? "true" : "false")
      column testId="editor" flex=1 padding=12 gap=8:
        input bind=title aria-label="Title" testId="title"
        textarea bind=body aria-label="Note" flex=1 testId="body"
```

- **View → Table View** (⌘2) shows the list as a native table. When `rows` names a `scroll`, each control in it that takes a press becomes a row, with its accessible name under Title and its other text under Details. To choose the columns, name a `table` with one `thead` row and give each `th` its own `id`. To hide a column for a while, set the same `display=(oneLevel ? "none" : "flex")` on its `th` and `td`. The order, the sort arrow and the widths that a person chose stay as they were, also after the app starts again.
- **View → Focus Editor** (⌘3) moves the focus to `documentField`. **View → Reset Pane Widths** restores the widths that the app starts with.
- **File → New Document from Selection** copies the title and body into a new text document. Finish composing text first. If the focused field uses `change`, the command sends its edit to the app. If the app is still processing the edit, choose the command again when it becomes available.

Write each `testId` as a literal, and use it once. `exact check macos` names a `testId` that is missing, repeated or on the wrong kind of element.

To offer **Save**, **Cancel** and **Discard** when closing a window or quitting, add `"saveButton": "save-note"` and `"unsavedIndicator": "unsaved-indicator"` to `workspace`, as in Fieldbook. Keep the indicator visible until the write succeeds. The Mac sends the last edit to the app before it asks. Save presses the button in that window once. The window closes after the write succeeds and the indicator disappears. If the write fails, the draft stays open for editing.

The two-second wait for pending edits ends before the prompt. Once you choose **Save**, the window waits for the write without a time limit. Choose **Cancel** on the progress sheet to keep editing. A write already sent to the app can still finish.

When you quit, the Mac asks about every edited window before saving any of them. It discards drafts only after all the requested saves succeed. Text documents opened from the File menu use AppKit’s own save dialog.

## Build the app

```sh
exact build macos
```

The build writes an ad hoc signed app bundle, `.exact/build/macos/<name>.app`, which runs on the Mac that built it. It also carries features that the app does not use, so that a later edit compiles nothing. Measure the size of a `--release` build, and give others only that one. A release links only what the app's own expressions need, so it compiles the host again, for some minutes, after an edit to an expression or to a value in one. Pass `--out <dir>` to write it elsewhere.

Two exports of the same app to different `--out` directories share a compiler cache. Keep `.exact/build/macos/work` in the app’s directory between release builds. A development build can also reuse a host shared across apps. To find the Swift files for a particular build, read `result.compiler_work` in the `--json` output. It gives the directory the compiler used, even if both the app and the export directory contain a `work` folder. With `--plan` it is `null`.

The app's icon is the largest PNG in `icons` of `app.json`, taking one with the `any` purpose first. macOS 26 and later round the corners of a full square. Earlier versions show the picture as drawn.

To see in advance whether an app builds, run `exact build macos --plan`, with `--release` for a release. It works on any computer. It refuses the source that the build refuses, and lists what signing still needs.

To share the app, build a release signed with a Developer ID and notarize it:

```sh
exact build macos --release --profile direct --dmg \
  --sign-identity "Developer ID Application: Example (TEAMID)" \
  --notary-profile example-notary
```

`--release` adds a zip of the debug symbols. `--dmg` also writes a disk image. `--notary-profile` names a profile that `xcrun notarytool store-credentials` saved in your Keychain: the build submits the app to Apple, waits and staples the ticket. `--dmg`, `--sign-identity` and the notarization options need `--release`.

To notarize without a saved Keychain profile, for example in CI, replace `--notary-profile` with an App Store Connect API key. The signing certificate must still be in the Keychain.

```sh
exact build macos --release --profile direct --dmg \
  --sign-identity "Developer ID Application: Example (TEAMID)" \
  --notary-key AuthKey.p8 --notary-key-id KEY_ID --notary-issuer ISSUER_UUID
```

- Pass `--notary-issuer` for a team key. Omit it for an individual key.
- You can set `EXACT_NOTARY_KEY`, `EXACT_NOTARY_KEY_ID` and `EXACT_NOTARY_ISSUER` in place of the three options. A direct release signed with a Developer ID Application certificate then notarizes without any notarization option.
- Use either a saved profile or a key. Exact refuses `--notary-profile` in a signed direct release while any of these variables has a value.
- Notarization needs the `direct` profile, which is the default, and a Developer ID Application certificate in `--sign-identity`. With another certificate, Exact refuses the notarization options and skips the variables with a notice.

If `host.macos.widgetBundle` shares an App Group such as `group.org.example.shelf`, enable it for both `org.example.shelf` and `org.example.shelf.widgets`. For Contract widgets that save values without a team prefix, enable `group.<bundle-id>.widgets` for both bundles. Set `IDENTITY` to the signing identity on both Mac profiles. Use two development profiles that include the same Mac or two Developer ID profiles.

```sh
exact build macos --release --sign-identity "$IDENTITY" \
  --provisioning-profile Shelf.provisionprofile \
  --provisioning-profile Widgets.provisionprofile
```

Exact matches the profiles by application identifier in either order. It checks the groups and certificate before compiling native code, embeds each profile in its bundle and signs and verifies the widget before the app. To sign both yourself, use `exact build macos --release --unsigned` and follow [the widget signing steps](../../../@main/contract/reference/APP-JSON.md#your-own-widgetkit-extension).

To send a zip in place of the disk image, make it with `ditto -c -k --norsrc --noextattr --keepParent MyApp.app MyApp.zip`. Without `--norsrc --noextattr`, the zip can hold extended attributes as `._` files, and `unzip` leaves them in the app, which breaks its signature.

For the Mac App Store, set `categories` in `app.json`, for example `"categories": ["productivity"]`. Exact writes the first category it recognizes for Apple platforms to `LSApplicationCategoryType`. Use a Mac App Store profile and the two signing identities for the same team.

```sh
exact build macos --release --profile app-store \
  --sign-identity "Apple Distribution: Example (TEAMID)" \
  --installer-identity "3rd Party Mac Developer Installer: Example (TEAMID)" \
  --provisioning-profile Notes.provisionprofile
```

Find the installer identity with `security find-identity -v -p basic`. The build embeds the checked profile, verifies that the installer and app signatures belong to the same team and writes a signed `.pkg` beside the app (`result.pkg` with `--json`). Check it with `pkgutil --check-signature Notes.pkg`. Omit notarization flags and `--dmg`. Submit the package yourself with [Transporter](https://developer.apple.com/documentation/xcode/packaging-mac-software-for-distribution). We have not verified Apple’s validation or App Review with a team’s store profile.

With `--release --profile app-store`, Exact turns on [App Sandbox](https://developer.apple.com/documentation/security/app-sandbox). macOS keeps the app's database and other private files in its container. A direct build's existing data stays outside that container. Plan how to transfer it before switching distribution.

Exact derives outgoing and incoming network access from requests and listeners, camera and microphone access from the grants of selected providers, and access to user-selected files from file inputs, document grants and workspaces. The Apple transport for `exact:http` listens on loopback to connect to the approved address. Apps that link it need both network entitlements. The store build omits the MCP relay. A store that declares `host.macos.mcpHttp` gets incoming access for its own loopback listener.

Remove helper mappings, `process.run` and `delivery.json` or use `--profile direct`. A widget extension needs its own store profile. Remove `host.macos.widgetBundle` for a store build or sign the app and widget separately outside Exact.

Exact refuses `host.macos.entitlements`, even without an `infoPlist` entry. Declare the capabilities your module requires and approve them in `app.json` under `grants`.

For [CloudKit or iCloud Documents](../../../@main/modules/AUTHORING.md#ask-for-access), add `requires device.cloudkit` or `requires device.icloud-documents` to the Swift module's `module.contract`, and add the same name to `grants` in `app.json`. The container is `iCloud.` and the bundle ID unless the grant names another, as in `device.cloudkit iCloud.org.example.shared`.

For a direct release, pass a Mac provisioning profile that includes the signing certificate and allows the app ID, the container, the service and the `Production` environment. Exact checks the profile, embeds it and signs the app:

```sh
exact build macos --release --profile direct \
  --sign-identity "Developer ID Application: Example (TEAMID)" \
  --provisioning-profile Notes.provisionprofile
```

Exact checks a Mac App Store profile in the same way.

To sign externally, inspect `entitlements` with `exact build macos --unsigned --plan --json`. Build with `--unsigned` and have your signer embed a matching profile and sign with the plist at `entitlements_path`. Add `--release` to both commands for the production environment.

### Add a desktop widget

Declare [a widget in app.json](../../../@main/contract/reference/APP-JSON.md#mac-widgets) and write its component in Contract. The Mac build generates a WidgetKit extension for the desktop and Notification Center. Include at least one system family, such as `systemSmall`.

Set `refresh` to a root value to publish changes from the running app. The app and extension need a shared App Group. To calculate a timeline independently of the app, export a function of the same name from a grant-free `app.ts`. A signed-in refresh needs `requiresSecrets` and profiles for both the app and the extension. Run `exact check macos` to check the component and the timeline.

### Keep a secret on the Mac

An app whose `app.ts` imports [`exact:secrets`](../typescript.md#keep-a-secret) keeps each value in the data protection Keychain, in the app's own group, readable after first unlock on this Mac only. `app.json` must name the app with an `app.id`, because macOS keeps each value under it. `exact build macos` and `exact dev macos` link the store only for such an app, and `exact dev macos` builds the whole app for it in place of the shared development host.

macOS lets an app use that Keychain only when its signature names an identifier that a provisioning profile authorizes. An ad hoc build, such as the default `exact build macos` or `exact dev macos`, runs, but each call fails with `SecretUnavailable`. To keep values, build a direct release with a Mac provisioning profile that authorizes the app's identifier and includes the signing certificate:

```sh
exact build macos --release --profile direct \
  --sign-identity "Developer ID Application: Example (TEAMID)" \
  --provisioning-profile Notes.provisionprofile
```

Exact embeds the profile in `Contents/embedded.provisionprofile` and signs the app with the `com.apple.application-identifier` that the profile authorizes. To sign externally, run `exact build macos --unsigned`, embed the profile at the same path and sign the app with that identifier. In an external signature, leave `keychain-access-groups` absent or name only that identifier. [Sign-in on macOS](../sign-in.md#try-sign-in-on-macos) needs the same signature.

### Include a signed helper

To build a command-line tool from your data crate, put its source in `src/bin/companion.rs` beside the crate’s `src/lib.rs`. Declare the target name and the path clients should use in `app.json`.

```json
{
  "rust": { "module": { "package": "example-data" } },
  "host": {
    "macos": {
      "store": true,
      "resources": [{ "bin": "companion", "to": "Helpers/mcp" }]
    }
  }
}
```

Keep `Cargo.lock` beside the workspace manifest and fetch dependencies before building. `exact check macos` checks the target name without compiling it. Development builds and signed direct releases build the tool offline with the library’s Cargo settings. Both install it at `Contents/Helpers/mcp`. You can rename the Cargo target and update `bin` without changing that path. If a client still points into `Contents/MacOS`, update its registration in your app.

For a tool you already built, use `from` in place of `bin`. Put the executable in the app directory. In `app.json`, map it to a file directly under `Helpers/`. Keep ordinary files and directories under `Resources/`.

```json
{
  "host": {
    "macos": {
      "resources": [
        { "from": "speech", "to": "Helpers/speech" }
      ]
    }
  }
}
```

Supply a single arm64 macOS executable with execute permission and a deployment target at or below `host.macos.minimumOS`. Use the system loader, omit linker environment settings and link non-system dependencies statically. The helper must work without entitlements.

Run `exact check macos` with the file in place. This checks the helper for a signed direct release. If you specify `--unsigned` or a different `--profile`, the check refuses the mapping. A build plan checks the selected build mode without opening the file.

Use `exact build macos --release --profile direct` to test locally. For distribution, add the signing and notarization flags above. Exact signs the helper before the app with the same identity and keeps the app’s entitlements on the app. Development builds accept only the Cargo form. Other distribution profiles and `--unsigned` refuse both forms.

In Swift, use `Bundle.main.bundleURL.appendingPathComponent("Contents/Helpers/speech")` as the executable URL. Your module owns the process, its pipes and shutdown. Ship a new app build to change the helper.

## Try the app from a script

Run the executable in a built app with these flags to press, type and resize without showing a window, then read a report and look at a picture. This example types a name, presses **Save** and waits half a second for the reply.

```sh
.exact/build/macos/Notes.app/Contents/MacOS/Notes \
  --exact-background --exact-probe report.json --exact-snapshot-png page.png \
  --exact-exit-after-probe --exact-script 'type:name:Ada;press:save;wait:500'
```

| Flag | What it does |
| --- | --- |
| `--exact-probe <report.json>` | Writes a report when the script ends: the `texts` of every mounted screen, also of one that a pushed screen or another tab hides, but not of a closed `dialog`, `focused_test_id`, `dialogs_open`, the window size and the script's result. The other flags in this table except `--exact-background` need it. Without it they make the app exit with status 1. |
| `--exact-script '<steps>'` | Runs the [steps](#script-steps) in order. |
| `--exact-snapshot-png <image.png>` | Saves a picture of the page before the report is written, with any open dialog. A sheet, dialog or popover with a window of its own, as without `--exact-background`, is in the picture alone. A transition that is still running appears at its end, so watch it on the screen. |
| `--exact-background` | Runs without showing a window. Such a run cannot show system prompts: a module's `present` operation needs a visible window in the active app and is refused with `busy`, and stderr names the cause. Until the person has answered the request for notifications in a normal run, `scheduleLocal` with `requestPermission=true` fails with `PermissionDenied` here and leaves the choice open. A module of the app that asks for a permission itself should not do so in such a run, because macOS can keep the missing answer as a refusal. A `CADisplayLink` that a module takes from its view never fires, so step its animation from a timer in such a run. The system runs no animation in a window that is not on screen and draws its switches grey, as in an inactive window, so check both without this flag. |
| `--exact-exit-after-probe` | Quits after the report is written. The exit status is 1 if the script missed a step. |
| `--exact-settings-dir <dir>` | Keeps `persist` state in [a directory you choose](../data.md#isolate-a-packaged-macos-probe). |

If a flag that starts with `--exact-` is misspelled, the app names the nearest one on stderr and exits with status 1. When it cannot write the report or the picture, or runs with `--exact-background` and cannot open its page, it says why on stderr and exits with status 1.

AppKit can leave a module's native view blank in a page picture, such as a web view that has just loaded, and it always leaves out [the video of an `AVPlayerLayer`](../../../@main/modules/AUTHORING.md#show-a-video-in-a-picture-of-a-mac-page). To supply the picture yourself, [override `ExactNativeInstance.snapshot` in the view's Swift class](../../../@main/modules/AUTHORING.md#fit-a-short-html-note-to-the-pane-on-ios-and-macos). Both `--exact-snapshot-png` and the `snapshot` command of the [control socket](#capture-and-measure-a-hidden-window) use it, except with `"scope":"window"`.

The socket asks only the views already mounted. All views together have two seconds to answer. A view that replies with `nil` or misses the deadline keeps AppKit's drawing.

### Wait for a control

If a native view mounts a button after a callback, wait for its `testId` before pressing it. This example gives the `Step` button up to two seconds to appear.

```sh
report=$(mktemp)
.exact/build/macos/Probe.app/Contents/MacOS/Probe \
  --exact-background --exact-probe "$report" --exact-exit-after-probe \
  --exact-script 'press:playtest;wait-for:Step:2000;press:Step'
```

`wait-for:<testId>:<milliseconds>` uses the same lookup as `press` and continues immediately if the target is in sight. A missing target name or invalid deadline puts the step in `script.missed` without waiting.

`script.reasons` has one entry for each step in `script.missed`, in the same order. For example, `wait-for:Step:90000` gives:

```json
[{"step": "wait-for:Step:90000", "reason": "Write wait-for:<testId>:<whole number from 1 to 60000>."}]
```

On timeout, the probe adds the step to `script.missed` and records the target and elapsed time in `script.timeouts`, for example `[{"test_id":"Step","waited_ms":2000}]`. The remaining steps still run. A plain `press` tries once. If the button is mounted but disabled, the probe lists the refused press in `script.missed`. A fixed `wait:250` always waits for the full 250 milliseconds.

The app writes a line on stderr for each missed step, such as `exact-macos: missed press:Step: No element with this testId is mounted.` With `--exact-exit-after-probe` it then exits with status 1. A step that ran can still lead to the wrong page, so check the report for the final state. For this script, pressing **Step** changes the label to **Resume**.

```sh
REPORT="$report" bun -e '
  const { texts } = await Bun.file(Bun.env.REPORT).json();
  if (!texts.includes("Resume")) {
    console.error({ texts });
    process.exit(1);
  }
'
```

### Script steps

Separate the steps with `;`. The pages of other tabs and the pages under the top one stay mounted, so several elements can have the same `testId`. A step, or a command of the [control socket](#capture-and-measure-a-hidden-window), takes the one on the open page. If only a hidden page has it, the step is missed and the reason says so.

| Step | What it does |
| --- | --- |
| `press:<testId>` | Presses a mounted, enabled button, link, checkbox or switch once. |
| `bench-press:<testId>:<count>` | Presses it 1 to 5000 times and times each press. |
| `wait:<milliseconds>` | Waits for that long. |
| `wait-for:<testId>:<milliseconds>` | Waits until the element is in sight, for 1 to 60000 milliseconds at most. |
| `type:<testId>:<text>` | Replaces the text of a field that a person can edit. `maxlength` cuts the text, as it cuts a paste. The text cannot contain `;`. |
| `submit:<testId>` | Submits a field, as Enter does. |
| `focus:<testId>`, `blur:<testId>` | Moves the focus to the element, or away from the element that has it. |
| `select:<testId>:<value>`, `range:<testId>:<number>`, `toggle:<testId>` | Changes a menu of options, a slider, or a checkbox or switch. |
| `shortcut:<chord>` | Presses the enabled element whose `aria-keyshortcuts` has the chord, such as `shortcut:Meta+Shift+K`. `cmd` and `command` also mean `Meta`, and case does not matter. While a field is being edited, it keeps its own keys, such as `Meta+Z` and `Meta+A`, and the step is missed. |
| `key:<characters>`, `key:<characters>:<key code>` | Presses one key without modifiers. If a field has the focus, a single character runs the field's `keydown` and is typed at the caret, in place of the selection. Any other key, such as Return or Backspace, goes only to the app's own key listeners and commands and does not edit the field: write `type`, `submit` or `tab` for that. If a view of a module has the focus, its `keyDown(with:)` gets the key first, and a key that it passes to `super` goes on to the page. Use the [key code](https://developer.apple.com/documentation/appkit/nsevent/keycode) for a key without a character: `key:x:119` is End. `tab` gives such a view the focus if its instance [overrides `keyView`](../../../@main/modules/AUTHORING.md#build-a-widget). The step is missed if nothing took the key. For a chord, write `shortcut:Meta+Z` in place of `key:cmd+z`. |
| `tab`, `tab:back` | Moves the focus to the next control or the previous one, as Tab and Shift-Tab do, also in an open sheet. |
| `back` | Goes back a page, as the toolbar’s Back button and ⌘[ do. |
| `scroll:<testId>:<points>`, `scroll-settle:<testId>` | Scrolls to an offset, or ends the scroll. Several `scroll` steps are one movement until `scroll-settle`, which calls `scrollend`. |
| `drag:<testId>:<dx>,<dy>` | Presses the middle of the element, moves by that many points, right and down for positive numbers, and lets go. The pointer on the screen stays where it is. A slider follows the drag from its middle. The step is missed if the page is the same afterwards. It does not drag a link or a file, select text or open a menu. |
| `hover:<testId>`, `contextmenu:<testId>` | Moves the pointer to the middle of the element, or opens its context menu there. |
| `request-close:<testId>` | Asks an open `dialog` to close, as Escape does. |
| `resize:<width>:<height>` | Sets the size of the window's content in points. The window stops at `minWidth` and `minHeight`, as for a person, and the step is then missed. |
| `scheme:<name>` | Uses `light` or `dark`, or follows the system with any other name. `exactViewport().prefersColorScheme` changes with it. |

## Capture and measure a hidden window

A build without `--release` accepts commands on a Unix socket. With `--exact-background` the window stays hidden, so this works while the display sleeps and needs no Screen Recording permission.

A release app has no socket. It names the flag on stderr and keeps running, so a script that waits for the socket waits in vain. To drive a release app, use [`--exact-probe` with `--exact-script`](#try-the-app-from-a-script).

```sh
app=.exact/build/macos/Notes.app/Contents/MacOS/Notes
"$app" --exact-background --exact-appearance dark --exact-control-socket /tmp/notes.sock &
ask() { printf '%s\n' "$1" | nc -U /tmp/notes.sock; }
until ask '{"op":"ping"}' 2>/dev/null; do sleep 0.1; done

ask '{"op":"resize","width":800,"height":600}'
ask '{"op":"scroll","testId":"notes","deltaY":240}'
ask '{"op":"layout","testId":"notes"}'
ask "{\"op\":\"snapshot\",\"path\":\"$PWD/dark.png\"}"
ask '{"op":"close"}'
```

Send one JSON object per connection, on one line. The reply is one line of JSON. `ok` is `false` when the app refused the command. Most refusals also have an `error` that says why. All sizes and positions are in the page’s own points. At a page zoom of 200%, `resize` makes the window twice as large.

| Command | Result |
| --- | --- |
| `{"op":"snapshot","path":"/abs/out.png"}` | Writes a picture of the page (the default, `"scope":"page"`), or of the sheet, dialog or popover in front if it has a window of its own. `images_pending` is `true` if an image was still loading. The command fails while a visible game canvas has no frame at its current size, so send it again. |
| `{"op":"snapshot","scope":"window","path":"/abs/window.png"}` | Start the app without `--exact-background` on an unlocked Mac. This asks macOS for just the app window, including its title bar and native toolbar. The server replies before running the next command. On macOS 14.0 through 14.3 you may need Screen Recording permission. If the window is hidden or macOS cannot capture it, the command returns `ok: false` and leaves the file alone. |
| `{"op":"resize","width":800,"height":600}` | Sets the size of the content, no smaller than `minWidth` by `minHeight`, and returns it. |
| `{"op":"layout","testId":"notes"}` | Returns the frame of each element with that `testId`, from the top left corner of its window, sheet or dialog. A search field in the toolbar can have a negative `y`. Leave `testId` out for every element that has one. A scroll view adds `offsetX`, `offsetY`, `contentWidth`, `contentHeight`, `viewportWidth` and `viewportHeight`. |
| `{"op":"scroll","testId":"notes","deltaY":240}` | Scrolls by a distance in points. A positive number shows content further down, or further right in a horizontal list. Use `offset` in place of `deltaY` to go to a position. Each command is a whole movement and ends with `scrollend`, in both directions. To send one movement in steps, add `"settle":false` to every command but the last. |
| `{"op":"press","testId":"save"}` | Presses the element, as the step `press:save` does. |
| `{"op":"type","testId":"name","text":"Ada"}`, `{"op":"submit","testId":"name"}` | Replaces the text of a field, or submits the field as Enter does. The text can contain `;`. |
| `{"op":"key","key":"j"}` | Presses one key without modifiers, as the step `key:j` does. `ok` is `false` if nothing took it. Add `"keyCode":53` for a key without a character, such as Escape. A chord such as ⌘K has no command here. Use the step `shortcut:Meta+K` of [`--exact-script`](#script-steps). |
| `{"op":"select","testId":"size","value":"m"}`, `{"op":"range","testId":"volume","value":4}`, `{"op":"toggle","testId":"done"}` | Changes a menu of options, a slider, or a checkbox or switch. |
| `{"op":"open","url":"/notes/3"}`, `{"op":"back"}` | Opens a URL of the app, or goes back a page. |
| `{"op":"show"}` | Returns the `url`, the `texts` of every mounted screen without those of a closed `dialog`, `view_count` and `revision`, a number that grows with each change of the page. The commands above that act on the page return the same. An action can finish after its reply, so send `show` until the text you expect is there. |
| `{"op":"close"}` | Quits the app. |
| `{"op":"metrics"}` | Returns the counts and timings that `--exact-probe` writes. |
| `{"op":"trace","action":"start","dir":"/abs/trace","width":720}` | Records a small gray picture now, after each update of the window and after each `scroll`. Without `width`, it is 720 pixels wide. |
| `{"op":"trace","action":"stop"}` | Ends the trace and returns the number of `frames` and of `dropped` updates. |

A trace writes two files. `frames.gray` holds one picture after another, one byte for each pixel and `width` × `height` bytes for each picture. `frames.json` appears when the trace ends, or when the app closes. It has `width`, `height`, `frames`, `dropped`, `startWallMs` in Unix milliseconds and `times`, the milliseconds from there to each picture. The app draws a picture before it goes on and writes it in the background. If four pictures are waiting, or the pictures would take more than a gigabyte, it skips the next one and counts it in `dropped`. Updates that the window shows together make one picture. All pictures show the area that the window had at the start, also after a `resize`. A game canvas is blank in a trace, and a sheet does not show in it.

## Share a Swift store across Mac windows

Open the database once per login. Let the application delegate retain it, and give each window’s [Swift module](../../../@main/modules/AUTHORING.md#choose-the-public-interface) its own observation. Closing a window ends just that observation. Signing out ends all observations before releasing the database.

This example simulates a login in an ordinary Mac app. For records that Exact keeps itself, [share an account between windows](../windows.md#share-an-account-between-windows) instead. No `app.ts` is needed.

### Open one database

Create a macOS framework target named `WordKit` and add [SQLiteData](https://github.com/pointfreeco/sqlite-data) and [GRDB](https://github.com/groue/GRDB.swift) to it. The example uses SQLiteData 1.13.0, GRDB 7.12.1 and a macOS 26 deployment target. Enable **Build Libraries for Distribution** so the app can import the framework through its Swift interface.

Exact supplies the app delegate. Use an associated object to give that instance a store. The static key identifies the property and stays the same across logins. Each login gets a fresh store.

```swift WordKit/WordStore.swift
import AppKit
internal import GRDB
internal import SQLiteData

@Table private struct Word {
  let id: Int
  var text: String
}

@MainActor
public final class WordStore {
  private static let tag = NSObject()
  private static let key = UnsafeRawPointer(Unmanaged.passUnretained(tag).toOpaque())
  public static var current: WordStore? {
    guard let owner = NSApp.delegate else { return nil }
    return objc_getAssociatedObject(owner, key) as? WordStore
  }

  private var db: DatabaseQueue?
  private var outputs: [UUID: AsyncStream<String>.Continuation] = [:]

  private init() throws {
    let queue = try DatabaseQueue()
    var migrations = DatabaseMigrator()
    migrations.registerMigration("words") { db in
      try db.execute(sql: "CREATE TABLE words(id INTEGER PRIMARY KEY, text TEXT NOT NULL)")
    }
    try migrations.migrate(queue)
    db = queue
  }

  public static func signIn() throws {
    guard let owner = NSApp.delegate, current == nil else { throw CancellationError() }
    let store = try WordStore()
    objc_setAssociatedObject(owner, key, store, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }

  public func insert(_ word: String) async throws {
    guard let db else { throw CancellationError() }
    try await db.write { db in
      try Word.insert { Word.Draft(text: word) }.execute(db)
    }
  }

  public func observe(_ output: AsyncStream<String>.Continuation) {
    guard let db else { return output.finish() }
    let id = UUID()
    outputs[id] = output
    let token = ValueObservation.tracking { db in
      try Word.order { $0.id }.select { $0.text }.fetchAll(db).joined(separator: " ")
    }.start(in: db) { _ in
      output.yield("Read failed")
      output.finish()
    } onChange: { words in
      output.yield(words.isEmpty ? "No words" : words)
    }
    output.onTermination = { [weak self] _ in
      token.cancel()
      Task { @MainActor in self?.outputs[id] = nil }
    }
  }

  public func signOut() {
    guard let owner = NSApp.delegate, Self.current === self else { return }
    for output in outputs.values {
      output.yield("Signed out")
      output.finish()
    }
    outputs.removeAll()
    db = nil
    objc_setAssociatedObject(owner, Self.key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }
}
```

Build the [dynamic framework](../../../@main/modules/AUTHORING.md#implement-the-same-member-on-each-host) and copy it to `modules/words/macos/Frameworks/macosx/WordKit.framework` in the app directory.

The queue is in memory. For a persistent store, open and migrate the account’s file off the main actor before showing its windows. If you already use SQLiteData, use the same database writer for observations and inserts.

### Give each window one subscription

Add `local/words` to `packages`. The `launch` entry runs the example’s sign-in once before the first window opens.

```json app.json
{
  "name": "Words",
  "app": { "id": "org.example.words", "name": "Words" },
  "host": { "macos": { "minimumOS": "26.0" } },
  "packages": ["local/words"],
  "launch": ["words"]
}
```

```swift modules/words/apple/launch/WordsLaunch.swift
import WordKit

enum WordsLaunch: ExactLaunchPart {
  static func launch() throws -> () -> Void {
    try WordStore.signIn()
    return { WordStore.current?.signOut() }
  }
}
```

```text modules/words/module.contract
module:
  async addWord(word: string) -> bool
  async endLogin() -> bool
  stream words: string latest-value
```

Each session captures its store on first use. Looking up the current store again on every write could send a delayed edit to a different account.

```swift modules/words/macos/Words.swift
import ExactAppModules
import struct ExactModules.CallContext
import WordKit

final class WordsModule: ExactModule {
  private weak var store = WordStore.current
  private var output: AsyncStream<String>.Continuation?

  func words(context: CallContext) -> AsyncStream<String> {
    output?.finish()
    return AsyncStream(bufferingPolicy: .bufferingNewest(1)) { continuation in
      output = continuation
      guard let store else { return continuation.finish() }
      store.observe(continuation)
    }
  }

  func addWord(context: CallContext, args: LocalWords_AddWordArgs) async throws -> Bool {
    guard let store else { throw CancellationError() }
    try await store.insert(args.word)
    return true
  }

  func endLogin(context: CallContext, args: LocalWords_EndLoginArgs) async throws -> Bool {
    guard let store else { throw CancellationError() }
    store.signOut()
    return true
  }

  override func destroy() {
    output?.finish()
    output = nil
  }
}
```

Use one `words()` resource per window. Each observation reads the current rows first, so a reopened window sees edits made while it was closed. A new subscription replaces the previous one in that window.

When the resource stops, `onTermination` cancels its observation. The UUID keeps late cleanup from removing a replacement. Closing the session calls `destroy()`, which finishes only that window’s stream.

```contract app.contract
use words, addWord, endLogin from "local/words"

routes nav:
  home "/"
  other "/other"

component App:
  resource list = words() as shape string
  mutation added as shape bool
  mutation ended as shape bool
  action addOak:
    send added = addWord(word="oak")
  action addElm:
    send added = addWord(word="elm")
  action fresh:
    openWindow(path("other"), reuse=false)
  action signOut:
    send ended = endLogin()
  view:
    main width="100%" height="100%":
      text list testId="value"
      button "Oak" press=addOak testId="oak"
      button "Elm" press=addElm testId="elm"
      button "Open" press=fresh testId="open"
      button "Sign out" press=signOut testId="sign-out"
      if failed(added) || failed(ended):
        text "Action failed" testId="failed"
```

### Check the window lifetimes

[Build the app](#build-the-app) and open `.exact/build/macos/Words.app`. To count observations, set breakpoints at `ValueObservation.tracking` and `token.cancel()`.

1. In window A, press **Open** to create B. Both show **No words**. There are two observations.
2. Press **Oak** in A. Both show **oak**.
3. Close A. Only B’s observation remains. Press **Elm** in B, then **Open**. Both windows show **oak elm**, with one observation each.
4. Press **Sign out**. Both show **Signed out** and the observation count falls to zero. An old window can no longer write.

To keep the current window open on macOS or iOS, add `login "/login"` to the routes. Show the login form there and start the words resource only on signed-in routes. Keep the Swift provider bound to the store it captured. After authentication, open a separate database for that account and start a fresh session on the signed-in route.

For sign-out, let `endLogin()` revoke the store first. Close the account’s other windows in the app and cancel queued writes. Check cancellation inside the database queue before starting each edit. A write already sent to an outside service can still finish.

```swift
try await db.write { db in
  try Task.checkCancellation()
  try Word.insert { Word.Draft(text: word) }.execute(db)
}
```

Wait for the successful reply before replacing the session. Keep the existing `signOut` action and add the following to the component.

```text
  task signedOut when ended == some(true):
    after(1, showLogin)
  action showLogin:
    restartSession(path("login"))
```

If you already call an action, action prop or injected action named `restartSession`, rename it and its bindings first. As with `close()`, the compiler refuses a call that could also name a host command. A direct binding such as `press=restartSession` still refers to your action.

`restartSession` ends the action. The initiating window drops its route history, undo actions, providers, pending calls and resource values. A late reply for row 7 from the first account cannot update row 7 in the second. The app still owns any data it saved outside the session.

### Open a persistent store while windows load

On macOS and iOS 26 or later, a window can show **Loading** while a login opens its file. This variation replaces `WordStore` in `WordKit`. The application delegate retains the signed-in account. Use an app-assigned UUID that stays the same across logins to the same account.

```swift
import Foundation
import Observation
internal import GRDB
internal import SQLiteData
#if os(macOS)
  import AppKit
#else
  import UIKit
#endif

@MainActor @Observable
public final class Account {
  private static let tag = NSObject()
  private static let key = UnsafeRawPointer(Unmanaged.passUnretained(tag).toOpaque())
  private static var owner: AnyObject? {
    #if os(macOS)
      NSApp.delegate
    #else
      UIApplication.shared.delegate
    #endif
  }
  public static var current: Account? {
    guard let owner else { return nil }
    return objc_getAssociatedObject(owner, key) as? Account
  }

  private let id: UUID
  private var attempt: Int64 = 0
  private var result: Result<DatabaseQueue, Error>?
  private var task: Task<Void, Never>?
  private var stops: [UUID: () -> Void] = [:]

  private init(id: UUID) { self.id = id }

  public static func signIn(_ id: UUID) throws -> Account {
    guard let owner, current == nil else { throw CancellationError() }
    let account = Account(id: id)
    objc_setAssociatedObject(owner, key, account, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    account.start()
    return account
  }

  private func start() {
    result = nil
    attempt += 1
    task = Task.detached { [weak self, id] in
      let opened = Result { try Self.migrate(id) }
      await self?.complete(opened)
    }
  }

  private nonisolated static func migrate(_ id: UUID) throws -> DatabaseQueue {
    let support = try FileManager.default.url(
      for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true)
    let folder = support.appendingPathComponent("org.example.words", isDirectory: true)
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    let db = try DatabaseQueue(path: folder.appendingPathComponent("words-\(id).sqlite").path)
    var migrations = DatabaseMigrator()
    migrations.registerMigration("words") { db in
      try db.execute(sql: "CREATE TABLE words(id INTEGER PRIMARY KEY, text TEXT NOT NULL)")
    }
    try migrations.migrate(db)
    return db
  }

  private func complete(_ opened: Result<DatabaseQueue, Error>) {
    guard !Task.isCancelled else { return }
    result = opened
  }

  public func retry(_ failedAttempt: Int64) -> Bool {
    guard case .failure? = result, attempt == failedAttempt, Self.current === self
    else { return false }
    start()
    return true
  }

  private func open() async throws -> DatabaseQueue {
    for await value in Observations({ self.result }) {
      try Task.checkCancellation()
      guard Self.current === self else { throw CancellationError() }
      if let value { return try value.get() }
    }
    throw CancellationError()
  }

  public func insert(_ word: String) async throws {
    let db = try await open()
    try await db.write { db in
      try db.execute(sql: "INSERT INTO words(text) VALUES (?)", arguments: [word])
    }
  }

  public func signOut() {
    guard let owner = Self.owner, Self.current === self else { return }
    task?.cancel()
    for stop in stops.values { stop() }
    stops.removeAll()
    result = .failure(CancellationError())
    objc_setAssociatedObject(owner, Self.key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }
}
```

The Mac launch part can return immediately. In `WordsLaunch.launch()`, replace the two lines with these, using the authenticated account ID in place of the sample ID.

```swift
let account = try Account.signIn(UUID(uuidString: "00000000-0000-4000-8000-000000000001")!)
return { account.signOut() }
```

Import Foundation in that file. On iOS call `Account.signIn(id)` once from the app's sign-in flow before mounting the signed-in screen. A window that closes cancels its own wait in `open()`. Only sign-out cancels the shared task. A migration already inside SQLite can finish, but its cancelled task cannot install the result. On sign-out, close the account’s other windows and [restart the current session](#check-the-window-lifetimes).

### Observe an existing fetch

In the same file, use your model's fixed [SQLiteData request](https://github.com/pointfreeco/sqlite-data/blob/1.13.0/Sources/SQLiteData/Documentation.docc/Articles/Fetching.md). This one reads a page and its total in one transaction. Creating the wrapper can run the first read synchronously. Use Swift 6.2 or later and mark the factory `@concurrent` to keep that read off the main actor. If the window already has the model, use it in place of `await Model(db)`.

```swift
private struct Words: FetchKeyRequest {
  struct Value: Sendable {
    var rows: [String] = []
    var total: Int64 = 0
  }

  func fetch(_ db: Database) throws -> Value {
    try Value(
      rows: String.fetchAll(db, sql: "SELECT text FROM words ORDER BY id LIMIT 50"),
      total: Int64.fetchOne(db, sql: "SELECT count(*) FROM words") ?? 0)
  }
}

@MainActor @Observable
private final class Model {
  @ObservationIgnored @Fetch var words: Words.Value

  init(_ db: DatabaseQueue) async {
    _words = await Self.fetch(db)
  }

  @concurrent private static func fetch(_ db: DatabaseQueue) async -> Fetch<Words.Value> {
    Fetch(wrappedValue: Words.Value(), Words(), database: db)
  }

  var snapshot: (Words.Value, Bool, Bool) {
    (words, $words.isLoading, $words.loadError != nil)
  }
}

extension Account {
  public func observe<Page: Sendable>(
    _ output: AsyncStream<Page>.Continuation,
    makePage: @escaping @MainActor ([String], Int64, Bool, Bool, Int64) -> Page
  ) {
    guard Self.current === self else { return output.finish() }
    let id = UUID()
    stops[id] = { output.finish() }
    let reader = Task { [account = self] in
      for await number in Observations({ account.attempt }) {
        output.yield(makePage([], 0, true, false, 0))
        do {
          let db = try await account.open()
          let model = await Model(db)
          try Task.checkCancellation()
          for await (value, loading, failed) in Observations({ model.snapshot }) {
            output.yield(makePage(value.rows, value.total, loading, failed, 0))
          }
          return
        } catch {
          guard !Task.isCancelled else { return }
          output.yield(makePage([], 0, false, false, number))
        }
      }
    }
    output.onTermination = { [weak self] _ in
      reader.cancel()
      Task { @MainActor in self?.stops[id] = nil }
    }
  }
}
```

[Observations](https://developer.apple.com/documentation/observation/observations) reads the initial snapshot and tracks every input read inside the closure. SQLiteData handles observation for `@Fetch`, so mark the wrapper `@ObservationIgnored`. Read [both projected properties](https://github.com/pointfreeco/sqlite-data/blob/1.13.0/Sources/SQLiteData/Fetch.swift) even when rows are unchanged.

A read error can leave the previous rows visible. A positive `failedAttempt` identifies a failed open. Both windows can request a retry of that number, but only the first request starts a migration.

Connect the [Words provider](../../../@main/modules/AUTHORING.md#stream-a-swift-fetch-model) and rebuild. On Mac, keep the routes, the `fresh` action and the **Open** button from the first example. Check the following in a test build.

1. Suspend the opening task before it opens the file. Open two windows, check **Loading** in each and close one.
2. Resume the task and throw a test error from the migration. The remaining window and a newly opened one should both offer **Retry**.
3. Retry from both and count one fresh open. Press **Add oak** in one window and check both totals.
4. Fail the next read without changing the page and check **Read failed**. Close each window and check that its reader ends.

## Keep a rename visible until the live query catches up

In this variation of [Words](#share-a-swift-store-across-mac-windows), edit the first word in a fresh database. Seed row 1 and a single revision counter in the migration after creating `words`.

```swift
try db.execute(sql: """
  INSERT INTO words VALUES (1, 'oak');
  CREATE TABLE counter(revision INTEGER NOT NULL);
  INSERT INTO counter VALUES (40);
  """)
```

Replace `insert` in `WordStore` with this method. Every writer advances the same counter inside the transaction that changes the rows. A throw rolls back both changes. Only return the revision after `write` commits.

```swift
public func rename(_ word: String) async throws -> Int64 {
  guard let db else { throw CancellationError() }
  return try await db.write { db in
    try db.execute(sql: "UPDATE words SET text = ? WHERE id = 1", arguments: [word])
    guard db.changesCount == 1,
      let revision = try Int64.fetchOne(db, sql:
        "UPDATE counter SET revision = revision + 1 RETURNING revision")
    else { throw CancellationError() }
    return revision
  }
}
```

Read the counter and the rows in one observation so both come from the same snapshot. Let the provider construct the generated record. Change `outputs` to `[UUID: () -> Void]` and the loop in `signOut()` to `for finish in outputs.values { finish() }`. Replace `observe` and rebuild the framework.

```swift
public func observe<Page: Sendable>(
  _ output: AsyncStream<Page>.Continuation,
  makePage: @escaping @Sendable (Int64, [String]) -> Page
) {
  guard let db else { return output.finish() }
  let id = UUID()
  outputs[id] = { output.finish() }
  let token = ValueObservation.tracking { db in
    guard let revision = try Int64.fetchOne(db, sql: "SELECT revision FROM counter")
    else { throw CancellationError() }
    let rows = try String.fetchAll(db, sql: "SELECT text FROM words ORDER BY id")
    return makePage(revision, rows)
  }.start(in: db) { _ in
    output.finish()
  } onChange: { output.yield($0) }
  output.onTermination = { [weak self] _ in
    token.cancel()
    Task { @MainActor in self?.outputs[id] = nil }
  }
}
```

Keep the launch code. Use this module declaration in place of the original.

```text modules/words/module.contract
type WordPage = { revision: int, rows: string[] }
module:
  async rename(word: string) -> int
  stream words: WordPage latest-value
```

In `WordsModule`, replace both occurrences of `AsyncStream<String>` with `AsyncStream<WordPage>`. Call `store.observe(continuation, makePage: WordPage.init)`. Replace `addWord` and `endLogin` with this method.

```swift
func rename(context: CallContext, args: LocalWords_RenameArgs) async throws -> Int64 {
  guard let store else { throw CancellationError() }
  return try await store.rename(args.word)
}
```

The draft stays visible until both the reply and a sufficiently recent observation arrive. Capture the edit number at Save so a reply cannot hide text typed during the write.

```contract app.contract
use words, rename, WordPage from "local/words"

component App:
  resource page = words() as shape WordPage else empty()
  mutation saved as shape number
  state draft = ""
  state edits = 0
  state sent = 0
  derive committed = match saved { case some(r) => r, case none => 0 }
  derive caughtUp = current(page) && page.revision >= committed
  derive observed = match first(page.rows) { case some(w) => w, case none => "" }
  derive dirty = edits != sent || failed(saved)
  derive shown = dirty || pending(saved) || !caughtUp ? draft : observed
  action edit(word: string):
    draft = word
    edits = edits + 1
  action save:
    if dirty && !pending(saved):
      sent = edits
      send saved = rename(word=draft)
  view:
    column:
      text shown testId="name"
      input value=shown input=edit aria-label="Word" testId="word"
      button "Save" press=save disabled=(!dirty || pending(saved)) testId="save"
      if failed(saved):
        text "Save failed. Try again." testId="error"
```

Use one revision sequence per store. When switching stores or rows, start a fresh editor. See [after a write](../../../@main/contract/reference/docs/recipes/after-a-write.md#wait-for-a-live-read) for the delivery orders.

## Undo a database edit in one Mac window

In a Swift provider, use `self.context.displayView?.window?.undoManager`. The module’s `self.context` has the view. The operation’s `context: CallContext` describes the request. Get the manager before the write. Looking up `NSApp.keyWindow` after the write could put the edit in another window’s history.

Extend [Words](#share-a-swift-store-across-mac-windows) to archive three rows in one transaction. Both windows observe the same rows. Only the module that made the edit registers Undo. Leave ⌘Z and ⇧⌘Z to the standard Edit menu so a focused text editor can handle them first through the [AppKit responder chain](https://developer.apple.com/library/archive/documentation/Cocoa/Conceptual/UndoArchitecture/Articles/AppKitUndo.html).

### Commit before registering Undo

In `WordStore.swift`, add `var archived: Bool = false` to `Word` and include `archived INTEGER NOT NULL DEFAULT 0` in the example’s `CREATE TABLE` statement. In the observation, replace `Word.order` with `Word.where { !$0.archived }.order`. Add this method to `WordStore`, rebuild `WordKit` and copy the framework back into the app.

```swift
public func setArchived(_ archived: Bool, ids: [Int]) async throws {
  enum ArchiveError: Error { case rowUnavailable }
  guard let db else { throw CancellationError() }
  try await db.write { db in
    for id in ids {
      try db.execute(
        sql: "UPDATE words SET archived = ? WHERE id = ? AND archived = ?",
        arguments: [archived, id, !archived])
      guard db.changesCount == 1 else { throw ArchiveError.rowUnavailable }
    }
  }
}
```

If a row is missing or already has the requested state, throwing rolls back the whole batch. Add `async archive() -> bool` to `module.contract` and import `archive` with the other operations in `app.contract`. Add a mutation and an action to `App`.

```text
  mutation archived as shape bool
  action archiveWords:
    send archived = archive()
```

Under `main`, add the button and a place to try text undo.

```text
      button "Archive" press=archiveWords disabled=pending(archived) testId="archive"
      if failed(archived):
        text "Archive failed" testId="archive-error"
      textarea aria-label="Draft" height=80 testId="draft"
```

### Register Redo before starting the async write

Add `import AppKit` and `import enum ExactModules.ModuleCallError` to `Words.swift`. Put these members in `WordsModule`. The operation requires an attached window. One call to `register` after the commit covers all three rows.

This example uses the first three IDs in a fresh database. In an app with a selection, capture the selected IDs once so Undo and Redo always edit the same rows.

```swift
private weak var history: UndoManager?
private var pending: [(ids: [Int], archived: Bool)] = []
private var writer: Task<Void, Never>?

func archive(context: CallContext, args: LocalWords_ArchiveArgs) async throws -> Bool {
  guard writer == nil else { throw ModuleCallError.busy(resource: "archive") }
  guard let store, let manager = self.context.displayView?.window?.undoManager
  else { throw CancellationError() }
  let ids = [1, 2, 3]
  try await store.setArchived(true, ids: ids)
  guard !Task.isCancelled, store === WordStore.current,
    self.context.displayView?.window?.undoManager === manager
  else { return true }
  history = manager
  register(ids, archived: false)
  return true
}

private func register(_ ids: [Int], archived: Bool) {
  history?.registerUndo(withTarget: self) { module in
    guard let store = module.store, store === WordStore.current else { return }
    module.register(ids, archived: !archived)
    module.pending.append((ids, archived))
    if module.writer == nil {
      module.writer = Task { await module.writeEdits(to: store) }
    }
  }
  history?.setActionName("Archive")
}

private func writeEdits(to store: WordStore) async {
  defer { writer = nil }
  do {
    while !pending.isEmpty && !Task.isCancelled {
      let (ids, archived) = pending.removeFirst()
      try await store.setArchived(archived, ids: ids)
    }
  } catch {
    pending.removeAll()
    history?.removeAllActions(withTarget: self)
    guard !Task.isCancelled, store === WordStore.current,
      let window = context.displayView?.window else { return }
    let alert = NSAlert()
    alert.messageText = "Could not change the archive. Check the current rows."
    alert.beginSheetModal(for: window, completionHandler: nil)
  }
}
```

In the existing `destroy()`, call `writer?.cancel()` and `history?.removeAllActions(withTarget: self)` before finishing the stream.

The [undo manager](https://developer.apple.com/library/archive/documentation/Cocoa/Conceptual/UndoArchitecture/Articles/UndoManager.html) records the inverse as Redo only while the Undo handler runs. Registering it after an `await` would create a new Undo entry. The writer processes rapid Undo and Redo requests in order. If one fails, it discards the remaining requests and clears only this module’s actions. The observations keep showing the committed rows.

### Try it in two windows

1. Rebuild and launch Words. Press **Open** to create a second window. In the first, press **Oak**, **Elm**, then **Archive**, waiting for each change. The third row is missing. Both windows still show **oak elm** and neither has an Undo entry.
2. Press **Oak** again, then **Archive**. Both windows show **No words**. Only the first offers **Edit → Undo Archive**.
3. Type in **Draft** and press ⌘Z. The text changes and the rows stay archived. Move focus out of the editor and choose **Undo Archive**. Both windows show **oak elm oak**. Choose **Redo Archive** to hide all three again.
4. Undo again in the first window. Press **Archive** in the second. **Redo Archive** in the first now fails because the second has already archived the rows. The second window can still undo its edit.

## Exchange messages with an HTML document

For an HTTPS page, set `height`, `sandbox` and `navigate=` on the `iframe`. Call `preventDefault()` in the action to keep the current page. WebKit asks again for a redirect.

An `iframe` with a local HTML file or a `data:text/html` URL runs the scripts of its document when it has `sandbox="allow-scripts"` and a `message` or `navigate` handler. Use `navigate=` to hear which link a person clicks while keeping the document in place. With `message=`, the app and the document send each other texts as they do [on Windows](windows.md#exchange-messages-with-a-document), and the example there runs on a Mac unchanged. On a Mac the scripts cannot reach into an `iframe` inside the document: its `contentDocument` is `null`.

`reload("board")` starts the document in the `iframe` with the `id` `board` again. Its `load` action runs again, and a `postMessage` after it in the same action goes to the new start.

## Keep a folder for each kind of file

Give an `input type="file"` an `id`. macOS then opens its panel in the folder and the view (icons, list or columns) that the person last used under this `id`, also after the app was quit.

```contract
component App:
  view:
    column gap=8:
      input type="file" id="artwork" accept="image/png" aria-label="Choose artwork"
      input type="file" id="vocabulary" accept=".txt" aria-label="Import vocabulary"
```

Inputs with the same `id` share a folder, also in different routes and windows. An input without an `id` opens in the folder that the app used last. `saveFile` keeps a folder in the same way under the `id` that is its first argument.

## Export a text file

In a standalone Mac app, add `"fs.write doc:/"` to the `grants` array in `app.json`. Call `saveFile` with `text` in a button's press action.

```contract app.contract
component App:
  state draft = ""
  action edit(value: string):
    draft = value
  action save:
    saveFile("export", text=draft, suggestedName="Note.md")
  view:
    column:
      textarea aria-label="Note" value=draft input=edit height="5rem"
      button "Save a copy" press=save
```

Use a single filename ending in `.txt`, `.md`, `.tsv` or `.json` and up to 64 KiB of UTF-8 text without nulls. The first save in a foreground press opens a save sheet. Choose a new file with the same extension. Existing files stay intact.

Cancelling leaves the folder unchanged. A failed write shows an alert. The action receives no path or completion event, so keep the draft available for another attempt. To write a whole selection from one press, [export several files](#export-several-files).

## Export a prepared file

`exact check macos` refuses the path form of `saveFile` (copy an existing file) and `showSaveFilePicker` (choose a destination). For **Save As**, use an app-owned export module. The [iOS example](ios.md#export-a-prepared-file) creates a module named `deck` and calls `exportDeck` from a Contract button. To use the same button on Mac, implement `exportDeck` in `modules/deck/macos/Deck.swift`.

Use `self.context.present` to [show an `NSSavePanel` as a sheet](https://developer.apple.com/documentation/appkit/nssavepanel/beginsheetmodal%28for%3Acompletionhandler%3A%29) on the active window. Set `nameFieldStringValue` to `args.suggestedName` before presenting the sheet.

A response of `.OK` confirms only the destination. Copy the ZIP to `panel.url` off the main thread and wait for the write to finish before returning `true` and releasing the prepared file.

Return `false` on `.cancel`. If the destination is missing or the write fails, throw an error so Contract sees `failed(copied)`. Keep the prepared ZIP in both cases so the user can retry.

## Preview a document

For files under `app:/data/`, `app:/cache/` or `app:/tmp/`, call [`showFile("app:/data/plan.pdf", title="Plan")`](../../../@main/modules/BUILTINS.md#show-a-file) in a standalone app. Add a read grant for the file's folder, such as `"fs.read app:/data"`, to the `grants` of `app.json`. `exact check macos` refuses `showFile` in an app with a collection, `surfaces`, `worlds` or a [shader canvas](../../../@main/contract/reference/docs/recipes/gpu-shader.md). Offer a web link there.

Quick Look sends the arrow keys to the control that had focus. Call `showFile` for the next row to replace the document and title without moving the window. Space and Escape close it and return focus to the control.

If Swift keeps the files, Space in a list can open [Quick Look](https://developer.apple.com/documentation/quicklookui/qlpreviewpanel), with the preview following the selection. On iOS, a button can show the selected document. A module of your app keeps the files and Contract passes their IDs.

```json app.json
{
  "app": { "id": "org.example.library", "name": "Library" },
  "packages": ["local/preview"],
  "assets": ["assets/documents"]
}
```

```contract modules/preview/module.contract
module:
  present preview(id: string) -> boolean
  async togglePreview(id: string) -> boolean
  async followPreview(id: string) -> boolean
```

The [selection of the list](../interactions.md#long-and-grouped-lists) is the key of one row. The arrow keys change it, and `follow` then gives the new ID to an open preview. `keydown` is on the list, so Space in the search field types a space.

```contract app.contract
use followPreview, preview, togglePreview from "local/preview"

type Document = { id: string, title: string }

component App:
  state documents: Document[100] = [
    Document(id="budget", title="Budget"),
    Document(id="minutes", title="Minutes"),
    Document(id="letter", title="Letter"),
  ]
  state query = ""
  state selected: string? = none
  derive shown = documents.filter(d => d.title.toLowerCase().includes(query.toLowerCase()))
  derive chosen = selected ?? ""
  mutation opened as shape bool
  mutation panel as shape bool
  task follow key=chosen:
    change(followSelection)
  action followSelection:
    if chosen != "":
      send panel = followPreview(id=chosen)
  action pressed(key: string):
    if key == " " && chosen != "":
      send panel = togglePreview(id=chosen)
  action open:
    send opened = preview(id=chosen)
  view:
    column padding=24 gap=12:
      input bind=query placeholder="Search" aria-label="Search" testId="search"
      list virtualized=true bind=selected keydown=pressed height=240:
        for d in shown key=d.id:
          button d.title height=48 background-color=(selected == some(d.id) ? "-exact-fill" : "transparent") testId=d.id
      button "Preview" press=open disabled=(chosen == "" || pending(opened)) testId="preview"
      if failed(opened) || failed(panel):
        text "This document cannot be shown." role="alert" testId="failed"
```

Put `budget.txt`, `minutes.txt` and `letter.txt` in `assets/documents`. To show files from another place, such as a folder of your app, change this function. An error that it throws sets `failed(opened)` or `failed(panel)`.

```swift modules/preview/apple/Documents.swift
import ExactModules
import Foundation

func documentFile(_ id: String) throws -> URL {
  guard
    let file = Bundle.main.url(
      forResource: id, withExtension: "txt", subdirectory: "assets/documents")
  else { throw ModuleCallError.declaredRefusal(reason: "No document has the ID \(id).") }
  return file
}
```

An app has one preview panel. It [looks for its controller](https://developer.apple.com/documentation/quicklookui/qlpreviewpanel/updatecontroller()) among the responders of the active window, so the module adds one after the window. It takes it out when the window closes and in `destroy()`.

```swift modules/preview/macos/Preview.swift
import ExactAppModules
import ExactModules
import QuickLookUI

final class PreviewModule: ExactModule {
  private var control: PreviewControl?

  func preview(context: CallContext, args: LocalPreview_PreviewArgs) async throws -> Bool {
    try show(args.id, context)
    return true
  }

  func togglePreview(
    context: CallContext, args: LocalPreview_TogglePreviewArgs
  ) async throws -> Bool {
    if let panel = control?.panel {
      panel.orderOut(nil)
      return false
    }
    try show(args.id, context)
    return true
  }

  func followPreview(
    context: CallContext, args: LocalPreview_FollowPreviewArgs
  ) async throws -> Bool {
    guard let control, let panel = control.panel else { return false }
    control.file = try documentFile(args.id)
    panel.reloadData()
    return true
  }

  override func destroy() {
    control?.remove()
    control = nil
  }

  private func show(_ id: String, _ call: CallContext) throws {
    let file = try documentFile(id)
    let control = try control ?? PreviewControl(self.context.window(call))
    self.control = control
    control.file = file
    let panel = QLPreviewPanel.shared()!
    panel.updateController()
    panel.reloadData()
    panel.makeKeyAndOrderFront(nil)
  }
}

/// Quick Look asks the responders of the active window, from the focused view outwards, for one
/// that controls its panel. This one comes after the window.
private final class PreviewControl: NSResponder, @MainActor QLPreviewPanelDataSource,
  @MainActor QLPreviewPanelDelegate
{
  var file: URL?
  private weak var window: NSWindow?

  init(_ window: NSWindow) {
    self.window = window
    super.init()
    nextResponder = window.nextResponder
    window.nextResponder = self
    // A window that closes takes the panel from this controller before `destroy()` runs.
    NotificationCenter.default.addObserver(
      self, selector: #selector(remove), name: NSWindow.willCloseNotification, object: window)
  }

  required init?(coder: NSCoder) { nil }

  /// The panel while it shows a document of this window.
  var panel: QLPreviewPanel? {
    guard QLPreviewPanel.sharedPreviewPanelExists(), let panel = QLPreviewPanel.shared(),
      panel.isVisible, panel.currentController as? PreviewControl === self
    else { return nil }
    return panel
  }

  /// A window does not retain its next responder, so take this one out before it goes.
  @objc func remove() {
    let open = panel
    let chain = window.map { sequence(first: $0 as NSResponder, next: \.nextResponder) }
    chain?.first { $0.nextResponder === self }?.nextResponder = nextResponder
    open?.updateController()
    open?.orderOut(nil)
  }

  override func acceptsPreviewPanelControl(_ panel: QLPreviewPanel!) -> Bool { true }

  override func beginPreviewPanelControl(_ panel: QLPreviewPanel!) {
    MainActor.assumeIsolated {
      panel.dataSource = self
      panel.delegate = self
    }
  }

  override func endPreviewPanelControl(_ panel: QLPreviewPanel!) {
    MainActor.assumeIsolated {
      panel.dataSource = nil
      panel.delegate = nil
    }
  }

  func numberOfPreviewItems(in panel: QLPreviewPanel!) -> Int { file == nil ? 0 : 1 }

  func previewPanel(_ panel: QLPreviewPanel!, previewItemAt index: Int) -> QLPreviewItem! {
    file as NSURL?
  }

  /// The panel has the keys. Its Up and Down belong to the list, as if the window had them.
  func previewPanel(_ panel: QLPreviewPanel!, handle event: NSEvent!) -> Bool {
    guard event.type == .keyDown, let window,
      event.specialKey == .upArrow || event.specialKey == .downArrow,
      let key = NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: event.modifierFlags,
        timestamp: event.timestamp, windowNumber: window.windowNumber, context: nil,
        characters: event.characters ?? "",
        charactersIgnoringModifiers: event.charactersIgnoringModifiers ?? "",
        isARepeat: event.isARepeat, keyCode: event.keyCode)
    else { return false }
    window.sendEvent(key)
    return true
  }
}
```

While the panel is open it has the keys. `previewPanel(_:handle:)` makes a new event with the app window's number for each Up and Down, because the event it gets belongs to the panel. Space and Escape close the panel without a call to the delegate, and the list still has the focus.

On macOS, `preview` answers as soon as the panel is open. On iOS it answers when the person closes the preview.

For iOS, add [`modules/preview/ios/Preview.swift`](ios.md#preview-a-document).

## Export several files

A module can ask for one folder and write several files into it. It returns an outcome for each file, so a name that is taken stops only that file.

```json app.json
{
  "app": { "id": "org.example.decks", "name": "Decks" },
  "packages": ["local/export"]
}
```

```text modules/export/module.contract
type Output = { name: string, text: string }
type ExportResult = { cancelled: bool, outcomes: string[] }

module:
  present exportFiles(files: Output[]) -> ExportResult
```

The outcomes are in the order of `files`. Each is `written`, `exists` or `failed`. Here the decks that were written leave the selection, and the others stay for another try in another folder. Cancelling keeps the whole selection.

```contract app.contract
use ExportResult, Output, exportFiles from "local/export"

type Deck = { id: string, text: string, note: string }

component App:
  state decks: Deck[] = [
    Deck(id="Spanish", text="hola\thello\n", note=""),
    Deck(id="Japanese", text="猫\tcat\n", note=""),
    Deck(id="Welsh", text="bore da\tgood morning\n", note=""),
  ]
  state selected: string[] = []
  state sent: string[] = []
  mutation result as shape ExportResult then finish
  action choose(id: string, checked: bool):
    selected = checked ? selected.append(id) : selected.filter(one => one != id)
  action save:
    let chosen = decks.filter(deck => selected.includes(deck.id))
    sent = chosen.map(deck => deck.id)
    send result = exportFiles(files=chosen.map(deck => Output(name=`${deck.id}.tsv`, text=deck.text)))
  action finish(done: ExportResult):
    if !done.cancelled:
      let outcomes = done.outcomes
      decks = decks.map(deck => sent.includes(deck.id) ? deck with { note: outcomes.at(sent.indexOf(deck.id)) ?? "" } : deck)
      selected = sent.filter(id => outcomes.at(sent.indexOf(id)) != some("written"))
  view:
    column padding=24 gap=12:
      for deck in decks key=deck.id:
        row gap=8:
          input type="checkbox" checked=selected.includes(deck.id) change=choose(deck.id) disabled=pending(result) aria-label=deck.id testId=deck.id
          text deck.id
          text deck.note testId=`${deck.id} note`
      button "Export" press=save disabled=(selected.isEmpty() || pending(result)) testId="export"
      if failed(result):
        text "Export failed. Try again." role="alert"
```

An empty new file claims the name, so a file that is already there stays as it is, also when another app adds it at that moment. The text then replaces the empty file in one step.

```swift modules/export/macos/Export.swift
import AppKit
import ExactAppModules
import ExactModules

final class ExportModule: ExactModule {
  func exportFiles(
    context: CallContext, args: LocalExport_ExportFilesArgs
  ) async throws -> ExportResult {
    let files = args.files
    let names = files.map(\.name)
    guard !files.isEmpty,
      names.allSatisfy({ !$0.isEmpty && !$0.hasPrefix(".") && !$0.contains("/") })
    else {
      throw ModuleCallError.invalidArgument(field: "files", detail: "Pass plain file names.")
    }
    let folder: URL? = try await self.context.present(context) { window, reply in
      let panel = NSOpenPanel()
      panel.canChooseFiles = false
      panel.canChooseDirectories = true
      panel.canCreateDirectories = true
      panel.message = "Choose a folder for \(files.count) files."
      panel.prompt = "Export"
      panel.beginSheetModal(for: window) { response in
        _ = reply.send(response == .OK ? panel.url : nil)
      }
      return { panel.cancel(nil) }
    }
    guard let folder else { return ExportResult(cancelled: true, outcomes: []) }
    let outcomes = await Task.detached {
      files.map { Self.write($0.text, to: folder.appending(path: $0.name)) }
    }.value
    return ExportResult(cancelled: false, outcomes: outcomes)
  }

  private nonisolated static func write(_ text: String, to file: URL) -> String {
    do {
      try Data().write(to: file, options: .withoutOverwriting)
    } catch CocoaError.fileWriteFileExists {
      return "exists"
    } catch {
      return "failed"
    }
    do {
      try Data(text.utf8).write(to: file, options: .atomic)
      return "written"
    } catch {
      try? FileManager.default.removeItem(at: file)
      return "failed"
    }
  }
}
```

## Save a package from a Swift document writer

A Swift module can give its window an [`NSDocument`](https://developer.apple.com/documentation/appkit/nsdocument) that saves a folder which Finder shows as one file. The page edits the text and Swift owns the media files. AppKit supplies Save, Save As, autosave, the window title and the question on closing an unsaved document. A lesson that has no name yet comes back if the app stops.

Declare the document type in `app.json`. `type` is a reverse-DNS name that your app owns.

```json app.json
{
  "app": { "id": "org.example.lesson", "name": "Lesson" },
  "packages": ["local/lesson"],
  "host": {
    "macos": {
      "document": { "name": "Lesson", "type": "org.example.lesson.document", "extension": "lesson" }
    }
  }
}
```

```text modules/lesson/module.contract
type Reload = { revision: string, text: string }

module:
  stream restored: Reload latest-value
  async open() -> string
  async edit(text: string) -> string
  async addAudio() -> string
```

`openDocument` attaches the document to the window. Call `updateChangeCount(.changeDone)` after each edit so that AppKit knows there is something to save.

```swift modules/lesson/macos/Lesson.swift
import AppKit
import ExactAppModules
import ExactModules

final class LessonModule: ExactModule, ExactDocumentWriter, ExactDocumentReader {
  struct Lesson: Sendable {
    var text = ""
    var audio: [String: URL] = [:]
  }

  private var lesson = Lesson()
  private var document: NSDocument?
  private var changes: AsyncStream<Reload>.Continuation?

  func restored(context: CallContext) -> AsyncStream<Reload> {
    AsyncStream(bufferingPolicy: .bufferingNewest(1)) { changes = $0 }
  }

  func open(context: CallContext, args: LocalLesson_OpenArgs) async throws -> String {
    document = try self.context.openDocument(self)
    return lesson.text
  }

  func edit(context: CallContext, args: LocalLesson_EditArgs) async throws -> String {
    lesson.text = args.text
    document?.updateChangeCount(.changeDone)
    return args.text
  }

  func addAudio(context: CallContext, args: LocalLesson_AddAudioArgs) async throws -> String {
    let panel = NSOpenPanel()
    panel.allowedContentTypes = [.audio]
    guard await panel.begin() == .OK, let url = panel.url else { return "" }
    let name = "\(UUID().uuidString).\(url.pathExtension)"
    lesson.audio[name] = url
    document?.updateChangeCount(.changeDone)
    return url.lastPathComponent
  }

  func read(from package: URL) throws {
    var saved = Lesson()
    saved.text = try String(contentsOf: package.appending(path: "text.txt"), encoding: .utf8)
    for file in try FileManager.default.contentsOfDirectory(
      at: package.appending(path: "media"), includingPropertiesForKeys: nil)
    {
      saved.audio[file.lastPathComponent] = file
    }
    lesson = saved
    changes?.yield(Reload(revision: UUID().uuidString, text: lesson.text))
  }

  func snapshot() throws -> Lesson { lesson }

  nonisolated func write(_ lesson: Lesson, to package: ExactDocumentPackage) async throws {
    let files = FileManager.default
    try files.createDirectory(
      at: package.url.appending(path: "media"), withIntermediateDirectories: true)
    for (name, source) in lesson.audio where try !package.keep("media/\(name)") {
      try files.copyItem(at: source, to: package.url.appending(path: "media/\(name)"))
    }
    try Data(lesson.text.utf8).write(to: package.url.appending(path: "text.txt"))
  }
}
```

```contract app.contract
use open, edit, addAudio, Reload, restored from "local/lesson"

component App:
  state body = ""
  resource reload = restored() as shape Reload
  task reflect key=reload.revision:
    change(restore)
  action restore:
    body = reload.text
  mutation opened as shape string then show
  mutation edited as shape string
  mutation added as shape string
  task start mount:
    after(1, load)
  action load:
    send opened = open()
  action show:
    match opened:
      some(text):
        body = text
      none:
        body = ""
  action type(text: string):
    body = text
    send edited = edit(text=text)
  action attach:
    send added = addAudio()
  view:
    column gap=8:
      textarea value=body input=type aria-label="Text" width="20rem" height="8rem"
      button "Add audio" press=attach
      if failed(opened) || failed(edited) || failed(added):
        text "Something went wrong"
```

For each save, autosaves included, Exact first commits the field being edited and waits for the window's Swift calls to finish. It then calls `snapshot()` on the main actor and `write` away from it, so you can keep typing during a slow save. An edit made after the snapshot leaves the document unsaved until the next save. Saves run one at a time, and a save that waited for another covers every edit made before it starts.

- Write every file into `package.url`. The new package replaces the saved one after `write` returns. If `write` throws, the saved package stays as it was and AppKit shows the error.
- `package.keep(path)` brings over a file that has not changed. `path` is relative to the package. A save in place reuses the stored file without rewriting its bytes, so never modify a file after keeping it. Save As makes a copy. `keep` returns `false` if the saved package lacks the file. It throws for a folder, for an absolute path or one with `..`, and for a symbolic link that leads out of the package.
- `write` must not wait for the main actor, because AppKit can block it until a save ends.
- Keep the source of each new media file until a save has written it.

To show a package that is already saved, pass its location: `openDocument(self, at: url)` calls `read(from:)` with it if the module has one. Calling `openDocument` again replaces the window's document. It throws while the current one has unsaved edits or is saving.

Closing the window of an unsaved document or quitting asks whether to save it. If an edit takes more than two seconds to reach Swift, the window stays open.

AppKit also autosaves a document that was never saved, media included, to a draft in its Autosave Information folder. If the app stops, the next launch gives the draft to `read(from:)` when `open` calls `openDocument(self)`, and the document is again unsaved and has no name. Saving or discarding it removes the draft. Where macOS is set to keep windows when an app quits, quitting keeps the draft too, and does not ask.

- The files of the document are in `document.fileURL`, or in `document.autosavedContentsFileURL` before the first save. Play a recording from there, because its place changes with the first save.
- Each call of `openDocument(self)` takes one draft, first the one edited last. Others wait for another call or another launch.
- If `read` throws, `openDocument` throws too. That draft stays for the next launch, and another call goes on without it.
- A module that is only an `ExactDocumentWriter` keeps no draft.

With a reader, **File → New** starts a fresh window on the same route with the module’s initial values. **Duplicate** opens the current edits and a separate copy of the media as an unsaved draft. Both commands expect the new window to call `openDocument` on mount. They leave recovered drafts for later. If the writer has the wrong type or the reader throws, the window keeps the request and any copied files until you retry or close it.

**Revert to Saved** asks before calling `read(from:)` with the package on disk. Saves wait while the confirmation sheet is open. AppKit autosaves in place. After an autosave, Revert is disabled until the next edit and cannot restore an earlier manual save. Read into a temporary value so that an error leaves the edits intact. The example sends the new text to the page through `restored`. Each revision has a different ID so that reverting twice to the same text updates the field both times.

For several package types, set `host.macos.document` to an array of those objects. Give each a distinct `type` and `extension`. Pass the matching writer and identifier together, for example `try self.context.openDocument(book, ofType: "org.example.book")`. The window uses that writer for every save. On mount, check `self.context.requestedDocumentType` to choose the same type as the window that requested New or Duplicate. Draft recovery takes the latest draft with that type’s extension.

Opening a package from Finder is not supported.

## Known limits

- Only Macs with Apple silicon. There is no Intel build.
- Keyframe animations play `background-color`, `opacity`, `translate`, `scale`, `transform` lists and rotation about the z axis (`rotate`) with fixed timing choices. A `visibility` track plays on its own or beside `opacity`. `exact check macos` refuses other tracks, such as `color`. [Play a sequence with `keyframes`](../motion.md#play-a-sequence-with-keyframes) has examples and the limits of each host.
- A `:hover` look draws `opacity`, `scale` and a `background-color` that is a literal colour, a `light-dark()` pair or a colour role that your design sets. Other roles pass `exact check macos` but leave the resting background in place. If the app sets `accent-color`, even a design override of `AccentColor` leaves the resting background in place. So do the look's other rows, such as `color`, `border-color`, `box-shadow`, `outline` and the rows of a `#name:` child: they pass the check and change nothing. [Styles](../styles.md#states) has an example and a table of hosts.
- Tab and Shift-Tab show the focused box’s own `:focus-visible` look. It draws the same properties as `:hover`, with the same colour limits. Each focus property overrides its hover value. The look disappears while another window has the keyboard. Moving focus, disabling the box or pressing any mouse button in its window clears the look. A press then shows the control’s `:active` style. AppKit still draws its focus ring unless you turn it off.
- Unsupported `input` types, AppKit roles outside the presented set and non-planar (x/y) rotations are also refused by `exact check macos`.
