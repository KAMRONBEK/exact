<!-- Published on exact.expo.dev. Keep contributor notes, LLPs, and checklists in README.md or issues/. -->

# Browser interactions

## Pull to refresh

Set `refresh=reload` on the scroll container and bind `refreshing` to
the state that tracks the request. At the top, pull down at least 64 CSS
pixels with one finger and release. A line marks the threshold. Set
`refreshing` to true when the request starts and clear it on success
or failure to allow another pull. Keep a refresh button for keyboard
and mouse users.

## Float a video

Give a URL-backed `video` an `id` and call `requestPictureInPicture(id)` from a press. Keep the player mounted. The browser uses that same video in the floating window.

```contract
type Page = { pictureInPictureEnabled: bool }

component App:
  resource page = exactPage() as shape Page
  state status = "Inline"
  action start:
    requestPictureInPicture("clip")
  action stop:
    exitPictureInPicture()
  action entered:
    status = "Floating"
  action left:
    status = "Inline"
  action refused(reason: string):
    status = reason
  view:
    column:
      video "/clip.webm" id="clip" controls=true playsinline=true enterpictureinpicture=entered leavepictureinpicture=left pictureinpictureerror=refused
      if page.pictureInPictureEnabled:
        button "Float video" press=start
        button "Return to page" press=stop
      text status
```

`pictureInPictureEnabled` tells you whether the browser offers the API. A request can still fail if the video has no metadata yet or the browser requires a fresh press. Use the enter and leave events to update the readout even when the viewer uses the browser's own controls.

Pass the ID of one mounted video to `requestPictureInPicture`. If the ID is missing or ambiguous, or the video or an ancestor is inert or marked `aria-hidden="true"`, Exact skips the request.

The video's `pictureinpictureerror` handler receives the browser's error name, `NotSupportedError` for a missing API or `UnknownError` for a failure without a valid name. If you remove a video with a pending request, Exact waits for the outcome and asks the browser to close any resulting window before releasing the source. The original handler can still receive events while that page is active.

Omit `disablepictureinpicture` to allow a request. Set it to `true` to ask the browser to prevent one. The iOS and macOS players always disable picture in picture, so omit the attribute there or set it to the literal `true`. Omit it on Android. Native apps read `false` for the capability and require the picture-in-picture commands and listeners to be omitted.

## Early input

A person can type, tick a checkbox or press a button before a page's script runs. By default, Exact records early input on admitted pages and delivers it once the script runs. When an admitted page has a `press` or `submit` and its script is part of the page, edits and actions are delivered in order, and an action sees the values the controls showed at the time. Other pages still build and work. Exact leaves their controls alone until the script runs, and keeps early presses only as the next paragraphs describe.

A large release page can show its buttons before its script has arrived. If the page is larger than about 12,500 bytes in Brotli and is not admitted, it keeps each press on a `button` and runs the actions in order once the script has run. An action then reads the state of that moment. Exact skips a press if its button has been removed, disabled or made inert by then, or if its element has become another button, for example because a `persist` state shows other content. If something is entered in a field before the script has run, none of the early presses run, so that an action never misses an edit. Some buttons wait for the script, and an early press on them runs no action: those with another event handler, and those whose action needs more than the state that the page shows, such as a command (`copyText`, `showModal`), a call to a module, a `persist` state, a state that a timer or a loaded image sets, loaded data, the route or the viewport. A button in a loop, an `if`, a `match` or a component with several uses also waits if any loop, key or condition of the app depends on one of these or on what a field edits. Its early press counts only if no other press ran before it, because that press can have changed the item. Some large pages keep no presses: a page of an app in which an action other than a press or a submit, such as an image's `load` action, runs a command, a visit that an app with routes restores after a reload or a return by Back, a page whose first render waits for a request, and any page of an app with `web_routes.transition` or a root that captures keys. A smaller page arrives together with its script and keeps none either. An early press is lost there if the connection stalls in the middle of the page or if the server sends the page without compression.

Some release pages fetch their script from `regions/` on first interaction. Others use `<script defer>`, which four or more pages can share. Once the markup arrives, these pages keep `submit` events and button presses even when the page is not admitted.

These pages also keep clicks on widgets such as `text "Apple" role="option" press=pick` and on marks such as `text "▸" aria-hidden=true press=open`. Give the same action to a named control because screen readers skip the mark. Exact skips clicks inside links when recording presses.

When the script runs, Exact replays the events. It skips a press if the pressed element has been removed, disabled or made inert. A replayed press also opens the popover or dialog that its button names.

