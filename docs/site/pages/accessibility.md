# Accessibility and screen readers

Exact passes names, roles and states to the platform's screen reader: VoiceOver on iOS and macOS, TalkBack on Android, Orca on Linux, and whichever one a reader uses with their browser. Each platform is told a different amount. This guide shows what to write so that the same app works with all of them, and where to add a visible cue because a host leaves something out.

[Accessible names and roles](controls.md#accessible-names-and-roles) has the rules for naming a control and the roles each host accepts.

## A list that reads well

```contract
type Message = { id: string, from: string, subject: string, unread: bool }

component App:
  state messages: Message[64] = [
    Message(id="m1", from="Garden club", subject="Picnic on Sunday", unread=true),
    Message(id="m2", from="Travel desk", subject="Train times", unread=false),
  ]
  state note = ""
  action archive(id: string, from: string):
    messages = messages.filter(m => m.id != id)
    note = `Archived the message from ${from}.`
  view:
    main:
      column padding=16 gap=12:
        h1 "Inbox"
        text note role="status" aria-live="polite" testId="note"
        if messages.length == 0:
          text "No messages"
        list listStyle="none" gap=8:
          for m in messages key=m.id:
            row role="listitem" gap=8 align-items="center":
              column role="group" flex=1 a11y-merge=true testId=`about-${m.id}`:
                text m.from
                text m.subject
                if m.unread:
                  image "symbol:mail" alt="Unread"
              button press=archive(m.id, m.from) aria-label=`Archive ${m.subject}` testId=`archive-${m.id}`:
                image "symbol:delete" aria-hidden=true
```

This app passes `exact check` on the web, iOS, macOS, Android and Linux.

- `a11y-merge=true` joins the text and `alt` into one label. With `role="group"` the first message appears in the browser's accessibility tree as a group named "Garden club, Picnic on Sunday, Unread". The button stays a separate stop.
- Use a literal `true` or `false` for `a11y-merge`. Keep it inside the `for` and omit `aria-label` on the same element.
- A child stays out of the label while its own `display` or `aria-hidden` attribute, or one on an element around it inside the group, hides it. With `text "Answer" display=(shown ? "flex" : "none")`, a screen reader reads the answer only while `shown` is true. `aria-hidden=(!shown)` does the same for the label but leaves the text on screen.
- Write that `display` as an attribute (or in a `style` with parameters). Text hidden by `visibility`, `opacity`, `@media` or a `style` without parameters stays in the label.
- A `label` around a field also leaves out a title that a `display` or `aria-hidden` attribute hides. If the whole title can be hidden, add an `aria-label` to the field. Without one, the field has no name while the title is hidden.
- Each Archive button names its message. Six buttons called "Archive" are hard to tell apart.
- The symbol inside the button is hidden, because the button already has a name.
- The status text is always on the page and starts empty. [Announce a result](#announce-a-result) explains why.

## Names, images and headings

- Give an image an `alt`. Use `alt=""` for a decorative one. The web refuses an image with neither. The other hosts accept it without a warning, so check the web even if you do not ship it.
- Use `h1` to `h6`, or `role="heading"` with `aria-level`. macOS reads a heading as plain text, so VoiceOver on a Mac cannot jump between them.
- Name a control with `aria-label` in an app that ships on Linux, which refuses `aria-labelledby`. On iOS, macOS and Android, `aria-labelledby` works for the literal `id` of a `text` in the same part of the view. They ignore any other `id` without a message, and the control has no name.
- `aria-description` adds a hint on the web and on iOS. `aria-describedby` works only on the web. Put help that everyone needs in visible text.

## Read a title before the label above it

A screen reader follows the order of the elements in the view, not where they are drawn. Write a row in the order it should be read, then use CSS `order` to move an element on screen:

```contract
type Article = { id: string, title: string, source: string }

component App:
  state articles: Article[8] = [
    Article(id="a", title="Tide tables", source="Harbour News"),
    Article(id="b", title="Seed swaps", source="Garden Weekly"),
  ]
  state saved = ""
  action bookmark(id: string):
    saved = id
  view:
    main:
      list listStyle="none" gap=16 padding=16:
        for a in articles key=a.id:
          row role="listitem" gap=8 align-items="center":
            column flex=1:
              text a.title font="-exact-headline"
              text a.source order=-1 font="-exact-caption1"
            button (saved == a.id ? "Saved" : "Bookmark") press=bookmark(a.id)
```

The source is drawn above the title. VoiceOver reads the title, the source and the button as three stops, then moves to the next row.

- `order` takes a whole number and works among the children of one `row`, `column`, flex or grid box. Lower numbers come first, and the default is 0. It cannot move an element out of its row.
- On the web and macOS, Tab also follows the order in the view, so moving a button with `order` does not change when Tab reaches it.
- On macOS, give a `popover` an `aria-label`. Without a name, AppKit reads its texts in the order they are drawn.
- Keep the two orders the same unless the reading order makes better sense on its own. A sighted person who uses a screen reader or Tab sees the focus jump where they differ.

## States

A state that a host does not pass on is silent there, even though `exact check` accepts it. Linux is stricter and refuses most of the ones it cannot use.

| Attribute | Web | iOS | macOS | Android | Linux |
| --- | --- | --- | --- | --- | --- |
| `disabled` | Yes | Yes | Yes | Yes | Yes |
| `aria-selected`, `aria-checked`, `aria-pressed` | Yes | As "selected" | Yes | Yes | On the matching role |
| `aria-expanded` | Yes | No | No | Android 16 and later | Yes |
| `aria-invalid` | Yes | No | No | Yes | On fields |
| `aria-busy` | Yes | No | No | No | Yes |
| `aria-current`, `aria-required`, `aria-disabled` | Yes | No | No | No | Refused |
| `aria-multiselectable`, `aria-readonly` | Yes | No | No | No | Refused |
| `aria-posinset`, `aria-setsize` | Yes | No | No | No | Refused |
| `aria-rowcount`, `aria-colcount`, `aria-rowindex`, `aria-colindex` | Yes | No | No | No | Refused |
| `aria-roledescription` | Yes | No | No | No | Refused |

- Use `disabled`, not `aria-disabled`.
- For a section that opens, change the button's text too, such as "Show options" and "Hide options". On iOS and macOS, `aria-expanded` alone says nothing.
- On Linux, use `input type="checkbox" switch` for a switch. A `button role="switch"` says whether it is on only in an app that [draws its own window](platforms/linux.md#run-and-build-the-app), and is silent about it in a GTK window.

See [State-bound attributes on the web](controls.md#state-bound-attributes-on-the-web) for examples of buttons and fields that change with state.

### Describe a partial list or grid

When only part of a set is on screen, give each item its position in the full set. This web listbox shows the third of 200 options.

```contract
column role="listbox" aria-label="Fruits" aria-multiselectable=true aria-readonly=false:
  row role="option" aria-selected=true aria-posinset=3 aria-setsize=200:
    text "Apple"
```

Use `aria-rowcount` and `aria-colcount` for a grid's dimensions and `aria-rowindex` and `aria-colindex` for the row and column. Positions and indices start at 1. A size or count can be 0. Use `-1` for an unknown total. Use `none` to omit a value. A Boolean `false` stays in the HTML.

These attributes describe the widget. Your component still handles selection, editing and keys. Use `readonly` to prevent edits to text, number, date and time inputs and to `textarea`. On a checkbox, switch, range or `select`, `aria-readonly` describes the state. Your app still controls changes. To describe a custom role in the reader's language, write a nonempty string such as `role="region" aria-label="Photos" aria-roledescription="carousel"`.

Windows and Linux refuse these nine attributes. They are silent on iOS, macOS and Android. Hosts check roles separately. For example, iOS refuses `role="listbox"` and `role="option"`.

## Announce a result

Contract has no announce command. A screen reader speaks when the text of a live region changes. Write both the role and `aria-live`, because the hosts look for different ones:

| On a `text` | Web | iOS | Android | Linux | macOS |
| --- | --- | --- | --- | --- | --- |
| `role="status"` alone | Browser decides | Speaks | Speaks | Silent | Speaks |
| `aria-live="polite"` alone | Browser decides | Silent | Speaks | Speaks | Speaks |
| Both | Browser decides | Speaks | Speaks | Speaks | Speaks |

When an unfinished polite text changes several times in quick succession, iOS and Android announce about three changes a second. The last text is announced if it is still visible and differs from the one announced before it. A finished sentence is announced at once: a text that ends with the sentence mark of any script, such as `.`, `。` or `؟`, or with a line break.

Show the result on screen as well. For an error, use `role="alert" aria-live="assertive"`, which interrupts what the screen reader is saying:

```contract
component App:
  state email = ""
  state problem = ""
  action typeEmail(v: string):
    email = v
  action join:
    let valid = email.includes("@")
    problem = valid ? "" : "Enter an email address with an @ sign."
    if !valid:
      focus("email")
  view:
    main:
      column padding=16 gap=12:
        h1 "Join the garden club"
        text "Email"
        input id="email" type="email" value=email input=typeEmail aria-label="Email" aria-invalid=(problem != "") testId="email"
        text problem role="alert" aria-live="assertive" testId="problem"
        button "Join" press=join testId="join"
```

- **Keep the region on the page and change its text.** On Linux and macOS, a region that an `if` adds is silent until its text changes, except that macOS speaks a new alert at once. iOS is the opposite: it also speaks a region that already has text when the screen opens.
- **Put `role="status"` on the `text`,** not on a `column` around it. iOS reads only the element's own text. A `role="alert"` can hold several texts.
- **End each message with a full stop,** or your language's own mark. iOS and Android hold back quick changes until a sentence ends or the text rests for about a third of a second.
- **`aria-live="off"`** silences a region on iOS, Android, Linux and macOS.
- **In a region with only `aria-live`,** such as a chat history, Linux and macOS speak just the texts that are new or changed. Android reads the whole region.
- **On Android, a region inside another region** is spoken by itself and left out of the outer one.

## Focus

`focus("id")` moves keyboard focus. On iOS and Android it reaches only a text field, so it cannot send VoiceOver or TalkBack to a heading or a button. To choose where VoiceOver starts in a new window, see [below](#suggest-where-voiceover-starts-in-a-new-window).

The hosts move the screen reader themselves when a screen changes:

- **iOS:** opening a sheet moves VoiceOver into it. Closing it returns to the element that opened it, and scrolls that row back into view if needed.
- **Android:** TalkBack goes to the first item of a new sheet. Each screen remembers where TalkBack was and returns there when you come back.
- **Linux:** closing a dialog returns focus to the control that opened it.
- **Web:** the browser handles dialogs and popovers.

`tabindex` works on the web and macOS. On iOS it can also make a separator with a `keydown` handler adjustable. `inert` hides a part of the page from input and from the screen reader on every host but Linux, which refuses both attributes.

On macOS, buttons and form controls without text, such as a checkbox or a select, follow the system Keyboard Navigation setting. Set `host.macos.keyboardNavigation` to `true` in `app.json` to include them even when that setting is off. Tab and Shift-Tab then leave a text area. An explicit `tabindex=-1` still skips a control.

On the web, a box or text with `press` and the role `button`, `link`, `checkbox` or `switch` gets `tabindex=0` unless you write your own. For a [composite widget](controls.md#press-a-widget-on-the-web), give the group one Tab stop. Move `tabindex=0` with the active member, or keep focus on the group and set `aria-activedescendant` to that member’s ID. In the second case, handle activation on the group because the member never gets keyboard focus.

A mark such as `text "▸" aria-hidden=true press=open` can give a pointer user a shortcut. You can also write `aria-hidden="true"`. A screen reader skips the mark. Make the same action available on a named control, for example through the tree item’s keys.

### Suggest where VoiceOver starts in a new window

VoiceOver starts at the first item of a new window, often a toolbar button. On iOS and macOS, you can suggest another place. Mark the element that matters most with `-exact-accessibility-default-focus=true`. This window suggests the question to VoiceOver while the answer field takes keyboard focus:

```contract
component App:
  state answer = ""
  action clear:
    answer = ""
  view:
    main:
      button "Clear" press=clear
      h1 "What is the capital of Peru?" -exact-accessibility-default-focus=true
      input bind=answer autofocus=true aria-label="Answer"
```

- Each window makes one suggestion, from the first scene it shows once it is active. Changing the question, replacing it or returning to the window suggests nothing new, so the reader keeps their place.
- Keep the marked element in that first scene. One that appears later, for example after its data loads, is not suggested. Mark a heading that is always there instead.
- A mark on a container suggests its first item. With several marked elements, the first visible one is used.
- The web, Android, Linux and Windows refuse the attribute. `exact check` names the line to change.

## Actions beyond a press

- **Reorder.** A row that can be dragged by a handle also gets "Move up" and "Move down" on iOS, macOS and Android. iOS and Android add "Move to" for each other list that takes the row. The host announces the move.
- **Swipe to delete.** Give the row a visible delete button too. The web and Linux refuse `delete` on a row.
- **Sliders.** VoiceOver adjusts an `input type="range"` on iOS. Android refuses one, so offer buttons that step the value.

You cannot add custom actions of your own.

## Adapt to the reader's settings

`exactViewport()` reports what the device says about the reader's preferences. A host that does not measure a setting returns a fixed value, and [Viewport fields](../../@main/modules/BUILTINS.md#viewport-fields) lists which host measures what.

```contract
type Reader = {
  screenReader: string,
  accessibilityTextSize: bool,
  prefersContrast: string,
}

component App:
  resource reader = exactViewport() as shape Reader
  view:
    main:
      column padding=16 gap=8 flex-direction=(reader.accessibilityTextSize ? "column" : "row"):
        text "Departures" font="-exact-headline"
        text "09:12 to San Jose" font="-exact-body"
        if reader.prefersContrast == "more":
          text "On time" color="CanvasText"
        else:
          text "On time" color="GrayText"
        if reader.screenReader == "on":
          text "The next stop is Central Station."
```

- `accessibilityTextSize` is `true` on iOS once the reader picks one of the large accessibility sizes. Use it to stack a row that no longer fits.
- `screenReader` is `"on"` or `"off"` on iOS and macOS and `"unknown"` everywhere else. Treat `"unknown"` as "maybe".
- [Respect reduced motion](motion.md#respect-reduced-motion) covers `prefersReducedMotion`.

**Text size.** Text set in `rem` or in a named font, such as `font="-exact-body"`, follows the reader's text size on iOS, Android and the web. A plain number does not. macOS and Linux keep one size. [Font sizes](styles.md#font-sizes) says how large `1rem` is on each host.

**Touch targets.** Give a small button padding. `-exact-hit-slop=12` enlarges the target without moving anything on the web, iOS, Android and macOS. iOS and Android take only a fixed length, such as `12` or `12px`, and Linux refuses the style. An `input` refuses it too. Put the `input` and its title in a [`label`](controls.md#accessible-names-and-roles), which hands it a tap anywhere inside. iOS passes no tap to a `range`, and Android passes one to a checkbox or a switch only. On iOS a switch also takes the taps just above and below it, in an area 44 points high. A button or another control beside the switch keeps its own taps, but a row that holds the switch gives way. On Android a switch or a checkbox takes the taps in the 48 dp square around its middle. Nothing warns about a small target or low contrast between text and its background.

## Windows and the terminal

The Windows preview exposes only its text field to Narrator: no buttons, text or announcements. Do not rely on it for people who use a screen reader.

A terminal app is characters on a grid. A screen reader reads what the terminal shows, with no names or roles from your app.

## Test it

Save this test in `app.test.contract` beside the inbox example. Run `exact test` to check the button's name and the text of the live region.

```contract
test "archiving a message says so":
  expect name "archive-m1" == "Archive Picnic on Sunday"
  tap "archive-m1"
  expect text "note" == "Archived the message from Garden club."
```

- `exact verify` opens every screen it can reach and reports a control with no role or no name.
- `contract previews app.contract --verify --json` prints the role, label and position of each element in your [previews](testing.md#preview-a-component), with merged labels joined.
- No test step reads a state such as `aria-checked`. Check the state behind it with `expect state`.

These checks do not run a screen reader. Before you ship, move through the app with the real one: VoiceOver and Accessibility Inspector on Apple platforms, TalkBack and Accessibility Scanner on Android, Orca on Linux, and the accessibility panel in your browser's developer tools.
