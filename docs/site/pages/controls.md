# Controls on each host

Write a control in Contract with its HTML name, such as `button`, `select` or `input type="range"`. Add an ARIA role where needed, such as `role="tablist"`. For each control it lists, the table shows which of the six hosts that `exact check <host>` supports draw it and which refuse it. [Web elements and styles](../../@main/web/ELEMENTS-AND-STYLES.md) covers the HTML and CSS that the web host writes for each element.

## Which control each host draws

| Control | Web | iOS | macOS | Android | Linux | Windows |
| --- | --- | --- | --- | --- | --- | --- |
| Button (`button`) | Yes | Yes | Yes | Yes | Yes | Yes |
| Text field (`input`) | Yes | Yes | Yes | Yes | Yes | Yes |
| Text area (`textarea`) | Yes | Yes | Yes | Yes | Yes | Yes |
| Switch (`input type="checkbox" switch`) | Yes | Yes | Yes | Yes | Yes | Yes |
| Checkbox (`input type="checkbox"`) | Yes | Yes | Yes | Yes | Yes | Yes |
| Radio button (`input type="radio"`) | Refused | Refused | Refused | Refused | Refused | Yes |
| Picker (`select`) | Yes | Yes | Yes | Yes | Yes | Yes |
| Wheel (`select appearance="-exact-wheel"`) | Refused | Yes | Refused | Refused | Refused | Refused |
| Slider (`input type="range"`) | Yes | Yes | Yes | Yes | Yes | Yes |
| Stepper (`input type="range" appearance="-exact-stepper"`) | Refused | Yes | Yes | Refused | Refused | Refused |
| Date (`input type="date"`) | Yes | Yes | Yes | Yes | Yes | Refused |
| Time (`input type="time"`) | Yes | Yes | Yes | Yes | Yes | Refused |
| Date and time (`input type="datetime-local"`) | Yes | Yes | Yes | Yes | Refused | Refused |
| Colour (`input type="color"`) | Yes | Yes | Yes | Refused | Yes | Yes |
| File (`input type="file"`) | With `pickFiles` | Yes | Yes | Yes | Yes | Yes |
| Progress bar (`progress value=…`) | Yes | Yes | Yes | Yes | Yes | Yes |
| Interval bar (`progress start=… end=…`) | Refused | Yes | Yes | Yes | Refused | Refused |
| Spinner (`progress`) | Yes | Yes | Yes | Yes | Yes | Yes |

"Refused" means `exact check` refuses the control. Each host draws these controls where the table says "Yes":