A replayed action can read a field's latest value. For example, if a field contains `a` when you press Save and `ab` when the script runs, Save can read `ab`. If Save clears the field, the next replayed action can read an empty string.

A page is admitted only when every control and every button on it is plain. A control is plain when: (1) its `value` or `checked` reads one state directly, that state is the page's own (a state of the root component, or of a component placed once and not inside a `for`), and no other control reads it; (2) its `input` or `change` action only stores its argument in that state, with no branch, call or second assignment, nothing else assigns that state, and a text field has an `input` action, not `change` alone; (3) nothing else about it reads a state that a control or a press changes: not `disabled` or any other attribute or style, not an option or child, not an `if`, `match` or `for` around it, not an element around it, and not the route when a press navigates; (4) it is not inside a `for`. A `button`, and a checkbox, range or `select` with a `press`, is plain by (3), and its action reads controls' states directly, not through a `derive`. A `press` on a text field or another element is not plain, nor is a checkbox, range or `select` with a reader on a page with no `press` or `submit`.

Before the page's script runs, Exact records image, video and audio events that have an action. For frames it records only `load`. It delivers these events in order once the script runs. Each action receives the time, duration or error from the moment of the event. On an admitted page, presses and edits keep their place among these events.

If an action replaces a source, Exact drops pending events from the old load. A seek also supersedes any remaining recorded `timeupdate` events for that player. On a page that records media events, replaying an earlier action preserves a later play, pause or seek made with the player's controls. This also applies when the action belongs to another element. When several early presses start and stop the same player, the last press wins. If the page's initial `paused` setting cancels an automatic start, the app receives neither the start nor the stop.

After `pass: Built N files`, the build says what early presses do on the pages that are not admitted, carry their own script and have a button with an action. For a large page that keeps presses it names up to five buttons that wait for the script, with their file, line and column in the Contract. The note asks for no change. For the full list, run the build with `--json` and read each page in `result.control_needs`: `early_presses` lists the buttons that wait, `early_input` gives the condition that keeps the page from admission, and `early_input_source` gives its place in the Contract file when there is one.

## Keyboard focus in groups

Use `button role="tab"` in a `tablist`, `button role="radio"` directly inside a `radiogroup`, or buttons inside a `menu`. Arrows move focus within the group and skip disabled members. Radio arrows press the new radio, so bind its `press` action to update `aria-checked`. In a menu, Up and Down move focus. Home and End focus the first and last available items. These keys do not activate a command. A tab list takes Left and Right, or Up and Down with `aria-orientation="vertical"`. A key handler on the group or one of its members takes over navigation.

When a `role="menu"` with `popover="auto"` opens from its button, focus moves to its first available button or link. Press Enter or Down on the button to start there, or Up to start at the last one. An item with `autofocus`, or focus that your app sets elsewhere, takes precedence. If the items load later, the menu takes focus when one becomes available. A key handler on the menu or one of its items turns this off, so move focus yourself. Up and Down do not open the menu when its button is inside a tab list, radio group or menu that uses those keys or has a key handler, or when the button or its toolbar has a `keyup` action.

A `role="menu"` with `popover="auto"` closes when Tab or Shift+Tab moves focus out of it. The menu stays open when focus moves into a popover opened from it. To keep the menu open and focus in place, call `preventDefault()` for the `Tab` key in a `keydown` action. Put that action on an element around the menu to keep the built-in arrow keys.

Give each tab button or link `role="tab"`. Set `aria-controls` to the ID of its `role="tabpanel"` and mark the selected tab with `aria-selected=true`. On first entry, Tab focuses the selected tab or the first available tab. Arrows move focus without changing selection. Enter activates the focused tab. Tab leaves the list for the next control.

On a page with only fixed tab lists, each list linked to a panel gets one Tab stop. When focus leaves the list, that stop follows the selected tab. Use literal IDs and roles or choose among literal values. If a panel appears conditionally, set `"web_mounted_references": true` in `app.json`. The list returns to native Tab order whenever none of its tabs names a mounted panel. Empty references and links to tooltips do not count.

Radio groups without key handlers keep one Tab stop, and on pages that already use focus recovery, all tab lists without key handlers do too. When focus leaves one of these groups, its stop moves to the selected tab or checked radio. If no available member is selected or checked, the stop stays on the last focused one.

Lists whose tabs can disappear or become disabled also keep one Tab stop. When you replace a focused tab, give both buttons the same `aria-controls` value naming one panel. The replacement takes the focus if it is available and no other tab names that panel before or after the change. The panel can mount later.

