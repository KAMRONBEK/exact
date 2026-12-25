# Open more than one window

An app with routes can open a route in a second window. On a Mac, each message or document can have its own window, and `Command`+`,` can open Settings. On an iPhone, the same code opens the route in place.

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

This app passes `exact check` on the web, iOS, macOS, Android and Linux.

## Three ways to open one

| Written as | Use it for |
| --- | --- |
| `openWindow(location)` in an action | A button or a shortcut. It works on the web, iOS, macOS, Android and Linux. |
| `link href=... window="new"` | A link that opens its own window. `window="reuse"` brings back a window that already shows the location. |
| `link href=... target="compose"` | One window with a name of its own, on the Mac |

Linux and Windows refuse `target` and `window` on a link, so use `openWindow` in an app that ships there. `openWindow` itself does not run in the Windows preview.

[Recipe: a second window](../../@main/contract/reference/docs/recipes/second-window.md) builds a compose window with `target`, and shows which state its two windows share.

## Which window comes forward

`window=` on a route's line decides what a second `openWindow` of that route does:

| Value | A second `openWindow` |
| --- | --- |
| `current` or `new` | Opens another window. `current` is the default. |
| `reuse` | Matches the route, path parameters and any query parameters marked `identity`. Message 1 and message 2 get one window each. |
| `single` | Brings back the route's one window, whatever its parameters. |

`openWindow(location, reuse=true)` and `reuse=false` override the route's line for one call.

## What each host does

| Host | `openWindow(location)` |
| --- | --- |
| Web | Opens a browser tab or window. Call it directly from a press, or the browser may block it. |
| macOS | Opens a window |
| iPad | Opens a second scene in [an app built with the standalone `core` host](platforms/ios.md#build-the-app), and otherwise opens the route in place |
| iPhone | Opens the route in place |
| Android | Opens a second task |
| Linux | Opens a window |

- On an iPad, a link goes to the root's `navigate` action first, so `window="new"` opens in place. Call `openWindow` from a button to get a second scene.
- An iOS app with account sign-in opens every route in place.
- `close()` closes the window it is called in. On an iPhone it does nothing, and the web refuses it.

## Share state between windows

Each window has its own `nav`, state and tasks. A saved collection can have readers in several windows.

On macOS, changing a root `persist` setting updates the other windows. Web tabs share settings unless you scope them to a window. On iPad and Android, a scene or activity reads saved settings when it opens. An already open one can still show the old value.

On the Mac, `exactPage().name` is the window's name: `main` for the first window, the link's `target` for a named one, and empty for the rest. It is empty on iOS. On the web it is the tab's [`window.name`](https://developer.mozilla.org/en-US/docs/Web/API/Window/name), which is empty in a tab that the reader opened.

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
- `me` names the window. It needs `time.seed` because two browser tabs can ask at the same instant. The seed is a random number on the web and 0 on the other hosts.
- `confirm` clears `unsent` only if the text is still the one that was sent.

This works on macOS and in web tabs, where a change reaches the other windows at once. On an iPad and Android, a window that is already open does not see the change. Linux refuses `exactTime()` in an app that sends requests.

A request that was slow or lost can still arrive late, for example when the keeper closes while it sends. If that matters, send a number that grows with each edit and let the server ignore a lower one. [Send text as a person types](data.md#send-text-as-a-person-types) covers several texts, failures and closed screens. To combine the two, add `keeps` to the conditions of its tasks.

## The Settings window on a Mac

A link with `aria-keyshortcuts="Meta+,"` becomes the **Settings** item in the app's menu. It opens a window that cannot be minimized or zoomed. [Recipe: a Settings window](../../@main/contract/reference/docs/recipes/settings-window.md) adds panes with icons to it.

## Window size and relaunch

Set the first Mac window's size with [`host.macos.window`](platforms/macos.md#window-and-system-version) in `app.json`. Its default content size is 900 by 640 points and its default minimum is 320 by 240. A new window normally starts at the size of the window that opened it.

A Mac app relaunches with one window. When you open a named window again, such as `target="compose"` or Settings, it returns to its [saved position and size](../../@main/contract/reference/APP-JSON.md#macos-window-size), even after a relaunch. Settings remembers the last pane only until the app quits.

With [`host.macos.workspace`](platforms/macos.md#lay-out-a-window-with-panes-and-a-table), the main window and each named window also remember their own divider positions and table columns. For example, `link href="/library" target="reading"` opens a window whose pane widths are saved separately from the main window's. Shrinking the window leaves its preferred widths intact. An unnamed window starts with the main window’s pane widths and table visibility. It uses the default table columns and saves no changes.

A [route split](navigation.md#show-a-list-beside-its-detail) keeps its width only while the window is open.

An iPad restores the screen each scene was showing.

`exact test` does not open windows: a test that reaches `openWindow` stops with `verify.incomplete`. Test the route on its own, and open the window by hand.