- **Web:** `<button>`, `<input>`, `<textarea>`, `<input role="switch">`, `<select>`, and `<progress>`.
- **iOS:** `UIButton`, `UITextField`, `UITextView`, `UISwitch`, `UIButton` with a square symbol (checkbox), `UIButton` with `UIMenu` (picker), `UIPickerView` (wheel), `UISlider`, `UIStepper`, `UIDatePicker`, `UIColorWell` with `UIColorPickerViewController`, `UIDocumentPickerViewController` (files and folders), `PHPickerViewController` (photos and videos), `UIProgressView`, and `UIActivityIndicatorView`.
- **macOS:** `NSButtonCell`, `NSTextField`, `NSTextView`, `NSSwitch`, `NSButton` checkbox, `NSPopUpButton`, `NSSlider`, `NSStepper`, `NSDatePicker` (date, time or both), `NSColorWell`, `NSOpenPanel` (files and folders), `PHPickerViewController` (photos and videos), a drawn bar (progress), and `NSProgressIndicator` (spinner).
- **Android:** `EditText` for text fields and text areas, a `PopupMenu` for a picker (a `ListPopupWindow` when an option has a second line), a `DatePickerDialog` for a date, a `TimePickerDialog` for a time, both in turn for a date with a time, the system’s document picker for files and folders, and a canvas for buttons, switches, checkboxes, sliders, progress bars and spinners. [What Android shows](platforms/android.md#what-android-shows) names what to use instead of a radio button or a colour input, both of which Android refuses.
- **Linux:** `GtkButton`, `GtkEntry`, `GtkTextView`, `GtkSwitch`, `GtkCheckButton`, `GtkDropDown`, `GtkScale`, `GtkProgressBar`, and `GtkSpinner`. A date or time button opens an editable field with a calendar or hour and minute lists. A colour button opens a `GtkColorDialog`. A file button opens a `GtkFileDialog`.
- **Windows:** drawn by Exact, with a system menu for a `select` and a native text editor over the focused field. A spinner is a still ring. Press a [file button](platforms/windows.md#what-windows-shows) to open the system file dialog. A colour button opens the [Windows colour dialog](https://learn.microsoft.com/en-us/windows/win32/dlgbox/color-dialog-box).

On iOS, macOS, Android, Linux and Windows, you can open the file picker from your own button. Keep the filters and handlers on the input. Give it an accessible name even when `display="none"` keeps it out of the focus order. On the web, Linux and Windows, an input with `visibility="hidden"` opens too. iOS, macOS and Android refuse `visibility` on an input, so use `display="none"` in an app for every host.

```contract
component App:
  state status = "Waiting"
  action choose:
    showPicker("docs")
  action receive(files: Picked[]):
    status = files.length.toString() + " selected"
  action stopped:
    status = "Cancelled"
  view:
    column:
      button "Import" press=choose
      input id="docs" type="file" accept=".epub,.txt" multiple change=receive cancel=stopped display="none" aria-label="Import document"
      text status
```

For a file input, call `showPicker` within five seconds of a press or menu choice. Each can open one picker. Enter or Space on the focused button counts as a press, as does a shortcut in the button’s `aria-keyshortcuts`. A key down counts too, also when a held key repeats. Escape does not count. A Linux app with a collection cannot use `keydown`.

For other pickers, call `showPicker` directly in the press handler. On Linux and Windows a `keydown` action can open them too. On Windows a `color` input and a `select` open this way, but not while they have `display="none"`.

```contract
component App:
  state tint = "#336699"
  state status = "Press O to import or C for a color"
  action choose(value: string):
    tint = value
  action hear(key: string):
    if key == "o":
      showPicker("notes")
    if key == "c":
      showPicker("tint")
  action receive(files: Picked[]):
    status = files.length.toString() + " selected"
  view:
    column keydown=hear:
      text status
      input id="tint" type="color" value=tint change=choose aria-label="Tint"
      input id="notes" type="file" change=receive display="none" aria-label="Import notes"
```

A choice in the menu of a [panel icon on Linux](platforms/linux.md#put-an-icon-in-the-panel) or a [notification area icon on Windows](platforms/windows.md#put-an-icon-in-the-notification-area) brings the window to the front before the picker opens. The choice can remove its own row from the menu in the same action.

A disabled or inert input opens nothing. When you choose files, `input` and then `change` receive them. On Cancel, only `cancel` runs. On iOS, macOS and Linux, focus returns to the button if it’s still visible and enabled. On Windows, using a shortcut leaves focus on the control that had it.

On every host you can [set `accept` from state](contract-grammar.md#records-and-lists). Use `webkitdirectory=true` to choose a folder.

On iOS and Android, `accept="image/*"` opens the photo picker and `accept="video/*"` offers videos in it. [Any other list](contract-grammar.md#records-and-lists) opens the files.

```contract
component App:
  state name = ""
  action choose:
    showPicker("photo")
  action receive(files: Picked[]):
    name = files.at(0)?.name ?? ""
  view:
    column:
      button "Add a photo" press=choose
      input id="photo" type="file" accept="image/*" change=receive display="none" aria-label="Photo"
      text name
```

On macOS, `showPicker` opens only file inputs. The panel opens as a sheet on the input’s window. A second call while the sheet is open does nothing.

On the web, call `showPicker` in the press handler and supply [`pickFiles` in a module](../../@main/web/DATA.md). The browser lets you choose the same file again.

## Buttons

A `button` uses the host's default appearance. Styles such as `width`, `margin`, `opacity` or `flex-grow` keep that appearance. A `background-color`, a border or a corner radius turns it into a plain box that draws your styles. `appearance="none"` asks for the plain box even without those styles. `appearance="auto"` asks for the default appearance, and `exact check` refuses it with a background (`lower-button-style-attr`).

A default button that is wider than its caption centers it. On the web, iOS, macOS, Android and Windows, `text-align` on the button moves the caption to a side: `button "Continue" press=next width="100%" text-align="start"`. A symbol beside the caption moves with it, except on macOS and Windows, where it stays at the button's edge. With the [uniform renderer](../../@main/contract/reference/APP-JSON.md#draw-the-app-with-exacts-renderer) both move on every native host.

A plain box lays out its children as a CSS block does, on every host. Its text is centered on a line of its own, so an `svg` or `image` before it stands above it, at the left edge on the native hosts. To put an icon beside a label, make the button a flex container:

```contract
component App:
  state sent = false
  action send:
    sent = true
  view:
    button appearance="none" display="flex" align-items="center" justify-content="center" gap=8 press=send:
      svg width=20 height=20 viewBox="0 0 20 20" aria-hidden=true:
        circle cx=10 cy=10 r=8
      text (sent ? "Sent" : "Send times")
```

Add `flex-direction="column"` to center the icon over the label. Without `display="flex"`, `flex-direction`, `gap` and `align-items` do nothing, and `exact check` says so (`lower-flex-on-block`). It also warns about an icon and a label with no layout at all (`lower-button-stacks`). A `width` or `height` on the icon makes a default button a plain box too, so a tab with `image "symbol:home" width=22 height=22` needs a layout. Without them the button stays the platform's, with the symbol beside the caption.

A plain box fades to 45% while it is `disabled`. To draw your own disabled look, write an `opacity`, or read the same state in the button's `background-color`, `color`, border or `filter`, directly or through a `derive`. `opacity=1` keeps full strength. In a Windows contrast theme, the box keeps full strength and its text takes the theme's disabled color.

```contract
component App:
  state count = 0
  action add:
    count = count + 1
  action addFive:
    count = count + 5
  action reset:
    count = 0
  view:
    column gap=8 padding=16:
      text `Count: ${count}`
      button "Add one" press=add
      button "Add five" press=addFive background-color="-exact-secondary-background" border-radius=8 padding=12
      button "Reset" destructive=true press=reset
```

This app passes `exact check` on the web, iOS, Android, macOS, Linux and Windows. "Add one" and "Reset" use the host's buttons, and "Add five" is a plain box.

`destructive=true` marks a button that deletes or discards. On iOS and macOS the native button takes the platform’s destructive role. The platform chooses how to show it. For example, a plain iOS button outside a list can keep its accent color when the role changes. An authored color or tint keeps the role. The web draws its text in the system red, and Linux gives the button GTK's `destructive-action` style. An alert's action on iOS, macOS and Android, and a menu item on iOS, take the platform's destructive style. In a grouped list, the title of a `button` row is red. The value can change while the app runs: with `destructive=archived`, an enabled row turns red when `archived` becomes true.

In a native iOS or macOS toolbar, name an icon button with `aria-label`. If its only child is a fixed symbol such as `image "symbol:ellipsis"`, you can mark the image `aria-hidden=true`. To request a point size, give `width` and `height` the same positive number, as in `width=24 height=24`. Omit both when you set `font-size` or want the system size. The bar still sets the tap target.

This iOS header button opens a menu. Put `press` on the menu action and `popovertargetaction="show"` on the opener.

```contract
routes nav:
  home "/"
component App:
  state favorite = false
  action toggleFavorite:
    favorite = !favorite
  view:
    main navigationKey=`${top(nav).id}` width="100%" height="100%":
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          header:
            h2 "Event"
            button popovertarget="event-detail-menu" popovertargetaction="show" aria-label="More":
              image "symbol:ellipsis" width=24 height=24 aria-hidden=true
          column id="event-detail-menu" popover="auto" role="menu" aria-label="Event actions":
            button role="menuitem" press=toggleFavorite popovertarget="event-detail-menu" popovertargetaction="hide":
              text (favorite ? "Remove from favorites" : "Add to favorites")
          if favorite:
            text "Favorite"
```

Set [`-exact-control-size`](#set-the-size-of-a-control) on a button or a group of controls.

Set `buttonStyle` to `plain`, `gray`, `tinted`, `filled`, `borderless`, `bordered`, `bordered-tinted`, `bordered-prominent`, `glass`, `prominent-glass`, `clear-glass` or `prominent-clear-glass`. iOS draws all twelve. Before iOS 26, the four glass styles draw as `bordered` or `bordered-prominent`.

The web accepts `buttonStyle` and ignores it: every style is the browser's plain button. To draw a prominent button there, give the button its own `background-color` in place of `buttonStyle`. If a condition chooses the style, as in `buttonStyle=(on ? "bordered-prominent" : "bordered")`, nothing on the web shows the choice, and `exact check web` warns with `web.button-style-ignored`.

Windows accepts all twelve styles, as a literal or a choice between literals such as `buttonStyle=(on ? "bordered-prominent" : "bordered")`. It draws them in four ways:

- `filled`, `bordered-prominent`, `prominent-glass` and `prominent-clear-glass` fill the button with the accent. The label is black or white, whichever has more contrast.
- `tinted` and `bordered-tinted` draw a light wash of the accent behind a label in the accent.
- `plain` and `borderless` show the label alone, in the accent.
- `gray`, `bordered`, `glass` and `clear-glass` draw the standard button.

On Windows, the accent is the nearest `accent-color`, then the `AccentColor` of the app's Forma design, then the desktop accent. A disabled filled or tinted button looks like a standard disabled button, and a disabled `plain` or `borderless` button shows its label in gray. In a Windows contrast theme, every style looks like the standard button, in the theme's button colors.

On macOS, `button "Review now" buttonStyle="bordered-prominent" press=review` is filled with the nearest `accent-color`, or else with the `AccentColor` of the app's Forma design, or else with the system's accent. So are `filled`, `prominent-glass` and `prominent-clear-glass`. AppKit draws a dark label on a light accent and a white one on the others, and leaves the accent out in a window that is not the key window. A disabled `filled` or `bordered-prominent` button is the system's grey. AppKit keeps the button’s natural size and draws its pressed and disabled states. If you lower `opacity` on a disabled prominent button, that value controls the dimming. The style leaves the window’s default action and Return key behavior unchanged.

Use `button "Known" buttonStyle="bordered" -exact-corner-style="capsule" press=mark` for a capsule with native press and focus feedback. On iOS, a bordered or prominent button takes the system's corners when the attribute is omitted or `dynamic`, and otherwise the named size or capsule. On macOS, the shape depends on `buttonStyle`:

| macOS button styles | Omitted or `dynamic` | `small`, `medium`, `large` | `capsule` | `border-radius` |
| --- | --- | --- | --- | --- |
| `glass`, `prominent-glass`, `clear-glass`, `prominent-clear-glass` | 8-point corners | 4, 8 and 12-point corners | Capsule | Corners of that radius |
| `bordered`, `bordered-tinted`, `bordered-prominent`, `filled`, `gray`, `tinted`, or no `buttonStyle`, on macOS 26 or later | System bezel | The same rounded rectangle for all three | Capsule | No effect |
| The same styles on earlier macOS | System bezel | System bezel | System bezel | No effect |
| `plain`, `borderless` | No bezel | No bezel | No bezel | No effect |

- On macOS 26 or later, the rounded rectangle and the capsule fill the button's height. The system bezel keeps AppKit's own height, centered in the button, so naming a corner can make the bezel taller.
- `border-radius` on a native button needs `appearance="auto"`, and it takes precedence over `-exact-corner-style`.

On iOS and macOS, `-exact-corner-style="circle"` gives a native button with a single symbol a natural size that is as wide as it is high:

```contract
component App:
  state open = true
  action close:
    open = false
  view:
    button buttonStyle="bordered" aria-label="Close" -exact-corner-style="circle" press=close:
      image "symbol:close"
```

- A `column` stretches the button to its own width by default. Add `align-self="flex-start"` to the button there.
- `exact check` refuses `-exact-corner-style="circle"` on a button with a `text`, without a single symbol `image` or `progress`, or in a `header` or a bottom toolbar (`lower-button-style-attr`).
- The web, Android, Linux and Windows refuse it too. For a round button there, write `button appearance="none" aria-label="Close" display="flex" align-items="center" justify-content="center" width=44 height=44 border-radius=22`, with a `background-color` and the same `image` inside.
- An app for both groups of hosts can keep the two buttons in [a file for each platform](contract.md#use-another-file-on-one-platform).

On Android, `filled` and `bordered-prominent` use the accent with a contrasting label. `tinted` and `bordered-tinted` use a lighter wash of the accent, `gray` uses a secondary fill and `bordered` draws an outline. The glass styles use a translucent fill. The other styles show just the caption.

On Linux, `filled`, `bordered-prominent`, `prominent-glass` and `prominent-clear-glass` fill GTK's button with the nearest `accent-color`, with a contrasting label. Without an `accent-color`, the button takes the [`suggested-action`](https://gnome.pages.gitlab.gnome.org/libadwaita/doc/main/style-classes.html) look of the system. A disabled one is GTK's disabled button, without the accent, and one with `destructive=true` takes GTK's [`destructive-action`](https://gnome.pages.gitlab.gnome.org/libadwaita/doc/main/style-classes.html) look. `plain` and `borderless` hide the face until the pointer is over it, and the other styles are GTK's plain button.

On Android, to use a parent’s font on a native button, write `appearance="auto" font-family="inherit"` on the button.

On the web, iOS, macOS and Windows, `flex-direction="column"` puts the second `text` of a native button under the first:

```contract
component App:
  state next = "10 minutes"
  action grade:
    next = "2 days"
  view:
    button press=grade buttonStyle="bordered-prominent" flex-direction="column":
      text "Good"
      text next
```

iOS shows the second line as the button's [subtitle](https://developer.apple.com/documentation/uikit/uibutton/configuration-swift.struct/subtitle), in UIKit's font for it, and VoiceOver reads one button, "Good 10 minutes". A `font-size`, `font-weight` or `color` on that `text` wins. UIKit starts both lines at the leading edge, and `text-align="center"` on the button centres them as the web does.

macOS writes the second line in the size of AppKit's [footnote style](https://developer.apple.com/documentation/appkit/nsfont/textstyle-swift.struct/footnote) and centres both lines unless the button has a `text-align`. VoiceOver, and a style on that `text`, work as on iOS. Windows centres both lines unless the button or first `text` has a `text-align`, and keeps each `text`'s own style.

Without the column, iOS, macOS and Windows show both texts as one title. Android and Linux cannot stack them, and `exact check` refuses the column there (`lower-button-style-attr`): write one `text`, or a custom button (`appearance="none"`) with both.

On the web, iOS and macOS, a `progress` in a native button shows that the button is at work:

```contract
component App:
  state saving = false
  action save:
    saving = true
  view:
    button press=save buttonStyle="bordered-prominent" disabled=saving:
      if saving:
        progress aria-label="Saving"
      else:
        image "symbol:checkmark"
      text "Save"
```

- iOS shows [UIKit's own spinner](https://developer.apple.com/documentation/uikit/uibutton/configuration-swift.struct/showsactivityindicator) in the place of the symbol, and macOS a small `NSProgressIndicator`. The title stays, and the button is still one element with the system's disabled look.
- VoiceOver reads the title and then the `aria-label`. Without an `aria-label`, the system says that the button is in progress. In a browser, the words become part of the button's name.
- A native button holds one `progress` or one `image`. The `progress` takes only an `aria-label` and a `testId`, and a button without a title needs an `aria-label` of its own.
- In a navigation bar or a toolbar, the spinner stands alone and the title names the button.
- Android, Linux and Windows refuse it. Put the `progress` beside the button there.

A native button without a width is as wide as its title. In a narrower one, the title takes more lines or ends with an ellipsis:

| Host | A title that is wider than the button |
| --- | --- |
| Web, iOS, Windows | It wraps, and the button grows to hold every line, at every text size. |
| macOS | It keeps one line, as an [AppKit push button](https://developer.apple.com/documentation/appkit/nsbutton/bezelstyle-swift.enum/push) does, and ends with an ellipsis. With `white-space="normal"` on the button, it wraps and the button grows. |
| Android, Linux | It keeps one line and ends with an ellipsis. |

A translation or a larger text size can make a title wider, so give a button a `width` only where a second line has room, and none on macOS, Android and Linux. For one line on iOS and Windows too, write `white-space="nowrap"` on the button. Windows refuses `line-clamp` there and takes it on a `text` inside the button. A `height` of your own stays as it is and can cut the title off, so write `min-height` instead. For a title that wraps on every host, use `appearance="none"`.

On iOS and macOS, `text-fit` lets a title of one line shrink before it ends with an ellipsis. The button needs a `buttonStyle` or `appearance="auto"`, and a literal `white-space="nowrap"`:

```contract
component App:
  state shown = false
  action show:
    shown = true
  view:
    column padding=16:
      button "Japanese dictionary" press=show buttonStyle="bordered" width=150 white-space="nowrap" text-fit="shrink 75%"
```

The title takes the largest size that fits, down to 75% of its font size. It returns to full size when the button widens. The button’s height and the size of a symbol beside the title stay the same.

Two texts in a row share one title. You can set `white-space="nowrap"` and `text-fit` on the button or on the first `text`. If the first text can be blank, set both on the button so the remaining text can shrink too. A symbol above or below the title also works when an `if` or `match` chooses the title. On iOS and macOS, `exact check` refuses a shrinking title with a subtitle. On Android, Linux and Windows, put a `text` with `text-fit` in a `button appearance="none"`.

In a browser that supports `text-fit`, a title without a symbol shrinks too. Past the limit it runs over the edge of the button, and the button loses a little height as the title shrinks. A title beside a symbol keeps its size.

A button whose title changes can keep one width: see [Keep a button as wide as its longest title](styles.md#keep-a-button-as-wide-as-its-longest-title).

A `buttonStyle` with a `background-color` is refused on every host (`lower-button-style`).

### Set the size of a control

Set `-exact-control-size` on a native control or on a row or column. Choose `mini`, `small`, `regular` (also called `medium`), `large` or `extra-large`. Press “Change size” to resize the menu on iOS and macOS and the text field on macOS. The button keeps its own size.

```contract
component App:
  state title = ""
  state status = "open"
  state compact = true
  action toggle:
    compact = !compact
  view:
    column gap=12 padding=16 -exact-control-size=(compact ? "small" : "regular"):
      input bind=title aria-label="Title" placeholder="Title"
      select bind=status aria-label="Status":
        option "Open" value="open"
        option "Done" value="done"
      button "Change size" press=toggle buttonStyle="bordered-prominent" -exact-control-size="large"
```

The nearest size reaches native controls through child components. If a conditional class or optional size leaves one arm unset, that arm inherits the surrounding size. With no size, the control keeps the host default.

If a size depends on a resource or local state that a child with `key=` cannot read, the compiler reports `lower-component-style`. Pass the choice as a prop, such as `Edit(compact=(host.platform == "ios")) key=1`, and set the size inside the child.

```contract
component App:
  view:
    row -exact-control-size="mini":
      button "Edit" buttonStyle="bordered"
      button "Save" -exact-control-size="small regular"
      button "Done" -exact-control-size="regular"
```

A pair gives the smallest and largest sizes that fit. Here Save uses small. If the row changes to large, Save uses regular. A pair on a container limits the size it passes down. An explicit size inside still wins.

- **macOS** sizes buttons, single-line text fields, menus (`select`), switches and checkboxes. Before macOS 26, `extra-large` draws as `large`.
- **iOS** sizes buttons and menus and draws `extra-large` as `large`. Text fields keep Dynamic Type. Switches and checkboxes keep their natural size. To size a button with a glass `buttonStyle`, set [`host.ios.minimumOS`](../../@main/contract/reference/APP-JSON.md#identity-and-install) to `"26.0"` or later, or use `bordered`.
- **The web, Android and Linux** accept the attribute without effect on native controls.
- **Windows** refuses the attribute. Leave it out there.

Wheel pickers and date pickers ignore inherited sizes. A button that the uniform renderer draws takes every size, also `extra-large`, on iOS, macOS, Android and Linux.

Use a literal or choose between literals. On iOS, macOS, Android and Linux, `exact check` refuses a size from an editable text field. On every host it refuses the attribute directly on a `textarea`, a colour input, a date input or a button drawn as a plain box (`lower-button-style-attr`).

## Text fields

On standalone iOS, [add the system Clear button](access-hatches.md) to a plain field with `input bind=reading hatch="clear-reading"`.

To paste text on iOS while the keyboard is closed, copy [the text-paste module](../../@main/apple/tool/tests/native_views/widgets/modules/text-paste) into `modules/text-paste/`. Add `"local/text-paste"` to `packages` in `app.json` and build the app with its Swift code. UIKit supplies the Paste label and decides when the button is available. The module uses `.labelOnly` and declares one event.

```contract modules/text-paste/module.contract
module:
  view text-paste:
    event pasted(value: string)
```

Your action receives the first text item and can trim or validate it. This example targets iOS only. On a shared screen, put the widget under `if page.platform == "ios":` as in the [feed form](../../@main/apple/tool/tests/native_views/widgets/app.contract). Without the guard, `exact check` refuses `local/text-paste` on other hosts.

```contract
use text-paste from "local/text-paste"

component Feed:
  state address = ""
  action acceptURL(value: string):
    address = value.trim()
  view:
    row:
      input bind=address aria-label="Feed URL" placeholder="Feed URL" flex=1
      text-paste(pasted=acceptURL, width=100, height=44)
```

For a bordered field on iOS and macOS, copy [the answer-field module](../../@main/apple/tool/tests/native_views/widgets/modules/answer-field) into `modules/answer-field/` and add `"local/answer-field"` to `packages`. Omit `shape` or set it to `"automatic"` for the system default. Give the field a width and leave `height` unset for its natural height. On other hosts, `exact check` refuses `local/answer-field`.

```contract modules/answer-field/module.contract
enum AnswerShape = "automatic" | "capsule" | "rounded-rectangle"

module:
  view answer-field:
    prop value: string
    prop request: number = 0
    prop shape: AnswerShape = "automatic"
    prop placeholder: string = "Answer"
    event changed(value: string)
```

On macOS 26.1 or later, use `shape="capsule"` for a short answer or `shape="rounded-rectangle"` for the editor. On iOS 27 the module passes the same choice to SwiftUI, but the iOS 27.3 simulator draws the same rounded rectangle for both. On earlier versions the module uses SwiftUI’s `.roundedBorder` on iOS and leaves the AppKit border unchanged.

```contract
use answer-field from "local/answer-field"

component Quiz:
  state answer = ""
  action edit(value: string):
    answer = value
  view:
    answer-field(value=answer, shape="capsule", changed=edit, width="100%")
```

Assign each accepted edit to `answer`. To reject an edit or reset the field immediately, declare `state request = 0`, pass `request=request` and set `request = request + 1` in the action. This tells the field to apply `value` even when it has the same text as before. Without that signal, an unchanged value takes effect when editing ends.

To choose a shape for several fields, pass it through a [form component](../../@main/apple/tool/tests/native_views/widgets/answers.contract) and set `shape` directly on any field that needs an override.

An `input` or `textarea` uses the host's default appearance until you give it a background, a border or a corner radius. The web, macOS, Android, Linux and Windows draw a box or a fill. iOS draws nothing around the text, like a new [`UITextField`](https://developer.apple.com/documentation/uikit/uitextfield/borderstyle-swift.property), so an empty field needs a `placeholder` or something that shows where it is.

```contract
component App:
  state name = ""
  state code = ""
  action typeName(v: string):
    name = v
  action typeCode(v: string):
    code = v
  view:
    column gap=12 padding=16:
      input value=name input=typeName placeholder="Name" aria-label="Name"
      input value=code input=typeCode aria-label="Code" border="1px solid -exact-separator" border-radius=8 padding=12
```

`exact check ios` warns [`lower-field-invisible`](../../@main/diag/REFERENCE.md#lower-field-invisible) about a field that starts empty with neither. A field in a grouped list, a card or a bar gets no warning.

A border needs a style. As in CSS, `border-width=1 border-color="-exact-separator"` alone draws nothing on any platform, and `exact check` warns [`lower-border-no-style`](../../@main/contract/reference/DIAGNOSTICS.md#lower-border-no-style). Add `border-style="solid"`, or write the whole `border`.

On macOS a field without a `height` is as tall as AppKit draws it, with its border: 24 points at the default size, and more with a larger font. A `textarea` has room for its `rows` inside its border. A `padding` above or below a field shares the room of the border, so a small one changes nothing. With a look of its own, a field is as tall as its line and its padding.

On iOS and macOS, a single-line text input without a `height` keeps the height of its own font as you type. Thai vowel and tone marks, stacked Tibetan letters and Arabic vowel marks can extend past that line. A larger `::placeholder` shares the input’s baseline. Give the field enough `padding` to keep both the placeholder and the typed text inside its border.

On iOS, use `input type="search"` on the page for a query with tall marks. It keeps the native magnifier and clear button. A search field in a system bar can cut off the top of a stack of marks.

```contract
component App:
  state name = ""
  view:
    column padding=16:
      input bind=name placeholder="ชื่อผู้รับ" aria-label="Name" border="1px solid -exact-separator" padding=8
```

Give a fixed single-line `input` a list of hints in order of preference. Put the longest first. On Android, iOS, Linux, macOS, Windows and the web, the field shows the first hint that fits, or the last if none fits. Android, Linux and Windows measure the hint inside the field’s padding at its `::placeholder` font size, or the editor’s size if you omit it. Without a `font-size`, an `input` in a GTK window has the font and size of the system’s theme, and the field chooses for that font. Screen readers get the hint that the field shows. The initial HTML uses the last hint until the browser measures the field.

```contract
component App:
  view:
    Search(name="Search books", longHint="Search by title or author", shortHint="Search")

component Search(name: string, longHint: string, shortHint: string):
  view:
    input type="search" aria-label=name placeholder=[longHint, shortHint]
```

On hosts without fitting, such as the terminal, the same component shows the last nonempty hint. If the translation of `shortHint` is empty, the field shows `longHint`. If both are empty, the hint disappears.

You can pass translations or other string expressions to `Search` or write `placeholder=[t("long"), t("short")]` directly. The field chooses again when its width or font changes and when the language changes at the same width. On macOS it measures inside the field’s insets. In a tokenized search field it also leaves room for tokens and search buttons. It keeps the text and selection. The hint appears when the field is empty. Each line break becomes a space. Use a nonempty list and nonempty string literals. The field skips empty translations and computed strings and shows no hint if all are empty.

Use one string for a `textarea`, a field with `field-sizing="content"` or a field in a `header`, directly in a bottom toolbar or in an alert dialog.

Put a form in a `scroll`. When the keyboard opens on iOS, the page ends at its top edge, also in a `modal` route, so a row of buttons below the `scroll` stands just above the keys. In an app that reads `keyboardHeight` from `exactViewport()`, a `modal` route keeps its height, and you make that room yourself. The `scroll` moves the focused field up to the middle of the space that is left, or until the form ends. The next field and the button after it then show above the keys, as they do in a phone's browser. In a sheet that grows when its keyboard opens, the field takes its place in the larger space. On Android the `scroll` moves only until the field itself shows, so give the field a `scroll-margin-bottom` as tall as what must stay in view below it. Outside a `scroll`, content that does not fit above the keyboard stays covered.

Give each editing role a stable name in shared fields so iOS can remember the keyboard the user chose for it. Other hosts validate the role and omit it. For example, use `input -exact-keyboard-context="word"` and `textarea -exact-keyboard-context="definition"` on every card. Use a nonempty string literal. Keep card text out of the name. Omit the attribute to use the system default. Only text editors on the page can supply a role. Leave it off controls such as date pickers, alert prompts and search fields in system bars.

On iOS, write `-exact-keyboard-accessory="done"` on a `textarea` to put a Done button above the keyboard. Return still inserts a line break. Done ends editing. With `keyboardDismissMode="interactive"`, the button follows the keyboard as you drag and stays if you reverse the drag. A field without the attribute does not inherit the button.

On iOS, buttons directly after a plain `input` or `textarea` can act on that field. Give the field a literal `id`, and name it in `aria-controls` for a keyboard button or in `commandfor` for Scan Text:

```contract
component App:
  state sentence = "a red book"
  action clear:
    sentence = ""
  view:
    column:
      textarea id="sentence" bind=sentence aria-label="Sentence"
      button "Clear" aria-controls="sentence" toolbarPlacement="keyboard" press=clear
      button "Scan Text" commandfor="sentence" command="capture-text-from-camera"
```

- `toolbarPlacement="keyboard"` needs a `press` and keeps the button in the page. On iPad the button also shows in the keyboard's shortcuts bar while the field has focus and accepts edits.
- `command="capture-text-from-camera"` opens the system's Scan Text camera. Accepted text replaces the selection or goes in at the caret. Leave off `press`. The button is disabled when the device cannot scan or the field does not accept edits.
- Write both values as literals. Password, search and `multiple` inputs cannot have either button.

`exact check` refuses both for the web, Android, macOS, Linux and Windows. For an app that also runs there, put the field and its buttons under `if page.platform == "ios":`, with `page` from [`exactPage()`](../../@main/modules/BUILTINS.md). In the `else:`, write the field with an ordinary Clear button and let the person type or paste. An `if` around the buttons alone is refused, because the field has to come directly before them.

iOS and macOS can turn a typed straight quote into a curly one and two hyphens into a dash. Where the text must stay as typed, as in a tag, a code or a search, write `-exact-smart-quotes=false` or `-exact-smart-dashes=false` on the `input` or `textarea`. With `markup="markdown"` both are off unless you write `true`. On macOS, `-exact-text-replacement=false` also keeps the person's own text replacements out of the field. iOS cannot turn these off for one field and ignores that attribute. On the web, the browser decides.

iOS and macOS also add spaces around a pasted word and take the extra space away with a cut one. Where each character counts, as in an answer that is compared or annotated by position, write `-exact-smart-insert-delete=false` on the `input` or `textarea`. That field then inserts exactly what was copied and removes exactly what was selected. Its smart quotes, dashes and correction stay as they are. On the web, the browser decides. Android ignores the attribute, Linux accepts only `false`, and `exact check` refuses it for Windows.

Browsers, iOS, macOS and Windows can offer to finish a sentence as a person types. Where the words must be their own, as in an answer to a question, write HTML's [`writingsuggestions=false`](https://html.spec.whatwg.org/multipage/interaction.html#writing-suggestions) on the `input` or `textarea`. It changes that field only and leaves spelling, correction and smart punctuation as they are. On the web, a field without it follows the page around it, and then the browser. On iOS and macOS it turns off inline predictions and Writing Tools, and the words above the iOS keyboard stay. On Windows, it asks the touch keyboard to turn off text prediction. Other keyboards and input methods may ignore the preference. `exact check` refuses it for Android and Linux.

On iOS and macOS, `-exact-writing-tools` overrides just the Writing Tools part of `writingsuggestions`. For example, write `textarea aria-label="Draft" writingsuggestions=false -exact-writing-tools=true` to type without inline predictions and still use Proofread when the system offers it. To leave predictions alone and disable Writing Tools, write `-exact-writing-tools=false` by itself. `exact check` refuses `-exact-writing-tools` on the web, Android, Linux and Windows.

The web, iOS and macOS accept `resize="none"` on a `textarea`. iOS and macOS take only that literal value and refuse any other, including one chosen by a condition such as `resize=(page.platform == "web" ? "none" : "")`. The web also accepts CSS values such as `"vertical"`.

Android, Linux and Windows refuse the `resize` style. For an app that also runs there, write the `textarea` with `resize="none"` under `if page.platform == "web":` and one without it in the `else:`. Declare `type Page = { platform: string }`, and read `page` with `resource page = exactPage() as shape Page`.

### Show a long value on several lines

An `input` shows one line, so a long web address runs out of view. On Android, iOS and macOS, `-exact-text-axis="vertical"` wraps it. The field grows with its lines up to `max-height` and then scrolls. It is still an `input`: Return and the keyboard's action key run `submit`, and a pasted line break is dropped.

```contract
component App:
  state address = ""
  state applied = ""
  action apply:
    applied = address
  view:
    column gap=12 padding=16:
      input bind=address -exact-text-axis="vertical" field-sizing="content" width="100%" max-height="5rem" enterkeyhint="done" submit=apply placeholder="Feed address" aria-label="Feed address"
      text applied width="100%" overflow-wrap="break-word"
```

It needs `field-sizing="content"` and works with `type="text"`, `"url"` and `"email"`. `exact check` refuses it for the web, Linux and Windows. There, show the whole value below an ordinary field:

```contract
component App:
  state address = ""
  state applied = ""
  action apply:
    applied = address
  view:
    column gap=12 padding=16:
      input bind=address enterkeyhint="done" submit=apply placeholder="Feed address" aria-label="Feed address"
      text address width="100%" overflow-wrap="break-word"
      text applied width="100%" overflow-wrap="break-word"
```

For text that has line breaks of its own, use a `textarea`.

On iOS and macOS, add `-exact-find=true` to search a long note with the system Find bar.

```contract
component App:
  state note = "first match\nsecond match"
  action findNote:
    openFind("body")
  view:
    column:
      button "Find" press=findNote
      textarea id="body" bind=note -exact-find=true aria-label="Note" height=120
```

For the button, build a standalone app from source. In a collection or an iOS Canvas or world app, omit the button and its action and use ⌘F in the focused editor.

Tap Find or focus the note and press ⌘F. Type `match`. With several editors on screen, `openFind("body")` searches only the editor with `id="body"`. Use ⌘G for the next match and ⇧⌘G for the previous one. Moving between matches leaves the note and its undo history unchanged. Close Find with Escape or the close button. The last match stays selected, so typing replaces it. When focus moves to the list, the page’s ⌘F shortcut works again.

`-exact-find` takes a literal `true` or `false` and defaults to `false`. Omit it on the web, Android, Linux and Windows.

With `field-sizing="content"`, an emoji can make a line taller if the font that draws it needs more room. A letter of a taller script does the same. Set `line-height` to reserve the same height for every line.

On iOS and macOS, leave out `line-height` in a plain text area to give stacked marks room above or below a letter. This works with the system font and with a font you load. Only the line with the marks needs extra room.

```contract
component App:
  state name = "بَّْٰٓ"
  state note = "ปู่ฎุ๋  بَّْٰٓ  Tiếng Việt  🧩"
  view:
    column gap=24 padding=24:
      input bind=name aria-label="Name" font-size=40 padding=24
      textarea bind=note aria-label="Note" font-size=16 height=24 padding=4
```

A fixed text area scrolls inside its box. Even when the padding leaves less room than one line needs, you can scroll to see its highest and lowest marks. To see them all at once, increase the height or use `field-sizing="content"`. With Poppins loaded, the emoji can make the middle line taller here.

```contract
component App:
  state note = "One\n🧩\nthree"
  view:
    textarea bind=note aria-label="Note" font-family="Poppins" font-size=16 height=72
```

On Android, iOS and macOS, `textarea markup="markdown" bind=body` keeps the Markdown source in `body`. The editor shows syntax in a secondary color in the caret’s paragraph. For a selection, it shows syntax from the first selected paragraph through the last. With separate selection ranges, iOS also reveals the paragraphs between them, while macOS reveals only the first range. When the editor loses focus, it hides the marks throughout the draft. Some stay visible, such as the numbers of a numbered list and the `|` of a table.

The editor draws these in place of the marks on iOS and macOS:

- **Bulleted lists** show a dot for each item, and **quotes** show a bar for each `>` before text. The caret or a selection in the paragraph brings back its `-`, `*`, `+` or `>`.
- **Tasks** such as `- [ ] Milk` show a checkbox (a circle on iOS), also while the caret is in the paragraph. A press on it writes `[x]` or `[ ]` in `body`. A checked box takes `accent-color`. On iOS, `accent-color` (or an explicit `caret-color`, when set) tints the circle in both states. The box is disabled while the field is not editable.

On Android, outside the selected blocks or when the field loses focus:

- Headings, bold text and links hide their syntax. Code fences hide their marks and keep their lines.
- A bullet becomes a dot. A task shows an empty or checked box. Move the caret into the task to edit `[ ]` or `[x]`.
- Each level of a quote shows a vertical bar. A horizontal rule shows a line.
- Footnote labels and ordered list numbers stay visible in a secondary color. Table separators stay visible.

For a Bold button on Windows or in a standalone Android app, keep the selection in the field with `retainFocus=true`.

```contract
component App:
  state note = "# Plan\n\nSome **bold** text\n\n[Site](https://expo.dev)"
  action bold:
    format("note", "bold")
  view:
    column:
      button "Bold" press=bold retainFocus=true
      textarea id="note" bind=note aria-label="Note" markup="markdown"
```

On Windows, select `Some` and press **Bold**. The source becomes `**Some**` and the word stays selected. Ctrl+Z restores the text and selection together. You can place the caret on each mark. The editor dims marks throughout the draft unless a high contrast theme uses the system text color. While a keyboard composes a word, the editor waits for the composition to finish before applying formatting. Use literal `markup="markdown"` on the textarea. Windows still refuses it on a separate `text` reader.

Windows leaves room for headings by using a line height of at least 2.1 times the font size throughout a Markdown field. At a font size of 16, allow 34 pixels per visible line, plus padding and borders. A field sized with `rows` can show fewer lines than a plain field.

On Android, put the caret in **Plan** to see `# Plan`. Move it into **bold** to see `**bold**` and hide the heading marker. Select `Some` and press **Bold**. The field writes `**Some**` into `note`. Press Undo immediately to restore the source and select `Some` again. Once you type or delete text, Android places the caret on Undo and Redo. Selection offsets count UTF-16 units in the source, including hidden marks.

### Format a Markdown draft with a toolbar

On the web and Linux, a Markdown editor's `select` event tells a toolbar which formats are active and which commands cannot run. The parent keeps the draft and both lists. The toolbar receives the lists and sends back the command that a person chooses, so any editor can use it.

```contract
component App:
  state body = "> A quoted passage\n\nSelect some words here."
  state formats = ""
  state unavailable = ""

  action remember(selection: MarkdownSelection):
    formats = selection.formats
    unavailable = selection.unavailable

  action apply(command: string):
    format("body", command)

  view:
    column gap=8:
      MarkdownToolbar(formats=formats, unavailable=unavailable, apply=apply)
      textarea id="body" bind=body markup="markdown" select=remember aria-label="Draft" height=180

component MarkdownToolbar(formats: string, unavailable: string):
  event apply(command: string)
  view:
    row gap=6:
      button "Bold" press=apply("bold") retainFocus=true aria-pressed=hasWord(formats, "bold") disabled=hasWord(unavailable, "bold")
      button "Italic" press=apply("italic") retainFocus=true aria-pressed=hasWord(formats, "italic") disabled=hasWord(unavailable, "italic")
      button "Quote" press=apply("quote") retainFocus=true aria-pressed=hasWord(formats, "quote") disabled=hasWord(unavailable, "quote")

fn hasWord(words: string, word: string) -> bool = ` ${words} `.includes(` ${word} `)
```

`retainFocus=true` keeps the focus and the selection in the editor when a person presses a button. `aria-pressed` marks an active format. `disabled` turns off a command that cannot run at the selection, such as Bold inside a fenced code block. The draft stays Markdown source. On Linux, block markers such as `>` stay visible while editing.

See [Events](contract-grammar.md#events) for the names in `formats` and the other fields of `MarkdownSelection`. `exact check` refuses `select` on a Markdown editor for iOS, macOS, Android and Windows.

### Choose the keyboard type

Set `inputmode` on an `input` to choose the on-screen keyboard: `"numeric"` for a number pad, `"decimal"` for a number pad with a decimal separator, `"tel"`, `"email"`, `"url"` or `"search"`. It only chooses the keyboard: the field takes every key that the keyboard shows, such as the comma beside the point on an Android number pad, and any pasted text. A string binding keeps the text as typed. `type="email"`, `type="tel"` and `type="url"` choose their keyboard themselves. On iOS, an editable `type="number"` input without `inputmode` requests the decimal pad, with a minus key above it unless `min` is zero or more. See the [number field recipe](../../@main/contract/reference/docs/recipes/number-field.md) for a number pad with a **Done** button.

To edit a number, bind a text input with `inputmode="decimal"` to a state initialized with a number literal or declared as `number`. For a numeric field such as `bind=settings.speed`, initialize the record with its constructor or declare its type, as in `state settings: Settings = makeSettings()`.

```contract
component App:
  state speed = 1.25
  view:
    input bind=speed inputmode="decimal" aria-label="Playback speed"
```

The field keeps `1,` as typed while `speed` holds `1`. Empty or invalid text leaves the last valid number in place. Each field shows its own draft while the number matches the value at the last edit. Changing the number elsewhere shows the new value immediately. Assigning the same number leaves the draft in place, even when it is invalid.

The field accepts the selected locale’s digits and decimal separator, ASCII digits, a comma and a point. It reads no grouping marks. For example, `1,250` means `1.25`, and `1,234,5` is invalid. An exponent works as in `parseNumber`, so `1e2` means `100`.

On blur or submit, the field shows ASCII digits with the locale’s decimal separator (a comma for French and a point for English). It omits grouping and trailing fractional zeros and shows `-0` as `0`. If the number would print with an exponent, the field keeps the digits of the last valid edit instead. As with `formatNumber`, `{}` in `strings/fr.json` supplies French formats.

For your own `blur` or `submit` action, use an explicit `value` and `input` handler. Inside a `for` loop use those attributes with a separate string draft per row.

### Read an amount of money

Keep the text as the person typed it, and the amount as a whole number of cents. `parseNumber` gives nothing for text that is not a number, so say that and do not take it as 0. Many number pads have a comma and no point, so read "12,50" as 12.50. Removing the comma would make it 1,250. "1,250" can mean two amounts, so refuse it. Show the amount that you read, so that the person can check it before saving.

```contract
fn cents(typed: string) -> number?:
  let text = typed.trim().replaceAll(",", ".")
  let point = text.indexOf(".")
  let clear = (point < 0 || text.length - point <= 3) && !text.toLowerCase().includes("e")
  let n = clear ? parseNumber(text) ?? 0 : 0
  n > 0 ? some(round(n * 100)) : none

fn money(cents: number) -> string = formatNumber(cents / 100, "currency", "USD")

component App:
  state typed = ""
  state saved = 0
  derive amount = cents(typed)
  action type(v: string):
    typed = v
  action save:
    match amount:
      case some(n):
        saved = n
      case none:
        focus("amount")
  view:
    column gap=8 padding=16:
      input id="amount" value=typed input=type submit=save inputmode="decimal" placeholder="12.50" aria-label="Amount" aria-invalid=(typed != "" && amount == none) testId="amount"
      if typed != "":
        text (match amount { case some(n) => `Amount: ${money(n)}`, case none => "Write one amount, such as 12.50" }) role="status" testId="read"
      button "Save" press=save disabled=(amount == none) testId="save"
      text `Saved: ${money(saved)}` testId="saved"
```

This test types what a person might:

```contract-test
test "an amount is read as one sum or refused":
  type "amount" "12,50"
  expect text "read" == "Amount: $12.50"
  tap "save"
  expect text "saved" == "Saved: $12.50"
  type "amount" " 1250 "
  expect text "read" == "Amount: $1,250.00"
  type "amount" ".5"
  expect text "read" == "Amount: $0.50"
  type "amount" "1,250"
  expect text "read" == "Write one amount, such as 12.50"
  type "amount" "1.234,56"
  expect text "read" == "Write one amount, such as 12.50"
  type "amount" "abc"
  expect text "read" == "Write one amount, such as 12.50"
  type "amount" "-5"
  expect text "read" == "Write one amount, such as 12.50"
  type "amount" "1e3"
  expect text "read" == "Write one amount, such as 12.50"
```

- Send and store the cents. Sums of whole numbers stay exact, while `0.1 + 0.2` is not `0.3`.
- Change the text only when the person leaves the field, if at all. A change while they type moves the caret.
- For a budget that can be 0, write `n >= 0`. For a currency without cents, such as the yen, do not multiply by 100, and refuse a fraction.

### Offer suggestions under a field

On the web, iOS and macOS, a text or search field can offer suggestions while a person types. The field takes any other text too:

```contract
component App:
  state fruit = ""
  view:
    column gap=12 padding=16:
      input list="fruits" bind=fruit placeholder="Fruit" aria-label="Fruit" testId="fruit"
      datalist id="fruits":
        option "Apple"
        option "Pear"
        option "Plum"
      text `You chose ${fruit}`
```

The options can come from state or a `resource` through a `for`. Give an `option` a `value` when the field should hold something else than its text. A field with `type="password"` takes no `list`.

On iOS and macOS, `option "東京" value="東京" title="とうきょう"` shows the reading on a second line. Type `とう` and choose the row, or highlight it with an arrow key and press Return. Only `東京` goes into the field. On iOS, an app with a `canvas` drawn by `data/` offers no field suggestions. On macOS, Escape dismisses the list and keeps the draft. Disabled options remain visible and cannot be chosen. The browser chooses how to show suggestions on the web.

On the web, `list` also works with `type="date"`, `"time"`, `"datetime-local"` and `"color"`. The browser's picker then offers the options. Write each `value` as the field holds it, such as `option "Christmas Eve" value="2026-12-24"`. Android, Linux and Windows refuse `list` on a text or date field. macOS also refuses it on a date field. Show a `button` for each suggestion below the field there.

In an iOS source build, the date button fits the localized date or the calendar symbol for an empty value. For example, `input type="date" bind=day -exact-max-text-size="large" aria-label="Day"` limits both the title and the space it takes. You can also put the limit on the enclosing group. An explicit width or height still applies.

On iOS, add `multiple` to a date input to show an inline calendar. Bind a `string[]` of local days in `YYYY-MM-DD` form. Each tap adds or removes one day. Paging keeps the selection, and changing time zones keeps the same day keys.

```contract
component App:
  state days: string[] = []
  view:
    column:
      input type="date" multiple min="2026-03-08" max="2026-04-02" bind=days aria-label="Days off"
      for day in days key=day:
        text day
```

Both limits are inclusive. The calendar returns the selected days in chronological order and returns `[]` when you clear the last day. Use a single date input for `list` suggestions or on other hosts.

On iOS, `list` on a date input puts a dot under each suggested day. To let someone open only days with a reading session, add `-exact-list-only=true` to the date input.

```contract
component App:
  state day = "2026-03-12"
  state history: string[] = ["2026-03-08", "2026-03-12"]
  view:
    column:
      input type="date" list="sessions" -exact-list-only=true bind=day aria-label="Reading history"
      datalist id="sessions":
        for d in history key=d:
          option value=d
      text `Reading on ${day}`
```

Each value is a local calendar day in `YYYY-MM-DD` form. Disabled options, invalid dates and days outside `min` and `max` get no dot. Updating `history` while the calendar is open keeps the visible month and selected day and sends no `input` or `change`. Omit `-exact-list-only` to allow any day in range. Only iOS supports this restriction. `exact check ios` refuses a date input in an app with a `canvas` drawn by `data/`.

## Edit a record field

Use `bind=draft.front` on an input to edit one field of a record in the current component's state. For a reusable control, declare which prop supplies its value and which action accepts an edit. Both inputs below update the same draft.

```contract
type Draft = { front: string, back: string }

component App:
  state draft = Draft(front="cat", back="猫")
  view:
    column:
      WordField(bind=draft.front)
      input bind=draft.back aria-label="Back"

component WordField(value: string, edit: action(string)):
  bind value = edit
  view:
    input value=value input=edit aria-label="Front"
```

`bind value = edit` pairs a prop of type `T` with an `action(T)`. The caller owns the state. Editing the front runs the equivalent of `draft = draft with { front: s }` in the caller, so an earlier edit to the back survives.

A component can declare one pair. To validate an edit or handle an optional record, pass the value and setter explicitly, as in `WordField(value=draft.front, edit=editFront)`.

## Switches, pickers and radio buttons

Use a switch for a setting that is on or off. Use a checkbox to mark an item, such as a completed task. For one choice among several, use a `select` on any host.

On Windows, you can also use `input type="radio"`. Give all choices in a group the same nonempty `name`. Give each choice a distinct `value` and set `checked` by comparing that value with the current choice. Tab visits the group once. The arrow keys select the next or previous enabled choice unless a `keydown` handler calls `preventDefault()`.

On iOS, a source build sizes `input type="checkbox" bind=done aria-label="Done"` to the system button with a square symbol. Checking it leaves its size unchanged. Omit `width` and `height` to let it grow with Dynamic Type. Tapping the surrounding `label` or activating the checkbox with VoiceOver also runs its `press` handler once. The embedded UIKit session builder has no checkbox presenter. Use a standalone app for this control.

On iOS and macOS a switch takes the size that the system draws, which is wider than on the web: 63 by 28 on iOS 27 and 54 by 24 on macOS 27. Leave its `width` out, so the text beside it starts after it. On Android a switch is 52 by 32 and a checkbox 18 by 18, the sizes of Material 3, unless you give it a size of its own. When it is on, it is drawn in the nearest `accent-color`. A tap on the `label` around it, or in the 48 by 48 area around its middle, changes it as well. On Android 11 and later, TalkBack says its state in the same words as for a system control.

On the web, Safari 17.5 and later draws its own switch. In other browsers, Exact draws one of 38 by 22 pixels in the nearest `accent-color`, or else in the browser's accent. It follows the writing direction, forced colours and reduced motion. On a touch screen, a tap in the 44 by 44 pixels around its middle also changes it. Your own styles, such as `width`, `height` and `background-color`, replace the defaults, but forced colours replace a `background-color`. To draw the whole control yourself, write `appearance="none"`.

```contract
component App:
  state wifi = false
  state plan = "free"
  action setWifi(v: bool):
    wifi = v
  action choosePlan(v: string):
    plan = v
  view:
    column gap=8 padding=16:
      input type="checkbox" switch checked=wifi change=setWifi aria-label="Wi-Fi"
      select value=plan change=choosePlan aria-label="Plan":
        option "Free" value="free"
        option "Team" value="team"
      text `Plan: ${plan}`
```

This app passes `exact check` on the web, iOS, Android, macOS, Linux and Windows. A `select` holds only `option` and `optgroup` elements, and each `option` belongs in one of them or in a `datalist` (`lower-option-parent`).

Use `for`, `if` or `match` to change the list of options. Give each option a stable value so a choice survives a change in order. The picker stays blank until an option matches the bound value.

An option can have an empty value, as in `option "All rooms" value=""`, and a person can choose it again after another. On the web, the blank is a hidden, disabled `option` in front of yours, also with an empty value. A browser test that selects by the value `""` finds the blank and cannot choose it, so select your option by its label.

On iOS, macOS and Android, a pop-up `select` with `align-self="flex-start"` in a column reserves room for its widest title after `text-transform`. Here the picker fits `STRASSE` even when it shows `AB`. The values stay `street` and `other`.

```contract
component App:
  state choice = "other"
  view:
    column:
      select align-self="flex-start" text-transform="uppercase" bind=choice aria-label="Street":
        option "Straße" value="street"
        option "ab" value="other"
```

In an iOS source build, a pop-up `select` reserves the width and height of its largest choices before the first frame. UIKit measures each title in the menu’s text size and layout direction. A second line appears only in the open menu. With a custom font size or a title that comes from live data, Exact estimates the size from the text. A wheel or a separate page of choices keeps its own layout.

The closed `select` shows its choice on one line. If the choice is too wide, iOS makes it smaller at the accessibility text sizes, down to half, and then ends it with “…”. At the other sizes it ends with “…” at once. Keep the choices short, or put a longer explanation in a text below.

On the web, WebKit browsers such as Safari ignore the `padding` and `border-radius` of a `select` until you write `appearance="none"`, which also removes the arrow. To match the other fields of your app, draw an arrow over the end and let presses through it:

```contract
component App:
  state plan = "team"
  view:
    column padding=16:
      row position="relative" align-items="center":
        select bind=plan aria-label="Plan" appearance="none" flex-grow=1 height=48 padding-left=12 padding-right=36 border-radius=12 background-color="-exact-fill":
          option "Free" value="free"
          option "Team" value="team"
        text "▾" aria-hidden=true position="absolute" right=14 pointer-events="none"
```

On Android, the choice stands at the start of the closed `select`, with a dropdown arrow in the same `color` at the end. Your `background-color`, border and corners keep the arrow. For the title in the middle without the arrow or the default fill, write `appearance="none"`.

To change the options from state:

```contract
component App:
  state plan = "team"
  state plans = ["free", "team"]
  action add:
    plans = ["business", "team", "free"]
  view:
    column gap=8 padding=16:
      select bind=plan aria-label="Plan":
        for id in plans key=id:
          option id value=id
      button "Show business plan" press=add
```

On iOS, write `select bind=plan appearance="-exact-wheel" aria-label="Plan":` in the example above to keep the choices visible on a wheel. The wheel centers the option whose value matches `plan`, even when you insert an option above it. Turning the wheel or adjusting it with VoiceOver updates the same binding. Use one line per option and leave out group headings. Omit `appearance` for the menu or when targeting other platforms.

### Group options under headings

Put options in an `optgroup` to show them under a heading in the menu:

```contract
component App:
  state choice = "basic"
  state installed = ["basic", "cloze"]
  state offline = false
  action goOffline:
    offline = true
  view:
    column gap=8 padding=16:
      select bind=choice aria-label="Note type":
        optgroup label="Installed":
          for name in installed key=name:
            option name value=name
        optgroup label="Suggested" disabled=offline:
          option "Listening" value="listening"
      button "Go offline" press=goOffline
```

`label` is required, and it can change while the app runs. `disabled` disables every option in the group. A group holds options, directly or through `for`, `if` and `match`, and no other group. Options can also stand before, between and after the groups. The bound value finds its option in any group, so the choice stays when an option moves to another one. The platform draws the heading, which nobody can choose. A native menu leaves out the heading of a group without options.

The same headings and changing options work on the web, iOS, macOS, Android, Linux and Windows.

### Explain an option under its title

A second `text` in an option explains it in the menu:

```contract
component App:
  state choice = "listening"
  view:
    column padding=16:
      select bind=choice aria-label="Note type":
        option "Basic" value="basic"
        option value="listening":
          text "Listening"
          text "Audio on front, transcript on back"
        option value="reading":
          text "Listening"
          text "Transcript on front, audio on back"
```

An option holds a string, one `text`, or two (`lower-option-text`). The menu draws both texts, so they take no attributes. An option with two needs a `value` (`lower-option-value`). The closed control shows the title only. A screen reader reads both in the menu.

The explanation stands under the title. Windows shows it in a column beside the titles, and macOS before 14.4 as the option's tooltip.

On the web, such a `select` is a [customizable select](https://developer.mozilla.org/en-US/docs/Learn_web_development/Extensions/Forms/Customizable_select): the page draws the menu, in its light or dark scheme, and a phone shows it in place of the system's picker. The closed control keeps the border, padding, font and colours that you write, and it is as wide as the chosen title unless you give it a `width`. A browser without customizable selects, such as Firefox 159, and a `select multiple` show both texts on one line with a space between them.

### Choose several values on the web

Write `select multiple` for a list in which a person can choose more than one option. Each `option` says with `selected` whether it is chosen, and `change` hands its action the values of all chosen options as a `string[]`, in the order they are written.

```contract
type Filter = { id: string, label: string, active: bool }

component App:
  state filters = [Filter(id="deck-1", label="Study", active=true), Filter(id="deck-2", label="Study", active=false), Filter(id="verbs", label="Verbs", active=false)]
  action choose(ids: string[]):
    filters = filters.map(f => f with { active: ids.includes(f.id) })
  view:
    column padding=16:
      select multiple change=choose aria-label="Filters":
        for f in filters key=f.id:
          option f.label value=f.id selected=f.active
```

Give each option its own `value`. Labels can repeat. If the action leaves the state as it was, the browser's selection goes back to it. On the web, a `select` without `value` or `bind` starts at its first enabled option and keeps what a person chooses, also when the action changes something else. `select multiple` takes no `value`, `input` or `bind`. For an `Id<T>`, write `value=formatId(id)`.

On iOS and macOS, put `select multiple change=choose aria-controls="q" toolbarPlacement="search"` beside an `input id="q" type="search"` in a header or inline. Give every option a distinct ID without a NUL character, including options the person has yet to choose. Each chosen option appears as a removable token. Removing a token or undoing a removal sends the chosen IDs to `choose`. The input keeps its query. On Mac, scroll across the tokens to see any that do not fit. Click a token to remove it, or press Delete at the start of the query to remove the last token. Undo restores a removal that the app accepted. On iOS, changes to `selected` wait for composition to end. On Mac the tokens can change while the text stays marked. Android, Linux, Windows and the web do not support this pairing.

For a list on a native host, write a switch (`input type="checkbox" switch`) for each choice, or a `select` of one value.

### Open a long list of choices as a page

On iOS, a `select` opens a menu by default. When the choices are too many for a menu, write `navigationPresentation="push"` on the `select`. Its row then opens the choices as a page of the navigation stack, with a checkmark on the current one:

```contract
routes nav:
  home "/"

component App:
  state voice = "Aria"
  state voices = ["Aria", "Bruno", "Clara", "Daniel", "Elena", "Felix"]
  view:
    main navigationKey=`${top(nav).id}` position="absolute" inset=0:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` position="absolute" inset=0:
          header:
            text "Reading" role="heading" aria-level=1
          list listStyle="grouped" flex=1 min-height=0:
            section:
              label:
                text "Voice"
                select bind=voice navigationPresentation="push":
                  for name in voices key=name:
                    option name value=name
```

Choosing a voice delivers `change` once and returns to the form. The headings of `optgroup`s and the second lines of options show on the page as they do in the menu. Back returns without a `change`. The page also closes when its `select` leaves the page, turns `disabled` or `inert`, or the app itself goes to another page. In a system tab bar it stays open while the person looks at another tab. The page is no route, so it has no URL and the router's stack does not include it.

The attribute takes only the literal `"push"` (`lower-attr-value`). The `select` keeps its menu where it is outside a navigation stack, such as in a dialog, and on the web, macOS, Linux and Windows. Android refuses a labelled `select`, with or without the attribute.

### Choose one entity by its ID

Give a `select` an `Id<T>` value to have the compiler hold every option and the change action to that entity. The host still receives strings.

```contract
type Deck = { id: Id<Deck>, name: string }

component App:
  state deck = parseId<Deck>("inbox")
  state inbox = Deck(id=parseId<Deck>("inbox"), name="Inbox")
  state travel = Deck(id=parseId<Deck>("travel"), name="Travel")
  action choose(value: Id<Deck>):
    deck = value
  view:
    column gap=8 padding=16:
      select value=deck change=choose aria-label="Deck":
        option inbox.name value=inbox.id
        option travel.name value=travel.id
      text `Deck: ${formatId(deck)}`
```

To omit the action, write `select bind=deck aria-label="Deck":`. An option with a card's ID is refused at that option (`type-id-mismatch`), as is one with a plain string or no `value` (`type-id-raw`). An action that takes another type is refused at `change` (`type-handler-payload`). The `value` of the action's optional `InputEvent` stays a string.

### Limit a time to an overnight range

On `input type="time"`, a `min` later than `max` sets a range that runs past midnight. This app keeps a time from 23:00 through 02:00:

```contract
component App:
  state start = "23:30"
  action setStart(v: string):
    if v >= "23:00" || (v != "" && v <= "02:00"):
      start = v
  view:
    input type="time" min="23:00" max="02:00" value=start change=setStart aria-label="Start"
```

The macOS and Linux pickers accept only times in the range. Android moves a time outside it to the nearer end. In a browser, a person can still type a time outside it, so check the value in the action as shown. The `v != ""` test ignores a cleared field.

iOS refuses a `min` later than `max` (`host.ios.time-precision`). For iOS, leave out `min` and `max` and keep the check in the action. Windows refuses time inputs.

### Ask for a date with a time

`input type="datetime-local"` picks a date and a time in one control. Its value is text such as `"2027-01-09T00:30"` with no time zone, so it names the same wall time wherever the app runs. This app offers the 90 minutes around midnight:

```contract
component App:
  state reminder = ""
  view:
    column gap=8 padding=16:
      input type="datetime-local" min="2027-01-08T23:30" max="2027-01-09T01:00" bind=reminder aria-label="Reminder"
      text (reminder == "" ? "No reminder" : reminder)
```

The iOS and macOS pickers offer 00:30 on the ninth and not on the eighth. They open at the current minute, moved into the limits, and write the state when you press Done. An empty value shows a calendar symbol with no date.

Android asks for the date and then for the time. Back in the second dialog returns to the date. The state changes once, when you confirm the time, and Cancel in either dialog leaves it as it was. The button shows the value in the reader's language, or a dash when it is empty.

`exact check ios` and `exact check macos` refuse a literal that is not written `YYYY-MM-DDTHH:mm` and a `min` later than `max` (`host.ios.time-precision`, `host.macos.time-precision`). Linux and Windows refuse the control. There, use `input type="date"` with a `select` for the time, or a text field on Windows.

### Offer a time in steps

`step` is a number of seconds on a time input, so `step="900"` offers a time every 15 minutes:

```contract
component App:
  state reminder = "08:00"
  view:
    column gap=8 padding=16:
      input type="time" min="08:00" max="18:00" step="900" bind=reminder aria-label="Reminder"
      text `Reminder at ${reminder}`
```

The iOS wheel opens beside the field and shows 00, 15, 30 and 45. Turn it to choose a time, or tap Done to accept the time it suggests. Tapping outside closes the wheel without making another choice. On macOS an arrow key goes to the next or the previous quarter, and a typed minute becomes the quarter before it. `datetime-local` takes the same `step`. A value the app sets between two steps opens at the step before it.

Android's clock shows every minute and has no limits. When you confirm a time outside `min` and `max` or between two steps, the state gets the nearest time they allow, or the later of two as near. A value between two steps opens at that time too. Steps count from `min`, or from midnight without one, and a `step` above one day (`86400`) on a time input is ignored. The clock has no seconds.

The iOS and macOS pickers count minutes from the hour, so a `step` has to divide the hour into whole minutes and a `min` has to be a literal on a step. Without `step`, the pickers offer every minute. `exact check` refuses any other step (`host.ios.time-step`, `host.macos.time-step`).

On iOS and macOS, `input type="date" min="2026-12-07" step="7"` accepts Mondays starting on December 7. The calendar counts days from `min`, or from 1970-01-01 without it. Use a literal whole number from 1 to 16,777,216 (`host.ios.date-step`, `host.macos.date-step`). On macOS, the calendar shows every day and enables Done only on a step. In a filled field, the up and down arrows on the day move by one step. Typing a date between steps leaves the bound value unchanged.

The Android picker offers every day. `exact check` refuses a date `step` other than `"1"` there (`host.android.date-step`). For Mondays only, use a `select` with those days, or check the day in the action.

A browser accepts a typed time between two steps, so check the value in the action there. The Linux picker lists every minute and every day, names the step above them, and lets a person apply only a time or a date on a step. It takes a date `step` in days, so `min="2026-12-07" step="7"` allows Mondays. Without a `min`, the days count from 1970-01-01.

### Choose a colour

`input type="color"` shows a colour and opens the system's colour picker. A choice gives you a `#` and six lower-case hex digits, such as `"#336699"`, with no opacity. This app previews the colour on `input` and saves it on `change`.

```contract
component App:
  state tint = "#336699"
  state saved = "#336699"
  action preview(value: string):
    tint = value
  action save(value: string):
    saved = value
  action reset:
    tint = saved
  view:
    column gap=12 padding=16 align-items="flex-start":
      input type="color" value=tint input=preview change=save aria-label="Highlight color"
      text "Highlighted text" background-color=tint
      button "Reset" press=reset
```

On iOS and macOS, add `alpha=true` to edit opacity. For example, start the highlight above at `"#ffff004d"` (yellow at about 30% opacity). The picker accepts six digits for an opaque colour and returns eight digits, `#rrggbbaa`. Changing only the opacity to 60% gives `"#ffff0099"`. Fully transparent yellow is `"#ffff0000"`.

On iOS and macOS, `input` runs for each colour you try. `change` runs once when the picker closes on a different colour. If the app writes a colour while the picker is open, both the control and the picker show it. A missing or malformed value shows black.

On iOS the picker is a sheet on an iPhone and a popover on an iPad. On macOS it is the system's colour panel, which closes the choice when you close the panel or open it for another control. VoiceOver reads the `aria-label` and the colour.

On Linux the button opens GTK's colour dialog. It reads hex digits in either case and shows black for an empty or malformed value. Select sends `input` and then `change` once if the result differs from the stored text. For example, confirming black in an empty field gives `#000000`. Cancel and a new value from the app both close the dialog without sending a choice.

On Windows the button opens the system's colour dialog. It reads hex digits in either case and shows black for an empty or malformed value. OK sends `input` and then `change` once if the result differs from the stored text, also when the app wrote a colour while the dialog was open. Cancel sends nothing. A screen reader reads the `aria-label` and the colour.

Android refuses the control. There, offer the colours as buttons or in a `select`.

### State-bound attributes on the web

Bind the attribute to the state it follows. For example, `button "Minus" press=dec disabled=(count == 0)` starts disabled when the count is zero. A press on a second button that raises the count to one enables Minus.

The page updates the existing control. A text field can change its `placeholder` or `disabled` state while the browser keeps the text you typed. A button can change its `aria-label`, `title` or `aria-expanded`. For [routed tabs](navigation.md#tabs), use `aria-selected=(nav.tab == "mail")`.

## Tabs and segmented choices

For an independent yes or no choice, a drawn button can use `role="checkbox"` with `aria-checked`. Reserve `aria-pressed` for a toggle button. For one choice among several, expose the group and each option. On the web, test that Tab enters at the selected option, an arrow moves the selection and Tab leaves the group.

A tab bar is a `row role="tablist"` of `button role="tab"` buttons, each with `aria-selected`, and a `role="tabpanel"` for the content. A segmented choice is a `role="radiogroup"` of `button role="radio"` buttons, each with `aria-checked`. Bind each button’s state to the current choice.

```contract
component App:
  state tab = "day"
  action pick(v: string):
    tab = v
  view:
    column gap=8 padding=16:
      row role="tablist" aria-label="Range":
        button "Day" role="tab" aria-selected=(tab == "day") aria-controls="panel" press=pick("day")
        button "Week" role="tab" aria-selected=(tab == "week") aria-controls="panel" press=pick("week")
      column id="panel" role="tabpanel":
        text (tab == "day" ? "Today" : "This week")
```

This app passes `exact check` on the web, iOS, Android, macOS, Linux and Windows.

- On the web, the arrow keys move focus between the tabs of a `tablist`: left and right, or up and down with `aria-orientation="vertical"`.
- On Linux, the arrow keys move to the next or previous `tab` button in its group and press it. They do the same for `radio` buttons that stand side by side without a `radiogroup` around them.
- On the web, Windows and Linux, the radio buttons in a `role="radiogroup"` share one Tab stop. On the web, put the buttons directly inside the group.
  - Tab enters at the checked button if it is enabled. Otherwise Windows and Linux start at the first enabled button. The web starts there too, but remembers the last focused button on return if it is still enabled.
  - The arrow keys focus and press the next or previous enabled button, wrapping at the ends. Left and Right follow the writing direction.
  - If you handle `keydown`, `keyup` or `keycapture` on the group or a radio button, you supply the navigation. On Windows and Linux this also applies to other elements in the group except text fields. Windows refuses `keyup`.
- On Android, the arrow keys move focus between the tabs of a `tablist`, without pressing them. [Toolbars and grids](#toolbars-and-grids) describes these keys.
- Each activation of a `radio` or `tab` button runs its `press`, even when it is already selected. To scroll the current list back to the top, check for that choice in the action before setting the selection.
- On iOS, a `row role="radiogroup"` of two or more plain native `radio` buttons is a segmented control.
- On macOS, a `tablist` or `radiogroup` is an `NSSegmentedControl` when it holds two or more native buttons with the matching role and only text inside, one of them is selected, and they stand in one row with no gap between them. With `direction="rtl"` the first segment is at the right, and the arrow keys still move to the side they point to. A `radio` button can instead hold a single `symbol:` image, and its `aria-label` then names the segment. Neither the group nor its buttons have a background or border of their own, the buttons have no key or hover action, and a symbol has no tint. Each group counts for itself: one with a `tab` or `radio` button of your own drawing, or with `appearance="none"`, stays a row of single buttons beside others that are segmented controls.

On iOS and macOS, a segmented radio group takes the buttons’ shared `-exact-control-size`. Set it once on the row. Different sizes keep the buttons separate. On iOS, mini through regular use the picker’s natural height. Large and extra-large use up to 48 points, limited by the height of the buttons.

To catch a change that would split the picker, add `requires="segmented-control"` to the row on iOS or macOS.

```contract
style Compact:
  -exact-control-size="small"

component App:
  state grid = false
  action choose(value: bool):
    grid = value
  view:
    row role="radiogroup" aria-label="View" class=Compact requires="segmented-control":
      button "List" role="radio" aria-checked=(!grid) press=choose(false)
      button "Grid" role="radio" aria-checked=grid press=choose(true)
```

Keep at least two plain radio buttons side by side with no gap and one choice checked. Let all the buttons size themselves or give them the same height. Use one text label per button. On macOS, each button needs a `press` action and can use one untinted symbol with an `aria-label` instead of text. On iOS, an empty, absolutely positioned `box` with `pointer-events="none"` can draw a divider.

You can put the buttons in a component. If you set `-exact-control-size="large"` on Grid, `exact check macos` and `exact check ios` point to that size. Remove the override to use the row’s size again. If the final layout or a bound value leaves the buttons separate, the development app warns once when they split. Omit `requires` for custom groups.

Other hosts have no such control, so `exact check` refuses `requires="segmented-control"` on a row that they can show. In a file that they share, put the row in a branch for iOS and macOS. A check for another host leaves that branch out:

```contract
type Page = { platform: string }

component App:
  resource page = exactPage() as shape Page
  state latest = false
  action choose(value: bool):
    latest = value
  view:
    column:
      if page.platform == "ios" || page.platform == "macos":
        row role="radiogroup" aria-label="Filter" requires="segmented-control":
          button "Featured" role="radio" aria-checked=(!latest) press=choose(false)
          button "Latest" role="radio" aria-checked=latest press=choose(true)
      else:
        row role="radiogroup" aria-label="Filter" gap=8:
          button "Featured" role="radio" aria-checked=(!latest) press=choose(false)
          button "Latest" role="radio" aria-checked=latest press=choose(true)
```

On the web, macOS, Linux and Windows, and on iPad and Android with a keyboard, a `listbox` of `option` elements or a `tree` of `treeitem` elements has one Tab stop. Except on the web, make each item a `button`, or a `row`, `column` or `box` with a `press` action, so it can take keyboard focus. On Linux, Windows and Android, a `text` with a `press` works too. On macOS, give one item `tabindex=0` to reach the group when Keyboard Navigation is off. Up and Down move past disabled items. On the web, Linux and Windows, the keys also move past an item with `aria-disabled` or `visibility="hidden"`, and the focus moves on from an item that gets `aria-disabled`. On Android, use `disabled` for an item that the keys must skip, because they still stop at one with `aria-disabled`. Home and End go to the first and last available items. Type the start of a label to move to a match. Space and Enter run the focused item’s `press` action. Moving focus alone leaves the selection unchanged.

```contract
component App:
  state selected = "Bold"
  action pick(name: string):
    selected = name
  view:
    column role="listbox" aria-label="Formatting":
      for name in ["Bold", "Italic", "Underline", "Code"] key=name:
        button name role="option" aria-selected=(selected == name) press=pick(name)
```

For a tree branch, set `aria-expanded` and give it a `press` action that toggles the children, in a `role="group"` after the branch. Right opens the branch or moves to its first available child. Left closes the branch or returns to the parent. In right-to-left text the keys reverse. A listbox with `aria-orientation="horizontal"` uses Left and Right instead of Up and Down.

```contract
component App:
  state opened = false
  state selected = ""
  action toggle:
    opened = !opened
  action pick(name: string):
    selected = name
  view:
    column role="tree" aria-label="Files":
      button "Folder" role="treeitem" aria-expanded=opened press=toggle
      if opened:
        column role="group" padding-left=16:
          button "Notes" role="treeitem" aria-selected=(selected == "Notes") press=pick("Notes")
      button "Readme" role="treeitem" aria-selected=(selected == "Readme") press=pick("Readme")
```

On the web, in a [virtualized listbox](../../@main/web/ELEMENTS-AND-STYLES.md#text-dates-images-and-lists), put `role="option"` on the root of each row. End and typing can reach options outside the visible window.

For a native listbox, put `role="listbox"` on a `list` with `virtualized=true`. Give the loop one root element, a focusable button or pressable box with `role="option"`. For a tree, use `role="tree"` and `role="treeitem"`. On macOS, iPad and Android, a choice nested inside another box participates only while mounted.

With this row structure, Home and End reach the first and last available choices. On macOS and iPad, an arrow can cross a run of disabled rows even when the next available item is outside the window. Where supported, Page Up and Page Down move by one viewport with a row of overlap. These keys and typing skip disabled rows and rows with a different role, even outside the window. The list scrolls the destination into view and gives it keyboard focus.

For choices at the row root, typing starts at the next row and wraps once. The next letter of a longer prefix checks the current match first. The search by row index checks at most 4,096 rows per letter and stops at the first match. Use `aria-label`, a plain title or a single unconditional text child. Give conditional or compound titles an explicit label. The search skips a name it cannot read without mounting the row.

On Linux and Windows, arrows, Home, End and typing can also reach nested items outside the window. Use one virtualized list in the group, without sections. The search for nested items can check the whole list. It also handles a second letter that arrives before the window shows the first match.

```contract
component App:
  state town = "Town 1"
  action pick(name: string):
    town = name
  derive towns = range(1000).map(n => n == 700 ? "Zurich" : `Town ${n}`)
  view:
    list role="listbox" aria-label="Towns" virtualized=true height=240 estimated-item-height=32:
      for name, n in towns key=n:
        button name role="option" tabindex=0 height=32 disabled=(n > 700 && n < 999) aria-selected=(town == name) press=pick(name)
```

On macOS or iPad, press End to focus Town 999. Up skips the disabled rows and focuses Zurich. Typing Z from Town 999 reaches Zurich too. Press Space to select it.

On the web, Linux and Windows, Tab also enters a virtualized list whose mounted rows are all disabled. It goes to the first available item and shows it.

Use `aria-disabled` for a choice that a person can still click to learn why it is unavailable. The keys skip it, and the action checks the state:

```contract
component App:
  state note = "Pick a seat"
  action pick(seat: string, taken: bool):
    note = taken ? `${seat} is taken` : `You have ${seat}`
  view:
    column:
      column role="listbox" aria-label="Seats":
        for seat in ["1A", "1B", "1C"] key=seat:
          button seat role="option" aria-disabled=(seat == "1B") press=pick(seat, seat == "1B")
      text note
```

To handle a key before the group does, put a `keydown` action on an element around the group and call `preventDefault()`. The action runs before the focus moves. An action on the group or an item replaces the group's keys.

Write the keys yourself for virtualized trees on the web and for a flat tree that uses `aria-level` to describe its branches. A field that controls a popup keeps its own keys. Other roles, including `treegrid` and `menubar`, still need app keys. To avoid the `lower-role-keys` warning, handle the keys with `keydown` on the group or a member. If another element names the listbox or tree in `aria-controls`, handle the keys on that element. If the group uses `aria-activedescendant`, handle the keys on the group and update the active item’s id.

## Toolbars and grids

On iPad with a keyboard, macOS, Android, Linux, Windows and the web, a `role="toolbar"` and a `role="grid"` are each one Tab stop. The arrows move focus inside the group. Use the same row on iPhone. For a native bar at the bottom of an iOS page, add [`toolbarPlacement="bottom"`](navigation.md#put-actions-and-search-at-the-bottom).

To visit each enabled action in order with Tab and in reverse order with Shift+Tab, use `role="group"`. On Android this also works when the buttons are native views.

```contract
component App:
  state bold = false
  state day = 2
  action embolden:
    bold = !bold
  action pick(n: number):
    day = n
  view:
    column gap=8 padding=16:
      row role="toolbar" aria-label="Format" gap=4:
        button "Bold" aria-pressed=bold press=embolden
        button "Plain" disabled=(!bold) press=embolden
        link "Help" href="https://example.com/help"
      column role="grid" aria-label="Days" direction="rtl":
        for week in [0, 1] key=week:
          row role="row":
            for n in [1, 2, 3] key=n:
              button `${week * 3 + n}` role="gridcell" aria-selected=(day == week * 3 + n) press=pick(week * 3 + n)
```

- In a toolbar, Left and Right move between its buttons, links and checkboxes, and go around at the ends. With `aria-orientation="vertical"`, Up and Down do. Home and End reach the first and the last.
- In a grid, put the cells of each line in a `role="row"`. Give each cell `role="gridcell"`. On the web, macOS, Linux, Windows and Android, a `columnheader` or `rowheader` can also be a cell. The arrows move by one cell and stop at the edges. Home and End reach the ends of the row, and Control with Home or End the first and the last cell. In a virtualized list these are cells of the rows that are loaded.
- A cell with buttons or links gives the focus to them, one after another. On the web, a cell of plain text takes the focus itself. On macOS, Linux, Windows, Android and iOS, the arrows skip a cell without a control.
- If a row leaves out a cell, give its other cells their `aria-colindex`, so that Up and Down stay in the column. They pass a row that has no cell there. macOS, Linux, Windows, Android and iOS use the positions of the cells on screen and need no `aria-colindex`. A cell that fills several columns is a `td` or `th` with `colspan`.
- Tab returns to the control that had the focus last, or in a grid to the cell with `aria-selected=true`.
- Left and Right follow the writing direction. Disabled and hidden controls are passed over. If the focused control is removed or disabled, the nearest one takes the focus.
- A text field, a `select`, a slider, and a group inside with its own role each keep their keys and their own Tab stop.

A `keydown`, `keycapture` or `keyup` action on the group supplies its own navigation. The same holds for an action inside the group, except on a text field or, on Android, a pressable member of the group. A grid with its own action inside a toolbar, for example in a popover, leaves the toolbar its arrows. To hear other keys, such as Page Down for the next month, put the action on an element around the group. It hears the arrows too. On Linux, Windows and Android, that outer action hears an arrow before the focus moves, and `preventDefault()` keeps the focus where it is. Windows refuses `keyup`.

On iPad, the Days grid above starts each row on the right. From day 2, Left moves to day 3 and Right returns to day 2. Home reaches day 1. Set `direction="rtl"` on the grid or on a column around it. If your language picker [changes the layout direction](styles.md#spacing-that-follows-text-direction), the next arrow follows the new order.

On iPad and macOS, set `direction="rtl"` on the toolbar or on a column around it to put the first button on the right. In this row, Left moves from Bold to Italic and Right returns to Bold. Home reaches the first remaining button.

```contract
component App:
  state tools: string[4] = ["Bold", "Italic", "Underline", "Code"]
  action drop(name: string):
    tools = tools.filter(tool => tool != name)
  view:
    row role="toolbar" aria-label="Formatting" direction="rtl":
      for tool in tools key=tool:
        button tool press=drop(tool)
```

On macOS, the one stop of a group follows the [Keyboard Navigation setting](accessibility.md#focus) as a single button does. `tabindex=0` on one of its buttons makes the group a stop without that setting.

On iPad with a keyboard, removing or disabling the focused button, link, checkbox or switch gives focus to the next available control in the row. If none follows, focus goes back. In a `role="group"` row you can wrap each button in a layout column. In a grid, if the row disappears, Exact tries the same column below and then above. Focus stays inside an open sheet or dialog. To choose another control, call `focus("id")` in the same action. If that control is disabled, Exact still tries the nearest available one. Keyboard recovery leaves VoiceOver focus alone.

In this example, Tab enters at Bold. Press Right twice to reach Underline. If another control follows the toolbar, Tab moves to that control and Shift-Tab returns to Underline. Press Space or Return on iPad to remove Underline. Code gets the focus. Remove Code and Italic gets the focus.

```contract
component App:
  state tools: string[4] = ["Bold", "Italic", "Underline", "Code"]
  action drop(name: string):
    tools = tools.filter(tool => tool != name)
  view:
    row role="toolbar" aria-label="Formatting":
      for tool in tools key=tool:
        button tool press=drop(tool)
```

On the web, a modal dialog can remove the focused toolbar button that opened it. When the dialog closes, the next available button gets focus. If you removed the last button, focus moves back one. In this example, press Enter on Italic and then on Remove. Underline gets focus. Choose Keep instead to return to Italic. To send focus elsewhere, call `focus(id)` after `close("confirm")` in the action.

```contract
component App:
  state tools: string[4] = ["Bold", "Italic", "Underline", "Code"]
  state pending: string? = none
  action ask(tool: string):
    pending = some(tool)
  action remove:
    tools = tools.filter(tool => some(tool) != pending)
    close("confirm")
  view:
    column:
      row role="toolbar" aria-label="Formatting":
        for tool in tools key=tool:
          button tool press=ask(tool)
      dialog id="confirm" bind=pending aria-label="Remove this tool?":
        button "Remove" press=remove
        button "Keep" commandfor="confirm" command="close"
```

On Android, Tab enters at the last button you focused. If Material has scrolled that button out of view, Tab enters at the first visible button instead. In a grid or a row of `role="tab"` buttons inside a `role="tablist"`, a selected member takes priority and scrolls into view. Arrows move focus without pressing a button. Press Enter to choose it. A second Tab leaves the group.

On Android, group keys and focus recovery apply to pressable controls such as buttons, links, checkboxes and switches. In a button’s `keydown` action, call `preventDefault()` to cancel an arrow move or to stop Enter or Space from pressing the button. This works with or without `tabindex`. When a key moves focus, Exact scrolls the destination into view. Text fields, sliders and links inside a paragraph do not take part.

On Android, Linux and Windows, removing, disabling or setting `aria-hidden=true` on the focused control moves focus to the next available control in the old row, or the preceding one if none follows. If the row disappears, the grid tries the same position in the cell below, then above, then the first surviving control. This works even when a `keydown` action supplies the keys. Calling `focus(id)` in the action overrides this choice when that element is present and enabled.

## Press a widget on the web

Give a `row`, `column`, `box` or `text` the role it plays in its group. For example, a listbox can move focus with the arrows and select the focused fruit with Enter or Space.

```contract
component App:
  state active = "apple"
  state selected = "apple"
  action pick(fruit: string):
    selected = fruit
  action move(key: string, event: KeyboardEvent):
    if key == "ArrowDown" || key == "ArrowUp":
      preventDefault()
      let next = active == "apple" ? "banana" : "apple"
      active = next
      focus(next)
  view:
    column role="listbox" aria-label="Fruits" keydown=move:
      row id="apple" role="option" tabindex=(active == "apple" ? 0 : -1) aria-selected=(selected == "apple") press=pick("apple"):
        text "Apple"
      text "Banana" id="banana" role="option" tabindex=(active == "banana" ? 0 : -1) aria-selected=(selected == "banana") press=pick("banana")
```

With your own key handler, you manage [focus within the group](accessibility.md#focus) for `option`, `treeitem`, `gridcell`, `row`, `menuitem`, `menuitemcheckbox`, `menuitemradio`, `tab` and `radio` on these elements. A role can also vary by item, as in `role=(branch ? "treeitem" : "option")`.

In a list of fallback roles such as `role="custom link"`, the first recognized role determines the Tab stop and activation keys.

Enter clicks the focused widget after your `keydown` actions. Space does too unless its role is `link`. Call `preventDefault()` if your action already handles the key. The click has `detail` 0. Holding the key, composing text, or holding Control, Alt or Meta adds no click.

## Press a widget on Linux and Windows

On Linux and Windows, a `row`, `column`, `box` or `text` with `press` and a widget role is a control as a `button` of that role is. Orca, Narrator and other clients find it by its role and name, hear its state and can press it. A click, Enter or Space presses it, and Tab stops at it. Its name is its `aria-label`, or else the text inside it.

```contract
component App:
  state online = true
  state deck = "Verbs"
  action turn:
    online = !online
  action pick(name: string):
    deck = name
  view:
    column gap=12 padding=16:
      row role="switch" aria-checked=online press=turn gap=8 padding=8:
        text "Study offline"
        text (online ? "On" : "Off") aria-hidden=true
      column role="listbox" aria-label="Decks":
        for name in ["Verbs", "Nouns"] key=name:
          row role="option" aria-selected=(deck == name) press=pick(name) padding=8:
            text name
```

This works with `button`, `link`, `checkbox`, `switch`, `radio`, `tab`, `option`, `treeitem`, `menuitem`, `menuitemcheckbox` and `menuitemradio`, and with `row` and `gridcell` in a grid. As in a browser, Space does not press an `a` with `href`, or a box or text with `role="link"`. It presses a `button` with that role. A `button` inside the box [keeps its own press](#press-one-control-inside-another), and a screen reader finds it as a control of its own. With `tabindex=-1`, Tab passes over the box, and a click still presses it.

A tree item can hold other items. Put them in a `role="group"`, and a screen reader reads each one by itself. On every host the name of the outer item leaves the group out, so the first item here is "Verbs".

```contract
component App:
  state chosen = "Past"
  action pick(name: string):
    chosen = name
  view:
    column role="tree" aria-label="Lessons":
      column role="treeitem" aria-selected=(chosen == "Verbs") press=pick("Verbs"):
        text "Verbs"
        column role="group" padding-left=16:
          text "Present" role="treeitem" aria-selected=(chosen == "Present") press=pick("Present")
          text "Past" role="treeitem" aria-selected=(chosen == "Past") press=pick("Past")
```

## Press one control inside another

A press runs one action: that of the innermost element with `press` under the pointer. The elements around it do not hear the press, so a button in a pressed card needs no `stopPropagation()`. On the web and Windows, a button without an action leaves the press to the card.

A word in a text can have a `press` of its own. Put it in a nested `text`, and give it `role="link"` if it goes somewhere or `role="button"` if it does something. Here "Share" and "terms" each act alone, and a press anywhere else in the card opens it:

```contract
component App:
  state last = "Nothing yet"
  action run(name: string):
    last = name
  view:
    column gap=12 padding=16:
      column role="button" aria-label="Open the song" press=run("Opened") gap=8 padding=12:
        text "Evening Song"
        button "Share" press=run("Shared")
        text:
          text "Read the "
          text "terms" role="link" press=run("Terms") text-decoration="underline"
          text " before you share it."
      text last
```

In a GTK window on Linux, Tab stops at the word, also when it wraps over two lines, and the focus ring goes around each part. Enter runs its action, and Space does too if its role is `button`. Orca finds the word by its role and its name, which is its `aria-label` or else its text. With `aria-hidden=true` on the word or on an element around it, Tab and a screen reader pass over the word, and a click still presses it. A word inside a `button` is part of that button and has no press of its own there.

## Sliders and progress

`input type="range"` follows HTML's rules. `min` is 0 and `max` is 100 by default, and a `max` below `min` becomes `min`. `step` is 1 by default, and `step="any"` removes it. A value is held between `min` and `max` and moved to the nearest step from `min`. A range with no `value` shows the midpoint.

Give `progress` a `value` for a bar. Its range runs from 0 to `max` (1 by default or if `max` is zero or negative). A plain `progress` shows a spinner. While a computed `value` is `none`, the bar gives its place to a spinner, or on the web to the browser’s moving bar. Android uses the nearest `accent-color` for both indicators. With animations off, the spinner shows a still ring.

On iOS, macOS and Android, a bar can also show how much of an interval has elapsed. Give it `start` and `end` in Unix milliseconds, with `end` after `start`. Omit `value` and `max`. Add `format="countdown"` to show the fraction left. Use the same end time on a `time` label.

```contract
component StudyBreak:
  resource wall = exactTime()
  state started = 0 persist
  derive finish = started + 120000
  action begin:
    started = wall.epochAtZero + performanceNow()
  view:
    column gap=12 padding=24:
      if started > 0:
        time datetime=finish format="countdown" testId="left"
        progress start=started end=finish format="countdown" aria-label="Time left"
      button "Start break" press=begin testId="start"
```

The host updates both displays without a `task`. The app saves the start time once per press, so opening it again after 45 seconds shows 75 seconds left and a bar that is 62.5% full. At the deadline the countdown stops at zero and the bar stays empty until the next press.

For a compact playback control on iOS 26 or later, set `appearance="-exact-thumbless"`. You can still scrub the track and adjust the value with VoiceOver. Switch back to `"auto"` to show the thumb at the same position. If you switch during a drag, the new appearance takes effect when the drag ends. The switch sends no `input` or `change`. Earlier iOS versions keep the thumb. Other hosts refuse `"-exact-thumbless"`, so use it in the iOS entry.

```contract
component App:
  state seconds = 30
  state compact = true
  action toggle:
    compact = !compact
  view:
    column:
      input type="range" min=0 max=120 step=1 bind=seconds aria-label="Playback" appearance=(compact ? "-exact-thumbless" : "auto")
      button "Toggle" press=toggle
```

On iOS and macOS, use `-exact-enabled-min` and `-exact-enabled-max` to limit what a person can select. For example, keep a ten-minute track visible while the first three minutes are available.

```contract
component Player:
  state position = 120
  state available = 180
  view:
    input type="range" min=0 max=600 bind=position -exact-enabled-max=available aria-label="Position in seconds"
```

At 120 seconds the thumb sits one fifth of the way across. Raising `available` to 240 leaves it there and sends no `input` or `change`. Omit either limit to use that end of the track. Only steps inside the limits are selectable. If none fit, the slider keeps its value. Other hosts refuse these attributes.

On iOS and macOS 26, a slider can fill from a value inside its range. `-exact-neutral-value=1` on a playback speed from 0.5 to 2 fills from 1 to the speed on either side, and shows no fill at 1. The bounds, the steps and what VoiceOver reads stay the same. Earlier versions of iOS and macOS fill from `min`. The web, Android, Linux and Windows refuse the attribute, so put such a slider in the app's iOS or macOS entry.

```contract
component App:
  state speed = 1
  view:
    row gap=12 padding=16 align-items="center":
      input type="range" min=0.5 max=2 step=0.25 bind=speed -exact-neutral-value=1 aria-label="Playback speed" flex-grow=1
      text `${speed}×`
```

On the web, iOS 26 and later, macOS, Linux and Windows, a slider can mark suggested values along its track. Put them in a `datalist` in the same component and name it with `list`.

```contract
component App:
  state goal = 15
  view:
    column gap=12 padding=16:
      input type="range" min=5 max=25 step=5 list="goals" bind=goal height=40 aria-label="Minutes" testId="goal"
      datalist id="goals":
        option "5" value="5"
        option "10" value="10"
        option "15" value="15"
        option "20" value="20"
        option "25" value="25"
      text `Daily goal: ${goal} min`
```

Marks leave the values and accessibility increments alone. The slider skips disabled options, values outside the range and values between steps. Repeated values share one mark.

On iOS and macOS the remaining marks must be evenly spaced and include both ends. A range from 2 to 9 by 2 stays plain because its last step is 8. Marks disappear when they would be closer than 8 points and return when the track widens. Before iOS 26 the track stays plain.

Linux and Windows hide marks closer than 8 pixels. A browser decides what to draw and shows no marks on a slider with your own track or thumb. Android refuses `list`. Omit it there to keep the stepped slider.

On the web, iOS, macOS, Windows and GTK on Linux, a drag sends `input` for each new value, and `change` once if it ends at another value. To show a preview only while the person holds the slider, use the pointer events of the range. They also run when the drag ends at the value it began from, which sends no `change`:

```contract
component App:
  state page = 2
  state saved = 2
  state previewing = false
  action begin:
    previewing = true
  action preview(n: number):
    page = n
  action commit(n: number):
    saved = n
  action finish:
    previewing = false
  action cancel:
    previewing = false
    page = saved
  view:
    column gap=12 padding=16:
      input type="range" min=1 max=5 value=page pointerdown=begin pointerup=finish pointercancel=cancel input=preview change=commit aria-label="Page"
      if previewing:
        text `Preview of page ${page}`
      text `Page ${saved}`
```

`pointerup` comes before `change`. `pointercancel` comes instead of `pointerup` when the system takes the pointer, and no `change` follows. A key sends `input` and `change` and no pointer event. The web, iOS, macOS, Android, Linux and Windows accept all three events. On macOS, a slider sends `pointermove` when AppKit reports a drag through the slider’s value action. Use `input` for the value at each new step.

On macOS, Android, Linux and Windows, disabling a slider or hiding it with `display="none"` during a drag also sends `pointercancel`. A slider that an `if` removes sends nothing more, so end the preview in the action that removes it.

`appearance="-exact-stepper"` draws a range as the platform's stepper on iOS and macOS. It uses the same bounds and value as a slider. Its two buttons move the value by `step` and repeat while held. Each step sends `input`. Releasing the button sends one `change` if the value differs from the starting value. The stepper shows no number, so add a label beside it to show the value. `contract vocab native-stepper` has an example. `contract vocab stepper` shows plus and minus buttons for every host.

On iOS and Android, use `input` to preview each new value and `change` to save it on release. On iOS, lifting outside the slider track or stepper button still commits a changed value. If the system cancels a drag or a hold, the control returns to its starting value and sends no `change`. If the preview has changed, one last `input` carries the starting value.

On Android a slider is 48 px high in the nearest `accent-color`. A press on its track moves the thumb there. A drag along the slider moves the thumb, and a drag that starts across it scrolls the page. Tab reaches the slider, and the arrow keys, Page Up, Page Down, Home and End move it. Each key sends `input` and `change`. [`::slider-track`, `::slider-fill` and `::slider-thumb`](styles.md#parts) colour its parts and set the height of the track and the width of the thumb, which is then round. A part without a style keeps the Material look, and a disabled slider keeps only the colour of its track.

```contract
component App:
  state volume = 50
  action setVolume(v: number):
    volume = v
  view:
    column gap=8 padding=16:
      input type="range" min=0 max=100 step=5 value=volume input=setVolume aria-label="Volume"
      progress value=0.4 aria-label="Upload"
      progress aria-label="Loading"
```

This app passes `exact check` on the web, iOS, macOS, Android and Linux. A range and a progress bar fill the width they are given. `width="auto"`, or a parent that shrinks to fit its content, gives them their own width instead. A `select` is no wider than the element that holds it.

## Accessible names and roles

`exact check` refuses a control with no name on every host. A control is a button, a link, a text field, a checkbox or switch, a radio button, a slider, a date or time picker, a file picker, a `select` and each of its `option`s, and any element with a widget role, such as `role="tab"`. Its name is the first of:

1. A non-empty `aria-labelledby`.
2. A non-empty `aria-label`.
3. For an `input`, `textarea` or `select`, the nonempty `text` title in a `label` that wraps the title and that one control.
4. For a button, link, option or role named from its content, the text inside it or an image with nonempty `alt`.

A range can show its title and current value side by side. Hide the number from assistive technology when the range already announces it. If the whole caption has `aria-hidden=true`, put the name on the range itself, as in `input(type="range", aria-label="Volume", value=volume)`. The hidden caption cannot supply a missing or blank name.

An `option` always needs text, because that is what the menu shows. Its `aria-label` replaces the text for a screen reader on the web, iOS and macOS, as in `option "Arc." value="deck-42" aria-label="Archived"`. On iOS and macOS the closed control has it as its value too. The menus of Android, Linux and Windows read the text.

On Android, a `label` can wrap a text field, a `textarea`, a checkbox, a switch or a slider. Put `aria-label` directly on any other control.

A `placeholder` is not a name, and neither is a symbol's own name, so a button that holds only `image "symbol:add"` needs an `aria-label`. A control with `aria-hidden` needs none. Neither does a button directly in a route's `header` with `-exact-button-role="close"`, `"cancel"` or `"confirm"`, because [iOS and macOS name it](navigation.md#close-cancel-and-done-with-the-systems-words). The other hosts need a title there, or an `-exact-fallback-title`. [`lower-control-unnamed`](../../@main/diag/REFERENCE.md#lower-control-unnamed) reports a control that nothing names, and [`lower-control-image-unnamed`](../../@main/diag/REFERENCE.md#lower-control-image-unnamed) a control that shows only an image.

Linux and Windows refuse `aria-labelledby`, so name a control with `aria-label` in an app that ships on either host. Both also refuse `aria-description`, `aria-current` and `aria-required`, and `aria-valuetext` except on a [spinbutton of your own](accessibility.md#build-a-stepper). Both accept `aria-describedby`, which describes a control with the text of the elements whose `id`s it lists. On Linux, that works on a button, link, checkbox, switch, slider or text field. Both accept `aria-activedescendant`, which [names the active option](accessibility.md#name-the-active-option-while-a-field-keeps-the-focus) of a combobox. [Accessibility and screen readers](accessibility.md#states) shows which states each host reads out.

A `role` must be an ARIA role: `exact check` refuses a misspelt one, such as `role="buton"` (`lower-unknown-role`). iOS and macOS refuse some roles:

| Roles | Refused on |
| --- | --- |
| `banner`, `contentinfo`, `figure`, `form`, `region`, `slider`, `timer`, and `spinbutton` unless it [takes the arrow keys](accessibility.md#build-a-stepper) | iOS and macOS |
| `article`, `columnheader`, `complementary`, `main`, `meter`, `navigation`, `note`, `rowheader`, `table` and `tooltip` | iOS |
| `menu` and `menuitem`, except in a [menu](interactions.md#dialogs-menus-and-sheets) | iOS |
| `combobox`, except on a `select` or a single-line `input` with `type="text"` or no `type` | iOS and macOS |
| `img` and `image`, except on a button, a link, an `image` or a box that does not scroll | macOS |

For a search field with suggestions, follow the [combobox recipe](../../@main/contract/reference/docs/recipes/combobox.md). Give the field `role="combobox" aria-controls="options"` and the list `id="options" role="listbox"`. Set `aria-expanded` while the list is open and `aria-activedescendant` to the active option’s id. Clear the id when the list closes.

On iOS and macOS the field keeps keyboard focus. If `aria-controls` names several elements, Exact uses the first visible listbox in that order. On iOS the field reports the number of results and announces the [active option](accessibility.md#name-the-active-option-while-a-field-keeps-the-focus). For a command palette, put the same field and list in a `dialog` and handle Escape in the field only while the list is open. A native `select` already has its role and needs no extra attributes.

We checked the field, list and active option through the accessibility interfaces of UIKit and AppKit. We haven’t checked what VoiceOver says.

To present several texts as one picture, put `role="img"` and an `aria-label` on the box around them:

```contract
component App:
  view:
    row role="img" aria-label="Rated 2 of 3":
      text "★"
      text "★"
      text "☆"
```

This app passes `exact check` on the web, iOS, macOS, Android, Linux and Windows. On iOS, macOS and Windows, assistive technology gets one image named "Rated 2 of 3" and none of the texts inside. Android exposes the image and also each text. Linux exposes the texts, but does not present the box as an image.

On iOS, put `role="row"` on a layout row and `press` on a button inside it.

These roles pass on every host: `alert`, `dialog`, `grid`, `group`, `heading`, `list`, `listbox`, `listitem`, `log`, `progressbar`, `radiogroup`, `search`, `separator`, `status`, `tablist`, `tabpanel`, `tree`, `treegrid`, `treeitem`, `gridcell` and `option`, and on a button, `button`, `checkbox`, `link`, `radio`, `switch` and `tab`. `searchbox` passes on an `input` on every host.

## Accent colour on controls

An `accent-color` on a control or on an element around it, or an `AccentColor` token in the app's [Forma design](forma.md), sets a control's accent colour. Some hosts keep the platform's accent on some controls, such as macOS on a switch or a slider.

On Linux and Windows, painted checkboxes, radio buttons, switches, sliders, progress bars and links use the nearest `accent-color`, then the design’s `AccentColor`, then the desktop accent. An inner `accent-color="auto"` skips the surrounding accent and returns to the design or desktop. A Windows contrast theme supplies its own highlight and link colours. When it ends, the controls and links return to the current accent.

The text cursor takes the accent on iOS only. Elsewhere, set `caret-color`, described below.

When a host keeps its own accent on a control, `exact check` warns `forma-unreachable`. It checks the hosts listed under `host` in `app.json`. `exact check <host>`, such as `exact check macos`, limits this warning to that host. If the platform's look is fine there, leave the warning: a check with `--strict` does not give it. If the warning says to keep the token, controls of the app take it on the hosts that it names, and go back to the platform's colour without it. To colour only your own boxes and text, name the token otherwise in the design, as in `brand.accent`, because only `AccentColor` reaches the controls.

Text, fills, borders, symbols and SVG shapes in the system colour `AccentColor` take the nearest `accent-color` too. On Linux and Windows, a box whose design sets `AccentColor` keeps the design’s colour inside a local `accent-color`. Without an accent from the app, text, fills, borders and symbols follow changes to the desktop accent. Unless the design sets `AccentColorText`, the painter chooses black or white for contrast with the accent. On Linux and Windows, `exact check` refuses `AccentColor` in an SVG.

The design's `AccentColor` can [follow a dial](forma.md#let-a-person-change-a-dial), so that a person picks the colour of the controls. In a native app, `accent-color="auto"` inside an element with another accent returns to the design's accent at the current hue. On the web, `auto` asks the browser to choose the accent. On iOS, when the design's accent follows a dial, the window takes the root element's accent. Setting `accent-color` on that element also tints alerts, menus and tab bars.

```contract
component App:
  state on = false
  action setOn(v: bool):
    on = v
  view:
    column gap=8 padding=16 accent-color="-exact-system-green":
      input type="checkbox" switch checked=on change=setOn aria-label="Wi-Fi"
      input type="range" min=0 max=10 value=5 aria-label="Level"
```

With `"host": {"ios": {"minimumOS": "17.0"}, "macos": {"minimumOS": "14.0"}}` in `app.json`, this app passes `exact check` on the web, iOS, macOS, Android, Linux and Windows. Plain `exact check` and `exact check macos` warn that macOS draws the switch and the slider in the system accent. Without the `host` keys, `exact check` does not warn.

`caret-color` colours the insertion point in the text fields of an element, on the web, iOS, macOS, Android, Linux and Windows (except in a Windows contrast theme, which keeps the system's caret). On iOS the selection, its handles and the button above the keyboard take the same colour, because UIKit draws them all in the tint of the field.

## Content helpers

`exact:content` is a library of Contract components for an app's content that comes with Exact. Import a part by name with `use`, and call it with parentheses. Pass every prop, with `none` for an option you don't need. Only `Badge`'s `ink` has a default, `none`, so you can leave it out.

```contract
use EmptyState from "exact:content"

component App:
  state count = 0
  action add:
    count = count + 1
  view:
    column flex=1:
      if count == 0:
        EmptyState(symbol="symbol:sparkles", title="No habits yet", message="Add one to start a streak."):
          button "Add a habit" press=add
      else:
        text (count == 1 ? "1 habit" : `${count} habits`)
```

This app passes `exact check` on the web, iOS, Android, macOS, Linux and Windows. `EmptyState` draws a centred symbol, a title and a message, with the `button` you indent under it.

### Props of the other parts

Wrap an optional value in `some`, as in `tint=some("AccentColor")`. The last column says on which hosts a call inside a `column` with every option set to `none` passes `exact check`. Keep `AnswerTile` and `RoundButton` inside a parent element in the app's root view. Both choose what to draw with a conditional, which cannot be the root of the app's view.

| Part | Props | Passes `exact check` on |
| --- | --- | --- |
| `Badge` | `label: string`, `tint: string?`, `ink: string? = none` | All six |
| `Count` | `value: number` | All six; [only in a `link` of a grouped list](interactions.md#show-a-count-on-a-link) |
| `RowText` | `title: string`, `detail: string`, `value: string?` | Web, Android, macOS, Linux, Windows |
| `StatBar` | `label: string`, `value: string`, `fraction: number`, `tint: string?` | Web, Android, macOS |
| `AnswerTile` | `label: string`, `status: string`, `press: action`, `testId: string` | Web, iOS, Android, macOS, Windows |
| `RoundButton` | `label: string`, `tint: string?`, `press: action`, `disabled: bool`, `testId: string` | iOS, Android, macOS |
| `SummaryCard` | `label: string`, `value: string`, `detail: string`, `progress: number?`, `symbol: string?` | Web, iOS, Android, macOS, Windows |
| `RingProgress` | `label: string`, `value: string`, `fraction: number`, `tint: string?` | iOS |
| `DoneMark` | `caption: string`, `done: bool` | Web, iOS, Android, Linux, Windows |

- **`fraction` and `progress`** run from 0 to 1.
- **`status`** is `"idle"`, `"selected"`, `"correct"`, `"wrong"`, `"dimmed"` or `"chosen"`.
- **`ink`** sets the label colour of a `Badge`.