Otherwise, removing or disabling the focused tab moves focus to the next enabled tab, or back one at the end. The same recovery works for a toolbar whose buttons bind `tabindex`. Write its arrow keys in a `keydown` action and keep the index in state within the bounds of the list. An explicit `focus(id)` in the action takes precedence.

## Declare editor shortcuts

Use `keycapture` on the page’s outermost element for a shortcut such as `/` that should work before a control has focus. The handler also receives keys from focused descendants outside modal dialogs. Put shortcuts for a modal on the dialog or its children. A key that closes the dialog cannot also trigger a page shortcut or dismiss the sheet beneath it. Check the keyboard event’s `isComposing` flag before acting on Enter so a person can confirm an input method candidate without submitting the form.

For a standalone page, add `"web_shortcuts": {}` to the manifest and give a button or link `aria-keyshortcuts="Mod+K"`. The browser sets the attribute to `Meta+K` on Apple devices and `Control+K` elsewhere. Separate alternatives with spaces, as in `"Mod+K /"`. The document dispatches a matching chord to the first visible, enabled button or link in the active modal or app. A button reached by Tab keeps its native Space and Enter activation. An element with a widget role and `press` keeps its activation keys too. A pointer-focused toolbar button lets the app claim Space. A game receives unclaimed keys.

Plain Escape dismisses an open automatic or hint popover first. Once those popovers are closed, Escape can activate a shortcut. A manual popover leaves the Escape shortcut available. A shortcut such as `Shift+Escape` still works with any popover open.

To allow a chord while editing text or on repeated keydown, list its exact authored spelling in the manifest, for example `"web_shortcuts": {"in_editors":["Mod+K"],"repeat":["ArrowRight"]}`. Composition and keys already claimed by another handler pass through.

To keep a mounted action available while its toolbar is collapsed, list the button’s Contract `id` in `web_shortcuts.when_hidden`, for example `["next-frame","previous-frame"]`. Visible matches take priority. The same modal, disabled, repeat and editing rules apply.

With `web_routes.client_shell`, an unfocused page sends body key events to the single visible, active element with a `navigate` handler. An open modal blocks this fallback. The capture handler can stop the key before it reaches the bubble handler. On a same-origin link with a `press` handler, that action owns plain clicks. A `target` that is empty or `_self` (in any letter case) counts as no target. Modified clicks, downloads and other link targets keep the browser default unless the action cancels it.

## Reference a dynamic target

Set `"web_mounted_references": true` in the manifest if an invoker, ARIA reference or dialog command names an ID that changes or mounts conditionally. This requires JavaScript. A keyed row keeps the authored DOM ID while it is the only copy. If more copies mount, each gets its own row ID. The browser sets the reference when it finds one matching element in the mount or keyed row. It removes the reference if that target disappears or becomes ambiguous. With this option, `showModal` and `close` look for a unique dialog after the turn commits. A missing or ambiguous target leaves the turn's state changes in place.

## Dismiss a dialog

Name the dialog so a screen reader announces its purpose when it opens. For a visible heading, give the heading `id="dialog-title"` and the dialog `aria-labelledby="dialog-title"`. Otherwise set `aria-label` on the dialog. The browser also accepts `title` as a fallback name. Both `aria-label` and `title` can read state.

Bind `close=dismissed` on the `dialog` to handle Escape, light dismissal with `closedby="any"`, and a native `command="close"` button. To keep the modal open, bind `cancel` and call `preventDefault()` in that action. After a successful save, call `close("dialog-id")` from the mutation’s completion action. If two dialogs share a selection slot, clear it in the close handler only when it still identifies that dialog.

## Ask before leaving a page

