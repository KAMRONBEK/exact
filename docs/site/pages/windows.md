# Open more than one window

An app with routes can open a route in a second window. On a Mac, each message or document can have its own window, and `Command`+`,` can open Settings. When iOS reports that the app lacks support for multiple scenes, the same code opens the route in place.

```contract
routes nav:
  inbox "/" Inbox:
    message "/message/:id" window=reuse Message
    settings "/settings" window=single Settings
  notfound render=build

component App:
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=`${top(nav).id}` navigate=follow width="100%" height="100%":
      outlet

component Inbox:
  action openMessage:
    openWindow(path("message", "1"))
  view:
    column position="absolute" inset=0:
      header padding="8px 16px":
        text "Inbox" role="heading" aria-level=1
      button "Open message" press=openMessage testId="open"
      link "Settings" href=path("settings") aria-keyshortcuts="Meta+," testId="open-settings"

component Message(id: string):
  view:
    column position="absolute" inset=0:
      header padding="8px 16px":
        text `Message ${id}` role="heading" aria-level=2

component Settings:
  view:
    column position="absolute" inset=0:
      header padding="8px 16px":
        text "Settings" role="heading" aria-level=2
```

This app passes `exact check` on the web, iOS, macOS, Android, Linux and Windows.

## Ways to open one

| Written as | Use it for |
| --- | --- |
| `openWindow(location)` in an action | A button or a shortcut. It works on the web, iOS, macOS, Android, Linux and Windows. |
| `link href=... target="_blank"` or `window="new"` | A link that always opens another window. On iOS, `window="new"` opens in place. |
| `link href=... window="reuse"` | A link that brings back the window of that page, or opens one. On iOS it opens in place. |
| `link href=... window="tab" aria-keyshortcuts="Meta+T"` | On macOS, opens a native tab in the window that issued the command. The tab keeps its history when detached. |
| `link href=... window="separate" aria-keyshortcuts="Meta+N"` | On macOS, opens a separate window even when the user prefers tabs. On other hosts use `window="new"`. |
| `link href=... target="compose"` | One window with a name of its own, on the Mac |

