# Keep data on the device

An app can keep two kinds of data on the device: a small value, such as a setting or a draft, and a collection of records that the app adds, changes and removes. Each kind runs on a different set of hosts today.

| Data | Declare it with | Web | iOS | Android | macOS | Linux | Windows |
| --- | --- | --- | --- | --- | --- | --- | --- |
| A small value | `state name = value persist` | Saved | Saved | Saved | Saved | Saved | Saved |
| Records | `collection` and `write` | Refused | Only per signed-in account | Refused | Saved | Saved | Refused |

"Refused" means that `exact check <host>` stops at the declaration.

Data from elsewhere has its own guides:

- A server's answers: [Data on the web](../../@main/web/DATA.md) declares a `source` and reads it with a `resource`.
- A calculation in TypeScript: [Write app logic in TypeScript](typescript.md).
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

- A persisted state holds a number, a string, a bool, a record, or an option or list of those, as in `state games: Game[50] = [] persist`. A record's fields follow the same rule. Give a list a maximum, because a value over the host's size limit is not saved.
- When you change a saved record type, the state starts from its declared value on the next launch. This happens when a field is added, removed, renamed, moved or given another type. The old value is not converted, so keep records that people cannot lose in [a collection](#keep-records-in-a-collection).
- A string can have a fixed set of values, as in `state level: enum<"low", "high"> = "low" persist`. A declared type such as `enum Level = Low | High` gets `type-persist-type`, also inside a record. Save the selected case as a string.
- Only the root component's state can be persisted. A child component's state is refused with `type-persist-child`.
- The web keeps each value in the browser's `localStorage` under `app.id`, and a new publication still reads it. [Offline data on the web](../../@main/web/DATA.md#offline-data-on-the-web) covers its size limit and how to import or share a value.
- iOS and macOS keep each value in the app's preferences, named after `app.id` in `app.json`; without an `app.id`, values are not saved or loaded. Android keeps each value in the app's private `SharedPreferences` (`exact.state`). Linux keeps each value in a file in the `settings` folder of [the app's data directory](platforms/linux.md#run-and-build-the-app), which `exact dev linux` keeps apart from the built app's. `exact check linux` refuses `persist` without an `app.id`, and a persisted state whose name is longer than 250 bytes. While one copy of a Linux app is open, a second copy starts with the saved values but does not save changes. Its window title says so, as it does when the app cannot open its `settings` folder. On iOS, macOS, Android and Linux, a value longer than 256 KiB once encoded is not saved, and the last saved one stays.
- On iOS and macOS, an app with [a collection for each signed-in account](sign-in.md) runs, but the value starts from its declared value at each launch.
- On Linux, an app with a `collection`, a `canvas` drawer, a game trial or [signed updates](platforms/linux.md#signed-updates) runs, but the value starts from its declared value at each launch.

### Send text as a person types

An editor without a **Save** button must not lose words when the connection drops, the person leaves the screen or the app quits. Keep the unsent text in a persisted state of the root and let a task of the root send it. A screen that the person goes back from loses its own state. If its last request then fails, nothing sends the words again.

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

A value over [the size limit](#save-a-small-value) is not saved, and nothing reports it. The limit is 256 KiB on a device and 65,536 characters in a browser, so 50 entries have room for 1,000 characters each. Linux refuses `maxlength`. Leave it out there and check the length in `edit`.

Each request holds the whole text, so sending it twice does no harm. Without a `timeout`, a request that never gets an answer would stop the task on the web.

In an app with several windows or tabs, each one would send the same text. [Let one window do it](windows.md#let-one-window-do-the-shared-work). The others show what they last loaded, so refresh `notes` there too when an entry leaves the list.

### Isolate a packaged macOS probe

Pass `--exact-settings-dir <dir>` with `--exact-probe` to keep the app's persisted root state in a directory you control. Start with an empty directory for a fresh run. Reuse it to test a relaunch of the same app, then delete it to clear those settings.

```sh
settings=$(mktemp -d)
out/Probe.app/Contents/MacOS/Probe --exact-background --exact-exit-after-probe \
  --exact-probe report.json --exact-settings-dir "$settings"
```

Without the flag, the probe shares the installed app's preferences. A bad directory or failed save stops the probe before it replaces the report. The flag leaves Keychain items and other AppKit preferences alone. For a local collection, choose its store separately with `--exact-origin-dir <dir>`.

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

`pending(books)` is true while the store opens, and `failed(books)` is true when it cannot open.

### Check which hosts run it

`contract build` refuses any app with a collection (`lower-collection-port`). Check one with `exact check <host> app.contract` instead.

- **macOS** runs the app above when `app.json` has an `app.id`, and the app has no `app.ts`, no `store.rs`, no app-owned Swift calls and no `copyText` command.
- **Linux** requires an `app.id` in `app.json`. A device-local collection can use local routes and `exactTime()`. It cannot use other sources, network requests, `app.ts`, `command` or `href`. It accepts `press`, `input`, `change` and `scroll`, plus `focus` and `blur` on text fields and `submit` on single-line fields. [Sign-in and secrets](sign-in.md) covers the Linux account provider.
- **iOS** requires an account partition for origin collections. Keep the same id, fields and order. Add `partition account keep-sealed` after `order` and [configure sign-in](sign-in.md#keep-records-per-account).
- **The web** refuses a collection with `web.input-invalid` and publishes no site. To keep many records in a browser, store them in IndexedDB from an app-owned view, as [Offline data on the web](../../@main/web/DATA.md#offline-data-on-the-web) describes.
- **Android** refuses a collection with `lower-collection-port`.

## Where the records are stored

Exact keeps a collection in its own store, a folder of files in the app's data folder. Exact does not offer SQLite to apps.

- macOS: the `<bundle id>/Origin` folder in the app's Application Support folder.
- Linux: `$XDG_DATA_HOME/exact/apps/<app id>/Origin`, or `$HOME/.local/share/exact/apps/<app id>/Origin` when `XDG_DATA_HOME` is not set.
- With an account partition, each account's records are in a folder of their own.

The store files the records under the app id and the collection's name. With a new `app.id` or a new collection name, the app no longer reads the earlier records.

## Change the record type

Changing the key or sort order stops the collection from opening. The same applies if you add, remove, rename or reorder a field or change its type. For the reading list, the message is "the collection `books` was written by another declaration of its shape, and this build has no migration yet".

The records stay on the device, and the collection opens again when a build restores the earlier declaration. Exact has no migrations yet, so settle the record type before people keep data in the app.
