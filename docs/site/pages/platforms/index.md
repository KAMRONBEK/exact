# Choose a platform

Start with `exact dev` on the web. You can keep the same app directory for other platforms. The terminal uses its own view in `terminal.contract`. Each guide lists the tools a platform needs, how to run the app while you work and how to build it.

| Platform | Build on | Run while you work | Status |
| --- | --- | --- | --- |
| [Web](../../../@main/web/AUTHORING.md) | Any computer | `exact dev web` | Most complete |
| [iOS](ios.md) | A Mac with Apple silicon and Xcode | `exact dev ios` | Most complete |
| Apple TV | A Mac with Apple silicon, Xcode and the Metal toolchain | `exact build tvos --sdk simulator` | One game with a Contract HUD |
| [macOS](macos.md) | A Mac with Apple silicon and Xcode | `exact dev macos` | Most complete |
| [Android](android.md) | macOS, Linux or Windows with the Android SDK (plain development APKs on Windows) | `exact dev android` on macOS or Linux with a CLI built from an Exact checkout or an installed toolchain with `android-builder`. Otherwise rebuild and reinstall | Ready to try |
| [Windows](windows.md) | Windows x64 or Arm | `exact dev windows` | Alpha. Refuses more than the others |
| [Terminal](terminal.md) | A Mac or Linux computer | `exact tui dev` | Ready to try |
| [Linux](linux.md) | Linux x86-64 with GTK 4 | `exact dev linux` | Alpha. Refuses more than the others |

`exact setup` checks the main build tools for the web, iOS, macOS, Linux, Windows and Android. It does not check the terminal.

## Check a platform without its tools

Run `exact check` for each platform you plan to ship. It catches unsupported features without a platform SDK or device. Apps with `app.ts` still need the [TypeScript tools](../start.md#typescript-tools) for the macOS, Linux and Windows checks.

Try the app on the target platform too. [Controls on each host](../controls.md) lists the controls that each platform draws and the ones it refuses. For example, Linux and Windows draw `input type="color"`, and Android refuses it.

```sh
exact check web
exact check ios
exact check macos
exact check android
exact check linux
exact check windows
exact check tvos
```

The terminal has no `exact check` host. `exact tui build` refuses styles a terminal cannot draw.

**Try a game on Apple TV.** In a source checkout, install the tvOS simulator runtime in Xcode. Boot an Apple TV simulator and set `TV` to its identifier from `xcrun simctl list devices booted`. From the checkout root, run the following commands with the checkout's `exact` on your path.

```sh
rustup target add aarch64-apple-tvos-sim
cd apps/chronobounce
exact check tvos
exact build tvos --sdk simulator
xcrun simctl install "$TV" .exact/build/tvos/Game.app
xcrun simctl launch "$TV" org.exact3.chronobounce
```

From Aim Left, press Right three times to focus Rewind. Press Select to add 50 points to the score. Menu returns to the Home Screen.

For your game, map one surface name to its Rust package in [worlds](../../../@main/contract/reference/APP-JSON.md). Use the same name in the root canvas, `exactSurface` and `postMessage`. The world fills the screen. The HUD lays out rows, columns, single-line text and system buttons inside the safe area. UIKit supplies their appearance and directional focus. Use buttons for choices in place of text fields.

## Not there yet

- **Apple TV distribution.** The simulator build produces no device archive, layered icon or Top Shelf image. For Apple Watch, [put a watch app](../../../@main/contract/reference/APP-JSON.md#an-apple-watch-app) in your iPhone app.
- **Games on Windows.** `exact check windows` refuses a `canvas` that shows a game listed under `worlds` in `app.json`. Build an app with a game for another platform. Windows shows a `canvas` that your own Rust draws, listed under [`surfaces`](../../../@main/contract/reference/APP-JSON.md#packages-and-modules) in `app.json`, and refuses any other. `exactSurface()` needs such a canvas in the app. On Windows, such a canvas also works in an app with [`"renderer": "uniform"`](../../../@main/contract/reference/APP-JSON.md#draw-the-app-with-exacts-renderer). [What Windows shows](windows.md#what-windows-shows) lists the other canvas limits.
- **A month or a week on iOS.** `exact check ios` refuses `input type="month"` and `input type="week"`. Use a `select` or a text field.
- **Some controls on Android.** `exact check android` refuses radio buttons, steppers, and inputs for a month, a week or a colour. [What Android shows](android.md#what-android-shows) names another control for most of them.
- **A signed Windows app or an installer.** `exact build windows` writes a folder that runs where you put it. With `--release` it also writes a zip to share. Windows can warn people who download it, because the program is not signed.
