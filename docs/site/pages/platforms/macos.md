# Develop and build for macOS

Exact builds a native AppKit app for Macs with Apple silicon. `exact dev macos` runs it while you edit, and `exact build macos` writes an app bundle.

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

The first run can take a few minutes to compile a development host. Exact reuses a compatible host across apps. An app that needs more than that host has, such as `app.ts`, its own Swift or `wakelock`, takes a few minutes once to compile a host of its own. After that, edits to Contract or `app.ts` take seconds. Run `exact why macos/publication` in the app directory to see what the last build reused.

The app opens in its own window and relaunches after each saved change. The keys from [Run the app](../start.md#run-the-app) work here too. Press `w` to serve the web build or `i` to add the iOS Simulator.

The development copy keeps its data where the built app does, in `$HOME/Library/Application Support/<app.id>`.

## Window and system version

In `app.json`, set `width` and `height` under `host.macos.window` to choose the main window's opening content size in points. The main window and windows opened by name share `minWidth` and `minHeight`. In this example, each window leaves at least 320 by 420 points for content below the title bar.

Buttons in a page's `header` go in the window's toolbar. If the first of them appears after the page has opened, the window keeps its size and the content gets shorter by the height of the toolbar. To keep the content still, show the buttons from the start and disable them until they apply.

Set the oldest macOS the app supports in `host.macos.minimumOS`. The default is macOS 14.0.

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

### What a relaunch opens

A relaunch opens the main window and no other. It does so whether or not **Close windows when quitting an application** is on in System Settings.

- A window opened with `openWindow` or `window="new"` does not return, and its place is not saved.
- A [named window](../windows.md#window-size-and-relaunch), such as Settings, does not return by itself. When the app opens it again, it has its last position and size.
- The main window opens centered at `width` by `height`. With [`host.macos.workspace`](#lay-out-a-window-with-panes-and-a-table), it has its last position and size.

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

## Lay out a window with panes and a table

Set `host.macos.workspace` in `app.json` for a window that shows a list beside an editor. AppKit then draws the dividers between the panes and saves their widths. The app also gets the menu commands below. Each value is the `testId` of an element in the view:

| Key | Names |
| --- | --- |
| `panes` | Two or more columns side by side, from left to right. |
| `dividers` | One `input type="range"` between each pair of panes. Bind it to the state that sets the width of the pane on its left, in points. |
| `rows` | The `scroll` that holds the list, or a `table` that is the only child of its `scroll`. |
| `documentTitle`, `documentField` | The text fields for the title and the body of the open item. |
| `unsavedIndicator` | Optional. An element that the view shows only while an edit is unsaved. The window then shows that it has changes and asks before it closes. |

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

- **View → Table View** (⌘2) shows the list as a native table. When `rows` names a `scroll`, each control in it that takes a press becomes a row, with its accessible name under Title and its other text under Details. To choose the columns, name a `table` with one `thead` row and give each `th` its own `id`.
- **View → Focus Editor** (⌘3) moves the focus to `documentField`. **View → Reset Pane Widths** restores the widths that the app starts with.
- **File → New Document from Selection** copies the title and the body into a new text document.

Write each `testId` as a literal, and use it once. `exact check macos` names a `testId` that is missing, repeated or on the wrong kind of element.

## Build the app

```sh
exact build macos
```

The build writes an ad hoc signed app bundle, `.exact/build/macos/<name>.app`, which runs on the Mac that built it. Its icon is the largest PNG in `icons` of `app.json`, taking one with the `any` purpose first. macOS 26 and later round the corners of a full square. Earlier versions show the picture as drawn.

To share the app, build a release signed with a Developer ID and notarize it:

```sh
exact build macos --release --profile direct --dmg \
  --sign-identity "Developer ID Application: Example (TEAMID)" \
  --notary-profile example-notary
```

`--release` adds a zip of the debug symbols. `--dmg` also writes a disk image. `--notary-profile` names a profile that `xcrun notarytool store-credentials` saved in your Keychain: the build submits the app to Apple, waits and staples the ticket. `--dmg`, `--sign-identity` and `--notary-profile` need `--release`.

### Include a signed helper

A direct release can carry one command-line tool that your Swift module runs. Put the executable in the app directory. In `app.json`, map it to a file directly under `Helpers/`. Keep ordinary files and directories under `Resources/`.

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

Use `exact build macos --release --profile direct` to test locally. For distribution, add the signing and notarization flags above. Exact signs the helper before the app with the same identity and keeps the app’s entitlements on the app. Development builds, other distribution profiles and `--unsigned` require removing the helper mapping.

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
| `--exact-probe <report.json>` | Writes a report when the script ends: the `texts` in the page, `focused_test_id`, `dialogs_open`, the window size and the script's result. The other flags in this table except `--exact-background` need it. Without it they make the app exit with status 1. |
| `--exact-script '<steps>'` | Runs the [steps](#script-steps) in order. |
| `--exact-snapshot-png <image.png>` | Saves a picture of the page before the report is written, with any open dialog. |
| `--exact-background` | Runs without showing a window. |
| `--exact-exit-after-probe` | Quits after the report is written. |
| `--exact-settings-dir <dir>` | Keeps `persist` state in [a directory you choose](../data.md#isolate-a-packaged-macos-probe). |

If a flag that starts with `--exact-` is misspelled, the app names the nearest one on stderr and exits with status 1. When it cannot write the report or the picture, or runs with `--exact-background` and cannot open its page, it says why on stderr and exits with status 1.

### Wait for a control

If a native view mounts a button after a callback, wait for its `testId` before pressing it. This example gives the `Step` button up to two seconds to appear.

```sh
report=$(mktemp)
.exact/build/macos/Probe.app/Contents/MacOS/Probe \
  --exact-background --exact-probe "$report" --exact-exit-after-probe \
  --exact-script 'press:playtest;wait-for:Step:2000;press:Step'
```

`wait-for:<testId>:<milliseconds>` uses the same lookup as `press` and continues immediately if the target is mounted. A missing target name or invalid deadline puts the step in `script.missed` without waiting.

`script.reasons` has one entry for each step in `script.missed`, in the same order. For example, `wait-for:Step:90000` gives:

```json
[{"step": "wait-for:Step:90000", "reason": "Write wait-for:<testId>:<whole number from 1 to 60000>."}]
```

On timeout, the probe adds the step to `script.missed` and records the target and elapsed time in `script.timeouts`, for example `[{"test_id":"Step","waited_ms":2000}]`. The remaining steps still run. Check the report for the final state. A plain `press` tries once. If the button is mounted but disabled, the probe lists the refused press in `script.missed`. A fixed `wait:250` always waits for the full 250 milliseconds.

The app can exit successfully after missing a step. For this three-step script, check that all three steps ran, none missed and pressing **Step** changed the label to **Resume**.

```sh
REPORT="$report" bun -e '
  const { script, texts } = await Bun.file(Bun.env.REPORT).json();
  if (script.steps !== 3 || script.missed.length || !texts.includes("Resume")) {
    console.error({ script, texts });
    process.exit(1);
  }
'
```

### Script steps

Separate the steps with `;`.

| Step | What it does |
| --- | --- |
| `press:<testId>` | Presses a mounted, enabled button or link once. |
| `bench-press:<testId>:<count>` | Presses it 1 to 5000 times and times each press. |
| `wait:<milliseconds>` | Waits for that long. |
| `wait-for:<testId>:<milliseconds>` | Waits until the element is mounted, for 1 to 60000 milliseconds at most. |
| `type:<testId>:<text>` | Replaces the text of a field that a person can edit. The text cannot contain `;`. |
| `submit:<testId>` | Submits a field, as Enter does. |
| `focus:<testId>`, `blur:<testId>` | Moves the focus to the element, or away from the element that has it. |
| `select:<testId>:<value>`, `range:<testId>:<number>`, `toggle:<testId>` | Changes a menu of options, a slider, or a checkbox or switch. |
| `shortcut:<chord>` | Presses the enabled element whose `aria-keyshortcuts` has the chord, such as `shortcut:Meta+Shift+K`. `cmd` and `command` also mean `Meta`, and case does not matter. While a field is being edited, it keeps its own keys, such as `Meta+Z` and `Meta+A`, and the step is missed. |
| `key:<characters>`, `key:<characters>:<key code>` | Sends a key-down event to the window. |
| `tab` | Moves the focus to the next control. |
| `scroll:<testId>:<points>`, `scroll-settle:<testId>` | Scrolls to an offset, or ends the scroll. |
| `hover:<testId>`, `contextmenu:<testId>` | Moves the pointer to the middle of the element, or opens its context menu there. |
| `request-close:<testId>` | Asks an open `dialog` to close, as Escape does. |
| `resize:<width>:<height>` | Sets the size of the window's content in points. |
| `scheme:<name>` | Uses `light` or `dark`, or follows the system with any other name. |

## Capture and measure a hidden window

A build without `--release` accepts commands on a Unix socket. With `--exact-background` the window stays hidden, so this works while the display sleeps and needs no Screen Recording permission.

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
| `{"op":"snapshot","path":"/abs/out.png"}` | Writes a picture of the window, or of the sheet in front. `images_pending` is `true` if an image was still loading. The command fails while a visible game canvas has no frame at its current size, so send it again. |
| `{"op":"resize","width":800,"height":600}` | Sets the size of the content and returns it. |
| `{"op":"layout","testId":"notes"}` | Returns the frame of each element with that `testId`, from the top left corner of its window or sheet. A search field in the toolbar can have a negative `y`. Leave `testId` out for every element that has one. A scroll view adds `offsetX`, `offsetY`, `contentWidth`, `contentHeight`, `viewportWidth` and `viewportHeight`. |
| `{"op":"scroll","testId":"notes","deltaY":240}` | Scrolls by a distance in points. A positive number shows content further down, or further right in a horizontal list. Use `offset` in place of `deltaY` to go to a position. |
| `{"op":"metrics"}` | Returns the counts and timings that `--exact-probe` writes. |
| `{"op":"trace","action":"start","dir":"/abs/trace","width":720}` | Records a small gray picture now, after each update of the window and after each `scroll`. Without `width`, it is 720 pixels wide. |
| `{"op":"trace","action":"stop"}` | Ends the trace and returns the number of `frames` and of `dropped` updates. |

A trace writes two files. `frames.gray` holds one picture after another, one byte for each pixel and `width` × `height` bytes for each picture. `frames.json` appears when the trace ends, or when the app closes. It has `width`, `height`, `frames`, `dropped`, `startWallMs` in Unix milliseconds and `times`, the milliseconds from there to each picture. The app draws a picture before it goes on and writes it in the background. If four pictures are waiting, or the pictures would take more than a gigabyte, it skips the next one and counts it in `dropped`. Updates that the window shows together make one picture. All pictures show the area that the window had at the start, also after a `resize`. A game canvas is blank in a trace, and a sheet does not show in it.

## Share a Swift store across Mac windows

Open the database once per login. Let the application delegate retain it, and give each window’s [Swift module](../../../@main/modules/AUTHORING.md#choose-the-public-interface) its own observation. Closing a window ends just that observation. Signing out ends all observations before releasing the database.

This example simulates a login in an ordinary Mac app. Exact’s [built-in account collection](../sign-in.md#try-sign-in-on-macos) supports one window. No `app.ts` is needed.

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

In a real app, call `WordStore.signIn()` after successful authentication. On sign-out, call `signOut()` on that store, clear any private state in the UI and close the old account’s windows before the next login. Finishing a stream alone can leave its last value on screen.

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

Import Foundation in that file. On iOS call `Account.signIn(id)` once from the app's sign-in flow before mounting the signed-in screen. A window that closes cancels its own wait in `open()`. Only sign-out cancels the shared task. A migration already inside SQLite can finish, but its cancelled task cannot install the result. Close the account's windows and clear their private state on sign-out.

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

```contract
  mutation archived as shape bool
  action archiveWords:
    send archived = archive()
```

Under `main`, add the button and a place to try text undo.

```contract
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

Cancelling leaves the folder unchanged. A failed write shows an alert. The action receives no path or completion event, so keep the draft available for another attempt.

## Export a prepared file

`exact check macos` refuses the path form of `saveFile` (copy an existing file) and `showSaveFilePicker` (choose a destination). For **Save As**, use the [deck module and Contract button](ios.md#export-a-prepared-file) and implement `exportDeck` in `modules/deck/macos/Deck.swift`.

Use `self.context.present` to [show an `NSSavePanel` as a sheet](https://developer.apple.com/documentation/appkit/nssavepanel/beginsheetmodal%28for%3Acompletionhandler%3A%29) on the active window. Set `nameFieldStringValue` to `args.suggestedName` before presenting the sheet.

A response of `.OK` confirms only the destination. Copy the ZIP to `panel.url` off the main thread and wait for the write to finish before returning `true` and releasing the prepared file.

Return `false` on `.cancel`. If the destination is missing or the write fails, throw an error so Contract sees `failed(copied)`. Keep the prepared ZIP in both cases so the user can retry.

## Save a package from a Swift document writer

A Swift module can give its window an [`NSDocument`](https://developer.apple.com/documentation/appkit/nsdocument) that saves a folder which Finder shows as one file. The page edits the text and Swift owns the media files. AppKit supplies Save, Save As, autosave, the window title and the question on closing an unsaved document.

Name one document type in `app.json`. `type` is a reverse-DNS name that your app owns.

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
module:
  async open() -> string
  async edit(text: string) -> string
  async addAudio() -> string
```

`openDocument` attaches the document to the window. Call `updateChangeCount(.changeDone)` after each edit so that AppKit knows there is something to save.

```swift modules/lesson/macos/Lesson.swift
import AppKit
import ExactAppModules
import ExactModules

final class LessonModule: ExactModule, ExactDocumentWriter {
  struct Lesson: Sendable {
    var text = ""
    var audio: [String: URL] = [:]
  }

  private var lesson = Lesson()
  private var document: NSDocument?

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
use open, edit, addAudio from "local/lesson"

component App:
  state body = ""
  mutation opened as shape string
  mutation edited as shape string
  mutation added as shape string
  task start mount:
    after(1, load)
  action load:
    send opened = open()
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

To show a package that is already saved, read its text and the names of its media files in `open`, then pass its location: `openDocument(self, at: url)`. Calling `openDocument` again replaces the window's document. It throws while the current one has unsaved edits or is saving.

A document that was never saved has no autosaved draft. Closing its window or quitting asks whether to save it. If an edit takes more than two seconds to reach Swift, the window stays open.

An app declares one document type. **File** offers Save and Save As. Opening a package from Finder, **New**, **Duplicate** and **Revert** are not supported.

## Known limits

- Only Macs with Apple silicon. There is no Intel build.
- Keyframe animations support `opacity`, `translate`, `scale` and rotation about the z axis (`rotate`) with fixed timing choices. `exact check macos` refuses other tracks, such as `background-color`.
- `:hover` and `:focus-visible` looks and press feedback (`-exact-press-opacity`, or `:active` with a scale, opacity or background) pass `exact check macos`, but the Mac shows the resting style. [Styles](../styles.md#states) shows how to draw a hover look.
- Unsupported `input` types, AppKit roles outside the presented set and non-planar (x/y) rotations are also refused by `exact check macos`.
