# Moving from Exact 2

Exact 3 is the default version of [expo/exact](https://github.com/expo/exact). The two versions have separate Git histories. Keep local edits and uncommitted work in your existing checkout.

## Keep an app on Exact 2

Use the [archived Exact 2 guides](https://exact.expo.dev/docs/exact2/start) and [final source release](https://github.com/expo/exact/releases/tag/exact2-final). To make a separate copy of that release, run this from the parent directory.

```sh
git clone --branch exact2-final https://github.com/expo/exact.git exact2
```

Keep the app pointed at its Exact 2 checkout. The development branch for that history is [exact2-release](https://github.com/expo/exact/tree/exact2-release).

## Try Exact 3 alongside it

Choose a new directory for Exact 3. From the same parent directory, run the following commands. Replace `../my-app` with the path from `exact3` to your Exact 2 app.

```sh
git clone https://github.com/expo/exact.git exact3
cd exact3
cargo run --locked -p exact-cli --bin exact -- migrate ../my-app --from-exact2
```

This prints a migration checklist and leaves your app unchanged. Without a path, the command checks the current directory, which is the `exact3` checkout. [Run Hello](start.md) in the new checkout, then try a small part of your app with a copy of its data. Check the [CLI reference](../../@main/cli/REFERENCE.md#migrate) before moving your build or update process.

## Read the checklist

The first lines describe what each host supports and which migration tools are planned. They appear even for an empty project. A pass means the command finished inspecting the source. It leaves installed data, credentials and updates untouched.

The remaining lines name files in your app, as in this output for an Exact 2 app.

```text
app.json#/rust: Use a value allowed by the manifest schema.
app.contract: ready for `exact migrate --write`.
drums.contract: no host runs `sequence`. On standalone iOS, macOS, Android and web, run `exact module install audio` for timed samples and `exact module install midi` for notes and control changes from a keyboard.
pads.contract: unchanged
```

- **`app.json`.** Each line names a field by its JSON pointer and says what Exact 3 expects there.
- **Contract files.** The scan includes nested `.contract` files and skips symbolic links, `.git`, `node_modules` and `target`. A line and column point to a manual edit. **Ready** means the syntax can be rewritten. **Unchanged** means the rewriter found no edits. Check each target even when the rewrite succeeds.
- **No host runs.** Every host refuses `sequence`, `exactTransport()`, `exactMIDI()`, `requestMIDIAccess()` and `sendMIDI()`. Keep an app that needs them on Exact 2, or replace them. On standalone iOS, macOS, Android and web, the [sounds module](../../@main/modules/AUTHORING.md#schedule-short-sounds) plays short takes. On standalone iOS, macOS, Android and web, the [MIDI module](../../@main/modules/AUTHORING.md#read-notes-from-a-midi-keyboard) reads notes and control changes from a keyboard. There is no `@exact/media-capture` package. On standalone iOS, macOS, Android and the web, the [microphone](../../@main/modules/AUTHORING.md#hear-the-microphone) module gives live samples.
- **Declares no `sound`.** The file calls `playSound` or `playSounds` and declares no WAV file, so nothing is heard. Declare each one at the top level: `sound "assets/kick.wav"`.
- **Sounds.** Declared sounds and [`playSound`, `playSounds`, `setSounds` and `stopSounds`](contract-grammar.md#theme-font-sound-and-other-resources) run on all six hosts.
  - On iOS and macOS, omit collections and `worlds`. On iOS, omit Canvas drawers in `data/` too. On macOS, omit `surfaces` and [shader canvases](../../@main/contract/reference/docs/recipes/gpu-shader.md) too. An app that needs one of these there can import the component that plays sounds with `use Pads from "./pads.contract" by platform`. A build for macOS then reads `pads.macos.contract` when that file exists. Give that file the same component without sounds.
  - `exact dev ios` plays sounds. If the app uses a Swift or Rust provider, including one from a standard package, run it with a CLI [built from an Exact checkout](platforms/ios.md#link-the-whole-app-from-a-checkout).
  - To [build an iOS app with sounds](platforms/ios.md#build-the-app), use that CLI on a Mac with Xcode. Run `exact build ios --sdk simulator` or `exact build ios --sdk device --unsigned` and sign the device app separately. Leave out `--host-pack` and `--profile app-drop`. Both options and the installed toolchain require a prebuilt host that lacks the sound player.
  - For Android, build from a source checkout on macOS or Linux, or on Windows for a plain Contract development APK.

## Check Siri and Shortcuts metadata on iOS

Keep the parameter’s `prompt` for Siri’s missing-value question. Keep `apple.systemImage` with at least one `apple.phrases` entry containing `${applicationName}`. To offer to open the app after a failed save, set `apple.openOnFailure` to `true` and declare `fails when` on the Contract tool.

Remove `apple.tool`. Use `"doors": ["apple"]` in the [tool descriptor](../../@main/contract/reference/APP-JSON.md#system-integration). Give the entry a `title` and use the same tool name in Contract and `intents.tools`.

For a local action with one or more string, number or widget entity arguments and an optional numeric result, [build a standalone iOS app](agents.md#declare-tools-in-your-app) to offer the action in Shortcuts. The prebuilt iOS host cannot run these tools through Siri or Shortcuts. Run `exact build ios --plan --json` in the app directory. Even with a valid descriptor, the plan reports `stampable: false` with `/intents` and `table.tools` in `native_reasons`. Removing `intents` alone leaves `table.tools`.

To use that host, remove both `intents` and the Contract `tool` declarations. Keep the actions and call them from the app's controls. Ask for missing values and let the user correct an error and retry in the app.

## Update Contract files

`exact migrate --write` uses the same rewriter as `contract migrate`. It changes one file in place, so run it on a copy or a committed file for each `.contract` file the checklist marks ready. From `exact3`, run the following command.

```sh
cargo run --locked -p exact-cli --bin exact -- migrate ../my-app/app.contract --write
```

For an Exact 2 file, it updates retired syntax, such as ending each block's first line with a colon and turning a `shape` into a `type`. This Exact 2 declaration:

```text
shape Note
  id: string
  title: string
```

becomes:

```text
type Note = {
  id: string,
  title: string,
}
```

The command keeps each [element custom property](styles.md#publish-a-value-to-a-web-stylesheet) and every `var(--name)` that reads it. Computed values such as ``--slider-progress=`${progress}%` `` stay as written.

Only an element can declare a custom property. Migration stops at a declaration in a `style`, state or `@media` block and names its line. Write it on the element and choose its value there.

Rename a property that starts with `--exact-` or `--x-`. `exact check` refuses these reserved names after the conversion. The four `--exact-safe-area-inset-*` rows are the exception and stay as they are.

A property set to `var(--exact-safe-area-inset-top)` takes the inset of the element whose style row reads it. If an element in between changes the inset, write the padding on the element that declares the property.

If migration stops, the file stays unchanged. Fix each reported problem and run the command again. With `--json`, each finding has a `range` in the original file. If an error appears only after conversion, the message gives the converted line and column and `range` is `null`.

Then check the app for each platform you ship. A check without a host covers only the hosts that `app.json` names under `host`, so it can pass when another platform refuses the app. For example, check the iOS build with this command.

```sh
cargo run --locked -p exact-cli --bin exact -- check ios ../my-app/app.contract
```

Exact 3 has 32 `@exact/*` packages: `age-range`, `app-icon`, `auth-session`, `background`, `barcode-scanner`, `bluetooth`, `calls`, `clipboard`, `contacts`, `device`, `dictionary`, `in-app-browser`, `keyboard`, `language-model`, `local-auth`, `local-network`, `local-server`, `location`, `login-item`, `maps`, `media`, `notifications`, `oauth`, `passkeys`, `pencil`, `photos`, `sensors`, `shader`, `sign-in`, `translation`, `vision` and `webview`. For a Convex backend, import [`@exact/convex`](typescript.md#use-convex) in `app.ts`.

Check [which operations run on each host](../../@main/modules/PACKAGES.md#where-packages-run) before porting a package call. Adding a grant cannot enable a missing operation. On a web page with account sign-in, `writeText` and `writeHtml` are the only package operations you can call.

- **Copy text.** All six hosts support `writeText` from `@exact/clipboard` as a statement. Check the [clipboard limits by host](../../@main/modules/PACKAGES.md#clipboard-limits-by-host), especially for web pages with account sign-in.
- **Read copied text.** Call `readText` from a button press on web pages without account sign-in, or in standalone iOS, macOS and Android apps without collections. Linux supports it in apps with or without a collection. On Windows, call it from a press in Contract.
- **Read a copied picture.** The same web pages and iOS, macOS and Android apps can [paste a picture](../../@main/modules/PACKAGES.md#paste-a-picture) with `readImage`. So can Linux apps without account sign-in and Windows apps. On Windows, call `readImage` from a button press in Contract.
- **Copy other content.** Standalone iOS, macOS and Android apps without collections, Linux apps with or without a collection, and Windows apps can copy HTML with `writeHtml`, an address with `writeUrl` or [a picture by its address](../../@main/modules/PACKAGES.md#copy-a-picture-by-its-address) with `writeImage`. They can also follow `clipboardKinds`. On Windows, use Contract for all four. The web supports `writeHtml` and, without account sign-in, `writeUrl` and `writeImage`.
- **Copy PNG bytes.** Where `writeImage` works, `app.ts` can also [call `writePng`](../../@main/modules/PACKAGES.md#exactclipboard), except on Windows.
- **Spotlight on macOS.** An app with a local collection can give one [Swift provider](../../@main/modules/AUTHORING.md#open-a-link-in-the-app) the `app.spotlight` grant. The provider indexes each item, removes it on deletion and maps a selection to a path. Exact 3 has no `@exact/search-index` package to share those rows with Shortcuts.
- **Reminders.** macOS apps with or without a local collection and standalone iOS and Android apps without collections support `scheduleLocal` and `cancelLocal`. Linux supports both with or without a [device-local collection](data.md#check-which-hosts-run-it), subject to the [Linux notification requirements](../../@main/modules/PACKAGES.md#exactnotifications). [Windows](platforms/windows.md#show-a-reminder) supports both. iOS, macOS, Android, Linux and Windows can [set a time](../../@main/modules/PACKAGES.md#remind-at-a-set-time). Linux shows a timed reminder while the app runs, or at the next start if its time passed while the app was closed. The web supports `scheduleLocal` for immediate reminders and refuses `cancelLocal`.
- **App badges.** The iOS, macOS and Linux apps that can call `scheduleLocal` can also [show a number on the app's icon](../../@main/modules/PACKAGES.md#show-a-number-on-the-apps-icon) with `setAppBadge` and `clearAppBadge`. Windows apps can too. On Linux and Windows, call both only from a Contract action. Installed web apps can do both where the browser has the Badging API. `exact check` refuses both calls on Android.
- **Record audio.** Use `@exact/media` on the web or in standalone iOS, macOS and Android apps without collections.

For a Mac app with rooms, list `"@exact/notifications"` in `packages` and `"notifications.deliver"` in `grants` in `app.json`. Import `scheduleLocal` from that package. From a button in the [room list](../../@main/modules/packages/notifications/tests/rooms/app.contract), pass the row key in the route. The first press can ask for permission.

```text
action remind(r: Room):
  scheduleLocal(id=r.id, title=r.title, daily="08:30", requestPermission=true, tapUrl=path("room", r.id))
```

If the click arrives before the first window opens, that window starts at the room. To keep an open list in its own window, declare `room "/rooms/:id" window=reuse Detail`. A click then opens a detail window or brings the window for that room forward. If the room is gone, offer a link back to the list. Use the same key with `cancelLocal(id=r.id)` when the reminder is no longer needed.

To read the clipboard, copy HTML, links or PNGs, use `clipboardKinds`, schedule or cancel reminders, or record audio on iOS, leave out Canvas drawers in `data/`. To do any of these with `surfaces` or `worlds` on iOS or macOS, build the app [from an Exact checkout](platforms/ios.md#link-the-whole-app-from-a-checkout).

For a [live voice meter](../../@main/modules/PACKAGES.md#show-a-live-recording-level), import `audioLevel` from `@exact/media` and declare `resource level = audioLevel() as shape number`. The active recorder supplies a peak from 0 to 1 every 60 ms. The level returns to 0 on stop. Keep the history in the view and clear it when starting a new recording.

To notice a reconnect, import `networkChanges` and `NetworkState` from [`@exact/device`](../../@main/modules/PACKAGES.md#send-again-after-a-reconnect) and declare `resource link = networkChanges() as shape NetworkState`. Compare `link.revision`, which grows even when the connection reads the same again. Then ask your server: a network path does not say whether it answers.

For a dismissible source link, add [`@exact/in-app-browser`](../../@main/modules/PACKAGES.md#exactin-app-browser) to `packages` in `app.json`. Import `openBrowser` and `BrowserResult` from that package. Send `openBrowser(url=link)` to a mutation from a press. iOS presents Safari, Android presents a Custom Tab and the web opens a new tab. On macOS the default browser takes over and the call returns `dismissed: false`.

## Move test steps

| Exact 2 step | How to exercise the behavior |
| --- | --- |
| `tap "@browser" dismissed` | Put `answer call "openBrowser" with {"dismissed":true}` before the tap that opens the link. |
| `answer source` | For a declared URL, use [`answer fetch`](testing.md#answer-requests). For a named app source, use [`answer source "load" with "Ready"`](testing.md#answer-a-source-or-module) or run the export in `app.ts`. Use `fail call "load" as unavailable times 1` to exercise a failure. |
| `scroll` | Trigger the app's `scrollIntoView` action with `tap` and assert `expect layout "row" top == 80`. A drag along a scroll box moves it: `tap "port" drag 0 -80`. A wheel or another gesture [needs a host](testing.md#steps). |
| `secret` | In a hostless test, put [`stored secret "rooms.session" "seed:fixture"`](testing.md#steps) before launch. Declare `secret.keep rooms.session` in the `grants` export of `app.ts`. |
| `hold fetch` | Set the reply with `answer fetch`, then [`defer fetch` and `release fetch`](testing.md#deliver-an-old-reply-late) with the same URL. For a launch read, put `before data` before the answer and `clock data` after the deferral. |
| `request POST` | Drive the action that sends the write and check its method, URL and body with `expect request POST`. For a direct setup write, [set the loopback server](testing.md#set-up-a-test-server) and keep the `request POST` step. |

To test a late read in `apps/notes`, answer the write first. Use the ticket numbers from `exact requests`. Here 3 is the PATCH and 2 is the earlier GET for the same URL. Both reads of the title should print `Ideas, sorted`.

```sh
exact open /notes/2
exact type title --text "Ideas, sorted"
exact press save
exact requests
exact answer 3 --body data/note-2-saved.json
exact clock +100
exact show title
exact answer 2 --body data/note-2.json
exact show title
exact close
```

The test clock stays fixed across writes. If each save sends one mutation and the next press needs a distinct timestamp, put `clock +1` after each save. Use `clock data` for replies alone and `clock settle` to run a pending one-millisecond timer.

To compare the next screen with a safe-area guide on the first one, write `remember layout "guide" as safe` before navigating. Then use `expect layout "next" right <= layout safe right`. The guide itself cannot be measured once the next route covers it. The runner refuses taps on controls behind the active route.

## Migrate an SVG chart to iOS

iOS, macOS, Android, Linux and Windows draw a `for` loop inside an `svg`, as the web does. Give each series a stable ID as its key. The order of the list is the paint order. A series that stays in the list keeps its shapes when you add, remove or move another one.

```contract
type Series = { id: string, d: string }
component App:
  state series = [Series(id="sales", d="M0 0L10 10"), Series(id="costs", d="M0 10L10 0")]
  view:
    svg width=20 height=20 viewBox="0 0 20 20":
      g opacity=0.8:
        for s in series key=s.id:
          path d=s.d stroke=(s.id == "sales" ? "#127654" : "#8a3ffc") fill="none"
```

The `opacity` and `clip-path` of a group apply to all its series together. On iOS, define a `clipPath` or gradient beside the loop, because a definition inside a loop is refused. The chart keeps its size when the list is empty.

If the items share one fill and stroke style, you can also [draw them as one `path`](contract-grammar.md#svg) whose `d` a `fn` computes from the list.

## Shade the inside of an SVG stroke on the web

For fixed artwork, save the complete drawing with its filter as `assets/raised.svg` and use `image "assets/raised.svg" width=160 height=80 alt=""` for a decorative image.

To keep the path editable, define the `filter` and its `fe*` elements inside the `svg`, as [Contract elements and styles on the web](../../@main/web/ELEMENTS-AND-STYLES.md) describes. You can also get this effect with two masks. Each mask cuts a shifted, blurred copy out of a white rectangle. The white areas let the highlight or shade show through along the inside edge of the stroke. Use `userSpaceOnUse` because a horizontal path has a bounding box of zero height.

```contract
component App:
  view:
    svg width=160 height=80 viewBox="0 0 160 80" background-color="#808080":
      defs:
        path id="line" d="M20 40H140" fill="none" stroke-width=12 stroke-linecap="round"
        mask id="light" maskUnits="userSpaceOnUse":
          rect width=160 height=80 fill="white"
          use href="#line" stroke="black" y=3 filter="blur(1.2px)"
        mask id="dark" maskUnits="userSpaceOnUse":
          rect width=160 height=80 fill="white"
          use href="#line" stroke="black" y=-3.6 filter="blur(2.4px)"
      use href="#line" stroke="#406090"
      use href="#line" stroke="black" opacity=0.15 mask="url(#dark)"
      use href="#line" stroke="white" opacity=0.8 mask="url(#light)"
```

For a changing line, replace the first `path` in `defs` with the group below and set `state paths = ["M20 40H140"]` in the component. An action can move the stroke with `paths = ["M20 32H140"]`. Keep the ID on the group. An ID inside the loop belongs to one iteration, so the five `use` elements outside it would lose their reference.

```text
g id="line":
  for line in paths key=line:
    path d=line fill="none" stroke-width=12 stroke-linecap="round"
```

## Keep custom video controls in full screen on the web

Give the container holding the video and its controls an `id`. Call `requestFullscreen` directly from the button's press action so the browser can use the gesture. No JavaScript module is needed.

```contract
component App:
  state full = false
  action changed(fullscreen: bool):
    full = fullscreen
  action toggle:
    if full:
      exitFullscreen()
    else:
      requestFullscreen("player")
  view:
    column id="player" fullscreenchange=changed:
      video id="clip" src="https://example.com/clip.mp4" width=320 height=180
      button (full ? "Exit full screen" : "Full screen") press=toggle
```

Let `fullscreenchange` update the label. It sends `true` when the container enters full screen and `false` when it leaves, including when the user presses Escape. If the browser declines the request, the label stays the same.

To show the video alone, use `requestFullscreen("clip")` and move `fullscreenchange=changed` to the `video`. The button is then outside the full-screen element.

If a link inside the player pushes a page onto the [stack](contract.md#routes-and-overlays), the browser stays in full screen. The new page may not respond to clicks, and Back returns to the full-screen player. To leave full screen when following the link, set `navigate=follow` on `main` and call `exitFullscreen()` before `go`.

```text
action follow(url: string):
  exitFullscreen()
  nav = go(nav, url)
```

## Move app logic and data

On every host, replace the `answer` dispatcher with [one named export per app source](typescript.md#export-a-function) in `app.ts`. Declare HTTP reads and writes in Contract `source` blocks. Standalone iOS and macOS account apps can display images. The iOS app can also run TypeScript. On macOS, an account app can run `app.ts` only if `app.json` declares [`dataActor`](sign-in.md#keep-records-per-account). Each window keeps its own actor under the shared login. Keep private records in the account collection.

In an iOS or macOS app with a local collection, a [compiled stream](rust.md#stream-values-to-a-screen) can update a transcript beside the room list. Declare the resource in the component that shows the room.

```text
resource caption = transcript("general") as shape string else empty()
```

In `app.rs`, send partial captions as they arrive. Each window shows the latest caption on its next frame. This example sends two captions and keeps the stream open for the next one.

```rust
use exact_app::{Error, Stream};

#[derive(Default)]
struct Rooms {
    feed: std::sync::Mutex<Option<Stream<String>>>,
}

exact_app::export!(Rooms: transcript);

impl Rooms {
    async fn transcript(&self, room: String, out: Stream<String>) -> Result<(), Error> {
        out.send(format!("{room}-draft")).await?;
        out.send(format!("{room}-done")).await?;
        *self.feed.lock().unwrap() = Some(out);
        Ok(())
    }
}
```

Use `EveryStream<T>` if the reader needs every update in order. The [Mac collection example](../../@main/host/macos/tests/app_code_combine.rs) pairs this Rust source with an ordered counter in `app.swift`.

In an iOS or Mac account app, export compiled sources and call them from Contract instead of importing `exact:app` or `exact:table` in `app.ts`. On macOS, the check and build refuse either import. On iOS, `exact check ios` accepts them, but calls through `app.ts` fail in the built app.

A Mac account collection can call a compiled source that returns one value, even when another source in the same library streams. For example, to request a caption only while the draft has text, export a compiled `caption` function that returns a string and bind it in the room view.

```text
resource preview = caption(draftText) when draftText != "" as shape string else empty()
```

If you clear the draft or close the window before the host starts the call, the library never receives it. If the call is already running, the host cancels it on its next pass. Another window can keep waiting for its own caption.

The Mac check refuses a call to a method whose signature declares a stream. If a callback opens a stream at run time, the host cancels it before showing a sample and the resource fails once.

> Streams of compiled code do not reach an account collection yet. Return one value from `transcript` or stream from a TypeScript dataActor.

For a live feed in an account collection, return an async iterator from the window’s [TypeScript actor](typescript.md#share-typescript-state-across-calls).

For a chat app on the web and Mac, keep the selected room in the root and [choose the list by platform](contract.md#use-another-file-on-one-platform). Put the shared view in `app.contract`.

```text
use RoomList from "./list.contract" by platform

component App:
  state room = "general" restore
  resource title = heading(room) as shape string
  view:
    column:
      text title
      RoomList()
```

Both builds use the same `app.ts`.

```ts
export function heading(room: string): string {
  return "Chat in " + room
}
```

Define `component RoomList:` in `list.contract` for hostless tests, in `list.web.contract` for the web and in `list.macos.contract` for the Mac. Use a source for the web list. In the Mac file, a [device-local collection](data.md#check-which-hosts-run-it) can share the window with a status menu and an app-owned Swift module. Send the room title to a Swift provider with a mutation. In the mutation’s `then` action, write the reply to the collection. To keep workspace and room sockets open across writes, name both sources in [`dataActor.sources`](typescript.md#share-typescript-state-across-calls). Each Mac window keeps its own client. Closing the window ends its connections.

For an app-managed login on the Mac, [sign the app for Keychain access](platforms/macos.md#keep-a-secret-on-the-mac) and keep the token with [`exact:secrets`](typescript.md#keep-a-secret). For example, add `statusCode` to the actor sources and call it from a resource. Replace the origin in both the grant and the request.

```ts
import { read } from "exact:secrets"
import { fetch } from "exact:http"
export const grants = "secret.keep chat.session\nnet.fetch https://chat.example.com"
export async function statusCode(): Promise<number> {
  const token = await read("chat.session")
  if (!token) return 401
  const response = await fetch("https://chat.example.com/me", {
    exactTimeout: 5000,
    headers: { Authorization: "Bearer " + token }
  })
  return response.status
}
```

The actor gives the request five seconds, including redirects. If time runs out, the promise rejects with `kind` set to `"Timeout"`. For a [Contract request](sign-in.md#send-the-token-with-a-request) beside a local Mac collection, reserve a separate Keychain name for the header. A name in a header is unavailable to `exact:secrets`. On the web, use an [`auth.web` cookie session](sign-in.md#sign-in-on-the-web) and let the same-origin backend add the bearer.

| Exact 2 feature | What to use in Exact 3 |
| --- | --- |
| Authenticated requests | A static site can use a [public OAuth client](sign-in.md#sign-in-from-a-static-site). For a cookie session, set [`auth.web.origin`](sign-in.md#sign-in-on-the-web) to a separate account server. The iOS and macOS account builds and a [local Mac collection](sign-in.md#send-the-token-with-a-request) can fill a `{secret:name}` header from the data protection Keychain. Local iOS collections lack the HTTP carrier. On an iPad and on macOS, the windows of an account app [share the sign-in](windows.md#share-an-account-between-windows). macOS sign-in is unverified for distribution. Besides streams, a Linux account app can only `GET` one address at the issuer. After sign-in, [Android](sign-in.md#sign-in-on-android) can send a bearer header to the HTTPS origin of `auth.resource`. If the provider issues a refresh token, Android renews an expired access token and can restore the sign-in after the app restarts. Without one, the person must sign in again after the access token expires or the activity is recreated. For two APIs, see [paired Apple clients](sign-in.md#sign-in-to-two-apis-on-apple-hosts) or [browser PKCE](sign-in.md#sign-in-from-a-static-site). |
| A live feed | The web, iOS, macOS, Android, Linux and Windows support [declared server-sent events](../../@main/web/DATA.md#follow-a-declared-stream), [NDJSON](../../@main/web/DATA.md#read-a-json-value-from-each-line) and [declared WebSocket streams](../../@main/contract/reference/docs/recipes/socket-ticket.md), which can send JSON messages. The old `fetch` option `exactStream` cannot open a WebSocket in an Exact 3 app source. On the web, on Linux, and in a standalone macOS or iOS app, including an [account app](sign-in.md#keep-records-per-account), a [session actor](typescript.md#share-typescript-state-across-calls) in `app.ts` can open a `WebSocket` of its own. Windows refuses session actors, and one on Android cannot open a `WebSocket`, so use a declared WebSocket stream there. |
| Mac message attachments | With a local collection, use [file transfers](typescript.md#send-an-app-file), [`resizeImage`](../../@main/modules/PACKAGES.md#make-a-photo-small-enough-to-upload), [`copyImage`](../../@main/modules/BUILTINS.md#copy-a-picture) and [`DataTransfer`](interactions.md#drag-and-drop). |
| Files for a named source | On iOS, macOS and Android, [install the storage module](../../@main/modules/AUTHORING.md#keep-files-between-launches). On iOS, an account app keeps its [files separate by account](../../@main/modules/AUTHORING.md#files-for-a-signed-in-account-on-ios). On the web, enable `app-sources` and use `import.meta.storage.fs`. |
| A setting or draft | Declare [root state with `persist`](data.md#save-a-small-value). Web, iOS, Android, macOS, Linux and Windows can save it. On the web, `web_settings.slots` can [import an older key](../../@main/web/DATA.md#offline-data-on-the-web) on the same origin. |
| `persist window`, or a choice kept for one tab | Declare [root state with `restore`](data.md#keep-a-value-with-its-window). |
| Durable rows | The web, Android, standalone iOS, macOS and Linux support local collections. iOS, Linux and macOS apps support account collections. [macOS sign-in](sign-in.md#try-sign-in-on-macos) is unverified for distribution. Windows refuses both forms, and the web and Android refuse account collections. See [offline web storage](../../@main/web/DATA.md#offline-data-on-the-web) for what a browser keeps. |
| `pinch` and `pinchrelease` on a container | Keep both handlers and add `gesture="pinch(min-delta=0.05)"` to the element. The actions get the scale and the midpoint, as before. They run on the web, Android, iOS and macOS. See [Pinch a grid or a map](motion.md#pinch-a-grid-or-a-map). |

For a Mac chat app with a local collection, save each attachment once. The host creates missing directories and replaces the file when the whole successful reply has arrived. Send a separate mutation for each part. Use the returned end offset as progress so retrying a part never counts it twice.

```ts
import { fetch } from "exact:http"
export const grants = `net.fetch https://files.example.org
fs.write app:/data/mail
fs.read app:/data/mail
fs.read app:/tmp/picked`
const path = "app:/data/mail/photo.jpg"

export function download(): number {
  const reply = fetch("https://files.example.org/photo", { exactBodyTo: path })
  if (!reply.exactBodyTo) throw new Error("Download failed")
  return reply.exactBodyTo.bytes
}

export function sendPart(start: number, end: number): number {
  const url = "https://files.example.org/part/" + start
  const options = { method: "PUT", exactBodyFrom: { path, start, end } }
  let reply = fetch(url, options)
  if (reply.status === 503) reply = fetch(url, options)
  if (reply.status !== 200) throw new Error("Upload failed")
  return end
}
```

For 10 MiB parts, set `end` to the smaller of `start + 10485760` and the file size. The host reads the range. For progress within a part, `uploadProgress()` requires a data actor, which a local Mac collection cannot use.

In `app.json`, list `@exact/vision` in `packages` and add `fs.read app:/data/mail` and `clipboard.write` to `grants`. Call `resizeImage(image="app:/data/mail/photo.jpg", maxSide=80)` for a JPEG preview. To copy the displayed picture, give the mounted `image` the ID `photo` and call `copyImage("#photo")` from a button. To drag the original, wrap the image in a link with `draggable=true` and `dataTransfer=DataTransfer(files=["app:/data/mail/photo.jpg"], names=["Photo.jpg"])`.

For a range you need to inspect, use `FileHandle.seek(toOffset:)` and `read(upToCount:)` in an [app-owned Swift module](../../@main/modules/AUTHORING.md). Use `Data.write(to:options:)` with `.atomic` for replacement, `URL.resourceValues` for size and `FileManager` for directories, copies and removal. The [Mac attachment example](../../@main/host/macos/tests/ibex/crop.rs) includes the provider and its grants.

For an app that scans labels, [port the image source](../../@main/modules/AUTHORING.md#port-a-label-scanner) with `exact module install scanner` on iOS and macOS.

## Plan the installed app upgrade

No host performs an in-place Exact 2 upgrade for you. Test with a copy of the app's data before replacing any installation. Choose the handoff for each store.

| Store | Migration |
| --- | --- |
| `persist` | Carry over explicitly declared settings. Declaring a new slot alone does not import an Exact 2 value. |
| `secret.keep` | Preserve credentials in the platform store under the same app ID. Allow for sign-in again until that handoff is available. |
| `storage.fs` | On iOS and macOS, [copy and verify named files before activation](../../@main/modules/AUTHORING.md#import-exact-2-files-on-apple-platforms). The storage provider is app-wide. Keep private records in an account collection. |
| `storage.sqlite` | Provide a native reader called `@exact/migrate-v2` and browser export scripts. Neither ships today. The app must define how its tables map to the new records. |
| Over-the-air updates | Ship the new trust root in the replacement app. Start a separate stream and retire the old update directory after a successful launch. |

Ship a new binary for Exact 3 on Mac or mobile. For [signed Exact 3 updates](../../@main/toolchain/guides/app.md#opt-a-build-into-signed-updates), source builds on iOS, macOS and Android can bundle `delivery.json`. For a [direct Mac release](../../@main/toolchain/guides/app.md#sign-a-mac-update), start a separate stream for each native build. The prebuilt iOS development host refuses `delivery.json`, and an installed toolchain leaves it out of an APK. Linux requires `host.linux.updates`. A full web page can stage updates but still runs the embedded build.

For a Mac app with a device-local collection, keep the app ID and the collection's name, fields, key and order. For example, ship Rooms with `delivery.json` and save the signed app. After editing the room list or its TypeScript, check the update against that copy from the app directory.

```sh
exact push macos --against ../Rooms.app --check
```

The signed update replaces the view, collection declaration and bytecode together. A rollback reopens the same rows, including writes made after the update. A change to the record layout needs a new binary.

Test the first replacement with a copy of the old installation. For an existing Mac Keychain item, preserve the app's signing requirement and use an app-owned Swift provider to read the same service and account. Check that the replacement can read it before retiring the old login path. Import named files with `AppFiles.importIfAbsent` so a second launch preserves later edits.

The [`variants`](../../@main/contract/reference/APP-JSON.md#install-a-development-build-beside-the-app) of an Exact 2 app keep their members, except `host.macos.icon`: a Mac app takes its icon from `icons`. In Exact 3, the app's own schemes in `protocol_handlers` also take the suffix, so add the variant's sign-in callback to your login server.

## Read the host kind in TypeScript

Exact 3 has no `exactHost()` global in `app.ts`. In `app.contract`, declare `type Page = { platform: string }` above your component. Inside it, use `exactPage()` to pass the platform to a [TypeScript source](typescript.md#export-a-function).

```text
  resource page = exactPage() as shape Page
  resource host = readHost(page.platform) as shape string
```

`page.platform` is `"web"` in a browser. Native hosts report names such as `"ios"`, `"android"`, `"macos"` and `"windows"`. To keep the two values that `exactHost()` returned, add this function to `app.ts`.

```ts
export function readHost(platform: string): string {
  return platform === "web" ? "web" : "native";
}
```

The host kind alone cannot tell you whether on-device speech recognition is available. Check that separately with your speech recognizer.
