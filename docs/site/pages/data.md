# Keep data on the device

An app can keep two kinds of data on the device: a small value, such as a setting or a draft, and a collection of records that the app adds, changes and removes. Each kind runs on a different set of hosts today.

| Data | Declare it with | Web | iOS | Android | macOS | Linux | Windows |
| --- | --- | --- | --- | --- | --- | --- | --- |
| A small value | `state name = value persist` | Saved | Saved | Saved | Saved | Saved | Saved |
| A value of one window | `state name = value restore` | Kept for the tab | Restored with the scene in standalone apps | Kept for the window, also when Android ends the app in the background | Restored with the main window and unnamed windows in standalone apps | Until the window closes | Refused |
| Records | `collection` and `write` | Refused | Saved in standalone apps | Saved | Saved | Saved | Refused |

"Refused" means that `exact check <host>` stops at the declaration.

This page covers the data. For a web app that also opens without a connection, add `"host": {"web": {"offline": true}}` to `app.json` and see [what it stores and needs](../../@main/web/REFERENCE.md#open-without-a-connection).

Data from elsewhere has its own guides:

- A server's answers: [Data on the web](../../@main/web/DATA.md) declares a `source` and reads it with a `resource`.
- If a read fails in one row of a list, [ask a second source for that key](contract.md#show-another-source-until-the-first-answer) with `else second(row.id)`.
- A calculation in TypeScript: [Write app logic in TypeScript](typescript.md).
- Native or WebAssembly app logic without a JS engine: [Compiled app code](compiled-app-code.md) (`app.rs`, `app.c`, `app.swift`, `app.kt`, and more).
- Records that belong to a signed-in account: [Sign-in and secrets](sign-in.md).

## Save a small value

`persist` on a state of the root component keeps its value between launches. The host reads the value when the app starts and saves it after each action that changes it.

```contract
component Settings:
  state units = "metric" persist
  state recent: string[] = [] persist
  action choose(u: string):
    units = u
  view:
    column gap=8:
      text `Units: ${units}`
      button "Metric" press=choose("metric")
      button "Imperial" press=choose("imperial")
```

- A persisted state holds a number, a string, a bool, a record, or an option or list of those, as in `state games: Game[50] = [] persist`. A record's fields follow the same rule.
- A saved value has a size limit: 64 KiB on the web, or 16 KiB for a state listed in `web_settings.slots`, and 256 KiB on every other host. Windows counts the binary value. Other hosts count JSON. A value over the limit is not saved. The last saved value stays, and the next launch reads that one. A test that uses `reload` names the state in its output. Give a list a maximum, limit the text that a person can type, and keep anything longer in [a collection](#keep-records-in-a-collection). `exact check` warns about a persisted list of records that has no maximum, or whose maximum is too long with 32 characters in each text (`lower-saved-size`). It cannot know how long a text gets, so count the characters where a person adds a record, as in `derive used = sum(notes.map(n => n.text.length + 50))`, where 50 stands for the record's other fields, and refuse more with a message on the screen. Up to 30,000 characters counted this way fit on every host without `web_settings.slots`, also when each of them needs an escape.
- On Windows a string takes five bytes plus its UTF-8 text, so at most 262,139 bytes of text fit. Quotes need no escaping. A record also stores the names and types of its fields. To test an edit against the Windows limit, run `exact test --target windows` with a `reload` after the edit. The `stored` step still checks the initial value against the 256 KiB JSON limit.
- Saved records read fields by name, also inside lists and options. Reordered fields keep their values. Removed fields are ignored. A new field takes its declared default, or `none` for an option, or `[]` for a list. The first field default needs a new build on iOS and the Mac.
- A missing required field, a changed kind, a string outside its enum, or a list over its maximum starts the whole state from its declared value.
- `exact push` checks shared saved records on iOS, Android, the Mac and signed Linux packages. It refuses a changed state that either release cannot read. The web has no publishing check. Use a new state name for an intentional reset. Older installed native readers still need an identical record shape; bootstrap facts cannot identify them.
- A plain choice, whose whole state is a string enum, may gain a case. It may not lose a case. After a rollback, a person who chose the new case gets the older release's declared value. Choices inside records keep the stricter rule above.
- The app gets no signal when a value is not saved or not read, and goes on with the value it has, so the person sees the loss only at the next launch. The browser's console or the device's log names the state and the reason, never the value. That is also so in a released app, except that a packaged Windows app shows a message the first time. `exact test` prints the line, and the test fails only if it uses `reload`. A browser can refuse because its storage is full, or blocked by a setting or a private window. iOS, macOS and Android write to disk after the action, and the system logs a write that fails: iOS and macOS name the state under `cfprefsd`, and Android names only the file, `exact.state.xml`, under `SharedPreferencesImpl`. Android writes about a tenth of a second after the action and [finishes the write](https://developer.android.com/reference/android/content/SharedPreferences.Editor) when the person leaves the app, so only a process that ends while the app is on the screen, as after a crash or `adb shell am force-stop`, can lose the last change. If the action also sends a `POST` or another write, Android holds the request back until the values are on disk. So an action can send a draft and clear it, and the old draft does not return after the server has it. Such an end can still stop the request or its answer. To send again without a double, [keep the text with an id until the reply](#send-text-as-a-person-types).
- A string can have a fixed set of values, as in `state level: enum<"low", "high"> = "low" persist`. A declared type such as `enum Level = Low | High` gets `type-persist-type`, also inside a record. Save the selected case as a string.
- Only the root component's state can be persisted. A child component's state is refused with `type-persist-child`.
- Use `forget units` in an action to remove the saved choice and evaluate the declared value again. Other open tabs and windows of the app follow. Until the person chooses again, each launch uses the default that version of the app declares. Assigning `units = "metric"` instead saves that choice even if the default changes.
- A design's dial that a person can change takes the same word, as in `hue: number = 295  in 0..360  step=1  runtime persist`. See [Let a person change a dial](forma.md#let-a-person-change-a-dial).
- A persisted value stays for whoever uses the app next, unless the app saves it for each account. An iOS or macOS app with [a collection for each signed-in account](sign-in.md#keep-records-per-account) does so, and so does a web page without routes that uses [Exact's sign-in](sign-in.md#sign-in-on-the-web). For what a person typed in any other app, [write the owner into the record](forms.md#keep-a-form-after-the-app-closes).
- The web keeps each value in the browser's `localStorage` under `app.id`, and a new publication still reads it. [Offline data on the web](../../@main/web/DATA.md#offline-data-on-the-web) covers how to import or share a value.
- iOS and macOS keep each value in the app's preferences, named after `app.id` in `app.json`; without an `app.id`, values are not saved or loaded, and `exact check macos` warns about it. Android keeps each value in the app's private `SharedPreferences` (`exact.state`). Linux keeps each value in a file in the `settings` folder of [the app's data directory](platforms/linux.md#run-and-build-the-app), which `exact dev linux` keeps apart from the built app's. `exact check linux` refuses `persist` without an `app.id`, and a persisted state whose name is longer than 250 bytes. While one copy of a Linux app is open, a second copy starts with the saved values but does not save changes. Its window title says so, as it does when the app cannot open its `settings` folder. Windows keeps each value in a file under `%LOCALAPPDATA%\Exact\apps\<app.id>\state` (`dev` under `exact dev windows`), and `exact check windows` refuses `persist` without an `app.id`.
- On iOS and macOS, an app with [a collection for each signed-in account](sign-in.md#keep-records-per-account) saves the values of each account separately. They return when that account signs in again, also after a relaunch. While nobody is signed in, each launch and each sign-out starts from the declared value.
- On Linux, an app with a `collection`, a `canvas` drawer, a game trial or [signed updates](platforms/linux.md#signed-updates) runs, but the value starts from its declared value at each launch.

### Send text as a person types

An editor without a **Save** button must not lose words when the connection drops, the person leaves the screen or the app quits. Keep the unsent text in a persisted state of the root and let a task of the root send it. The state of a screen ends when the person goes back from it, so if its last request then fails, nothing sends the words again. A form with a **Save** button is better off [in its own screen](forms.md), where a reload keeps it.

```contract
type Note = {
  id: string,
  text: string,
}

type Unsent = {
  id: string,
  text: string,
  sent: bool,
}

type Reply = {
  ok: bool,
}

api desk:
  url "https://notes.example"
  source notes() -> Note[50]:
    get "/notes"
  source save(id: string, text: string) -> Reply:
    patch "/note"
    body json
    timeout 10000

routes nav:
  notes "/" Notes:
    note "/note/:id" Editor
  notfound render=build

component App:
  state unsent: Unsent[50] = [] persist
  state sending = Unsent(id="", text="", sent=false)
  resource notes = desk.notes() else empty()
  mutation saved as shape Reply
    refreshes notes
    then markSent
    on failed(e):
      unsent = unsent.filter(u => u.id != sending.id).concat(unsent.filter(u => u.id == sending.id))
  derive next = unsent.find(u => !u.sent) ?? Unsent(id="", text="", sent=true)
  provide:
    notes
    unsent
    edit
  task outbox when !next.sent && !pending(saved) && !failed(saved):
    every(1000, post)
  task again when !next.sent && !pending(saved) && failed(saved):
    every(10000, post)
  task tidy when unsent.some(u => u.sent) && !pending(notes) && !failed(notes):
    after(1, dropSent)
  action edit(id: string, text: string):
    let entry = Unsent(id=id, text=text, sent=false)
    if unsent.some(u => u.id == id):
      unsent = unsent.map(u => u.id == id ? entry : u)
    else:
      unsent = unsent.concat([entry])
  action post:
    sending = next
    send saved = desk.save(next.id, next.text)
  action markSent:
    unsent = unsent.map(u => u.id == sending.id && u.text == sending.text ? Unsent(id=u.id, text=u.text, sent=true) : u)
  action dropSent:
    unsent = unsent.filter(u => !u.sent)
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=`${top(nav).id}` navigate=follow width="100%" height="100%":
      outlet

component Notes:
  inject:
    notes: Note[50]
  view:
    scroll position="absolute" inset=0:
      column padding=16 gap=8:
        text "Notes" role="heading" aria-level=1
        for n in notes key=n.id:
          link n.id href=path("note", n.id)

component Editor(id: string):
  inject:
    notes: Note[50]
    unsent: Unsent[50]
    edit: action(string, string)
  derive draft = unsent.find(u => u.id == id)
  derive loaded = notes.find(n => n.id == id)
  derive shown = match draft { case some(u) => u.text, case none => match loaded { case some(n) => n.text, case none => "" } }
  derive ready = unsent.some(u => u.id == id) || (notes.some(n => n.id == id) && unsent.length < 50)
  action typed(text: string):
    edit(id, text)
  view:
    column position="absolute" inset=0 padding=16 gap=8:
      link "Notes" href=path("notes")
      textarea value=shown input=typed disabled=!ready maxlength=1000 aria-label="Note"
      text (match draft { case some(u) => u.sent ? "Saved" : "Not sent yet", case none => "" })
```

- **While a text waits,** the editor shows it instead of the server's copy, also after a relaunch without a connection.
- **One request at a time.** `outbox` sends the first text that waits, a second after the last reply. More typing meanwhile changes the entry, so `markSent` leaves it unsent and it goes out again.
- **After a failure,** the entry moves to the end of the list, so one text that the server refuses does not hold up the others. `again` waits ten seconds.
- **After a reply,** the entry stays until `notes` has loaded again. Without `sent`, the editor would show the old text for a moment.
- **When the list is full,** the editor of any other note is disabled. Dropping the oldest entry would lose its words.
- **Until `notes` has loaded,** the editor is disabled too, because typing into an empty field would replace a text that the person has not seen.

For a purchase or another write that cannot safely happen twice, [keep the operation until the server settles it](orders.md).

A value over [the size limit](#save-a-small-value) is not saved, and only the host's log says so. The limit is 256 KiB on a device and 65,536 characters in a browser, so 50 entries have room for 1,000 characters each.

Each request holds the whole text, so sending it twice does no harm. Without a `timeout`, a request that never gets an answer would stop the task on the web.

In an app with several windows or tabs, each one would send the same text. [Let one window do it](windows.md#let-one-window-do-the-shared-work). The others show what they last loaded, so refresh `notes` there too when an entry leaves the list.

### Isolate a packaged macOS probe

Pass `--exact-settings-dir <dir>` with `--exact-probe` to keep persisted root state, split widths and sidebar visibility in a directory you control. An empty directory starts each sidebar visible at its declared width. Reuse it to test a relaunch of the same app, then delete it to clear those settings.

```sh
settings=$(mktemp -d)
out/Probe.app/Contents/MacOS/Probe --exact-background --exact-exit-after-probe \
  --exact-probe report.json --exact-settings-dir "$settings"
```

Without the flag, the probe shares the installed app's preferences. A bad directory or failed save stops the probe before it replaces the report. The flag leaves Keychain items and other AppKit preferences alone. For a local collection, choose its store separately with `--exact-origin-dir <dir>`.

## Keep a value with its window

`restore` on a state of the root component keeps its value with one window or browser tab. Use it for a selection or an open sidebar that must not follow the person into another window. A [`reset`](contract.md#move-between-screens) of the router gives every such state its declared value again, so that the next person does not see it. `push`, `back`, `replace` and `go` keep the values.

```contract
component Library:
  state selection = "" restore
  state collapsed = false restore
  action select(id: string):
    selection = id
    collapsed = true
  view:
    column gap=8:
      text `Selected ${selection} / ${collapsed ? "closed" : "open"}`
      button "Select A" press=select("A")
```

If the library uses a local [collection](#keep-records-in-a-collection), pass the row's key to `select`. The window saves the key and the sidebar flag. Read the item from the collection and allow for a row that has since been deleted.

On iOS and Android the stack of screens returns with the window even without `restore`, and an ordinary `state` does not. If a screen reads which item it shows from an ordinary `state`, it returns without the item. [Keep the item in the route](contract.md#keep-the-item-in-the-route), as in `/recipes/:id`, and use `restore` for what has no place in an address.

- **Web.** The browser keeps the value in the tab's `sessionStorage` under `app.id`. A reload or Back from another site shows it in the first frame, and a tab that the browser reopens has it too. A new tab starts with the declared value. A tab that the person duplicates starts with a copy of the values, and the two are separate from then on. Nothing is stored until an action changes the value. A `reset` after that stores the declared value in its place.
- **Android.** The value is saved with the activity's state. It returns when Android recreates the activity or ends the app in the background. Android recreates the activity while the app is on the screen when the display's density changes, as with the “Display size” setting, or on a foldable whose two screens differ in density. The stack of screens returns then, but an ordinary `state` starts from its declared value and a list starts at its top. The value ends when the person closes the activity. An app with [Exact's sign-in](sign-in.md#sign-in-on-android) saves it for the account that is signed in. A recreated activity starts signed out, and the value returns when the same account signs in. The sign-in of another account deletes it, and so does a `reset` before the sign-in.
- **Linux.** The value lasts until the window closes.
- **iOS and iPadOS.** In a standalone app, the value returns when the system restores the scene. Each scene has its own record, even when two windows opened with `target="_blank"`. A launch link takes precedence, even if it opens the first page. A new scene starts with the declared values.
- **macOS.** In a standalone app, AppKit can reopen the main window and every unnamed window, whether opened by a link, an action or an incoming URL. Each gets its own selection and sidebar state, even if the windows reopen in a different order. A link that launches the app takes precedence in the window it opens. Closing a window ends its session. If “Close windows when quitting an application” is on in System Settings, a normal quit leaves no windows to reopen. Named secondary windows start with the declared values.
- **Collections on Apple devices.** On Mac and iPad, windows share the rows of a local collection. When the system returns a window’s saved record, that window recovers its own route and `restore` values. On iPhone a request for another window opens the route in place. A launch link opens its route and skips the saved values. On iOS and iPadOS, a collection with `callEvents` requires one window. A Home Screen quick action received before the collection opens also skips the saved values. With Exact's sign-in, the window waits for the account to open. If the same account is still signed in, the example above shows A with the sidebar closed. Signing out or opening the window under another account clears the selection and expands the sidebar.
- **Windows.** `exact check windows` refuses `restore`. Use an ordinary state, which already lasts until its window closes.
- The state holds a number, a string, a bool, a string enum or an ID, or one option or list of those. A record, a list of lists and an optional list are refused (`type-persist-type`). Choose either `persist` or `restore` for a state.
- The limit is 16 KiB of JSON, counted in UTF-8 bytes, for each state on the web. On Android, iOS, iPadOS and macOS, all the restored states of a window share 16 KiB with their names and a short header, and none of them is saved if they exceed it. An app with routes still saves its stack of screens. An app without routes saves no window record. A value that is not saved stays on the screen.
- After an update of the app, a value returns to the state that has its name, if the state can still hold it. On Android, iOS, iPadOS and macOS, an update that changes the `routes` block starts the window afresh.
- Signing out or replacing the router with `reset` gives the state its declared value again. On the web this also reaches the other open tabs, and in an app that calls `reset`, so does clearing the site's `localStorage` in one tab. A tab that missed either catches up when the person returns to it. It notices a missed clear only if the app had called `reset` before the clear. On Android, a sign-in or sign-out with Exact's sign-in does the same without `reset`. On a web page that uses [Exact's sign-in](sign-in.md#sign-in-on-the-web), the value ends when the account signs out or another signs in, and an app with routes cannot use `restore`.
- Use `forget selection` to remove the choice from this tab or window and evaluate its declared value again. Other tabs and windows keep their choices.
- In `exact test` and `exact test web`, `reload` keeps these values, and `stored selection "first"` opens the app with one. On the web, if a value goes over the limit above, `reload` brings back the last one that the tab saved. With `--target ios`, `macos` or `linux`, `reload` starts these states from their declared values and `stored` refuses them. The iOS test driver does not simulate UIKit restoring a scene. With `--target android`, going over it starts all of them from their declared values, and `stored` refuses the line that goes over it. In an app with Exact's sign-in the values belong to the signed-in account. `stored` refuses them there, so sign in and choose the value in the test.

## Keep records in a collection

A collection holds records of one type, each with a unique string key. Actions add, change and remove records with `write`, and the host keeps them in a store on the device. A collection stays on the device: Exact does not sync it with a server.

In this reading list, type a title and select **Add book**. To rename a book, type its new title in the same field and select **Rename** on its row.

```json app.json
{
  "name": "Books",
  "app": { "id": "com.example.books", "name": "Books" }
}
```

```contract
type Book = {
  id: string,
  title: string,
  read: bool,
  addedAt: number,
}

type Clock = {
  epochAtZero: number,
}

collection books: Book key id origin:
  order (addedAt desc)

component Books:
  state draft = ""
  state lastAdded = ""
  derive hasTitle = draft.trim() != ""
  resource wall = exactTime() as shape Clock
  derive addWhy = match failure(added) { case some(f) => f.message, case none => "" }
  action typeTitle(v: string):
    draft = v
  action add:
    if hasTitle && !pending(added):
      write added = books.add(Book(title=draft, read=false, addedAt=(wall.epochAtZero + performanceNow())))
      lastAdded = added.id
      draft = ""
  action markRead(b: Book):
    write books.set(b.id, read=true)
  action rename(b: Book):
    if hasTitle:
      write books.put(Book(id=b.id, title=draft, read=b.read, addedAt=b.addedAt))
  action remove(id: string):
    write books.remove(id)
  view:
    column gap=8:
      if failed(books):
        text "Books are unavailable." role="status"
      if !pending(books) && !failed(books):
        input value=draft input=typeTitle aria-label="Title"
        button "Add book" press=add
      if failed(added):
        text `The book couldn't be added: ${addWhy}` role="status"
      list virtualized=true height=384 estimated-item-height=48:
        for b in books:
          row height=48 gap=8:
            text b.title
            if !b.read:
              button "Mark read" press=markRead(b) aria-label=`Mark ${b.title} read`
            button "Rename" press=rename(b) disabled=(!hasTitle) aria-label=`Rename ${b.title}`
            button "Remove" press=remove(b.id) aria-label=`Remove ${b.title}`
```

### Declare a collection

`collection books: Book key id origin:` names the collection, its record type and its key field. `origin` means that the app itself creates the records.

- The key field is a `string`. The other fields each hold a `string`, a `number`, a `bool` or a string enum such as `enum<"low", "high">`. A named enum with cases, an option, a list or a record field gets `type-collection-field`.
- `order (addedAt desc)` sorts the records by one `string` or `number` field, `asc` or `desc`. Without `order`, the records are sorted by key.
- An app declares at most one collection. A second one is refused with `type-collection-count`.

### Change records

Each `write` goes in an action, as one of four operations. A `write` in a view is refused with `syntax-write-outside-action`.

| Write | What it does |
| --- | --- |
| `write books.add(Book(...))` | Adds a record with a new key: 32 lowercase hexadecimal characters that the host chooses. Leave the key out, or the compiler refuses the write with `type-write-add-key`. |
| `write books.put(Book(id=key, ...))` | Adds the record, or replaces every field of the record with the same key. |
| `write books.set(key, read=true)` | Changes the named fields of the record with that key. It fails when no record has the key. |
| `write books.remove(key)` | Removes the record with that key. Removing a key that no record has succeeds. |

- Name a write to follow it, as in `write added = books.add(...)`. Later in the same action, `added.id` is the new record's key. `pending(added)` is true until the store finishes the write, and `failed(added)` and `failure(added)` report a failed one.
- The writes of one action make one change, which the store applies whole or not at all. One path through an action can make at most 8 writes (`lower-collection-write-limit`).
- The store syncs each change to disk before it acknowledges the write.

### Read records

A `for` placed directly in a `list virtualized=true` reads the collection, in the collection's order. The list needs a fixed `height` and an `estimated-item-height`, and the loop takes no `key=`: each record's key identifies its row.

That loop is the only way to read a collection. Reading it anywhere else, such as `books.length`, a `derive` over it or a second loop, is refused with `type-collection-window`, and an `if` around a row is refused with `lower-collection-template`. A collection has no lookup by key, filter or count.

The list can be on the screen of a route, also behind a [guard](sign-in.md#show-screens-only-to-signed-in-people) that waits for an answer. Only one screen can hold it. In this app for macOS and Android, `Checking` shows until the server answers, and then the books or the sign-in screen:

```contract
type Session = {
  signedIn: bool,
}

type Book = {
  id: string,
  title: string,
}

source getSession() -> Session:
  url "https://books.example/session"

collection books: Book key id origin:
  order (title)

routes nav pending=Checking:
  shelf "/" Shelf:
    when session.signedIn else redirect login
  login "/login" Login

component App:
  resource session = getSession() as shape Session else empty()
  view:
    main navigationKey=`${top(nav).id}`:
      outlet

component Checking:
  view:
    text "Checking your sign-in…"

component Login:
  view:
    text "Sign in to see your books."

component Shelf:
  view:
    list virtualized=true height=384 estimated-item-height=48:
      for b in books:
        row height=48:
          text b.title
```

Linux and local iOS collections refuse the HTTP source. A guard that reads only the state of the app works there too.

The list shows the first records in the collection's order: as many as fill the window's height at the estimated row height, and 128 more, up to 256.

A local collection on macOS, Linux or Android shows its first frame after the store answers its first read. You can add a book as soon as the button appears. On a Mac, a shortcut pressed while the store opens waits for that frame if the window keeps focus. If another app instance holds the store or the record type has changed, the window shows why it cannot open.

On hosts that show the app sooner, `pending(books)` is true while the store opens. The example hides the input and button until the store is ready and shows a message if `failed(books)` is true. A write before the first read finishes adds nothing. Name the write to see the `collection-opening` error through `failure(added)`.

### Check which hosts run it

`contract build` refuses an app with a collection (`lower-collection-port`), except with `--target android`. Check one with `exact check <host> app.contract` instead.

- **macOS** requires an `app.id` in `app.json`. A local collection can share a window with [TypeScript sources](typescript.md#export-a-function), a [session actor](typescript.md#share-typescript-state-across-calls), [app-owned Swift modules](../../@main/modules/AUTHORING.md) and [Open at login](platforms/macos.md#open-at-login). A Swift provider can keep state between calls. Read its streams from Contract. You can [resize an attachment and copy its picture](migrate.md#move-app-logic-and-data). Leave out `store.rs` in this app.
  - The app can read HTTP sources, show a [picture that a source answers](contract.md#show-a-picture-that-needs-a-header) and [send an order once](orders.md). To keep such pictures between launches with `host.macos.pictureCache`, add an [account partition](sign-in.md#keep-records-per-account).
  - To open another copy of the reading list, declare `routes nav:` with an indented `library "/"` before `component Books:`. Put `link "New window" href="/" target="_blank"` in the column. An action can also call `openWindow(path("library"), reuse=false)`. Set `reuse=true` to bring forward a window already showing the library. Use unnamed windows.
  - Add a book in either window and both lists show it once the store saves it. The draft in the other window stays as you typed it. To remember a selection, mark the selected key with [`restore`](#keep-a-value-with-its-window). Closing one window leaves the others open.
- **Linux** requires an `app.id` in `app.json`. [Sign-in and secrets](sign-in.md) covers the Linux account provider. A device-local collection can use local routes, `exactTime()` and `exactViewport()`. [Several windows](platforms/linux.md#show-a-collection-in-several-windows) can share it if no route of the app has a guard. The app can read a `resource` from `app.ts`, and a mutation in `app.ts` can [send requests](typescript.md#what-a-function-can-use). The collection cannot use HTTP sources declared in Contract or other host sources, such as `exactPage()`. It can [copy text](../../@main/modules/BUILTINS.md#copy-text).
  - A `link` can open a local path in an app with `routes`, or an `https:` address without credentials. A `link` with a `press` handler runs the handler and does not open its `href`. An `https:` address that the app computes opens only when a `link` in the app also has it as a literal `href`.
  - A button can open or close a `dialog` with `commandfor` and `command`. The `dialog` accepts `cancel` and `close`.
  - The app accepts `press`, `input`, `change`, `scroll`, `hover` and `contextmenu`, plus `focusin` and `focusout` on containers. Text fields accept `focus` and `blur`, and single-line fields accept `submit`. Elements accept [`pointerdown`, `pointermove`, `pointerup` and `pointercancel`](interactions.md#track-one-hold), and a file input accepts `cancel` and `error`.
  - An app that uses `@exact/notifications`, for reminders or a badge, has the [limits of Linux reminders](../../@main/modules/PACKAGES.md#exactnotifications) too.
- **iOS** keeps an `origin` collection on the device without sign-in. Leave out `partition` and build a standalone app with `exact build ios --sdk simulator`. For an app that signs in, add `partition account keep-sealed` after `order` and [configure sign-in](sign-in.md#keep-records-per-account).
  - To open the reading list twice on iPad, declare `routes nav:` with an indented `library "/"` before `component Books:`. Put `link "New" href="/" target="_blank"` in the column. Both windows see each saved book. Keep the selected key in `state selection = "" restore` on `Books` so it returns with its window.
  - A local collection can use [module streams in `app.ts`](typescript.md#wait-for-a-promise) or [compiled streams](migrate.md#move-app-logic-and-data). Leave out `dataActor`. The app cannot use HTTP requests, images, SVG, dialogs, alerts or `exactPage()`.
  - To edit a note, bind the field with `value` and one `input` handler that takes a string. Save with a button’s `press` handler. The local host refuses `submit`, `paste`, composition events, `InputEvent` and a field with both `input` and `change`.
  - Tap the field to focus it. The local host lacks `autofocus`, the `focus` and `blur` commands, switches and `aria-keyshortcuts`. For a toggle, use a `button` with `aria-pressed`.
  - Run `exact check ios` to find other unsupported handlers, commands and manifest settings. Examples include keyboard and hover handlers, `scrollMetrics`, `resize`, `intersect`, `truncationchange`, `copyText`, `share`, `openURL`, `showPicker`, `scrollIntoView` with `then=` and `share_target`.
- **The web** keeps the records of a collection without a `partition` in the reader's browser. A page can use several collections. Show each in its own vertical virtualized list with a literal height, and put its loop directly in the list. [Offline data on the web](../../@main/web/DATA.md#offline-data-on-the-web) lists the other limits and says when a browser can remove the records. The web refuses a collection with an account partition or an HTTP source.
- **Android** requires an `app.id` in `app.json`. A collection can share the app with `app.ts`, installed modules and HTTP sources. Include `app.collection` alongside `app.plan` in each signed update. The records belong to the installation. Android refuses account partitions and account calls in apps with a collection. Windows in the same process [share the records](windows.md#share-state-between-windows).
- **Windows** refuses a collection.

## Where the records are stored

On every host but the web, Exact keeps a collection in its own store, a folder of files in the app's data folder. Exact does not offer SQLite to apps.

- iOS keeps local records in `Library/Application Support/Origin` in the app's data container.
- macOS: the `<bundle id>/Origin` folder in the app's Application Support folder.
- Linux: `$XDG_DATA_HOME/exact/apps/<app id>/Origin`, or `$HOME/.local/share/exact/apps/<app id>/Origin` when `XDG_DATA_HOME` is not set.
- The web: an IndexedDB database of the site's origin, named by the site's base path and `app.id`. Clearing the site's data deletes the records.
- Android: the `exact/<app id>` folder in the app's internal storage (`Context.getFilesDir`). Android's Auto Backup includes it, for an app with up to 25 MB of data. Uninstalling the app or clearing its storage deletes the records.
- With an account partition, each account's records are in a folder of their own.

The store files the records under the app id and the collection's name. With a new `app.id` or a new collection name, the app no longer reads the earlier records.

## Change the record type

Changing the key or sort order stops the collection from opening. The same applies if you add, remove, rename or reorder a field or change its type. For the reading list, the message is "the collection `books` was written by another declaration of its shape, and this build has no migration yet".

The records stay on the device, and the collection opens again when a build restores the earlier declaration. Exact has no migrations yet, so settle the record type before people keep data in the app.