In a shared app, put links with `window="tab"` or `window="separate"` under `if page.platform == "macos":` where `page` reads `exactPage()`. In a Mac app with an [account collection](#share-an-account-between-windows), use `target="_blank"` instead.

### Open a window from a link on Linux and Windows

Run this app with `exact dev linux` or `exact dev windows` and press each link in the first window:

```contract
routes nav:
  list "/" List
  note "/notes/:id" Note

component App:
  view:
    main:
      outlet

component List:
  view:
    column gap=12 padding=24:
      link "Note 1" href=path("note", "1")
      link "Note 1 in its window" href=path("note", "1") window="reuse"
      link "Note 2 in a new window" href=path("note", "2") window="new"
      link "Help" href="https://example.com/help" target="_blank"

component Note(id: string):
  state words = ""
  action edit(value: string):
    words = value
  action done:
    close()
  view:
    column gap=12 padding=24:
      h1 `Note ${id}`
      input value=words input=edit aria-label=`Words of note ${id}`
      button "Done" press=done
```

- **Note 1** opens in the same window. Hold Control or press the middle button, and it opens in a new one.
- **Note 1 in its window** opens a window the first time and brings it forward the next time, with the words still in it. After you close that window, the link opens a new one.
- **Note 2 in a new window** opens another window each time.
- **Help** opens the person's browser, and the app stays where it is. Linux opens only `https://` addresses this way, and Windows also `http://`.

Control and the middle button open a window only in an app that opens windows itself, with `openWindow` or with one of these links. In any other app, Control changes nothing and the middle button does nothing. A link with `press` runs its action also while Control is held. A middle click opens its page and does not run the action.

`window="auto"` follows the [route's line](#which-window-comes-forward). Both hosts refuse a `target` other than `_blank`, and `window` on a link to another site. Linux refuses links that open another window in an app with [an account or a collection with a route guard](#share-state-between-windows).

[Recipe: a second window](../../@main/contract/reference/docs/recipes/second-window.md) builds a compose window with `target`, and shows which state its two windows share.

## Which window comes forward

`window=` on a route's line decides what a second `openWindow` of that route does:

| Value | A second `openWindow` |
| --- | --- |
| `current` or `new` | Opens another window. `current` is the default. |
| `reuse` | Matches the route, path parameters and any query parameters marked `identity`. Message 1 and message 2 get one window each. |
| `single` | Brings back the route's one window, whatever its parameters. |

`openWindow(location, reuse=true)` and `reuse=false` override the route's line for one call.

On Linux and Windows, if the window that should come back is already closing, the page opens in a new one.

## What each host does

| Host | `openWindow(location)` | `close()` |
| --- | --- | --- |
| Web | Opens a browser tab or window. Call it directly from a press, or the browser may block it. | Refused by `exact check web` |
| macOS | Opens a window | Closes the window, as its close button does |
| iPad and iPhone | Requests a scene when UIKit reports multi-scene support in [the standalone app](platforms/ios.md#build-the-app). Otherwise opens in place. | Closes a scene when another is open |
| Android | Opens a second task | Ends the task |
| Linux | Opens a window | Closes the window |
| Windows | Opens a window | Closes the window |

- On iOS, a link goes to the root's `navigate` action first, so `window="new"` opens in place. Call `openWindow` from a button to get a second scene.
- On an iPad and on macOS, the windows of an app with an account collection [share its rows and its sign-in](#share-an-account-between-windows).
- `close()` closes the window whose action calls it, also from a dialog or a modal page, and in the action that takes an answer. On macOS, a document with unsaved edits stays open while a dialog covers it. `close(id)` closes a dialog and leaves the window open.
- On an iPad and on Android, the app's only window stays open. On macOS, Linux and Windows, the app ends with its last window. On Windows, each window opens where the person last left one in its place, and **Exit** on the app's icon closes them all. On Linux, `exact check` refuses `close()` in a game and in an app with live activities.
- On macOS, `keepRunning` or a status item keeps the app running, and `close()` then hides its first window as `hideWindow()` does.
- On Windows, `keepRunning` or an icon in the notification area keeps the first window, which the close button hides. The close button of any other window closes it. `close()` in the first window ends it and removes its icon, and the other windows stay. `exact check windows` refuses another window in an app whose window [covers every display](platforms/windows.md#cover-every-display).

### Finish work before a window closes

On macOS and Linux, an action on `beforeunload` runs when a person closes the window. On macOS it also runs when the app receives a quit request. On Linux it runs when a person chooses Quit from a status item. Call `preventDefault()` to keep the window open. Call `close()` when the work is done, which does not ask again:

```contract
component App:
  state leaving = false
  action before:
    leaving = true
    preventDefault()
  action discard:
    close()
  view:
    column beforeunload=before:
      if leaving:
        button "Close without saving" press=discard
```

On the web, macOS and Linux, a root component can ask whether any mounted editor has a pending save. Declare the Boolean under `collect:` and read it in the action bound to `beforeunload`. Each editor reports a Boolean expression of its own state, props or mutation status. Read layout in an action and save the result in state before reporting it.

```contract
source save() -> bool:
  url "https://example.org/save"
  method "POST"

component App:
  collect:
    saving: bool = any
  action before:
    if saving:
      preventDefault()
  view:
    column beforeunload=before:
      Editor()

component Editor:
  mutation saved as shape bool
  report:
    saving = pending(saved)
  action commit:
    send saved = save()
  view:
    button "Save" press=commit
```

Only the action bound to `beforeunload` can read `saving`. To use it in a helper, pass it as an argument, as in `check(saving)`. Calling the same action from a button reads the default, false. `exact check windows` refuses `beforeunload`. A custom Windows host can support it by enabling the [`before-unload` feature](https://github.com/expo/exact/blob/main/host/windows/README.md#protect-a-draft-on-close) of `exact-windows`.

Put `report:` on the component that owns the list. A component inside a `for` row cannot report directly, except in a navigation's tab panels (outside any inner data loop). For other rows, use `items.some(…)` in the owner's report.

With no reports, `saving` is false. Visits to the same address count separately. A sheet covering an editor or a switch to another tab keeps the editor's report while it stays mounted. Popping the page removes its report as soon as navigation commits. If a write must block Quit after the page is gone, let the app own the write.

On the web, the browser decides whether to show a confirmation prompt. Each browser tab reads only the editors mounted in its own page.

On macOS, each standalone window reads only its own editors' reports, even when you open the same route twice with `openWindow("/", reuse=false)`. Close asks just that window. Quit reviews the windows open when Quit begins, including hidden windows. A window opened while another window is deciding gets no review on that attempt. If the app uses `cancelClose()`, a veto pauses Quit. Call `close()` to continue to the next window or `cancelClose()` to stop Quit and leave the windows open. While Quit waits for an answer, other windows ignore Close and `close()`. Without `cancelClose()`, the first veto stops Quit.

`exact check macos` refuses the listener in an app with a collection, an account, a `workspace`, an embedded route such as `route-panel`, or `host.macos.document`, or one that calls `restartSession`. The close button and ⌘W ask before hiding a window kept by `keepRunning` or a status item. Calling `hideWindow()` directly skips the question. ⌘Q and Quit from the Dock ask even when the window is hidden. A veto brings the window back.

To answer after a save on macOS, include both `close()` and `cancelClose()` in the app. Call `close()` on success to finish the original close or quit. Call `cancelClose()` when the person stays or the save fails. Every vetoed quit needs an answer, since macOS can be waiting to log out or restart. Without a call to `cancelClose()` in the app, a veto cancels Quit immediately and a later `close()` closes only the window.

- Put the one listener on a root view outside any `if` or `for`. `exact check macos` and `exact check linux` refuse it elsewhere, and `exact check linux` also refuses it in an app with a collection, an account, reminders, live activities, live updates (`updates` with `mode` set to `live`), server regions or a game.
- On Linux, hiding the window to a status item does not ask. If the app keeps a hidden window, the window comes back.
- A sign-out that closes other windows does not ask them.
- On the web, the browser [asks the person itself](../../@main/web/INTERACTIONS.md).

On [iPhone Duo](https://developer.apple.com/videos/play/tech-talks/111464/), the inner display allows new windows and the outer display does not. UIKit can report multi-scene support on both displays. If it declines an `openWindow` request, the app gets no failure notice. To keep the current route when a request fails, run `exact module install scenes` in a standalone iOS app. Mark the destination `window=new` so the build enables multiple scenes.

Use the [two-card example](../../@main/modules/schema/src/local/install/scenes/cards.contract) to offer a choice. Import `SceneState`, `sceneState` and `requestScene` from `"local/scenes"`. In the root component, declare `resource scenes = sceneState() as shape SceneState else empty()`. Show Compare only when `scenes.supportsMultipleWindows` is true.

Call `send request = requestScene(url=path("card"))` with `mutation request as shape bool`. True means the app submitted the request. UIKit can still decline it. If a scene is unavailable or UIKit declines, `scenes.failedURL` holds the requested path. Offer an Open here button that calls `nav = go(nav, path("card"))`. The next submitted request clears the failure and only the latest request can report one.

## Share state between windows

Each window has its own `nav`, state and tasks. The host and the kind of [collection](data.md#read-records) determine which windows share records.

- **Mac.** The main window and any unnamed windows share a local `origin` collection. Use `openWindow` or an internal link with `target="_blank"`. `exact check macos` refuses links that open named windows, such as `target="compose"` or Settings. A collection declared with `from` instead of `origin` runs in one window.
- **Mac or iPad, app with accounts.** The windows [share the account's records](#share-an-account-between-windows).
- **iPad, local collection.** The windows share a local collection, unless the app uses `callEvents`, which shows a collection in one window only.
- **Android.** Activities in the same process share a local `origin` collection. Each window sees its own pending edits. The other windows see them as the store saves them, in the same order.
- **Linux.** The windows [share a local collection](platforms/linux.md#show-a-collection-in-several-windows). An app with an account, or with a collection and a route guard, has one window, and `exact check linux` refuses both `openWindow` and links that open another window in it. Windows also [share the app's reminders](platforms/linux.md#show-reminders-from-several-windows).

[Check which hosts run it](data.md#check-which-hosts-run-it) lists the other limits of a collection and the hosts that refuse one.

To try it on Android, set `app.id` in `app.json` and run `exact build android`. Type a title and choose **New window**. The new window starts with an empty field. Add a book there and return to the first window. The book appears alongside your unfinished draft. You can close either window and keep adding books in the other.

```contract
routes nav:
  library "/" Books
  notfound render=build

type Book = { id: string, title: string }
collection books: Book key id origin:
  order (title)

component App:
  view:
    main width="100%" height="100%":
      outlet

component Books:
  state draft = ""
  action another:
    openWindow("/", reuse=false)
  action typeTitle(v: string):
    draft = v
  action add:
    if draft != "":
      write books.add(Book(title=draft))
      draft = ""
  view:
    column gap=8:
      button "New window" press=another
      input value=draft input=typeTitle aria-label="Title"
      button "Add book" press=add
      list virtualized=true height=384 estimated-item-height=48:
        for b in books:
          row height=48:
            text b.title
```

Changing a root `persist` setting updates the app's other windows. On the web, the app's other open tabs take the change too, unless you [scope the setting to a window](../../@main/web/DATA.md#offline-data-on-the-web). To keep a value in one browser tab across reloads without a `web_settings` entry, declare the root state with [`restore`](data.md#keep-a-value-with-its-window) instead of `persist`. `exact check windows` refuses `restore`.

On the Mac, `exactPage().name` is the window's name: `main` for the first window, the link's `target` for a named one, and empty for the rest. It is empty on iOS. On the web it is the tab's [`window.name`](https://developer.mozilla.org/en-US/docs/Web/API/Window/name), which is empty in a tab that the reader opened.

### Use native modules in several windows

On Linux and Windows, each window of an app with [native modules](../../@main/modules/AUTHORING.md) opens its own copy of each module. A stream sends its values to the window that reads it. When a window closes, only its calls and streams end, and when a module fails in one window, the others go on. The copies share the module's data folder, so two of them can write the same file. Each window also runs its own copy of `app.ts` and opens its own copy of [compiled app code](compiled-app-code.md) and of a Rust data crate.

On Linux and Windows, the windows share one provider of reminders, so each can replace or cancel what another one set. If the provider fails in one window, reminders stop in all of them until the app starts again. On [Linux](platforms/linux.md#show-reminders-from-several-windows), a click goes to the window that the person used last. On [Windows](platforms/windows.md#show-a-reminder), a reminder stays when the window that set it closes. In a built app, a click on it then goes to the window that has been open the longest. Under `exact dev`, that click does nothing if the reminder already showed when its window closed.

Here every window copies its own draft. The comment stays green in each one:

```contract
decoration comment color="#15803d" font-style="italic"
routes nav:
  home "/"

component App:
  state draft = "let x = 1;\n// note"
  derive start = draft.indexOf("//")
  derive marks = TextDecorations(value=draft, spans=start < 0 ? [] : [TextDecorationSpan(name="comment", start=start, end=draft.length)])
  action edit(value: string):
    draft = value
  action copy:
    copyText(draft)
  action another:
    openWindow(path("home"), reuse=false)
  view:
    column gap=12:
      textarea value=draft input=edit decorations=marks font-family="monospace" height=120 aria-label="Source"
      button "Copy" press=copy
      button "New window" press=another
```

Add the grant `clipboard.write` to `app.json`. On Linux, `exact check` refuses `openWindow` in an app with an account, or with a collection and a route guard.

### Share an account between windows

The windows of a Mac or iPad app with an [account collection](sign-in.md#keep-records-per-account) share one sign-in and the account's records. A record that one window saves appears in the others.

In a macOS or iOS app with `dataActor`, each window keeps its own TypeScript module state. To [follow a chat reply](typescript.md#read-a-reply-as-it-arrives), put the `answer(question)` resource on the conversation page. Two windows can ask different questions at once. Closing one stops just its reply.

- Two windows can show the same record. Change it with [`set`](data.md#change-records), which changes only the fields that you name. `put` replaces the whole record, so it can undo what another window saved.
- When a person signs out in one window, every window drops the account's records and returns to `/`. The same happens when another account signs in, or when the server ends the login. Text that a window has not saved is lost, and so is a write that has not finished.
- Text that a person is dragging to another app at that moment stays with the drag.
- A root `persist` setting that one window changes reaches the others, which keep their place and their unsaved text. While an account is signed in, the setting [is saved for that account](data.md#save-a-small-value), so it returns after a relaunch and when that account signs in again. While nobody is signed in, it starts from its declared value at each launch and each sign-out.
- When its last window closes, the app waits for its writes to finish, for up to three seconds.
- On an iPad, `openWindow(location, reuse=true)` brings back the window that shows that location.
- On an iPad, a window that iPadOS closed in the background or restores after a restart opens at `/`. With [`restore` state](data.md#keep-a-value-with-its-window), it returns to its screen and restored values if the same account is still signed in.
- On macOS, use `openWindow(path("note", id), reuse=false)` in a button action or an internal link such as `link href="/notes/42" target="_blank"` with text inside it. Give every link a fixed internal path and `target="_blank"`, and leave off `press`. The Mac checker refuses `close()` in an account app and `exactPage().name` in one that opens windows.

### Let one window do the shared work

A `task` runs in every window. If it acts on a `persist` state, such as text that is still to be sent, each window does the same work, and an older text can reach the server after a newer one. No check reports this. Let the windows agree on one of them, the `keeper`:

```contract
type Reply = {
  ok: bool,
}

source saveNote(text: string) -> Reply:
  url "https://notes.example/note"
  method "PATCH"
  body json
  timeout 10000

component App:
  state text = "" persist
  state unsent = false persist
  state keeper = 0 persist
  state keeperUntil = 0 persist
  state me = 0
  state sending = ""
  resource time = exactTime()
  mutation saved as shape Reply then confirm
  derive keeps = me != 0 && keeper == me
  task turn when unsent:
    every(1000, takeTurn)
  task outbox when unsent && keeps && !pending(saved):
    every(1000, post)
  action edit(value: string):
    text = value
    unsent = true
  action takeTurn:
    let t = time.epochAtZero + performanceNow()
    if keeps:
      keeperUntil = t + 5000
    elif t > keeperUntil:
      me = t + time.seed
      keeper = t + time.seed
      keeperUntil = t + 5000
  action post:
    sending = text
    send saved = saveNote(text)
  action confirm:
    if text == sending:
      unsent = false
  view:
    column gap=8 padding=16:
      textarea value=text input=edit aria-label="Note"
      text (unsent ? "Not sent yet" : "Saved")
```

- While there is something to send, every window runs `takeTurn` each second. The keeper extends its turn by five seconds. If the keeper closes, its turn runs out and another window takes over.
- A window that has just become the keeper sends a second later. If two windows take the turn at the same moment, both see by then which of them has it.
- `me` names the window. It needs `time.seed` because two windows can ask at the same instant. The seed is a random number that is new in each window.
- `confirm` clears `unsent` only if the text is still the one that was sent.

A change reaches the other windows at once. On Linux, this app needs [presenters with the `wall-clock` feature](platforms/linux.md#install-the-tools). Linux refuses `exactTime()` in an app with `app.ts` or native modules and no collection.

A request that was slow or lost can still arrive late, for example when the keeper closes while it sends. If that matters, send a number that grows with each edit and let the server ignore a lower one. [Send text as a person types](data.md#send-text-as-a-person-types) covers several texts, failures and closed screens. To combine the two, add `keeps` to the conditions of its tasks.

## The Settings window on a Mac

A link with `aria-keyshortcuts="Meta+,"` becomes the **Settings** item in the app's menu. It opens a window that cannot be minimized or zoomed. [Recipe: a Settings window](../../@main/contract/reference/docs/recipes/settings-window.md) adds panes with icons to it.

## Show the window full screen

On the web and in a Mac, Linux or Windows app, `requestFullscreen()` shows the page or the window full screen, and `exitFullscreen()` takes it back. This button and the F key do both. A browser hears the key once `app.json` has [`"web_shortcuts": {}`](interactions.md#keyboard):

```contract
type Window = { fullscreen: bool }

component App:
  resource view = exactViewport() as shape Window
  action toggle:
    if view.fullscreen:
      exitFullscreen()
    else:
      requestFullscreen()
  view:
    button (view.fullscreen ? "Leave full screen" : "Full screen") aria-keyshortcuts="F" press=toggle
```

`fullscreen` changes once the system has made the change, and also when the person presses Escape in a browser, on Linux or on Windows, or uses the green button on a Mac. If the request is refused, it stays `false`.

- **Web:** call `requestFullscreen()` directly from a press or a key. A browser refuses it a few seconds after the last press, so do not wait for a timer or a reply. While one [element](migrate.md#keep-custom-video-controls-in-full-screen-on-the-web) has the screen, `fullscreen` is `true` as well. It stays `false` when the person puts the browser itself in full screen. Safari on iPhone refuses the request for a page.
- **macOS:** the window moves to its own Space. A hidden or minimized window and Settings stay as they are.
- **Windows:** the window covers its display without its frame and its menu bar. The app does not hear the Escape that leaves full screen. A window that closes in full screen opens at its earlier size and place. A hidden or minimized window stays as it is, and so does one that [covers every display](platforms/windows.md#cover-every-display).
- **Linux:** the window covers its display without its title bar and its menu bar, whose shortcuts still work. The app does not hear the Escape that leaves full screen. `fullscreen` is also `true` when the person or the desktop made the window full screen, and Escape then goes to the app. An app with a collection or an account can use both commands and read `exactViewport()`. An app with native modules, local reminders or [`copyText()`](../../@main/modules/BUILTINS.md#copy-text) can too, if it has no `app.ts`. An app with `app.ts` and no collection can use both commands, but cannot read `exactViewport()`. Give each command its own button there. A game, an app with live activities and an app with live signed updates have neither command.
- **iOS and Android:** `exact check` refuses both commands. The app already fills the screen.

## Move a small window by its empty space

A Mac window moves by its title bar. In a small one, such as a player whose [title is hidden](../../@main/contract/reference/APP-JSON.md#macos-window-appearance), `app-region="drag"` on a box lets a person move it by the empty space in that box too:

```contract
component Player:
  state playing = false
  state volume = 40
  action toggle:
    playing = !playing
  view:
    column app-region="drag" width="100%" height="100%" padding=16 gap=8:
      text "Episode 12"
      button (playing ? "Pause" : "Play") press=toggle
      input type="range" min=0 max=100 bind=volume aria-label="Volume"
      text "The first train leaves at dawn." user-select="text"
```

- Give it to the root of one route, and only the windows of that route move this way.
- A control, a field, selectable text and a scroll bar inside keep their own drag. So does a box that can take the focus or that listens for a pointer, a swipe or a double-click. Other text moves the window.
- `app-region="no-drag"` on a box inside takes that box out, such as the space between small buttons.
- A click on the strip still fires `press`, and a double-click fires `dblclick`. In the title bar, a double-click keeps the system action. Put `app-region="no-drag"` on a button to keep clicks inside the strip.
- The value can change with state, such as `app-region=(locked ? "no-drag" : "drag")`.
- `app-region` is a CSS property. On the web it works in an installed app that [covers its title bar](../../@main/contract/reference/APP-JSON.md) and does nothing in a tab. There the browser also takes a drag over selectable text, so put `app-region="no-drag"` on a box around it. iOS and Android ignore it. `exact check` refuses it for Linux and Windows.

## Window size and relaunch

Use `resize` to reflow a page as its size changes. To wait until the reader lets go of the window edge before regenerating thumbnails, run `exact module install window-resize` in the app directory. It works in standalone macOS and iPadOS apps. Set `host.ios.minimumOS` to `"26.0"` or later in `app.json`.

Read `windowResize()` in the root component. The stream starts with the state of this window. `active` stays true through a pause. `completed` counts the releases since this read began, even if the last size arrived earlier. A keyboard, a rotation or a switch between displays alone leaves both fields unchanged.

```contract
use WindowResize, windowResize from "local/window-resize"

component Reader:
  resource drag = windowResize() as shape WindowResize else empty()
  state thumbnails = 0
  task redraw when drag.completed > 0 key=drag.completed:
    change(regenerate)
  action regenerate:
    thumbnails = thumbnails + 1
  view:
    column:
      text (drag.active ? "Resizing" : "Ready") testId="status"
      text `Thumbnail updates: ${thumbnails}`
```

Set the first Mac window's size with [`host.macos.window`](platforms/macos.md#window-and-system-version) in `app.json`. Its default content size is 900 by 640 points and its default minimum is 320 by 240. A new window normally starts at the size of the window that opened it.

For **Window → Zoom**, set [`idealWidth` and `idealHeight`](../../@main/contract/reference/APP-JSON.md#macos-window-size) together. Zoom fits that content size on the current display. Choose Zoom again to return to the previous size and position. You can still resize the window beyond its ideal size.

Named windows inherit the main window’s ideal size unless you override it in `named`. Unnamed windows use the system default. Settings disables Zoom, so omit both ideal dimensions from `named.settings`.

To give Settings its own content size, add this object under `host.macos.window` and open it with `link href="/settings" target="settings"`.

```json
{
  "named": {
    "settings": { "width": 540, "height": 560, "minWidth": 540, "minHeight": 520 }
  }
}
```

Set the main window's dimensions directly on `host.macos.window`. Each entry in `named` inherits any opening and minimum dimensions you omit. Exact refuses `named.main`. The minimum must fit the opening size and any ideal size after inheritance. Opening a live window keeps its current size. A saved frame takes precedence over the opening size, subject to the minimum.

A Mac app normally relaunches with one window. In a standalone app with [`restore` state](data.md#keep-a-value-with-its-window), macOS can [reopen the main window and any unnamed windows](platforms/macos.md#what-a-relaunch-opens) that were open when the app quit. Even when the windows share a local `collection`, each returns to its own route with its own restored values. With [Exact's sign-in](sign-in.md#keep-records-per-account), each window gets its restored values back only if the same account is still signed in.

When you open a named window again, such as `target="compose"` or Settings, it returns to its [saved position and size](../../@main/contract/reference/APP-JSON.md#macos-window-size), even after a relaunch. Closing a named window as a tab preserves its last separate frame. Settings remembers the last pane only until the app quits.

With [`host.macos.workspace`](platforms/macos.md#lay-out-a-window-with-panes-and-a-table), the main window and each named window also remember their own divider positions and table columns. For example, `link href="/library" target="reading"` opens a window whose pane widths are saved separately from the main window's. Shrinking the window leaves its preferred widths intact. An unnamed window starts with the main window’s pane widths and table visibility. It uses the default table columns and saves no changes.

A [route split](navigation.md#show-a-list-beside-its-detail) keeps its width only while the window is open.

An iPad restores the screen each scene was showing. An app with an [account collection](#share-an-account-between-windows) does this only with `restore` state and only if the same account is still signed in.

`exact test` does not open windows: a test that reaches `openWindow` stops with `verify.incomplete`. Test the route on its own, and open the window by hand.
