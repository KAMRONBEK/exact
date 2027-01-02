# Develop and build for Android

By default, Exact builds an Android app as an APK for 64-bit Arm phones and emulators. `exact build android` writes an APK, and on macOS or Linux (from a source checkout or an installed toolchain with `android-builder`), `exact dev android` runs the app on a phone or emulator with live reload. For a 32-bit Arm device, build from a source checkout on macOS or Linux with `host.android.abis` set to `["armeabi-v7a"]` and [check the Rust target and app limits](../../../@main/contract/reference/APP-JSON.md#identity-and-install).

## Install the tools

Follow [Install Exact](../start.md#install-exact) on macOS, Linux or Windows, then install:

- JDK 17 or later. On a Mac the build finds one from Homebrew, an installer or Android Studio, and on Linux under `/usr/lib/jvm`. Set `JAVA_HOME` on Windows, or to choose another on macOS or Linux.
- The Android SDK with platform 36 or later, platform-tools for `adb`, build-tools 37.0.0 and NDK 27.1.12297006. macOS and Linux use the newest NDK in the SDK from 27.1.12297006 on; Windows uses 27.1.12297006. Set `ANDROID_HOME` (or `ANDROID_SDK_ROOT`) to the SDK directory. Without either, the build looks in `$HOME/Library/Android/sdk` on macOS, `$HOME/Android/Sdk` on Linux and `%LOCALAPPDATA%\Android\Sdk` on Windows.
- A Kotlin compiler. On macOS the build uses the one in Android Studio, or `kotlinc` on your `PATH` or in `KOTLINC`. On Linux put `kotlinc` on your `PATH` or set `KOTLINC`. On Windows set `KOTLIN_HOME` to the absolute path of a Kotlin compiler distribution whose `lib` directory holds `kotlin-compiler.jar` and `kotlin-stdlib.jar`.
- On macOS and Linux, the `zip` command and Python 3 (`python3`) on your `PATH`. Windows uses `aapt` from build-tools instead of `zip`, and needs `python3` (3.9 or later) on your `PATH` only for [offline Play exports](../../../@main/toolchain/guides/store.md#export-for-play).
- The Rust target for Android, added from the clone so that it matches the pinned Rust version.

```sh
sdkmanager 'platform-tools' 'platforms;android-36' 'build-tools;37.0.0' 'ndk;27.1.12297006'
rustup target add aarch64-linux-android
```

Run `exact setup --check` to check the SDK platform, build tools, NDK and JDK (plus Kotlin, Python and `zip` on macOS and Linux). For a build from the clone, it also checks Cargo, the Android target for the pinned Rust version and, on Windows, `KOTLIN_HOME`. On macOS and Linux, running it in an app's folder also checks what that app's Android build needs, such as `spirv-val` for its `surfaces`. If a tool is missing, setup tells you how to install or select it.

On macOS and Linux, an app with an `app.ts` also needs the [TypeScript tools](../start.md#typescript-tools), including `exact-ts-build`. `exact build android` names a missing one before it compiles anything.

## Run the app

`exact dev android` needs macOS or Linux and either a CLI built from an Exact checkout or an installed toolchain with `android-builder`. On Windows, or with a toolchain without `android-builder`, [build and install the APK](#build-and-install-the-app) instead.

Start an emulator or connect a phone with USB debugging enabled. With the default ABI, an emulator needs a 64-bit Arm system image. Then run the command in the app directory.

```sh
exact dev android
```

It checks the app as `exact check android` does, builds a development APK, installs it and opens the app. With several devices connected, name one in `ANDROID_SERIAL`. The APK is for the first ABI in `host.android.abis` that the device supports, or `arm64-v8a` if the app sets none.

The first build from a source checkout compiles the Android host, which can take 20 minutes. It prints each step as it starts. Later builds reuse the host and take seconds. For 64-bit Arm, the development build carries most host features, used or not, so an edit that starts to use one rarely compiles the host again.

When you save an edit, Exact builds and installs the APK again and restarts the app.

- An app with [compiled app code](../compiled-app-code.md) reopens at the page it showed. Other apps reopen at their starting screen.
- An edit to compiled app code alone is faster: Exact compiles only that code (`libexact_app_code.so`, or a child-first DEX via a warm JVM worker for `app.kt`-only apps) and sends it to the installed app. If the edit changes which functions the file exports, or the signature of one that `app.ts` calls, Exact builds the whole APK. Omit `--host-pack` for apps with compiled app code.
- If the check or build fails after an edit, the terminal shows the error and the installed app stays as it was. Save a fix to try again. A failure when the command starts ends it.

Press `r` to build and install the whole APK again, `w` to also serve the web build and open it in your browser, or `q` to quit. To build the APK without a device, pass `--once`. It uses the first ABI in `host.android.abis`, or `arm64-v8a` if the app sets none, and prints the path of the APK.

## Build and install the app

To build an APK and install it yourself, start an emulator or connect a phone as above. Run the following commands in the app directory.

```sh
exact check android
exact build android
adb install -r .exact/build/android/app.apk
```

The APK is in `.exact/build/android/` in the app's directory. Pass `--out` to write it elsewhere. By default, Exact signs the APK with a local test key for your own phones and emulators. [Sign with your own key](#sign-with-your-own-key) to give the app to others.

On macOS and Linux, new checkouts share your test key so a build from one can update an app from another without losing its data. Exact keeps `exact/android/debug.keystore` in your cache directory. It uses `$XDG_CACHE_HOME` if set and `$HOME/.cache` otherwise.

A checkout that already has a key keeps it. If the cache is empty, build first from the checkout that signed the installed app. Exact will copy that key into the cache for new checkouts.

Open the app from the launcher, or start it with `adb`, replacing `com.example.myapp` with the [package name](#app-settings) from your build.

```sh
adb shell am start -n com.example.myapp/exact.android.ExactActivity
```

After an edit, build and install again. The first build from a source checkout compiles the host, as described above, and later builds reuse it. On macOS and Linux, run `exact build android --profile app-drop` for an APK to give to someone or to measure its size. Its host has only what the app uses, and compiles once more when that changes. So does the host of an app with text that needs the full text engine, such as `overflow-wrap="anywhere"`.

### Build on Windows

From a source checkout on Windows, `exact build android` builds a test-signed `arm64-v8a` development APK (`--profile direct`) for plain Contract apps: views, text, bundled images, buttons, keyed rows, text inputs with local state, declared sounds and `event_streams`. Run `exact build android --plan` first to check the Android SDK, NDK Clang for `host.android.minSdkVersion` (default 29), `KOTLIN_HOME` and plan compatibility before compiling.

For a Windows source build without `--host-pack`, give `image` a literal path under `assets/`. You can pass the path through component arguments and defaults. If the compiled plan still reads a `data` binding or chooses the path from state, use a matching host pack or build on macOS or Linux.

Exact keeps your Windows test key in `%LOCALAPPDATA%\exact\android\debug.keystore`. Builds from different folders use the same key, including builds with a host pack. To check that two builds can update the same installation, run this command in each app folder with the Android SDK build tools on your path. The signer certificate’s SHA-256 digest should match.

```powershell
apksigner verify --print-certs .exact/build/android/app.apk
```

Keep `exact` and `android` as ordinary folders under `%LOCALAPPDATA%`. Exact refuses links and junctions there. Your account must own the key file. In **Properties → Security → Advanced**, check that inheritance is disabled and the only permission entry grants your account at least Read access.

If Exact refuses the key, it leaves the file in place. Check its permissions or restore the original file. If you lose the key or the installed app used a temporary key, back up the app’s data before uninstalling it. Android requires an uninstall to switch keys.

To package an APK on Windows from a prepared Android host stage, pass `--host-pack <dir>` (Windows only, with `--profile direct` and without `--release`). The stage provides `unsigned.apk`, `unstripped/libexact_android.so` and either `dex/classes.dex`, `app-classes.jar` with `kotlin-stdlib.jar`, or `kotlin/ExactActivity.kt` (the Kotlin form needs `KOTLIN_HOME` and a JDK with `jar.exe`). Add `--link-resources` to relink the manifest, `app.plan` and bundled images for a plain Contract app with text or images after text or image edits; layout, style, action or minimum-SDK changes require restaging the host. An installed Windows toolchain with an `android-builder` part uses its prebuilt hosts for matching plain apps without local Rust or `KOTLIN_HOME`.

Windows Android builds refuse the following (build on macOS or Linux instead):

- `--release` (except offline Play exports below), `--profile app-drop`, `--abis` and any `host.android.abis` other than `["arm64-v8a"]`. Signed updates (`delivery.json`) are left out with a warning.
- `app.ts`, [compiled app code](../compiled-app-code.md), `collection` declarations, embedded games (`worlds`), GPU canvases (`surfaces`), `rust.module.package` live queries and apps that read or offer home-screen widgets (declared home-screen widgets are omitted).
- In a source build without `--host-pack`, features outside the plain Contract subset above, such as `routes`, `timers`, `keyframes`, `persist`, custom fonts, vectors, video, audio, native views, sign-in (`auth`), packages and composition events (`compositionstart`, `compositionend` and `isComposing`).
- With `--host-pack`, [`host.android.pictureCache`](../contract.md#show-a-picture-that-needs-a-header), `event_streams`, app sources, native views and `local/*` modules. Adding `--link-resources` also refuses custom fonts, vectors, video, audio, declared sounds, sign-in and package extensions.

Preparing a Google Play input (`toolchain/mobile_worker.py android`) requires macOS or Linux, while signing and exporting an approved Play input (`exact release android --store-input ... --expect ...` or `exact build android --release --profile play --store-input ... --expect ...`) also runs on Windows with `python3` (3.9 or later) and JDK 17 or later (`java`, `jarsigner` and `keytool`) on your `PATH`, `EXACT_BUNDLETOOL`, and the upload-key settings in [Export for Play](../../../@main/toolchain/guides/store.md#export-for-play).

### Sign with your own key

Android installs an update only if [the same key](https://developer.android.com/studio/publish/app-signing#considerations) signed it. An APK that people install directly needs a key that you keep. Make one once, outside the folder of the app, and back it up.

```sh
mkdir -p ../keys
keytool -genkeypair -keystore ../keys/myapp.p12 -alias myapp -keyalg RSA -keysize 4096 -validity 10000
```

Set the keystore, the alias and the password, then build. A relative path starts at the folder of the app.

```sh
export EXACT_STORE_KEYSTORE=../keys/myapp.p12 EXACT_STORE_ALIAS=myapp
read -rs EXACT_STORE_PASSWORD && export EXACT_STORE_PASSWORD
exact build android --profile app-drop
```

Set `EXACT_KEY_PASSWORD` too if the key has a password of its own. The build checks the key before it compiles anything. `--release` uses the key as well. A development build keeps the test key, and so does every build without these settings. A phone that has the app with the test key needs it uninstalled first, which deletes its data.

If you already set these variables for Play, the same upload key signs your direct APKs. With `--json`, a build reports `"signing": "keystore"` for your key and `"signing": "local-test"` for the test key. Play signs the APKs it delivers with the app signing key. When that key differs from the upload key, a Play install and a direct install cannot update each other.

## Keep a secret

An `app.ts` that imports [`exact:secrets`](../typescript.md#keep-a-secret) builds with `exact build android`. In an app without `app.ts`, so does a [Rust data crate](../rust-data.md#keep-a-secret) with a `secret.keep` grant, from a checkout on macOS or Linux.

In both cases the app keeps each value in its own file under `noBackupFilesDir`, encrypted with an AES-GCM key that the Android Keystore holds and never gives out. Android leaves the folder out of Auto Backup and device transfer, and the key stays on the device, so a copy of the folder on another device cannot be read.

- Set `app.id` in `app.json`. Without it, `exact check android` refuses the app. The Android package comes from `app.id`, unless you also set `host.android.applicationId`.
- Android refuses grants that require a presence policy or StrongBox. For example, use `secret.keep totp.entries` only if the app can read the value without a prompt.
- In `app.ts`, a store failure is an error with the code `SecretUnavailable`, such as when the Keystore refuses to open a value. In a Rust data crate, the query fails.

## Test the app on a device

Test what the app does with [`exact test --target android`](../testing.md#run-the-tests-as-another-platform), which needs no device. Of the commands that drive a running app, only `exact press` works on Android. For the rest, use `adb`. `exact press` and the [list of elements](#list-the-elements-on-the-screen) need a development build, which `exact dev android` and `exact build android` make.

### Press by testId

Open the app on a device or an emulator, then run `exact press` in the app's folder:

```sh
exact press android "save"
exact press android "qty" --action "Reset quantity"
```

The first command presses the element with that `testId`. The second runs [an action that the element offers to TalkBack](../accessibility.md#offer-a-buttons-press-on-another-element), by the name that TalkBack speaks, and leaves the focus where it is. This includes the Delete of a row with `delete=`, and "Move up" and "Move down" on a reorder handle.

- Both use the element's accessibility node, as TalkBack does, and send no touch. TalkBack itself does not run. To test a touch, use `adb shell input tap` as below.
- An unknown name fails, and the message lists the names that the element offers. A disabled button, an element that TalkBack cannot reach and a press that the app refuses fail with the reason.
- The app must be in front. If a popover and the page share a `testId`, the popover takes the press. With several devices connected, name one in `ANDROID_SERIAL`.
- The command reports a refusal from the press itself. It does not wait for later work such as a network reply. If Android stops waiting for the app, the press may still run. Read the screen before trying again.
- An APK from `--profile app-drop` or a release does not answer. One from `--host-pack` answers only if the pack was made from a development build.
- `exact test` has no Android device to run on. It runs `tap "qty" action "Reset quantity"` without a device, also with `--target android`.

### List the elements on the screen

```sh
adb shell dumpsys activity com.example.app | grep '^ *element '
adb shell input tap 540 1200
```

In a development build, the first command prints a line for each element that the page and its open sheets, dialogs and popovers show, also while something keeps changing:

```
  element [63,373][1017,499] testId="save" text="Save"
```

An APK from `--profile app-drop` or a release prints no elements. There, `adb shell uiautomator dump` lists the elements once the page has been still for a second, with each `testId` as the `resource-id`.

The numbers are the left, top, right and bottom edges in pixels of the screen. The text is the element's text or its `aria-label`, and it is empty for a password field. The page behind an open modal dialog is left out, as are the contents of a web view. This script taps the middle of the element with a `testId`:

```sh
tap() {
  set -- $(adb shell dumpsys activity com.example.app |
    sed -nE "s/^ *element \[(.*),(.*)\]\[(.*),(.*)\] testId=\"$1\" .*/\1 \2 \3 \4/p" | head -1)
  [ $# = 4 ] && adb shell input tap $((($1 + $3) / 2)) $((($2 + $4) / 2))
}
tap save
```

`adb exec-out screencap -p > page.png` takes a screenshot.

## Diagnose a style refusal

For `animation` and `-exact-exit-animation`, check and build require a complete literal or a [choice between complete strings](../motion.md#play-a-sequence-with-keyframes). For a fixed delay, write `animation="wiggle 5000ms ease-in-out 1200ms infinite"`. For [visibility stops](../motion.md#hide-a-panel-after-it-has-closed), use one literal animation. A tooltip can fade out and hide without a separate timer.

For `background-image`, write a complete gradient such as `background-image="linear-gradient(red, blue)"`. To switch gradients, [put a complete literal in each arm of a condition](../styles.md#layer-gradients-behind-a-container). Check and build refuse an interpolated angle, a computed string and a `match`.

Run `adb logcat -s Exact:W` with a development build. Each style below that Android leaves unset logs its property and the fix. A refused action logs its name and the fix. Any refused action also logs its reason after `session error`.

- For `border-width`, write a number such as `border-width=0.5` or include the unit in the string, as in `border-width="0.5px"`. A nonzero width like `"0.5"` lacks a unit.
- For `z-index`, write an integer such as `z-index=2` or use `z-index="auto"`. A fractional level such as `"0.5"` is invalid.

Check and build flag invalid width and stacking literals, including those in a choice. A computed string can pass both steps and still be unreadable, as can a value from a store or a server. The view then appears without that style, and the rest of the page is unaffected. If a later press gives an unreadable value to a style that the view shows, Android refuses the press and keeps the previous screen.

## App settings

- Set `host.android.applicationId` to use an existing package name. The default is `app.id` with each hyphen replaced by an underscore. `app.name` is the label under the icon.
- Set `host.android.minSdkVersion` in `app.json` to an integer from 29 through 36 supported by your NDK. The default is Android 10 (API 29). Apps with a game under `worlds` or a canvas under `surfaces` default to API 33 and [require at least Android 11 (API 30)](../../../@main/game/GUIDE.md#android-below-api-33) and Vulkan 1.1. A direct APK with an embedded game can include both Arm ABIs. The standalone `game.apk` requires ARM64 and API 33.
- Set `host.android.targetSdkVersion` to `37` to opt into [Android 17 behavior](https://developer.android.com/about/versions/17/behavior-changes-17) without raising the minimum. The default is `36`. Keep `36` if the app uses `@exact/local-network`. The package cannot yet request local network access.
- To open links to your website in the app, list its hosts in `host.android.appLinks`. See [Web links on Android](../../../@main/contract/reference/APP-JSON.md#web-links-on-android).
- Every app can use the network. Other permissions come from the packages the app uses, and `app.json` names them in two places. For a standard package such as `@exact/location`, write each permission with its usage text in the top-level `permissions`. For a module of the app's own, list the names in `android.permissions`, as [Ask for access](../../../@main/modules/AUTHORING.md#ask-for-access) describes.
- A local build shows the largest PNG in `icons` of `app.json` as its app icon, taking one with the `maskable` purpose first. Without a PNG, Android shows its default icon, and `exact check android` warns when `icons` lists only other formats, such as SVG.
- To let a person choose another icon, list it in `alternate_icons` and use [`@exact/app-icon`](../../../@main/modules/PACKAGES.md#exactapp-icon).
- `app.version` is the version name and `host.android.buildNumber` the version code. When you [export a mobile package](../../../@main/toolchain/guides/store.md), `--version`, `--build-number` and `--icon` set them and the icon instead.

If your app posts [messaging notifications](https://developer.android.com/training/cars/communication/notification-messaging), add this setting to `app.json` to use the [built-in messaging screen](https://developer.android.com/reference/androidx/car/app/messaging/MessagingServiceConstants) in the Android Auto launcher.

```json
{ "host": { "android": { "carMessagingService": true } } }
```

Exact writes the service, its filter and the Android Auto descriptor. Leave them out of your manifests. The service returns no binder. Your app still posts `MessagingStyle` notifications and handles their reply and mark-as-read actions. The screen shows messages received during the current drive.

## Receive a share

To take links and text from the share sheet of other apps, declare [`share_target`](../../../@main/contract/reference/APP-JSON.md#receiving-a-share-on-android) in `app.json`. The same declaration serves the web and iOS. To send the app what a browser sends, replace `org.example.shelf` with the app's package:

```sh
adb shell "am start -a android.intent.action.SEND -t text/plain \
  -n org.example.shelf/exact.modules.exact_share.ShareTarget \
  --es android.intent.extra.SUBJECT 'A page' --es android.intent.extra.TEXT 'https://example.org/'"
```

## What Android shows

Exact draws most of an Android app itself, on one canvas: boxes, text, buttons, lists, images and vector graphics. These use Android's own views and services:

- Text fields
- Alerts and action sheets, and the window that holds a sheet or popover
- The menu that a `select` opens (`PopupMenu`, or `ListPopupWindow` when an option has a second line)
- The calendar of a date input (`DatePickerDialog`)
- The clock of a time input (`TimePickerDialog`), in 12 or 24 hours as the phone is set. A date with a time opens the calendar and then the clock
- The system picker for files (`ACTION_OPEN_DOCUMENT`) and folders (`ACTION_OPEN_DOCUMENT_TREE`). [Set `accept` from state](../contract-grammar.md#records-and-lists) to change the filter between picks.
- Pickers that a package opens, such as the photo picker
- Web views and video
- The share sheet, and the app that `showFile` opens
- Haptic feedback for gestures and the `haptic` command, predictive back, dynamic color and scroll physics

Use `webkitdirectory=true` to import a folder. Try creating a folder called `Album` inside Downloads, then put pictures in it and in a subfolder. Choose `Album` in the system picker. This example lists the first 100 matching paths, such as `Album/2026/a.jpg`.

```contract
component Album:
  state status = "Choose an album"
  action picked(files: Picked[]):
    status = files.length == 0 ? "No pictures" : files.slice(0, 100).map(f => f.relativePath).join(", ")
  action failed(message: string):
    status = message
  view:
    column:
      input type="file" webkitdirectory=true accept="image/*" change=picked error=failed aria-label="Choose album"
      text status
```

If a cloud provider is still loading the folder, the picker sends `copy-failed` to `error` without importing a partial list. Wait for the folder to finish loading in the provider’s app and choose it again.

The app gets copies and keeps no permission to reopen the folder. To edit a document in place, save one or keep access to a folder, [install the documents module](../../../@main/modules/AUTHORING.md#edit-documents-in-place-on-android).

A [run-time dial](../forma.md#let-a-person-change-a-dial) recolours the canvas, text fields and an open sheet. To change the colour behind the system bars too, set `viewport-fit="cover"` and give the root a background that follows the dial. With the default `auto`, that area keeps the system colour. Android's own colours stay in alerts, in the menus and pickers of the list above, and in the handles and highlight of a text selection.

The canvas draws switches, checkboxes, sliders, progress bars and spinners in the accent colour. The arrow, Page Up, Page Down, Home and End keys move the slider that was touched last. `exact check android` refuses the inputs that Android cannot draw. For `input type="radio"`, use a `select` or a `radiogroup` of buttons. For a month, a week or a colour, use a `select` or a text field. Which controls Android draws next is decided by measurement on phones.

### Popovers and menus

Android opens a popover in its own window and leaves the page undimmed. With a [`position-area`](../contract-grammar.md#popover-position-area) the popover opens at its button, and with a [`position-anchor`](../interactions.md#popovers) beside the box you name. It follows either as the page scrolls. Without them a panel is in the middle of the screen, and a `role="menu"` opens [below its button](../interactions.md#dialogs-menus-and-sheets). A tap outside reaches the control under your finger. For `popover="auto"` and `popover="hint"`, that tap or Back also requests dismissal. Android receives the outside touch as soon as your finger goes down. A button that targets the open popover runs its own command on release.

A `manual` popover stays open on an outside tap or Back. Give it a button with `popovertarget` and `popovertargetaction="hide"`. An explicit `closedby` overrides these defaults. Use `any` for both ways to dismiss, `closerequest` for Back alone or `none` for neither.

If a `dialog` has a `popover` attribute, `showModal()` and `command="show-modal"` still open it as a modal dialog. The page dims and receives no touches until the dialog closes.

A dialog closes the way it opened, as in a browser. Opened as a popover, it stays open on `close(id)`, `command="close"` and `command="request-close"`, and its `cancel` and `close` actions do not run. Hide it with `popovertargetaction="hide"` or `command="hide-popover"`. Those two do nothing to a dialog that `showModal()` or `command="show-modal"` opened.

Give a `role="menu"` popover an `aria-label`. Android exposes the menu as a list with that name, as it does for a native popup menu. A `role="alertdialog"` popover uses a modal native alert. Its default allows Back only.

## Known limits

A native view, such as a module's widget or a map, erases text, images and borders that come before it and lie inside its box, even where the view is transparent. `exact check android` accepts this. Put the native view first and give what goes above it `position="relative"`. For a transparent view that belongs above the whole page, such as confetti, [draw it above the canvas](../../../@main/modules/AUTHORING.md#cover-the-page-with-a-transparent-android-view).

An APK holds bundled videos of up to 10 MiB each and 32 MiB together. `exact check android` names one that exceeds this. The limits do not apply to files that `assets` in `app.json` lists. Play a longer video from a web address. A bundled sound for `audio` can be any size.

A video plays on under an opaque box, so you can show the box until `playing`. A paused video under the box has no player: it sends `durationchange` when the box goes or the video plays.

`exact check android` refuses these, which other platforms accept:

- A `transition` that animates `opacity` on a box with a `gesture`. Put the `opacity` and its `transition` on a `view` around that box or inside it. The box itself can animate `translate`, `scale` and, where the rotation rules below allow it, `rotate`.
- A `transition` that gives `visibility` a duration or a delay, also through `all`, in any of these cases: the box does not set its own `visibility`, that `visibility` can be `"unset"`, the easing for `visibility` is not `linear`, `ease`, `ease-in`, `ease-out` or `ease-in-out`, or the box has an `id` and a `motion(..., then=...)` waits for that `id` or for a computed name. iOS and macOS refuse these cases too. To [hide a panel after it has closed](../motion.md#hide-a-panel-after-it-has-closed), choose between `"visible"` and `"hidden"` on the same box. For an immediate change, append `visibility 0s` to the list.
- A `transition` list that animates `opacity`, `rotate`, `scale`, `transform`, `translate` or `visibility` and also has a property or easing that Android does not play, such as `color`, `steps()`, `step-start`, `step-end` or `linear()`. See [Transitions](../motion.md#animate-a-change-with-transition).
- `transform-origin` on a box with a `gesture`. On other boxes, use it for `scale` alone unless the box has a [`transform` list](../motion.md#play-a-sequence-with-keyframes) at rest or in every choice of `animation`. With such a list, you can also use `translate`, `rotate` or `-exact-layout-transition`. Exact keeps `transform="skewX(10deg)"` as a list, but treats `transform="rotate(10deg)"` on its own as `rotate`.
- A `rotate` that turns outside the display plane, or turns a text field, a control such as a `select`, or a scroller, also inside the box, or turns a `text` with styled parts such as a `strong`. On other boxes, texts, images and buttons, use a number of degrees such as `rotate=(distance * 5)` or choose between literal angles with `rotate=(picked ? "90deg" : "0deg")`.
- `-exact-layout-transition` on a `scroll`, a box with `overflow="auto"` or `"scroll"`, a field, a video, a native view or a `button` with children. Put it on a `view` around the element. A `dialog` or a popover cannot play one either.
- `copyText` unless clipboard write access is granted in `app.json`.
- `user-select="text"` inside a `button`. Put selectable text outside the button. A paragraph with a run hidden from TalkBack offers TalkBack no selection.
- An SVG shape with a computed `transition`, a `transition` of another value than `stroke-dashoffset`, or a spring, `steps()`, `step-start`, `step-end` or `linear()` easing. A new outline, color or dash list shows at once. Bind a changing `stroke-width`, `stroke-opacity`, `stroke-dasharray` or `stroke-dashoffset` on each shape, not on its `g`.

An app whose TypeScript [shares state across calls](../typescript.md#keep-a-client-on-android) with `dataActor` needs a build from a clone of the Exact repository. Release APKs can open secure WebSockets and encrypt secrets with a key from Android Keystore. Every socket grant of the actor must permit secure WebSockets only. `net.websocket wss:` is one that does. The release was run on an Android 10 emulator and not yet on a phone.

For a static drawing, put the SVG file under `assets/` and give its path to `image`. With `assets/home.svg` and `assets/work.svg`, this app shows both badges.

```contract
component App:
  view:
    row:
      Badge(label="Home")
      Badge(label="Work", icon="assets/work.svg")

component Badge(label: string, icon: string = "assets/home.svg"):
  view:
    image icon alt=label width=48 height=48
```

The build draws each picture once and puts a PNG in the APK. You can move `Badge` to another Contract file and import it. Paths still start at the app directory. If a file is missing, `exact check android` points to the argument or default that names it. Write each complete path so the build can find it. For a drawing that changes with data, use an inline `svg`.

To release on Google Play, follow [Export a mobile package](../../../@main/toolchain/guides/store.md#export-for-play).