Bind `beforeunload=leave` on the editor and call `preventDefault()` in `leave` only while edits are unsaved. The listener goes away when the editor unmounts. The [browser decides whether to ask for confirmation](https://html.spec.whatwg.org/multipage/browsing-the-web.html#steps-to-fire-beforeunload) and can skip the prompt if the user has yet to interact with the page.

## Show a tooltip

On the web and macOS, put `interestfor` on a button or link. Give its popover a matching literal `id` in the same component, branch and row. You can reuse the same id in every copy of a component and every keyed row.

```text
component App:
  view:
    column:
      for label in ["Draft", "Report"] key=label:
        row:
          button label interestfor="tip" aria-describedby="tip"
          text ("Save " + label) id="tip" role="tooltip" popover="hint"
```

Hovering or focusing the button from the keyboard opens the row’s hint above the scrolling content. Leaving the button, moving focus away or pressing Escape dismisses it. Pressing the button with Enter or Space cancels the delay or closes the hint and runs the usual action. Touch does not start a hover timer.

Set `web_tooltips.hover_delay_ms` and `web_tooltips.focus_delay_ms` in `app.json` to choose each delay. Both accept whole milliseconds from 0 through 65535. AppKit uses the system tooltip delay for each setting you omit. The other `web_tooltips` options below apply only on the web.

On the web you can also give the hint `id="hint" role="tooltip" popover="manual"` and reference it from the control with `aria-describedby="hint"`. Inside a dialog, put both elements in that dialog. In a keyed list, give each row its own pair. The browser shows the hint near the pointer after 380 ms or centered on a keyboard-focused control after 180 ms.

By default, Escape dismisses a visible hint and keeps focus on the control. During the delay, Escape cancels the hint and can still close a dialog or menu. Opening an automatic popover (`popover="auto"`) cancels a pending hint or dismisses a visible one. Opening another manual popover leaves the hint alone.

After Tab, moving the pointer inside another control replaces the pending or visible keyboard tooltip with that control’s delayed hint. A dialog that reopens under a stationary pointer keeps its keyboard hint centered on the focused control.

Use `aria-controls="hint"` when the hint repeats the button's accessible name. Use `aria-describedby` for additional help. To show the current platform’s shortcut, give the button `aria-keyshortcuts="Mod+Z"` and set `web_tooltips.show_shortcuts` in the manifest. A hint opened with `interestfor` or `aria-controls` shows ⌘Z on Apple platforms and Ctrl+Z elsewhere. With `interestfor`, a `popover="hint"` can show the shortcut without `role="tooltip"` and takes precedence over separate `aria-describedby` help.

```json
{"web_tooltips":{"dismiss_on_keydown":true,"placement":"below","viewport_inset":12,"show_shortcuts":true}}
```

With these settings, any key dismisses a pending or open hint and continues to its usual handler. Escape closes the active dialog, and shortcuts can still activate their buttons. A below-first hint flips above when space runs out. The inset reserves space on all four sides, in CSS pixels. A long hint wraps to its available width and fits within the available height.

Set `web_tooltips.ignore_drags` to `true` to prevent hover hints from opening as you drag across controls. Set `web_tooltips.dismiss_on_background_move` to `true` to cancel a pending or visible keyboard hint when the pointer moves over the page background. Keyboard focus stays on the control. Both settings default to `false`.

With `follow_on_resize: true`, a focused or hovered hint follows its target while the viewport or target resizes. Set `pointer_center_max_width: 160` to center pointer hints on controls up to 160 CSS pixels wide. Wider controls use the pointer’s entry position.

## Preview another app

A fixed preview needs only its URL, sandbox and title.

```contract
iframe src="https://preview.example.org/" sandbox="allow-scripts" title="Phone preview" width=320 height=480
```

To fit a hosted message with guest scripts disabled, leave `height` unset and use `max-height` to limit the frame.

```contract
iframe src="https://preview.example.org/message" sandbox="" title="Message" width="100%" frame-sizing="content-height" max-height=240
```

In the message’s initial HTML, [allow the embedding page’s origin](https://developer.chrome.com/blog/responsive-iframes).
For a reader at `https://reader.example.org`, include
`<meta name="responsive-embedded-sizing" content="allow-origins=https://reader.example.org">`.
Without permission or browser support, the frame keeps its usual sizing, as with `frame-sizing="auto"`.
Both values are web-only literals. Use an HTTPS URL or loopback HTTP for local testing.

For a bound URL or a frame with `allow-same-origin`, declare the preview server in `app.json`, for example `"web_previews": {"origin": "http://localhost:4911"}`. For multiple servers, use `"web_previews": {"origins": ["http://localhost:4911", "http://localhost:4912"]}`. Publish again to change the list.

Serve the editor on a different port. Use HTTPS in deployment. An HTTP preview that retains its origin also needs an HTTP editor.

```contract
iframe src=previewUrl sandbox="allow-scripts allow-same-origin" title="Phone preview" load=loaded message=ready
```

The preview document replies through the port the editor sends on load. Compare the sender with the configured editor origin and parent window.

```js
window.addEventListener("message", event => {
  if (event.origin === editorOrigin && event.source === parent &&
      event.data === "exact-preview-connect" && event.ports[0]) {
    event.ports[0].postMessage("ready");
  }
});
```

The Contract `ready` action receives the string from that frame. Navigating to a new URL or removing a frame retires its previous document.
