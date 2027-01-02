# Navigation bars, tabs and split views

A route's `header` becomes the platform's navigation bar on iOS and macOS. Tabs keep a stack of screens each, and a split shows a list beside its detail when the window is wide enough. This guide builds a mail app with all three.

[Routes and overlays](contract.md#routes-and-overlays) covers how to declare routes and move between them. Read it first if `routes`, `push` and `outlet` are new to you.

## A mail app

```contract
routes nav:
  tab mail "/" split width=320 minWidth=700 empty=NoMessage Mail:
    message "/message/:id" Message
    compose "/compose" modal Compose
  tab search "/search" Search
  notfound render=build

type Mail = {
  id: string,
  from: string,
  subject: string,
}

fn mails() -> Mail[] = [
  Mail(id="1", from="Garden club", subject="Lunch on Friday"),
  Mail(id="2", from="Study group", subject="Compiler notes"),
]

component App:
  action pick(name: string):
    nav = select(nav, name)
  action follow(url: string):
    nav = top(nav).name == "message" && url.startsWith("/message/") ? replace(nav, url) : go(nav, url)
  view:
    main navigationKey=`${top(nav).id}` navigationBack="back" navigate=follow width="100%" height="100%" display="flex" flex-direction="column":
      column flex=1 min-height=0 position="relative":
        outlet
      row role="tablist":
        button role="tab" aria-controls="panel-mail" aria-selected=(nav.tab == "mail") press=pick("mail") testId="tab-mail" flex=1:
          image "symbol:mail"
          text "Mail"
        button role="tab" aria-controls="panel-search" aria-selected=(nav.tab == "search") press=pick("search") testId="tab-search" flex=1:
          image "symbol:search"
          text "Search"

component Mail:
  view:
    column testId="inbox" navigationScroll="mail-list" position="absolute" inset=0 display="flex" flex-direction="column":
      header display="flex" align-items="center" padding="8px 16px":
        text "Inbox" role="heading" aria-level=1 flex=1
        link href=path("compose") aria-label="New message" testId="new":
          image "symbol:compose"
      list id="mail-list" listStyle="inset-grouped" flex=1 min-height=0:
        section:
          for m in mails() key=m.id:
            link href=path("message", m.id) testId=`mail-${m.id}`:
              text m.subject

component Message(id: string):
  action leave:
    nav = back(nav)
  view:
    column testId="message" position="absolute" inset=0:
      header display="flex" align-items="center" gap=8 padding="8px 16px":
        button id="back" press=leave aria-label="Back" testId="back":
          image "symbol:back"
        text "Message" role="heading" aria-level=2 flex=1
      for m in mails().filter(x => x.id == id) key=m.id:
        text `${m.from}: ${m.subject}` padding=16 testId="body"

component NoMessage:
  view:
    column align-items="center" justify-content="center" height="100%":
      text "No message selected" testId="empty"

component Compose:
  action cancel:
    nav = back(nav)
  view:
    column testId="compose" position="absolute" inset=0:
      header display="flex" align-items="center" padding="8px 16px":
        button "Cancel" id="back" press=cancel testId="cancel"
        text "New message" role="heading" aria-level=2 flex=1
      textarea value="" aria-label="Message" placeholder="Message" height=200

component Search:
  view:
    column testId="search" position="absolute" inset=0:
      header padding="8px 16px":
        text "Search" role="heading" aria-level=1
```

The screens of a stack share the `outlet`. Write `outlet` on its own. Put attributes such as `padding=20` on the box around it and place other content beside it. Here the outermost element of each one has `position="absolute"` and `inset=0`, so it fills the box around the `outlet`. A screen without them starts where the screen below it started, and is as tall as its content.

The `column` around the `outlet` leaves room for the tab bar. On Android `Compose` opens in that column, with the tabs below it; `modal detents="large"` opens it as a sheet over them. In an app without tabs, put the `outlet` directly in `main` with `position="relative"` on `main`, as the example under [Grow a screen out of what was pressed](#grow-a-screen-out-of-what-was-pressed) does. `exact check` refuses a box between them (`lower-route-place`).

This app passes `exact check` on the web, iOS, macOS, Android and Linux. For Windows, remove `empty=NoMessage`.

`follow` replaces an open message at the top of the stack, so `back(nav)` returns to the list. The browser keeps its own history. After you follow links to two messages, the browser's Back button returns to the first message.

## What a header becomes

Put a `header` first in the route's component, after an optional `head`. Give it one heading for the title. A header with only bar controls can omit the heading.

| In the header | On iOS and macOS |
| --- | --- |
| The heading | The title. On iOS, `aria-level=1` is a large title and any other level a small one. macOS has one size. |
| A group containing only an `image "assets/mark.png" alt=""` followed by an `h2 "Library"` | The image replaces the centered inline title on iOS and sits in the center of the window toolbar on macOS. |
| On a pushed screen, the control that [`navigationBack`](#going-back) names | The platform's Back button, which presses that control. With no such control, the platform adds its own. |
| Other buttons and links before the heading | Items on the leading side |
| The same after the heading | Items on the trailing side |
| `role="status"` text | An item on the corresponding side on iOS. The Mac toolbar skips it. |
| A [single-choice `select`](#show-the-current-choice-in-the-header) | A pop-up on the corresponding side, showing the chosen option |
| The first other text after the heading | The subtitle, on macOS and on iOS 26 and later |
| The first `input type="search"` | The search field |
| The first `role="tablist"` | A segmented control, one segment for each tab: in place of the title on iOS, in the middle of the toolbar on macOS. Keep the heading. It still names the page for the Back button’s history and for screen readers. |
| A menu or a `dialog`, and on macOS another `popover` | Nothing in the bar. It opens from its button, as it does elsewhere in the page. |

On iOS, keep buttons beside the title by putting them and the level-two heading in a single `row role="group"` directly inside the header. The heading still names the page in Back history. You can also write `h2` or omit the level on `text role="heading"`. A tab list takes the title slot first, then a wordmark, then a group of buttons. Keep buttons that open a menu, popover or dialog outside the row. Inside it, they make all the buttons ordinary bar items. On macOS the heading remains the window title and the buttons stay in the toolbar.

```text
header:
  button "Menu" press=menu
  row role="group" align-items="center":
    button press=prev aria-label="Previous day":
      image "symbol:sf/chevron.left"
    text "Today" role="heading" aria-level=2
    button press=next aria-label="Next day":
      image "symbol:sf/chevron.right"
  button "Upgrade" press=upgrade
```

For a wordmark, put the image and heading together in their own row. Use a transparent image whose opaque pixels form the lettering. Both platforms fit it at 24 points high, preserve its proportions and tint it with the system label color. The heading still names the page for VoiceOver and Back history. On macOS, the Window menu and VoiceOver use the title from `head` if present and the heading otherwise. The window shows that text while the image loads or if it fails to load, unless you set `hiddenTitle: true`. When space runs short, the wordmark yields to the toolbar buttons. Keep the buttons outside the row and leave the title position free of tabs.

```text
header:
  row:
    image "assets/mark.png" alt="" height=24
    h2 "Library"
  button "Edit" press=edit
```

The web, Android and Linux draw the header in the page as you wrote it. Before a [`scroll document`](#going-back), the web also keeps it at the top of the window. None of them adds a Back button, so write one in each pushed screen, as `Message` does above. Without it, a person on Android has only the system gesture. Beside the inbox in a wide window, the same control closes the message.

On these hosts the `header` is an ordinary box, so its title and buttons stand under each other until you lay them out. Write `display="flex" align-items="center"` on the `header` and `flex=1` on the title to put them in one row, as this app does. To keep a subtitle under the title, put both in a `column` with `flex=1`. With `viewport-fit="cover"` on the root, give the `header` `padding-top="var(--exact-safe-area-inset-top)"` to keep it clear of the status bar. On a screen that does not scroll, put this padding [on the route](pitfalls.md#a-safe-area-inset-is-zero-inside-a-route) instead, so that the content also starts below the bar on iOS.

- Activating the selected tab in a header runs its `press` again, including in the title’s segmented control on iOS and macOS. Check whether the tab is already selected in your action to scroll its list back to the top.
- `exact check` warns [`lower-header-unplaced`](#warnings-and-refusals) for anything else in the header, such as a second search field. iOS leaves it out.
- On iOS, a large title shrinks into the bar as the page scrolls. In an app with `viewport-fit="cover"`, iOS finds the scroller by itself if one vertical `scroll` or `list` starts at the top of the page. Otherwise, set `navigationScroll` on the route's outer element to the `id` of the scroller. Without it, the large title stays in place, and in a `cover` app the content shows through behind it.
- For a small title on iOS and a level 1 heading elsewhere, choose the level by platform: `aria-level=(page.platform == "ios" ? 2 : 1)`, with `page` from [`exactPage()`](../../@main/modules/BUILTINS.md).
- The bar has one line for the title and ends a longer one with “…”. `overflow-wrap` has no effect there. On iOS, a small title stops growing at 21 points, so about 25 letters fit beside a Back button at every text size. A large title keeps growing. At the larger accessibility sizes it shows about 13 letters. Put a longer name in a heading of the page.
- In an iOS app with `viewport-fit="cover"`, a vertical `scroll` or `list` that reaches under the bar starts its content below it, and a short page bounces. Content exactly as tall as its `scroll`, for example with `min-height="100%"`, starts under the bar. Set `navigationScroll` to move it below.
- To be told when a refactor takes the bar away, add `requires="navigation-bar"` to the `header`, for example in a component that your screens share. `exact check` then refuses the header with the reason, such as a view that comes before it. The attribute adds nothing to the app.
- On iOS and macOS, a pushed screen with no `header` still gets a bar with a Back button. The first screen of a stack gets none.
- A `header` in the navigation root, beside the screens, is no bar. Every host draws it as you wrote it, and it stays when the screen changes. On iOS, it starts below the navigation bar of the current screen. With `viewport-fit="cover"` on the root, or `navigationBar="transparent"` on that screen, the bar takes no space from the root, so a header at the top overlaps it. It also overlaps the bar if the header itself reads `var(--exact-safe-area-inset-top)`, which starts it at the top of the window. To show only the shared header, set `navigationBar="none"` on the screens.

To keep a label above the current screen, put it before the `outlet` and give it a higher `z-index` so the page background cannot cover it. On iOS, open Detail and turn the phone. The label and the page move together below the Back button. Go back to Home and the label returns to the top of the safe area. Leave out any padding for the bar.

```contract
routes nav:
  home "/" Home
  detail "/detail" Detail

component App:
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=`${top(nav).id}` navigate=follow position="relative" display="flex" flex-direction="column":
      text "Reading list" position="relative" z-index=1
      outlet

component Home:
  view:
    column:
      link "Open Detail" href=path("detail")

component Detail:
  view:
    column background-color="Canvas":
      text "Chapter one"
```

### Rename the title on iOS

On iPhone and iPad, a person can rename a page from its title. In place of the heading, put a text field directly in the route's first `header`:

```text
header:
  input type="text" toolbarPlacement="title" value=name change=rename aria-label="Deck name"
```

- Write `type="text"` and `toolbarPlacement="title"` as literals. The field also needs `value`, `change` and an `aria-label` that is not blank.
- The field is the title, so the `header` takes no other heading. A `role="tablist"` also needs the title's place, so put it below the `header`.
- `change` runs once for each rename, with the new name. It does not run if the person cancels, leaves the name as it was, or enters a blank name.
- While the field has `disabled=true` or `readonly=true`, the title offers no Rename. Use this while a save is running.

To add commands to the title menu on iPhone and iPad, put buttons with `toolbarPlacement="title-menu"` directly in the same header. Tapping the title shows the buttons in document order. A disabled button stays in the menu.

```text
header:
  input type="text" toolbarPlacement="title" value=name change=rename aria-label="Deck name" readonly=saving
  button "Duplicate" toolbarPlacement="title-menu" press=duplicate
  button "Export" toolbarPlacement="title-menu" press=exportDeck
```

While `saving` is true, Duplicate and Export stay available. When it becomes false, iOS adds Rename. For the two commands alone, replace the input with `h2 name`. Use an inline title. UIKit shows no menu on an expanded large title, so `exact check` refuses `h1` or `aria-level=1` in a standard header with a title menu. Keep the heading centered and any tab list outside the header.

With `toolbarPlacement="editor"` or `"browser"` on the header, UIKit keeps even an `h1` inline. Tap the title at the leading edge for the menu. UIKit puts buttons with `toolbarPlacement="center"` in the middle when they fit and can move them to More when space is tight. On other hosts, use a button with a `popovertarget` that opens a menu.

The other hosts refuse `toolbarPlacement="title"`. For an app that also runs there, [choose by platform](contract.md#use-another-file-on-one-platform), with `page` from [`exactPage()`](../../@main/modules/BUILTINS.md). Give their `header` a heading, and put the field in the page:

```text
header:
  if page.platform == "ios":
    input type="text" toolbarPlacement="title" value=name change=rename aria-label="Deck name"
  else:
    h2 name
if page.platform != "ios":
  input type="text" value=name change=rename aria-label="Deck name"
```

### Show the current choice in the header

Put a single-choice `select` before the heading for a leading item or after it for a trailing item. iOS shows a pop-up in the navigation bar and macOS shows one in the window toolbar. Android, Linux, Windows and the web keep the control in the page.

```contract
routes nav:
  appearance "/"

component App:
  state mode = "system"
  action pick(value: string):
    mode = value
  view:
    main navigationKey=`${top(nav).id}` width="100%" height="100%":
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` position="absolute" inset=0:
          header display="flex" align-items="center":
            h2 "Style" flex=1
            select value=mode change=pick aria-label="Appearance":
              option "System" value="system"
              option "Light" value="light"
              option "Dark" value="dark"
          scroll flex=1 min-height=0:
            text `Mode: ${mode}`
          row role="toolbar" toolbarPlacement="bottom":
            button "Use system setting" press=pick("system")
```

Choosing Dark sends `"dark"` to `pick`. The bar shows **Dark** and reads it as the value of **Appearance**. Pressing Use system setting changes the same control back to **System**. Bar options use text alone. An image on a UIKit menu action would hide the selected title, so the bar leaves out option symbols. To group the pop-up with nearby buttons on iOS, put them together in a `row role="group"`. A select with `optgroup` in the header keeps the whole header in the page on iOS and macOS, and `exact check ios` warns (`lower-header-no-bar`). Move that select below the `header` to get a native bar.

The last row belongs to this screen. On iOS and iPadOS it becomes the [bottom toolbar](#put-actions-and-search-at-the-bottom). When the tabs are at the bottom, the toolbar sits above them. Omit `toolbarPlacement` on Linux and Windows.

For controls shared across tabs, put an accessory beside the tab list. For example, a player can show the current track and a Pause button above the tabs on iOS 26 and later and on Android.

```text
row navigationTabAccessory=true height=52 align-items="center":
  text track flex=1
  button "Pause" press=pause
row role="tablist" aria-label="Music" tab-bar-minimize="on-scroll-down":
  button role="tab" aria-controls="panel-library" aria-selected=(nav.tab == "library") press=choose("library"):
    image "symbol:play"
    text "Library"
  button role="tab" rel="search" aria-controls="panel-search" aria-selected=(nav.tab == "search") press=choose("search"):
    image "symbol:search"
    text "Search"
```

On iOS 26 and later, `tab-bar-minimize="on-scroll-down"` lets the tab bar shrink as the page scrolls down. Use `"on-scroll-up"` for the other direction or `"never"` to keep the full bar. See [Tabs](#tabs) for the search tab and its placement.

### Offer recent searches on macOS

Write `-exact-menu="search"` on a button to list it in the menu of the search field's magnifying glass. The app keeps the list of queries, so it decides what is worth repeating:

```contract
routes nav:
  home "/"

component App:
  state query = ""
  state recent: string[10] = []
  action find(value: string):
    query = value
  action search:
    if query.trim() != "":
      recent = recent.filter(q => q != query).prepend(query, 10)
  action forget:
    recent = []
  view:
    main navigationBack="back" width="100%" height="100%":
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` navigationBar="auto":
          header:
            h1 "Cards"
            input type="search" value=query input=find submit=search aria-label="Search cards" placeholder="Search"
            for q in recent key=q:
              button q -exact-menu="search" press=find(q)
            if recent.length > 0:
              button "Clear Recent Searches" -exact-menu="separator search" press=forget
          text `Cards matching ${query}`
```

On macOS, a button in the `header` shows only in that menu, and a button in the page shows in both places. The other hosts draw the buttons where you write them. For an app that also runs on a phone, put them in the page, for example while the query is empty.

### Put actions and search at the bottom

In a native header on macOS or iOS, write `button "Undo" -exact-visibility-priority="high" press=undo` to keep Undo visible longer as space shrinks. The system moves `low` items into overflow before `standard` items (the default), then `high` items. This preference preserves the order of the buttons. It also applies to the iOS bottom toolbar. Before iOS 27, UIKit uses its default order.

On iPadOS 16 and later, set `toolbarPlacement="editor"` on the route header to keep the title at the leading edge and show only the chevron for the system Back button. Use `toolbarPlacement="browser"` for the same layout with history navigation. Both styles show the title inline, even with an `h1`, and omit the wordmark image. Put `toolbarPlacement="center"` on each action button you want in the middle, directly inside the header. UIKit decides which actions fit as the window narrows.

```text
header toolbarPlacement="editor":
  h2 "Draft"
  button "Bold" toolbarPlacement="center" press=bold
  button "Italic" toolbarPlacement="center" press=italic
  button "Share" press=share
```

Use these placements in the iOS entry. On other hosts, omit them and put the buttons before or after the heading.

On iOS 16 and later, `button "Done" toolbarPlacement="pinned-trailing" press=done` stays at the trailing edge of the header, past search and More. Keep the pinned group small because it cannot move into More. Use `button "Archive" toolbarPlacement="overflow" press=archive` for a command that belongs only in More. A disabled command stays in the menu. On macOS use a high priority for Done and an explicit menu for Archive.

On iPadOS 16 and later, let people move and remove buttons in a route’s first native header. On iPadOS 27, choose **View > Customize Toolbar** in the menu bar.

```text
header id="editor" toolbarPlacement="customizable":
  h2 document
  button "Share" id="share" press=share
  button "Annotate" id="annotate" disabled=locked press=annotate
  button "Print" id="print" press=printDocument
```

Give the header a literal `id` for each arrangement. Reuse it for documents that share the arrangement. Give each button a distinct literal `id` and put it directly in the header. Keep these IDs when you translate a label. [UIKit saves the arrangement](https://developer.apple.com/documentation/uikit/uinavigationitem/customizationidentifier) across launches. Use `disabled` for permissions so the button keeps its place. Pinned and overflow-only actions stay outside the editor.

The title stays inline, even with an `h1` or a leading-aligned `h2`. A button can use `press`, `popovertarget` or `commandfor` with `command="show-modal"`. Include at least one customizable button besides the control named by `navigationBack`. On a pushed route, UIKit uses that control for Back.

On iPadOS 17 and later, a popover can point to a visible button. On iPadOS 16 UIKit does not report the button’s frame, so a popover uses the page as its anchor.

On iPhone the buttons keep their declared positions. For hosts other than iOS, omit `toolbarPlacement="customizable"`. On Mac, use a [window toolbar](platforms/macos.md#let-people-arrange-the-windows-toolbar).

On iOS 27.1 or later, give a header or bottom toolbar button `-exact-bar-axis="horizontal-only"` to hide it when no horizontal bar is available, or `"vertical-preferred"` to favor the side bar. `"automatic"` restores the default.

In a route’s native header on iOS and macOS, put related buttons in a named row. When space is short, the system can replace the buttons with one menu named by the row’s `aria-label`.

```text
header:
  h2 "Article"
  row role="group" aria-label="Text size":
    button "Smaller" disabled=(size <= 12) press=smaller
    button "Reset" press=resetSize
    button "Larger" press=larger
```

On macOS the buttons share a segmented control. Each press runs one action and leaves no segment selected. Smaller stays disabled at the minimum size, even in the toolbar’s overflow menu. AppKit uses the highest visibility priority among the buttons for the whole group.

Add `toolbarPlacement="menu"` to the `row` to show the menu at every width. Write this value and the `aria-label` as literals. Put only action buttons directly in the group, without an `if` or `for` around them.

On macOS, the buttons stay separate if the row contains a link, a button with `contextPopover` or a button showing a `progress` spinner. To keep the group compact, move those items outside the row. Put a Return-default button directly in the header.

Inside a native `role="menu"`, use the same named row without `toolbarPlacement` to [make a submenu](interactions.md#open-a-submenu).

The other hosts refuse `toolbarPlacement="menu"`. On Android, Linux, Windows and the web, use a button with a `popovertarget` that opens a menu.

On iOS, the buttons of a toolbar row at the end of the route become the platform's bottom toolbar. Put an `input type="search"` between them to choose where search goes:

```contract
routes nav:
  home "/"

component App:
  state query = ""
  state filtered = false
  action search(value: string):
    query = value
  action filter:
    filtered = !filtered
  action add:
    query = ""
  view:
    main navigationBack="back" width="100%" height="100%":
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` navigationScroll="cards" flex=1 min-height=0:
          header:
            h1 "Cards"
          scroll id="cards" flex=1 min-height=0:
            text `Cards matching ${query}`
          row role="toolbar" toolbarPlacement="bottom" aria-label="Card actions":
            button "Filter" press=filter aria-pressed=filtered
            input type="search" value=query input=search aria-label="Search cards" placeholder="Search"
            button "Add" press=add
```

To show a verb beside a symbol in the bottom toolbar on iPhone and iPad, put both an image and text in a button that performs an immediate action. A button with a menu keeps the symbol alone. For an icon alone, give the button an `aria-label` and omit the text. Here Archive changes to Unarchive while Delete stays icon-only.

```text
row role="toolbar" toolbarPlacement="bottom" aria-label="Actions":
  button press=archive disabled=saving:
    image "symbol:sf/archivebox" aria-hidden=true
    text (archived ? "Unarchive" : "Archive")
  view flex=1
  button press=remove aria-label="Delete":
    image "symbol:delete" aria-hidden=true
```

VoiceOver and the overflow menu use the button’s `aria-label` if present and its text otherwise.

On iOS 26 and later, an iPhone shows search as a field or a button to fit the width. The other actions leave while a person searches and return on Cancel. On iPad, inside a tab and on earlier versions, the search field is in the navigation bar and the buttons stay at the bottom.

To keep Search as a magnifying glass even when a field would fit, add `searchBarPlacement="button"` to the search input in the iOS entry. On iOS 26 and later, tapping the button opens the field. Rotating the phone keeps the search open. Cancel brings back the button, Filter and Add. Earlier versions use automatic placement. Omit the attribute on macOS, where the bottom row stays in the page and the window toolbar manages its own search field.

The row must be the last child of the route's outer element, and the screen needs a navigation bar. Use one search field for each screen, here or in the `header`. The web, macOS and Android draw the row where you wrote it. Linux and Windows refuse `toolbarPlacement`.

### Put controls beside the search field

On iOS and macOS, a search field can have both scopes and removable tokens. Put the controls beside the `input` in a header or on the page. Give each one `toolbarPlacement="search"` and set its `aria-controls` to the field's `id`.

A single `select` supplies the scopes. A [`select multiple`](controls.md#choose-several-values-on-the-web) puts a token in the field for each selected option. Use either select or both, in either order. Changing scope keeps the query, the insertion point and the tokens. Removing a token sends the remaining values to the multiple select's `change` action and leaves the scope alone.

To offer a filter as a suggestion, give the search input a `list` and put an option in that `datalist` with the same nonempty `value` as the filter. The suggestion appears for any query until the filter is selected. Tap it or highlight it and press Return to add the token without changing the query or scope. Removing the token offers it again. A hidden select offers no filters. Other suggestion values replace the query.

For a single on/off filter, use a `button` with `aria-pressed` in place of the selects. The button shows its image if it has one.

This iOS example starts with a Due token. To use it on macOS, omit `toggle`, `searchScopeActivation` and the Done button and its action.

```contract
routes nav:
  home "/"

component App:
  state query = ""
  state scope = "book"
  state due = true
  state pad = false
  action search(value: string):
    query = value
  action choose(value: string):
    scope = value
  action filters(ids: string[]):
    due = ids.length > 0
  action searching(event: ToggleEvent):
    pad = event.newState == "open"
  action showDue:
    due = true
  action done:
    close("words")
  view:
    main width="100%" height="100%":
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` flex=1:
          header:
            h1 "Words"
            row:
              input id="words" type="search" list="filters" value=query input=search toggle=searching aria-label="Search words"
              select value=scope change=choose aria-controls="words" aria-label="Search in" toolbarPlacement="search" searchScopeActivation="text-entry":
                option "This Book" value="book"
                option "Library" value="library"
              select multiple change=filters aria-controls="words" toolbarPlacement="search":
                option "Due" value="due" selected=due
          datalist id="filters":
            option "Due" value="due"
          text `${query} in ${scope}`
          if !due:
            button "Show due words" press=showDue
          if pad:
            button "Done" press=done
```

To keep the title, Back and bar buttons visible while searching on iOS, write `hidesNavigationBar=false` on an `input type="search"` directly inside the `header`. This leaves the field where iOS puts it. A change during a search applies to the next search. Other hosts already keep the bar visible.

For a header search on iOS, you can also request `searchBarPlacement="button"`. The following options apply only to header search on iOS.

| Write | Result |
| --- | --- |
| `searchScopeActivation="text-entry"` on the `select` | The scopes appear with the first character and stay until the search ends. Without it they appear with the search. |
| `searchBarPlacement="stacked"` on the `input` | The field has a row of its own below the title at every width. Without it, or with `"automatic"`, the system chooses the place. A change during a search takes effect when the search closes. |
| `toggle` on the `input` | A `ToggleEvent` when the search opens or closes. The search stays open while the keyboard is away or the query is empty. |
| `close("words")` in an action | Ends the search as Cancel does. The field's `cancel` runs, and `preventDefault()` in it keeps the query. |

An `option` with `disabled` stays visible and cannot be chosen, on macOS and in a page on iOS. The search bar of an iOS `header` cannot show that, so leave the option out with an `if` there.

### Hide the bar or make it clear

`navigationBar` on the route's outer element takes one of five values:

| Value | Result |
| --- | --- |
| `auto` | The platform's bar. This is the default. |
| `none` | No bar. iOS and Android draw your `header` in the page, and the iOS edge swipe still goes back. Linux hides the `header`. |
| `transparent` | A clear bar over the top of the scrolling content, for a screen that starts with a photo. The background returns as the content scrolls. |
| `clear` | The title and buttons without a background, also while the content scrolls behind them, for a reading screen. |
| `opaque` | A background behind the title and buttons, also at the top of the content. |

From iOS 26 an `opaque` bar has no background behind a large title, because UIKit would draw it over the title. It appears when the title shrinks. For a background from the start, give the heading a small title, such as `aria-level=2`.

On iOS, a solid `background-color` on the route's outer element continues behind the bar and the home indicator when that element covers the screen. The bar's title, the clock and the battery turn light or dark where the system's colour would be hard to read on it. For the clock and the battery, your own `status-bar-style` comes first. In a [sheet](#sheets), an `opaque` bar takes the page's colour too.

The system's colour stays in these cases:

- **Title, before iOS 26:** while the content scrolls under the bar, unless the bar is `clear`, or `opaque` in a sheet.
- **Title on an `opaque` bar outside a sheet:** the bar keeps its own background, and its title keeps the system's colour. From iOS 26, a large title with no background behind it still changes.
- **Clock and battery, before iOS 26:** when the app's content area reaches the top of the window, as with `viewport-fit="cover"` on the root element.
- **Clock and battery, on iOS 26:** when the content area reaches the top of the window and the screen's bar is `opaque`.

On Android, the system navigation buttons can have a different colour from the status icons. For a dark game, put `-exact-navigation-bar-style="light-content"` on the full-screen element. Use `"dark-content"` over a light surface or `"auto"` to follow the element’s colour scheme. You can bind the value to state. If you omit it, the buttons follow the system theme. Set `status-bar-style` separately for the clock and battery.

On macOS, `navigationBar="clear"` removes the separator and keeps the native toolbar transparent as you scroll. Give the route’s outer element a solid `background-color`, such as `light-dark(#fff2d0,#221f18)`, to extend the colour behind the window buttons. A sheet or a second window keeps its own appearance. With either `auto` or `clear`, a sheet with `head title="Notes"` shows “Notes” in its own title bar and leaves the window below it titled as before. Back restores the previous page’s toolbar. On macOS, `opaque` behaves like `auto`.

If the Mac window opens with `host.macos.window.hiddenTitle: true`, put `navigationBar="clear"` on the detail page and a heading such as `h2 "Book"` in its `header`. The title appears in the same toolbar, at the same height. It follows the heading unless `head` supplies a title. A wordmark or a tab list keeps the title position. Back restores the previous page’s wordmark or hidden title.

Android and the web show your `header` as with `auto` for both values. Linux draws it without its background for `clear`.

A `chrome` block in the route's component sets the same things in one place:

```contract
routes nav:
  tab photos "/" Photos:
    photo "/photo/:id" Photo
  tab albums "/albums" Albums
  notfound render=build

component App:
  action pick(name: string):
    nav = select(nav, name)
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=`${top(nav).id}` navigate=follow width="100%" height="100%" display="flex" flex-direction="column":
      column flex=1 min-height=0 position="relative":
        outlet
      row role="tablist":
        button role="tab" aria-controls="panel-photos" aria-selected=(nav.tab == "photos") press=pick("photos"):
          text "Photos"
        button role="tab" aria-controls="panel-albums" aria-selected=(nav.tab == "albums") press=pick("albums"):
          text "Albums"

component Photos:
  view:
    column position="absolute" inset=0:
      header:
        text "Photos" role="heading" aria-level=1
      link "Open the lake photo" href=path("photo", "lake")

component Photo(id: string):
  chrome:
    title = `Photo: ${id}`
    bar = "none"
    tab-bar = false
  view:
    column position="absolute" inset=0:
      header:
        text id role="heading" aria-level=2

component Albums:
  view:
    column position="absolute" inset=0:
      header:
        text "Albums" role="heading" aria-level=1
```

`title` is the document's title, `bar` is `navigationBar`, and `tab-bar = false` hides the tabs while this screen shows. `scroll-edge = primary` names the screen's first vertical `scroll` or `list` as its `navigationScroll`.

### Grow a screen out of what was pressed

On iOS 18 and later and on Android, a new screen can grow out of the photo or card that opened it. Set `navigationSource` on the route's outer element to the `id` of that element:

```contract
routes nav:
  home "/" Photos
  photo "/photo/:id" Photo

component App:
  view:
    main navigationBack="back" width="100%" height="100%" position="relative":
      outlet

component Photos:
  view:
    column position="absolute" inset=0:
      header padding=16:
        text "Photos" role="heading" aria-level=1
      for n in ["1", "2", "3", "4"] key=n:
        link `Photo ${n}` id=`photo-${n}` href=path("photo", n) width="8rem" height="6rem"

component Photo(id: string):
  action leave:
    nav = back(nav)
  view:
    column navigationSource=`photo-${id}` position="absolute" inset=0:
      header display="flex" align-items="center" gap=8 padding=16:
        button id="back" press=leave aria-label="Back":
          image "symbol:back"
        text `Photo ${id}` role="heading" aria-level=2 flex=1
```

The element must be on the screen right below. On iOS, Back returns the screen to it, and a person can also pinch the screen or drag it down. On Android, Back moves as it does everywhere else.

A screen opens as usual when the element is missing or when the person has asked for less motion. On Android this also goes for an element that is scrolled out of sight, and for a screen with a text field, a video or a native view. On iOS, a screen whose element is out of sight zooms from the middle, and a `modal` zooms only the screens after its first. The web, macOS, Linux and Windows open every screen as usual.

### Going back

Back removes the top screen and does nothing on the first one. iOS adds the edge swipe, macOS a toolbar button, Android its system gesture, and Linux the Back key, Alt+Left and Escape.

In a Mac app with a local collection, choose **Window → Back**, press Command-[ or swipe back on a trackpad with page swiping enabled. In a test, use `back`. Keep the library mounted with `stack(nav)` so it keeps its scroll position. Save the selected key in the window's root state before pushing the detail.

```text
state selection = "" restore
action show(id: string):
  selection = id
  nav = push(nav, path("note"))
```

Pass `note.id` to `show` from the row. Each window keeps its own selection. With `restore`, the key is part of that window's restoration record.

A screen under another one stays mounted and its values stay up to date. Nobody can press or type there, but a [module's view](../../@main/modules/AUTHORING.md#build-a-widget) on it can still send its events.

Each tab has its own stack. Back removes the top screen of the tab that shows. The screens under it, and those of the other tabs, keep their scroll position, the text in their fields and their playing media. This also holds in a loop over `nav.tabs` that you write yourself, when each tab is keyed by `name` and each screen by `id`:

```contract
routes nav:
  tab home "/":
    day "/day/:n"
  tab other "/other"
  notfound

component App:
  state title = "Home"
  action open(n: number):
    nav = push(nav, path("day", `${n}`))
  action close:
    nav = back(nav)
  action pick(name: string):
    nav = select(nav, name)
  action rename:
    title = "Start"
  view:
    main navigationKey=`${top(nav).id}` navigationBack="close":
      button "Home" press=pick("home")
      button "Other" press=pick("other")
      button "Rename Home" press=rename
      button "Day 1" press=open(1)
      button "Day 2" press=open(2)
      button "Back" id="close" press=close
      for tab in nav.tabs key=tab.name:
        text (tab.name == "home" ? title : "Other") testId=`title-${tab.name}`
        for visit in tab.stack key=visit.id:
          column navigationKey=`${visit.id}`:
            Day(tab=tab, day=visit.params.n)

component Day:
  props:
    tab: Tab
    day: string
  state note = ""
  action edit(value: string):
    note = value
  view:
    column:
      text `${tab.name} ${day}`
      input input=edit value=note aria-label="Note" placeholder="Note"
      scroll height=200:
        for hour in range(24) key=hour:
          text `${hour}:00`
```

Here `Day` takes the whole `Tab` but reads only `tab.name`, so opening or closing another day leaves its content alone. A screen that reads `tab.stack.length` updates when the depth changes. If a child needs only the name, you can also pass it `tab.name` as a string.

`navigationBack="back"` on the root names a control by its `id`. While that control is on screen, Back presses it instead, so Back and Cancel do the same thing in the example's compose screen. The value is an `id`, not the name of an action: `lower-navigation-back-id` warns when nothing has it.

The control's action can do something else before it leaves, such as end a selection:

```text
action leave:
  if selecting:
    selecting = false
  else:
    nav = back(nav)
```

The first Back then ends the selection and the second leaves the screen, with the Back button of the bar on iOS and with the system's Back on Android. The web is different: the browser's Back button goes back in the browser's history at once and runs no action of yours. An app cannot hold it, so show a Cancel button beside the selection too.

In a standalone iOS app with a native navigation bar, set `navigationBack` on the root and put one [hosted web view](../../@main/modules/AUTHORING.md#show-a-hosted-page-on-ios) directly under the pushed route. While the view has a previous page, Back returns to that page before leaving the route. If two visible, interactive views offer history, Back goes to the route instead.

The screen need not have the named control. If it does, the web view takes Back first only when both conditions hold.

- The control is enabled and its action is only `nav = back(nav)`.
- Neither the screen nor the control is in a sheet or an inspector.

A Back control in an open inspector also takes precedence over a web view in the detail screen. An active `-exact-confirm-leave` on the screen takes precedence over its web view.

On iOS the bar shows a chevron for that control. Write `navigationBackDisplay="text"` beside a pushed screen's `navigationKey`, or on the root for every pushed screen, to show the control's own title instead, such as Cancel in an editor. The edge swipe works as it does with the chevron: it goes back when the control's action is only `nav = back(nav)`, and is off when the action does more. `"automatic"` on a screen brings its chevron back. The other hosts refuse the word, so put it in an arm for iOS if the app has other targets.

On iOS, adding `testId="detail-back"` to that control keeps the system Back button and its history menu. In an XCTest on iOS 17 or later, use `app.navigationBars.buttons["detail-back"]`. On iOS 16, find the system button with `app.navigationBars["detail-back"].buttons["BackButton"]`. If the control is disabled or has a nonblank `aria-label`, the bar shows a custom button with the identifier on the button itself.

On Android, Back on the first screen of any tab leaves the app, unless the control that `navigationBack` names is on that screen. A menu that opens over the first screen closes with Back when its closing button has that `id`.

A screen that opens or closes on Android slides a short way in the reading direction while the old screen fades out and the new one fades in. On Android 14 and later, a Back gesture moves the screen with the finger instead, where the screen can follow it. If one of the two screens has a text field, a video, a frame or another native view, the new screen is in its place at once, and the old one slides away over it without that view. The change shows at once in these cases:

- The action replaces the screen, selects another tab or goes back more than one screen, or it sets `motion(transition="none")`.
- One of the two screens is a sheet, a `modal` or a column of its own.
- The screen under the one that closes gets its first text field, video, frame or other native view in the same change.
- The screen that closes has a `translate`, a `rotate` or a `scale` of its own, or another place than the screen under it.
- Animations are off in the settings of the device, or the person explores the screen by touch, as with TalkBack.

To give a screen a movement of its own, such as a fade, [choose how it opens and closes](motion.md#choose-how-a-screen-opens-and-closes).

On the web, Back and Forward put the page and each `scroll`, `list` or `overflow="auto"` box where the reader left it. Write `scroll-restoration="manual"` on a box that your app places itself, such as a carousel with a bound `scrollLeft`.

Within the same web document, Back and Forward also return focus to the control that had it, such as the link that opened the next page. If that control is gone, hidden or disabled, focus moves to the page's first heading. An action that goes back can focus another control instead with `focus` or `selectText`, as [Sheets](#sheets) shows.

To link to a part of a page, give the part an `id`, as in `h2 "Install" id="install"`, and write `link "Install" href="/guide#install"`. On a standalone web page or an embedded app with document history, the link scrolls the window and any scroll box around the part, if the part is there when the page opens. In an app with an `outlet`, one of its links must also name the part in full, as here. For a computed name, such as `` `/guide#${name}` ``, or a part that appears later, such as with its data, read `fragment(top(nav))` in the view. The page then scrolls when the part appears, unless the reader clicks, types or scrolls first.

Back and Forward within the same document use the reader's saved position instead of the part. A reload does too, unless the app reads `fragment(top(nav))`: it can then go to the part again.

On the web, `scroll document` makes a screen's scroller the page itself: the window scrolls it, so Page Down works from the first moment and a phone's browser hides its toolbar. Around it, use `column` boxes with the height of the window, with `height="100%"`, `flex=1 min-height=0` or `position="absolute" inset=0`. A `header` before the scroller stays at the top. A box with `position="fixed"` can stand beside it too. Move any other box into the header or into the scroller, where `position="sticky"` with `bottom=0` pins it. A web app built with `--embed` can use the word when it also has `--history document`, and its offsets then begin where the app is mounted. On the other platforms the word changes nothing.

In a standalone web app, opening a screen with `navigationPresentation="modal"` over `scroll document` holds the window still. The modal is at most as high as the window and scrolls what does not fit. In an embedded app with `--history document`, the host can still scroll the window. When Close reveals the same `scroll document` page, the window stays where the reader last saw it. A wheel step during Back starts there too.

Open `/compose` directly in the example below. Because `compose` is a child of `inbox`, the inbox stays visible behind the modal. It takes no input, but a script can still scroll the list. With no earlier history entry to restore, Close keeps the list where the script left it. In a split view, both the detail and the list beside it keep their places if they stayed visible.

To put this inbox in a longer page, build it with `--embed --history document`. The list has a fixed height and the app has no `scroll document`, so the app does not reset the window position when you open or close Compose. Back restores the list and leaves the window position to the host page and the browser.

A list directly under the modal keeps its measured row heights and continues to fetch pictures just beyond the visible rows when the browser is idle. This works whether the list scrolls with the window or in its own box. In a hand-written stack, give the root and each page a `navigationKey`. Scroll down the inbox, open Compose, press Send and then close it. The new message appears at the end of the list and the same message stays in view.

```contract
routes nav:
  inbox "/":
    compose "/compose"

component App:
  state count = 400
  action open(url: string):
    nav = push(nav, url)
  action send:
    count = count + 1
  action close:
    nav = back(nav)
  view:
    view navigationKey=`${top(nav).id}` navigate=open position="relative":
      for e in stack(nav) key=e.id:
        if e.name == "inbox":
          column navigationKey=`${e.id}`:
            button "Compose" press=open("/compose")
            list aria-label="Messages" virtualized=true height=400 estimated-item-height=40 overflow-y="auto":
              for i in range(count) key=i:
                row:
                  text `Message ${i}` height=50
        if e.name == "compose":
          column navigationKey=`${e.id}` navigationPresentation="modal" position="fixed" inset=0:
            button "Send" press=send
            button "Close" press=close
```

Each path argument fills one segment. It cannot be empty, equal `.` or `..`, or contain `/`, `\` or NUL. Pass the original text to `path()`. For example, `"%2F"` becomes `%252F` in the address and comes back as the three characters `%2F`.

If the slash separates two names, give each its own parameter. To keep the whole ID, put it in a query and mark it `identity` so changing the ID starts a new visit.

```contract
routes nav:
  home "/"
  repo "/repo/:owner/:name"
  note "/note" ?id: string identity

component App:
  view:
    column:
      link "Open project" href=path("repo", "team", "notes")
      link "Open note" href=path("note", id="team/notes")
      text top(nav).url
```

The links open `/repo/team/notes` and `/note?id=team%2Fnotes`. On the note page, `searchParam(top(nav), "id")` returns `"team/notes"`.

`exact check` catches an invalid literal. If an ID from a server cannot fill a path segment, a link that uses it in `href` keeps its label and loses its destination until the ID changes. In an action, a refused `path()` rolls back the action.

### Step from one item to the next

A "Next" button on a page can change the page in place. Both of these leave the list under the new page:

- `nav = replace(nav, path("message", id))` changes the page on top. Another `id` makes the page a new visit: its state starts anew, and it opens at its top. If the address is the same, nothing changes. A change to only the query can [keep the visit](#change-a-filter-or-section).
- `nav = go(back(nav), path("message", id))` takes the page away and opens another in one step. The page is a new visit even at the same address.

On the web, neither adds an entry to the browser's history, and nor does `reset` in an action. The address changes in place, so the browser's Back button skips the page that was there. A `link` that `navigate=follow` handles does add an entry, even where the new page takes the place of the one on top, and Back returns to the page with the link.

Neither step tells a screen reader that the page is a different one. On iOS, VoiceOver stays where the button was and says nothing. Say it in a [live region](accessibility.md#announce-a-result) of the root component, outside the `outlet`, because a region on the page itself is new too. Set its text in the action that steps, as in `heard = "Message 3 of 12"`.

### Replace a screen under the current one

A draft can finish saving while another screen covers it. `replaceCovered(nav, visit, location)` changes the draft's screen where it is in the stack, so a swipe back shows the saved document from its start. Take the visit's ID, `top(nav).id`, when the save starts:

```contract
routes nav:
  inbox "/" Inbox
  draft "/draft" Draft
  document "/documents/:id" Document
  contact "/contact" Contact

type Saved = { id: string }

source upload(text: string) -> Saved:
  url "https://mail.example/documents"
  method "POST"
  body json

component App:
  state draftVisit = -1
  mutation saved as shape Saved
    then showSaved
  action save(text: string):
    draftVisit = top(nav).id
    send saved = upload(text)
  action showSaved(reply: Saved):
    nav = replaceCovered(nav, draftVisit, path("document", reply.id))
  action follow(url: string):
    nav = go(nav, url)
  provide:
    save = save
  view:
    main navigationKey=`${top(nav).id}` navigate=follow width="100%" height="100%" position="relative":
      outlet

component Inbox:
  view:
    column position="absolute" inset=0:
      h1 "Inbox"
      link "New draft" href=path("draft")

component Draft:
  inject:
    save: action(string)
  state text = ""
  view:
    column position="absolute" inset=0:
      h1 "Draft"
      input bind=text aria-label="Message"
      button "Save" press=save(text)
      link "Contact" href=path("contact")

component Document(id: string):
  view:
    column position="absolute" inset=0:
      h1 `Document ${id}`

component Contact:
  state note = ""
  view:
    column position="absolute" inset=0:
      h1 "Contact"
      input bind=note aria-label="Note"
```

The contact stays on screen with its note and its scroll position. The document gets the visit ID that `replace` would give it: another route, path parameter or `identity` query is a new visit.

Only a visit under the top of the selected stack changes. Otherwise the router stays as it is:

- The person went back from the draft. A later visit to `/draft` has another ID, so a late reply leaves it alone.
- The draft is on top. Use `replace` for that case, as in `nav = top(nav).id == draftVisit ? replace(nav, url) : replaceCovered(nav, draftVisit, url)`.
- The draft is in the stack of another tab.

The first screen of a stack can change only to a [peer](#change-a-filter-or-section) of its tab. If `replace` or `replaceCovered` tries to change it to another route, the router stays as it was. The same happens when no route matches and the app has no `notfound` route. The action keeps its other writes, including those after the call.

`replaceCovered` also checks the whole address before changing the stack. A bad parameter value, an undeclared query parameter or a malformed address leaves the visit alone. On the web, the console reports what went wrong and how to fix it.

For example, press **New draft**, **Save and view contact**, then **Finish save**. The reply names `/documents/x`, but `id` must be an unsigned integer. Both writes in `finish` take effect, so Contact shows “Saved, replies 1”. **Back** still opens the draft. Change `x` to `7` and repeat to open the document instead.

```contract
routes nav:
  inbox "/":
    draft "/draft"
    contact "/contact"
    document "/documents/:id: uint"

component App:
  state draftVisit = -1
  state saved = false
  state replies = 0
  action edit:
    nav = push(nav, "/draft")
  action save:
    draftVisit = top(nav).id
    nav = push(nav, "/contact")
  action finish(url: string):
    saved = true
    nav = replaceCovered(nav, draftVisit, url)
    replies = replies + 1
  action goBack:
    nav = back(nav)
  view:
    main:
      h1 top(nav).name
      if top(nav).name == "inbox":
        button "New draft" press=edit
      if top(nav).name == "draft":
        button "Save and view contact" press=save
      if top(nav).name == "contact":
        button "Finish save" press=finish("/documents/x")
        button "Back" press=goBack
      if saved:
        text `Saved, replies ${replies}`
```

A failed `path()` stops the action before the router gets an address. The whole action also rolls back if a route reaches the top with invalid parameters, for example after `push(nav, url)` with `url` equal to `"/documents/x"`.

On the web, the browser can change only the current history entry. The draft's entry keeps its old address until you return to it. For example, if the save returns `7`, Back from Contact opens `/documents/7` and corrects the address. This also works after a reload or a jump back from another site. If a second save replaces Document 7 with Document 8 while Contact is still open, Back opens `/documents/8`. Forward returns to the same visit to Contact. If the browser discards the history entry’s state and blocks tab storage, only the original address remains.

If you change only the fragment, as in `nav = replaceCovered(nav, draftVisit, "/draft#saved")`, Back opens the same draft at its new address. A link to `/draft` still opens a draft.

### Change a filter or section

A filter or a segmented control can keep its choice in the page's query. `replace` then changes the address without adding a page. Here the text in the search field stays when the reader switches sections:

```contract
routes nav:
  library "/" Library
  book "/book/:id" ?section: string = "overview" Book

component App:
  view:
    main width="100%" height="100%" position="relative":
      outlet

component Library:
  view:
    column position="absolute" inset=0:
      h1 "Library"
      link "Book 7" href=path("book", "7")

component Book(id: string, section: string):
  state query = ""
  action show(next: string):
    nav = replace(nav, path("book", id, section=next))
  view:
    column position="absolute" inset=0:
      h1 `Book ${id}`
      row role="group" aria-label="Section":
        button "Overview" press=show("overview") aria-pressed=(section == "overview")
        button "Notes" press=show("notes") aria-pressed=(section == "notes")
      input type="search" bind=query aria-label=`Search ${section}`
```

To start each section with an empty search field, mark the parameter with `identity`: `?section: string = "overview" identity`. A change of its value is then a new visit.

From `/book/7?section=overview`, `replace` does this:

| New address | `section` | Visit ID and the page's state |
| --- | --- | --- |
| `/book/7?section=notes` | Ordinary | Kept |
| `/book/7?section=notes` | Marked `identity` | New |
| `/book/8?section=overview` | Either | New |

The visit ID is `top(nav).id`. State or an element that you key by it lasts as long as the visit.

For filters with separate paths, mark each alternative root of a tab with `peer`. Give it a literal path and put it directly under the tab.

```text
routes nav:
  tab home "/"
  tab feed "/feed":
    newest "/feed/new" peer
    following "/feed/following" peer
```

In Feed, use `nav = replace(nav, "/feed/new")` to change the filter and `nav = replace(nav, "/feed")` to return to the default. Each change of route starts a new visit at depth one. Back skips earlier filters and the other tabs keep their stacks. A link to `/feed/following` opens Feed with just that visit. A detail nested under a peer opens above it. A peer cannot be a `split` itself, but a route under it can.

## Tabs

`tab mail "/"` declares a tab, and the routes indented under it belong to its stack. `select(nav, "mail")` shows a tab as the person left it. Selecting the tab that already shows returns it to its first screen. With `outlet`, each tab button needs `aria-controls="panel-<tab name>"`.

The first tab's path must be `/`, or the app needs a `notfound` route.

On the web, a link can open a page over a different tab. In the mail app, `/message/1` opens over Mail. To open it over Search, add the encoded path of that tab as `_context`. At `/message/1?_context=%2Fsearch`, `top(nav).tab` is `"search"` and `depth(nav)` is `2`.

A tab bar is native on iOS and on macOS, but each asks for different content:

| Host | When it draws its own control |
| --- | --- |
| iOS | A horizontal bar with at least two visible tabs becomes a `UITabBarController` when each tab has a name and an icon: a symbol, a bundled PNG or a photo from the web. For an icon alone, supply the name with `aria-label`. |
| macOS | A row of at least two text-only tabs, one of them selected and with no gap between them, can become an `NSSegmentedControl`. [Tabs and segmented choices](controls.md#tabs-and-segmented-choices) lists what else keeps it a drawn row. |
| Web, Android, Linux, Windows | Never. The row is drawn as you wrote it. |

So the example has a native tab bar on iOS and a drawn row on the Mac. Without the images it is the other way around.

- From iOS 26 the tab bar floats, and by default each page ends above it. For lists that show through under the bar, write `viewport-fit="cover"` on the root. Then also set `navigationScroll` on each `modal` page to the `id` of its `scroll`, or the sheet can open with its first lines under its header.
- On iOS, a tab's icon can be [a photo at an `https://` address](../../@main/contract/reference/docs/recipes/tabs.md) in a [standalone app](platforms/ios.md#build-a-standalone-simulator-app), in `exact dev ios` and in a Simulator app that `exact build ios` stamps. For the last two, the app must not link the [module SDK](platforms/ios.md#build-the-app), as an app with its own native module does.
- A photo leaves the bar as you wrote it in a stamped device app, and in an app with a canvas, a collection or a declared game world.
- The icon must be a direct child of the tab. It can be a component whose root is the `image`, such as `Icon(src="assets/home.png")`. With a box around the image, iOS keeps the row as you drew it.
- Text inside a box in a tab, such as `row: text "3"`, is its badge on iOS.
- `aria-label` on a tab is what VoiceOver says in place of the visible text. The bar and the sidebar keep showing the text.
- `inert` on a tab, or on the `tablist`, keeps it in the bar and in the sidebar, but VoiceOver and the keyboard pass it. The screens in the tab stay.
- `rel="search"` marks one tab as the search tab on iOS 18 and later. On the web, Linux and Windows, which draw the row as you wrote it, that tab looks and works like the others. On iOS, to let Cancel in the search field go back to the tab that the search was opened from, see [Return from a search tab](../../@main/contract/reference/docs/recipes/tabs.md#return-from-a-search-tab).
- On a web page, a `button role="tab"` accepts `rel=""`, `rel="search"` and `rel="search action"`. The words can come in either order. Case and repetition make no difference. The HTML button omits `rel`. A link keeps its link types.
- iOS 26 sets the search tab apart from the others. iOS 27 keeps it among them. Write `tabPlacement="separate"` on the tab to set it apart there too. Before iOS 26 there is no such look. The other hosts refuse the word, and so does a tab without `rel="search"`.
- `appearance="none"` on the `tablist` keeps your own drawing on iOS. There or on a `tab`, it also removes the line that Android draws under the selected tab, as a border of your own does.
- iOS does not show a row between the pages and its tab bar, such as "No connection" or a player. The bar covers the row, and its space stays empty. Write `navigationTabAccessory=true` on the row, and iOS 26 and later show it in a capsule above the tabs. For an earlier iOS, put the row inside each page.
- To adapt a player in a standalone UIKit app without Canvas, give the accessory row `id="player"` and declare `type Bars = { tabAccessoryEnvironment: string? }`. Inside the component, read `resource bars = exactGeometry("player") as shape Bars`. Keep Play in the row and hide secondary text when `(bars.tabAccessoryEnvironment ?? "regular") == "inline"`. UIKit reports `"regular"` when the accessory has its own row. Before iOS 26 or outside an active accessory, the value is `none`. To test both placements, override the accessory trait on the mounted UIKit strip. In the iOS 27 simulator probe, programmatic scrolling kept the strip regular at both text sizes. Explicit trait overrides changed the reading to inline and back while Play kept focus.
- `toolbarPlacement="sidebar-adaptable"` on the `tablist` asks for a sidebar. On iOS 18 and later a person can turn the tab bar of a wide iPad window into one and back. iPadOS picks the one that shows first. The selected tab and the screens in it stay, also if other tabs come, go or change their names. A narrow window and an iPhone keep the ordinary bar.
- On iPadOS 18 and later, use `row role="tablist" id="workspace" toolbarPlacement="sidebar-adaptable customizable"` for the first native tab bar outside the keyed screens. Each visible tab needs an icon and a name, either visible text or an `aria-label`. Keep the row’s literal `id` and each tab’s distinct literal `id` stable across updates. For example, give Library `id="library" toolbarPlacement="fixed"` to keep it in place and Stats `id="stats" toolbarPlacement="optional"` to start it in the sidebar. UIKit remembers where people put Stats even if you translate its label. Reset restores the current defaults. One `rel="search"` tab can omit its ID and uses the system placement.
- A long press or a secondary click on a tab opens the menu that its [`contextPopover`](interactions.md#open-a-menu-from-a-tab) names, and a tab with `dropAccept` [takes what is dragged](interactions.md#drop-on-a-tab), in the bar and in the sidebar.
- On iOS 18 and later, a tab of the native bar can leave the bar while the window has a compact width. For example, give Library `id="library"` and History `id="history" toolbarPlacement="compact-in(library)"`. At a compact width, the bar leaves History out and highlights Library while History is selected. Put a link to History on a Library page, so people can still reach it. While Library itself is hidden, History shows in the bar.
- For `compact-in`, both tabs need unique literal `id`s in the same horizontal `tablist`, and the named tab takes no `toolbarPlacement` of its own. The web, Android, macOS, Linux and Windows refuse it, and every host refuses a value chosen by a condition. In a shared app, write the History button twice: with the placement under `if page.platform == "ios":`, and without the placement and the `id` under `else:`, with `page` from [`exactPage()`](../../@main/modules/BUILTINS.md).
- To hide a tab, set `display="none"` on it. An `if` around it changes which tabs exist.

On macOS, `toolbarPlacement="sidebar-adaptable"` moves a tab bar whose tabs each have a symbol or bundled PNG out of the page and into the sidebar of the window, with their images, badges and order. The page gets the rest of the width. The arrow keys choose a tab. The button in the toolbar, **View > Show Sidebar** and Control-Command-S hide the sidebar and show it again. The main window and each [named window](windows.md#ways-to-open-one) remember the width of their sidebar and whether it was hidden. A page that hides the `tablist` hides the sidebar with it, and the button too.

On a Mac, if any tab has an `https://` photo, the whole bar stays in the page.

For a sidebar with your own controls, use [`aside toolbarPlacement="sidebar"`](../../@main/apps/custom-sidebar/app.contract). On macOS, Linux and Windows, the first visible such aside on an uncovered screen gets the pane. A visible native tab sidebar takes precedence. Other asides stay in the page. Use `appearance="none"` to keep an aside in the page everywhere. On the web and on hosts without a native sidebar, all asides stay in the page. On macOS and Linux they also stay there in an app with a collection or an account, and on Linux in one with a drawing, a game, or signed updates without `dataActor` or compiled app code. A Linux app needs [presenters with the `custom-sidebar` feature](platforms/linux.md#show-a-sidebar).

The page gets the remaining space, but `exactViewport()` reports the full window width. If you show the aside at 700 points or wider, opening it in an 860-point window or dragging the divider leaves the reported width at 860. Narrowing the window below 700 hides the aside.

On macOS and in a wide iPad window on iPadOS 18 or later, the sidebar can list links below the tabs, such as favorites. After the `tablist` with `toolbarPlacement="sidebar-adaptable"`, add one `column toolbarPlacement="sidebar"` in the same parent. Name each section with `aria-label`:

```text
column toolbarPlacement="sidebar":
  section id="favorites" aria-label="Favorites" toolbarPlacement="sidebar-collapsed":
    for d in decks key=d.id:
      link d.name href=path("deck", d.id)
    button "New Deck" press=newDeck
```

- Put each `link` and `button` directly in the section. A `link` becomes a row, and a `button` becomes an action of the section.
- `sidebar-collapsed` starts the section closed on macOS and iPadOS 26.1 or later. Give each section a stable, unique `id` so a Mac window remembers whether you left it open.
- On Mac, click the disclosure triangle or use Up and Down to reach the heading. Right opens it and Left closes it. From a link, Left moves to the heading. Hover over the heading to show its buttons, or press Return on the heading for the first action. Opening a sheet keeps the deck selected.
- These rows appear only in the sidebar. Repeat important links in a page for an iPhone and for windows that show the tab bar.
- The web, Android, Linux and Windows refuse `sidebar` on the column and `sidebar-collapsed` on its sections. In a shared app, write the column under `if page.platform == "ios" || page.platform == "macos":`, with `page` from [`exactPage()`](../../@main/modules/BUILTINS.md), and show ordinary links in the page on the other hosts.

On macOS and iPadOS 18 or later, the same sidebar column can also hold one `header`, one `footer` and one toolbar with your own content. Put each one directly in the column:

```text
column toolbarPlacement="sidebar":
  header:
    text "Profile"
  section id="decks" aria-label="Decks":
    for d in decks key=d.id:
      link d.name href=path("deck", d.id)
  footer:
    text "Last sync today"
  row role="toolbar" toolbarPlacement="bottom":
    button "Account" aria-keyshortcuts="Mod+J" press=account
```

- The `header` shows above the tabs and the `footer` below the sections. Both scroll with the rows.
- The toolbar stays at the bottom of the sidebar while the rows scroll. It needs both `role="toolbar"` and `toolbarPlacement="bottom"`.
- Hiding the sidebar removes its controls from the focus order. On Mac, Command-J still opens Account. On iPad the shortcut works only while the sidebar is visible. Repeat Account on the page for people using the top bar or an iPhone.

The `tablist` itself can keep `sidebar-adaptable` on both iOS and macOS.

The web, Android, Linux and Windows refuse `sidebar-adaptable`, so an app for them too writes `toolbarPlacement=(page.platform == "ios" || page.platform == "macos" ? "sidebar-adaptable" : "")`, with `page` from `exactPage()`. For a Mac that keeps the row in the page, leave `"macos"` out.

A page can hide its own copy of these links while the sidebar shows the sections. Give an element in the tab's page an `id`, and read the bar from there:

```contract
type Bars = { tabBarPlacement: string?, isTabBarShowingSections: bool? }

component Library:
  resource bars = exactGeometry("library") as shape Bars
  view:
    column id="library":
      if !(bars.isTabBarShowingSections ?? false):
        link "Birds" href="/deck/birds"
```

- On iOS, `tabBarPlacement` is `"top"`, `"bottom"`, `"leading"`, `"trailing"` or `"sidebar"`. On macOS it is `"sidebar"` while the sidebar of the window shows the tabs.
- `isTabBarShowingSections` is true while a Mac or iPad sidebar shows sections, even when they are closed. For any other visible bar or sidebar it is false.
- Both are `none` before iOS 18, while the native bar or sidebar is hidden, and for an element outside the page of the selected tab. On macOS they are also `none` while the tabs stay in the page.

The web, Android, Linux and Windows refuse these two fields. So do an iOS app with a `canvas` and a UIKit app of your own that embeds an Exact session. For an app that also runs on the other hosts, put this `Library` in `library.ios.contract` and one that always shows the link in `library.contract`, and [choose the file by platform](contract.md#use-another-file-on-one-platform).

[Recipe: tabs](../../@main/contract/reference/docs/recipes/tabs.md) has a tab bar that shrinks as the page scrolls.

## Show a list beside its detail

`split` on a route's line shows that route and the screen below it side by side:

```text
tab mail "/" split width=320 minWidth=700 empty=NoMessage Mail:
```

| Field | Meaning | Default |
| --- | --- | --- |
| `width` | The list's width | 320 |
| `minWidth` | The window width at which the split opens | 600 |
| `minPane`, `maxPane` | The smallest and largest list widths. Set both to allow resizing. | |
| `empty` | A component for the detail side while nothing is open. It can keep local state. | Blank |
| `default` | A child route whose view fills the detail while the list is open. Choose either `default` or `empty`. | Blank |

To show All Decks beside the library, name its route on the split.

```text
routes nav:
  library "/" split Library width=240 minWidth=600 default=all:
    all "/all" Decks
    deck "/deck" Deck
```

At `/`, a wide window shows the library and All Decks. Put the [header](#what-a-header-becomes) first in the outer column of `Decks`. The [iPad example](../../@main/apple/tool/tests/navigation/panes/decks.contract) uses this header above a scrolling list.

```text
header:
  button "Settings" press=settings
  h2 "All Decks"
  button "Add" press=add
  input type="search" aria-label="Find decks" value=query input=search aria-controls="matches" searchResultsPlacement="detail"
if query != "":
  column id="matches":
    text `Matches for ${query}` height=44
```

On iPad, the detail's navigation bar shows the title, buttons and search field without a Back button. Search results appear over the list in the same column. When you dismiss the Settings sheet, the list keeps its scroll position.

On macOS the toolbar uses the All Decks header, with no Back button. The Mac toolbar keeps a [wordmark](#what-a-header-becomes) centered over the detail and gives the buttons priority when space runs short.

A narrow window shows the library and its header first. Opening `/deck` replaces the default view. The deck stays open as the window narrows or widens. Back returns to `/` in one step. Opening `/all` explicitly gives All Decks its own visit even in a narrow window.

The default leaves the URL and `top(nav)` at the library. In `Library`, mark the row for the current page using the split width and the route together.

```text
derive selected = top(nav).name == "all" || (top(nav).name == "library" && !splitCollapsed(nav, "library"))
view:
  link "All Decks" href="/all" aria-current=(selected ? "page" : "false")
```

Use an `outlet` and a direct child page without parameters, a guard, a presentation or another split. For a child declared in a route fragment, use its local name, such as `default=all` for `library.all`. Only one direct child can have that name.

The component must work without route props, resources, mutations or values supplied by the list. Provide shared values from the app root. A guard on the split also protects its default. The default and an explicit visit have separate state.

On the web the default shows its header and actions in the page. Windows refuses the empty pane. Android refuses the `splitCollapsed` call in this example.

For example, `library "/" split Library width=440 minPane=390 maxPane=610 empty=Empty:` starts the list at 440 points. Drag its edge to give the list between 390 and 610 points. The article wraps to fit the remaining space. Opening another article keeps the chosen width. A smaller window can temporarily narrow the list.

| Host | List width |
| --- | --- |
| Web | Drag the divider. |
| iPadOS 26 or later | Drag the edge between two columns in a regular-width window. |
| macOS | Drag the divider or use Tab to focus it and press Left or Right. Double-click to return to `width`. The main window and each named window remember the width for each split across launches. |
| Earlier iPadOS, Android, Linux and Windows | The declared width stays fixed where the host shows a split. |

On iPad, `exact dev ios` and apps stamped by `exact build ios` show both columns when the window is wide enough. Dragging the edge between columns on iPad requires a [standalone build](platforms/ios.md#link-the-whole-app-from-a-checkout). If Exact warns that an older host lacks the split presenter, [update the host pack](platforms/ios.md#build-the-app).

Below `minWidth`, the app shows one screen at a time, and the message opens on top of the list. An open message stays open when the window changes size. Without `minWidth`, an iPad also shows one screen while its window is compact, as in Slide Over.

- The split needs a route line. A list and a detail in one window do not split by themselves.
- The detail must be a route indented under the split route, and not a `modal` one (`route-split-leaf`).
- A split can hold one more split, for three columns.
- Windows refuses `empty`.

A page can change its own column while the split is open. Give the outermost element of the list's page a computed `navigationSplit`. This works in an `outlet` and in a hand-written stack:

```text
derive pane = closed ? "collapsed" : wide > 0 ? `${wide}` : "none"
```

```text
column navigationKey=`${e.id}` navigationSplit=pane:
```

- `"collapsed"` hides the column, and the page above it takes the room. The list keeps its state. With three columns, the second list stays beside the detail.
- A width such as `"280"` replaces `width`, between `minPane` and `maxPane` if the route has them. If the columns ask for more than the window has, the later ones get what is left. The list cannot be dragged while its page sets the width.
- `"none"` returns to `width`, or to the width the person chose.

The columns move at once, and the URL stays the same. Each visit to the list has its own value. `splitCollapsed` does not change when a page hides its column.

`navigationSplit="split"` on the first pane of a hand-written stack means the same as the route line. Without a split route, `navigationSplit=320`, with a number, splits only the published web page, from 900 pixels. iOS, macOS and Android ignore it, and Linux and Windows refuse it. Linux takes `"none"` there.

To choose a layout from a pane’s actual width, read `exactSurface("exact.navigation")` in the component that owns the router. Use an `outlet` or give both the root and the visit panes a `navigationKey`.

```text
type Pane = { id: string, interactive: bool, width: number }
type Visible = { entries: Pane[] }
component App:
  resource panes = exactSurface("exact.navigation") as shape Visible
```

On iOS and macOS, the record appears after the first scene in both `exact dev` and standalone builds. Use an app without a collection. On iOS, a custom Canvas drawer or a GPU world also rules out this reader. Android, Linux and Windows refuse this reader.

On a live standalone web page with the `app-sources` module, [turn on browser measurements](../../@main/web/INTERACTIONS.md#find-the-width-of-a-visible-pane) by setting `web_routes.report_visible_visits` to `true` in `app.json`. Leave it off if the host supplies its own record. While the browser or an Apple app measures panes, a host write cannot replace or clear the measurements.

`panes.entries` lists visits in stack order. A pane must have some area on screen. A partially clipped pane reports its full width in points on Apple platforms or CSS pixels on the web. An empty detail has no visit. A sheet or an open modal dialog leaves the visit behind it in the list with `interactive` set to `false`. A full screen removes the visits behind it until it closes. Apple platforms measure the pane where layout places it, so a `transform` on a pane changes neither its width nor its place in the list.

### Three panes that become two, then one

A mail app shows folders, letters and the open letter in a wide window. A middle width has room for two, and there the folders are the ones to hide. `minWidth` alone cannot do that. The folders' split cannot need a wider window than the split inside it (`route-split-width`), so the folders would stay, and the letter would cover the list.

Give both splits the same `minWidth`, and hide the folders with `navigationSplit="collapsed"` until the window is wide enough for three:

```contract
routes nav:
  folders "/" split width=220 minWidth=720 empty=NoLetter Folders:
    letters "/f/:folder" split width=340 minWidth=720 empty=NoLetter Letters:
      letter "/f/:folder/:id" Letter

type Port = { width: number }

component App:
  state side = false
  resource port = exactViewport() as shape Port
  derive foldersPane = port.width >= 1080 || side ? "none" : "collapsed"
  action follow(url: string):
    side = false
    nav = go(nav, url)
  action toggleSide():
    side = !side
  provide:
    foldersPane
    width = port.width
    toggleSide
  view:
    main navigationKey=`${top(nav).id}` navigate=follow position="relative" width="100%" height="100%":
      outlet

component Folders:
  inject:
    foldersPane: string
  view:
    column testId="folders" navigationSplit=foldersPane position="absolute" inset=0 background-color="Canvas":
      header:
        h1 "Folders"
      for f in ["inbox", "done"] key=f:
        link f href=path("letters", f) testId=`folder-${f}` padding=12

component Letters(folder: string):
  inject:
    width: number
    toggleSide: action()
  view:
    column testId="letters" position="absolute" inset=0 background-color="Canvas":
      header:
        if width < 720:
          link "Folders" href=path("folders") navigationBack="back" testId="to-folders"
        elif width < 1080:
          button "Folders" press=toggleSide testId="show-folders"
        h1 folder
      scroll flex=1 min-height=0 width="100%":
        column:
          for n in ["1", "2", "3"] key=n:
            link `Letter ${n}` href=path("letter", folder, n) testId=`letter-${n}` padding=12

component Letter(folder: string, id: string):
  view:
    column testId="letter" position="absolute" inset=0 background-color="Canvas":
      header:
        link "Back" href=path("letters", folder) navigationBack="back"
        h1 `Letter ${id}`
      text `The letter ${id} of ${folder}.` padding=12

component NoLetter:
  view:
    text "Choose a letter" testId="none"
```

- From 1080 points the window shows all three, from 720 points the letters and the open letter, and below that one page.
- In the middle width, the **Folders** button brings the folders back beside the letters. Opening a link hides them again.
- The open letter stays open at every width. On a phone, **Back** goes to the letters, and there **Folders** is a link that goes back to the folders.

```contract-test
test "Three panes, then two, then one":
  size 1200x800
  at "/f/inbox"
  clock settle
  expect layout "folders" width == 220
  expect layout "letters" width == 340
  expect text "none" == "Choose a letter"
  tap "letter-2"
  clock settle
  expect layout "letter" width == 640
  resize 900x800
  clock settle
  expect layout "letters" width == 340
  expect layout "letter" width == 560
  tap "show-folders"
  clock settle
  expect layout "folders" width == 220
  resize 390x800
  clock settle
  expect layout "letter" width == 390
  back
  clock settle
  expect layout "letters" width == 390
  tap "to-folders"
  clock settle
  expect layout "folders" width == 390
```

### Show the list as a sidebar

On an iPad or a Mac, use `listStyle="sidebar"` for the destinations of a split. The selected row identifies the first detail route in the next column.

```contract
routes nav:
  library "/" split Library width=240 minWidth=600 empty=NoDeck:
    deck "/deck/:name" Deck
    cards "/deck/:name/cards" ?q: string = "" Cards
    compose "/compose" modal Compose

component App:
  action follow(url: string):
    nav = (top(nav).name == "deck" || top(nav).name == "cards") && url.startsWith("/deck/") ? replace(nav, url) : go(nav, url)
  view:
    main navigationKey=`${top(nav).id}` navigate=follow width="100%" height="100%":
      outlet

component Library:
  action compose:
    nav = push(nav, "/compose")
  view:
    column navigationScroll="decks" height="100%":
      list id="decks" listStyle="sidebar" flex=1 min-height=0:
        section:
          header:
            text "Decks"
          link "Birds" id="deck-birds" href="/deck/birds"
          link "Trees" id="deck-trees" href="/deck/trees"
        section:
          button "New Deck" press=compose

component NoDeck:
  view:
    text "Choose a deck"

component Deck(name: string):
  view:
    column:
      text name
      link "Cards" href=path("cards", name, q="owl")

component Cards(name: string, q: string):
  view:
    column navigationSource=`deck-${name}`:
      text `Cards in ${name} matching ${q}`

component Compose:
  action done:
    nav = back(nav)
  view:
    button "Done" press=done
```

- Give the list an `id` and name it in `navigationScroll` on the split’s primary page. Keep the two names in sync if you compute them. The compiler refuses the style outside a split.
- By default, the sidebar selects the one link whose `href` matches the whole address of the first page in the next column. Two matches or no matches leave the list unselected.
- To keep Birds selected at `/deck/birds/cards?q=owl`, give the link a unique `id` and name it in `navigationSource` on the root of Cards. This works even when the app opens directly at that address. The link still opens `/deck/birds`. If the source is missing or isn't a local link in this list, the whole address decides.
- A sheet or a page pushed by the detail leaves the selection and scroll position in place.
- In this example, choosing a sidebar link calls `follow`. If the top route is `deck` or `cards`, `follow` replaces it with the link’s destination. Choose Trees from `/deck/birds` and the detail changes to `/deck/trees`. The selection moves from Birds to Trees. Without `follow`, Trees opens on top of Birds and Birds stays selected.
- On iPadOS 26 or later, select Birds and choose **Sidebar and detail** in the VoiceOver rotor. Swipe down from Birds to reach Cards, the first enabled control on the visible detail page. Swipe up from Cards to return to Birds. Select Trees and the same gesture returns to Trees. Start each jump on one of those two controls. The rotor disappears when the sidebar is hidden or overlays the detail, the panes fold together, a sheet or dialog covers either pane, or the detail has no enabled control. On a Mac, the same pair appears as linked elements.
- On macOS 26 or later, when the split fills the window, the system draws the sidebar behind the window controls and down to the bottom edge. Leave the primary page’s background clear. To use your own colour, set `background-color` on the `column` with `navigationScroll`. Give it `height="100%"` to fill the pane even with one row.
- On a Mac, click a destination to give the list the keyboard. Type the start of a title to open the first matching link and scroll it into view. For example, type `tre` to reach Trees past Travel. Section headings and counts do not take part. When a search field has focus, typing edits the search.
- Up and Down open the link above or below. Option-Up and Option-Down go to the first and last links. Tab stops once for the destinations. Use a `button` for a sheet so that it has its own Tab stop and the arrow keys skip it.
- On a Mac the list can also be the middle column of a nested split. Rows, symbols and labels follow “Sidebar icon size” in System Settings. Changing the size keeps the selected row in view.
- While the window shows one screen at a time, no row is selected and the links push. An iPhone and a narrow iPad window then show inset cards.
- The sidebar appearance on iPad requires iOS 26 or later and an app that [links the whole of Exact](platforms/ios.md#link-the-whole-app-from-a-checkout).
- The web, Android, Linux and Windows refuse `"sidebar"`. Use `"inset-grouped"` there, and [choose the file by platform](contract.md#use-another-file-on-one-platform).

To suggest a colour for just the icon, put `-exact-symbol-color-rendering-mode="preferred"` on the symbol. With Multicolor selected on a Mac, the folders use their own colours. Choose a single accent in System Settings and both use it. The focused selection shows a white icon and an inactive sidebar dims its icons. On iPad the suggested colour applies directly. Omit the mode to keep a fixed colour.

```text
link href="/deck/birds":
  image "symbol:sf/folder" aria-hidden=true color="-exact-system-orange" -exact-symbol-color-rendering-mode="preferred"
  text "Birds"
link href="/deck/trees":
  image "symbol:sf/folder" aria-hidden=true color="-exact-system-green" -exact-symbol-color-rendering-mode="preferred"
  text "Trees"
```

To draw attention to one count, import `use Count from "exact:content"` and put the count after the title in each link.

```text
link href="/due":
  text "Due today"
  Count(value=3, prominence="increased")
link href="/archive":
  text "Archived"
  Count(value=128, prominence="decreased")
```

An increased count has a filled background. A decreased count uses plain secondary text, the usual look on iPad and Mac. Omit `prominence` for the platform default. Zero disappears. A narrow row shortens the title first. VoiceOver reads the title and number once unless the link supplies its own `aria-label`.

If picking another row would throw away a draft, put `-exact-confirm-leave` on the root of the routed editor. On iOS, iPadOS and macOS the editor can keep the draft in its own state. For example, give the deck above a title field.

```text
component Deck(name: string):
  state draft = ""
  view:
    column -exact-confirm-leave=(draft != ""):
      text name
      input bind=draft aria-label="Title" placeholder="Title"
```

With a draft in Birds, picking Trees leaves Birds selected and asks before replacing it. **Keep Editing** leaves the text and history alone. **Discard** opens Trees once. Back asks the same question when it would remove the editor. Resizing the window preserves the visit and asks nothing.

Keep the navigation action simple. The router remembers the move and rolls back other writes in that action. A second selection cannot change the destination while the question is open. A forced reset, such as signing out, clears the request.

On a Mac, Escape chooses **Keep Editing**. A [Mac workspace](platforms/macos.md) with a `saveButton` also offers **Save**. If the write fails, the window shows an error and keeps the editor open. Once the write succeeds and the unsaved indicator clears, the router checks `-exact-confirm-leave` again. If another field still has edits, the window asks again before leaving.

See the [two-note editor](../../@main/apple/tool/tests/navigation/departure/app.contract). For an iOS app with a GPU world, a custom Canvas drawer or a collection session, keep the requested move in root state and apply it on **Discard**. Use the same approach on other platforms.

### Hide the list

On an iPad and a Mac, a person can hide the list to read at the full width of the window. Give them a button, or let the system's own controls do it:

```text
component Article:
  derive hidden = paneHidden(nav, "library")
  action toggle:
    if hidden:
      showPane("library")
    else:
      hidePane("library")
  view:
    button (hidden ? "Show Library" : "Hide Library") press=toggle
```

`paneHidden(nav, "library")` is true while the person has the list hidden, whether they used your button, the system's button, a swipe or a menu. All three calls take the literal name of a route with `split`.

- Hiding the list is no navigation. The address, Back, and the article's scroll position and state stay as they are. The hidden list keeps its own scroll position and state.
- The choice does not depend on the width of the window. While the app shows one screen at a time, `splitCollapsed` is true, `paneHidden` keeps its value, and `showPane` and `hidePane` set what happens when there is room for both again.
- On iPadOS 26 or later the bar has the system's sidebar button. An app that uses one of the three calls keeps the two side by side in portrait too. Where the system has no room for both, it shows the list over the article, and `paneHidden` is false while the list is on screen.
- On macOS a split gets the standard sidebar button, **View > Hide Sidebar** and Control-Command-S automatically. The button stays available while the sidebar is hidden and disappears in a single column. The detail’s title and actions follow the divider. The menu and shortcut act on the key window. Your own command with the same shortcut wins, and the menu item then has no shortcut.
- `navigationSplit="collapsed"`, with which a page hides its own column, does not change `paneHidden`. The list is on screen only while neither hides it.
- Only the first column can hide. On macOS, the main window and each named window remember the View menu choice for each split across launches. If your app calls `hidePane` or `showPane`, it must save that choice itself to keep it across launches. A window without a name starts with the list shown, as does each window on iPadOS.
- The component in `empty` can ask `paneHidden(nav, "library")` and call `showPane`. It reads `nav` but cannot assign it.
- On iOS, run `exact dev ios` with a CLI built from an Exact checkout, which [links the whole app](platforms/ios.md#link-the-whole-app-from-a-checkout), or build [a standalone `core` app](platforms/ios.md#build-the-app). The `exact dev ios` of an installed toolchain and stamped `exact build ios` builds refuse the three calls. `exact check ios` refuses them in an app that uses a collection, draws a canvas from its `data/` crate or declares `worlds`.
- Android, Linux, Windows and the web refuse the three calls (`route-split-target`).

A covered or hidden page keeps its timers and requests running. To pause one of them, use [`visitVisible()`](contract.md#pause-while-a-page-is-covered).

## Sheets

Write `modal` on the route to open a sheet on the web, iOS, macOS and Android. Give the sheet a heading, as in `Compose` above. To choose the opening height on the web, iOS and Android, put it first in `detents`. On Android only a route with `detents` opens as a sheet.

```text
settings "/settings" modal detents="medium,large" Settings
```

On the web, declare a separate route for each sheet you want to stack. For example, push `"/note"` from Home, then `"/note/next"` from Note. Home and Note stay visible behind Next and keep their scroll positions. Only Next takes input. Back returns focus to Note.

```text
routes nav:
  home "/" Home render=build:
    note "/note" modal detents="large" Note render=build:
      next "/note/next" modal detents="medium" Next render=build
```

On iOS, a solid `background-color` on the route's outer element fills the whole sheet, also behind the bar and the home indicator. The bar's title turns light or dark where the system's colour would be hard to read on it. Before iOS 26 it does so only while the page is at its top, unless the bar is `clear` or `opaque`. An element that is translucent, rounded, faded or inset colours only its own box, and the sheet keeps its own background around it. Without a `background-color`, the sheet's look depends on the iOS version:

- From iOS 26, the system's sheet material shows through the page, and through pages without a `background-color` that are pushed inside the same sheet.
- Before iOS 26, the sheet has the background of the system: white in light mode and black in dark mode.

A page that scrolls a list with `listStyle="grouped"` or `"inset-grouped"` gets the system's background for grouped lists instead.

For a solid sheet on every version, write `background-color="-exact-background"` on the outer element of each page in it.

[`color-scheme`](forma.md#light-and-dark) on the same element picks light or dark for the page, its bar and the buttons in it, but not for the sheet material. Set a `background-color` with it, so that light text does not end up on a light sheet.

The bar and the toolbar of a pushed screen follow the `color-scheme` of its outer element too. If such a screen has no `background-color` and its title could not be read on the app's background, the screen gets the background of the system.

In a browser narrower than 840 pixels, `medium` opens halfway up the window. `large` leaves a gap at the top. `120` is 120 pixels high and `45%` is a share of the window’s height. `fit-content` fits the contents. No sheet passes the limit of `large`. With two stops, press Resize or drag the handle to switch heights. From 840 pixels on, the sheet is a centered card.

The browser names the dialog after its heading and moves focus inside. Escape and a press on the dimmed page use the sheet's Back control, if present. Going back in a browser returns focus to the opener, unless the action also calls `focus` or `selectText`:

```text
action choose:
  nav = back(nav)
  focus("draft")
```

The focus then goes to `draft` at once, and it stays there or where the person moves it next. This also holds for a pushed page and for an action that opens a sheet. In a browser, a modal route is a sheet only over a page that was already on the screen.

Otherwise it shows as a full page, so include a way back such as Cancel. For example, this happens when:

- Someone opens the address directly or reloads it.
- An action starts a new stack with the modal route, as in `nav = reset(nav, path("login"))` after a sign-out.
- An action uses `open` to show the modal route together with a parent page that was not on the screen.
- A guard redirects to the modal route, and no page that was on the screen is left under it.

In a stack that you write with `for e in stack(nav)`, a sheet can change its height while it is open on iOS and Android. Bind `navigationSelectedDetent` on the page's outer element, the one with `navigationKey`, to one of the route's `detents`. The sheet moves when the value changes, and a person can still drag it elsewhere. To ask for the same height again, also bind `navigationDetentRequest` to a number and raise it. `navigationGrabber="visible"` or `"hidden"` shows or hides the handle:

```text
column navigationKey=`${e.id}` navigationSelectedDetent=(editing ? "large" : "medium") navigationGrabber="hidden":
```

On iOS, Android and the web, a page can also change which heights its sheet offers while it is open. List every height on the route line, then bind `navigationDetent` on the page's outer element to the ones available now. This sheet has no 120-point stop while its text is being edited:

```text
lookup "/lookup" modal detents="120 medium large" undimmed="120"
```

```text
column navigationKey=`${e.id}` navigationDetent=(editing ? "medium large" : "120 medium large"):
```

- Name heights from the route's `detents`, spelled the same way and each once. Every possible value must be written out in the app, and none can be empty. In a conditional, either branch can list the heights in any order. The route sets their order.
- In a tab, put the same binding on the keyed page inside `for e in t.stack key=e.id:` under `for t in nav.tabs key=t.name:`. If a page serves several sheet routes, each needs `detents` for a computed list. Use a test such as `if e.name == "lookup" || e.name == "notes":` to limit the binding to those routes.
- For a single literal, write the heights from shortest to tallest, as in `navigationDetent="medium large"`. In that literal, keep point heights separate from `medium` and percentages.
- If the current height is no longer offered, the sheet moves to the next taller one, or to the tallest that is left. When the height is offered again, the sheet stays where it is. To move it back on iOS and Android, also bind `navigationSelectedDetent`.
- On iOS, while the `undimmed` height is not offered, the page behind is dimmed and takes no touches. On Android and the web it never takes them.
- A `navigationSelectedDetent` that is not offered is ignored.
- The page stays open and keeps its text and scroll position.
- In a browser at least 840 pixels wide the sheet is a centered card, and the list changes nothing.
- In a browser, a page that computes `navigationPresentation` has no Resize handle. If its list starts with `medium` or `fit-content`, it has that height. Otherwise it is as tall as `large`.

On Android a sheet ends at the status bar and the navigation bar, also with `viewport-fit="cover"`, so `var(--exact-safe-area-inset-top)` is 0 on its pages.

To let the sheet reach the top edge of the screen on Android, add `navigationFullSizeContent="true"` to the same outer element:

```text
column navigationKey=`${e.id}` navigationFullSizeContent="true" background-color="-exact-background" position="absolute" inset=0:
```

- At a stop as tall as the window, such as `large`, the sheet's background goes on behind the status bar and the camera cutout. The page, or its `header`, still starts below the status bar, so do not add padding for it. A lower stop looks the same as without the attribute.
- The upper corners are square at the top of the screen and round again as the sheet is dragged down. A `border-radius` on the page keeps its own corners.
- The status bar icons become light or dark to suit the sheet's background, and change back when the sheet moves down or closes. On a sheet narrower than the window they stay as they are.
- The first page of the sheet decides for the pages pushed inside it. The value can be computed.
- iOS, macOS and the web accept the attribute on a sheet, and it changes nothing there.

On Android a modal route without `detents` opens as a page in the box that holds the `outlet`, and so does one that shows a `video`. It covers the window only where that box does: a tab bar outside the box stays in view and can be pressed. To cover the bar, give the route `detents="large"`, which opens a sheet up to the status bar, or hide the bar with [`tab-bar = false`](#hide-the-bar-or-make-it-clear) in the page's `chrome`. With `viewport-fit="cover"` a page at the top of the window starts under the status bar. Add `padding-top="var(--exact-safe-area-inset-top)"` to its outer element. On Android a page’s `navigationDetent` can only choose among the `detents` of its route. On macOS, Linux and Windows a page cannot set it.

Three other route options change the presentation.

- `fullscreen` covers the whole window. On Android it opens in the box that holds the `outlet`, as a modal route without `detents` does.
- `modal-on-compact` is a sheet below 600 pixels and an ordinary pushed screen above that.
- `inspector` is a column at the trailing edge, beside the page it belongs to. macOS and iOS 26 or later show the column when that page is the second column of a `split` and the window has room. Everywhere else the route is a sheet, as with `modal`. Nest it under the route of that page.

On iOS and macOS, set the inspector’s width separately from the sidebar’s.

```text
library "/" split Library width=220:
  article "/read" Article:
    details "/read/info" inspector Details width=320 minPane=260 maxPane=420 detents="large"
```

The inspector opens at 320 points. Drag its divider to choose a width between 260 and 420 points. Reopening the inspector keeps that choice. The sidebar stays at 220 points. When the inspector becomes a sheet, only its sheet settings apply, so this example opens at the large detent.

Use `width` alone for a fixed column. Give `minPane` and `maxPane` together for a resizable column. The starting width defaults to 320 points and must fall within the range. Omit all three for the platform’s default, or when targeting a host that always shows a sheet.

On iOS, put `-exact-defer-system-gestures="bottom"` on a full-screen drawing page to let a stroke start at the bottom edge. A repeated swipe can still go Home. The home indicator keeps its usual visibility. Dismissing the page restores the presenter's preference. To request several edges, separate their names with spaces, as in `"left bottom"`. Use physical edges (`top`, `right`, `bottom`, `left`) or `"none"` to clear an ancestor's request.

[Recipe: edit in a sheet](../../@main/contract/reference/docs/recipes/edit-sheet.md) fills a form from a row and saves it.

### Let a page ask for a sheet

In a stack that you write with `for e in stack(nav)`, a page whose route line has no `modal` can still open as a sheet on iOS and macOS. Set `navigationPresentation` to `"modal"` on the page's outer element, the one with `navigationKey`. The value can be computed for each visit:

```text
main navigationKey=`${top(nav).id}` navigationBack="back" width="100%" height="100%":
  for e in stack(nav) key=e.id:
    column navigationKey=`${e.id}` navigationPresentation=(e.name == "add" ? "modal" : "") background-color="-exact-background" position="absolute" inset=0:
```

- On iOS, a keyed page with `navigationPresentation="modal"` can set a literal `navigationDetent="large"`, `"fit-content"` or a list such as `"fit-content large"`. If every sheet route that can show this page declares `detents`, the list chooses among those heights. If any sheet route omits `detents`, the list supplies heights only for routes that omit them. On those routes, `navigationSelectedDetent` selects a height from the page’s list. For `fit-content`, leave out `height` and a full-height `min-height` such as `"100%"` or `"100vh"` so the children set the page’s height. Even with `position="absolute" inset=0` the page measures its content at the sheet’s width. The key must identify a stack entry for UIKit to present a sheet.
- With an empty value, a page whose route line has no `modal` opens as an ordinary pushed screen.
- On iOS, macOS and Android, a computed value works only inside a navigation root: put `navigationKey` on the app's outer root element, or `navigationBack` on an enclosing element. Outside one, the page opens in place.
- The value can read state or `exactViewport()`. An open page then changes its presentation when the value changes.
- On Android the page opens in the box that holds the `outlet`, as a `modal` route without `detents` does. For a sheet with heights there, write `modal` and `detents` on the route line.
- In a browser, a computed `"modal"` makes the page a modal dialog with the size that you give it, not a sheet. The page below stays visible behind it, so set a `background-color`. For a sheet in the browser, write `modal` on the route line and leave out `navigationPresentation`.
- Linux and Windows refuse the attribute.

### Return a choice from a sheet

A screen can open a picker and get the person's choice back. Name the action that receives it in `push`, and pass the value to `back`:

```contract
routes nav:
  card "/" Card:
    decks "/decks" modal Decks

component App:
  view:
    main width="100%" height="100%":
      outlet

component Card:
  state deck = "Inbox"
  action choose(name: string):
    deck = name
  action pick:
    nav = push(nav, path("decks"), result=choose)
  view:
    button `Deck: ${deck}` press=pick testId="deck"

component Decks:
  action travel:
    nav = back(nav, result="Travel")
  action cancel:
    nav = back(nav)
  view:
    column gap=8 padding=16:
      h2 "Choose a deck"
      button "Travel" press=travel testId="travel"
      button "Cancel" press=cancel testId="cancel"
```

The screen that opened the picker gets the choice and keeps its other state. A plain `back(nav)` returns nothing. If the picker was opened by its address or an ordinary link, `back` with a `result` only goes back. The picker route can also omit `modal`.

The compiler checks these rules:

- Both screens are components named in `routes`, and `push` names the picker with `path(...)`.
- The receiving action belongs to the screen that calls `push`. It takes one parameter with a type, and each of its statements assigns that screen's own state. It cannot read route parameters (path or query), injected values or route resources, even through a derive.
- A `push` or `back` with `result` is the only statement in its action.
- A screen can call `back` with a `result` only if some `push` to it has one. The value has the type of the receiving action's parameter, and every such `push` uses the same type (`route-result`).

Only the screen on top can open a picker or return a choice. In a split, the list's screen can open one while nothing is open beside it. Otherwise the press does nothing.

Leaving the picker in any other way cancels: swiping its sheet down, the system's Back, or the browser's Back button. On the web the picker has its own address. After the browser's Back, Forward shows the picker again, but a choice there only goes back. The same holds after a reload, which ends the wait for a choice, and in a second tab that opens the address.

### Close, Cancel and Done with the system's words

On iOS and macOS, a button directly in a route's `header` can say what it is for, and the system names it. Give it `-exact-button-role` and leave out the title and the image.

```contract
routes nav:
  home "/":
    editor "/editor" modal

component App:
  state draft = ""
  action edit:
    draft = ""
    nav = push(nav, "/editor")
  action leave:
    nav = back(nav)
  view:
    main navigationKey=`${top(nav).id}` navigationBack="leave" position="absolute" inset=0:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` position="absolute" inset=0:
          if e.name == "home":
            button "Edit" press=edit
          else:
            header:
              if draft == "":
                button id="leave" -exact-button-role="close" press=leave
              else:
                button id="leave" -exact-button-role="cancel" commandfor="discard" command="show-modal"
              h1 "Editor"
              button press=leave disabled=(draft == "") -exact-button-role="confirm" -exact-return-presses="default"
            input bind=draft aria-label="Name"
            dialog id="discard" role="alertdialog" aria-label="Discard changes?":
              button "Keep Editing" commandfor="discard" command="close"
              button "Discard Changes" destructive=true commandfor="discard" command="close" press=leave
```

| Role | iOS 26 and later | Earlier iOS | macOS |
| --- | --- | --- | --- |
| `close` | An × | An × in a circle | "Close" |
| `cancel` | An × | "Cancel" | "Cancel" |
| `confirm` | A prominent checkmark | A bold "Done" | "Done" |

- The words are in the app's language, on the button, in VoiceOver and in the overflow menu.
- A title replaces what the button shows, as in `button "Save Deck" press=save -exact-button-role="confirm"`. Without a title, an `aria-label` such as "Close Preview" keeps the symbol on iOS and gives the button that name in VoiceOver and in the overflow menu. The Mac shows it.
- The `header` must be the navigation bar of a route in `routes`. If the compiler cannot confirm that, it refuses the role as `lower-route-bar` and says why, for example a second heading or a condition before the `header`.
- The role changes no behaviour. Your `press` or command still closes the sheet, asks or saves.
- Write the role as one of the three words. When it depends on state, put one button in each arm of an `if`, as above.
- The web, Android, Linux and Windows require a title or `-exact-fallback-title`. Android, Linux and Windows show the fallback on an ordinary button. iOS and macOS ignore it.
- On the web, `button press=save -exact-button-role="confirm" -exact-fallback-title="Done"` shows **Done** in the accent color. Cancel uses the same tint at regular weight. Close shows an × with the fallback title as its accessible name. An explicit title replaces the symbol. You can override the defaults with a class or inline styles.

## Test it

Save this test in `app.test.contract` beside the mail app and run `exact test`. The `size` step sets the window width and height.

```contract-test
test "a wide window shows the list, then the message beside it":
  size 1200x800
  clock settle
  expect text "empty" == "No message selected"
  tap "mail-1"
  clock settle
  expect layout "inbox" width == 320
  expect layout "message" width == 880
```

`exact test` does not draw native bars. Run the app on a phone and a Mac to see those.

## Warnings and refusals

| ID | Cause |
| --- | --- |
| `lower-header-unplaced` | The bar has no place for something in the `header`. |
| `lower-header-no-bar` | The `header` has two headings, content and no heading, or a `select` with `optgroup`, so there is no bar. |
| `lower-route-bar` | The compiler cannot confirm that a `header` with `requires="navigation-bar"`, or with a button that has a role, becomes the bar, or `navigationBar` is on an element that is not a route, such as the navigation root. |
| `lower-back-twice` | A pushed screen draws its own Back button and gets the bar's too. |
| `lower-screen-by-state` | Screens are switched with `if`. Use routes, so Back and links work. A panel with `flex-shrink=0` beside the page can switch its content. |
| `lower-route-place` | A pane is not directly inside the navigation root, or a tab has no matching `aria-controls`. |
| `lower-route-scroll` | `navigationScroll` names no scroller in the route. |
| `route-split-leaf` | A `split` route has no screen under it to show. |
