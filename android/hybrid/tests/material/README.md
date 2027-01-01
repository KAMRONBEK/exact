# Android platform controls

The Material controls in `android/hybrid/app/src/material/controls` replace
`ExactControlsStub.kt` in a host that selects them. This Gradle project compiles
them with the canvas host and runs their tests on APIs 29, 36 and 37. It needs
JDK 21, Gradle 9.6 or newer and the Android 36 SDK in `ANDROID_HOME`. Run from
the repository root:

```sh
gradle -p android/hybrid/tests/material \
    --project-cache-dir "$PWD/target/android/gradle" testDebugUnitTest
```

Run the command again with `-PplainHost` after changing field composition, dark mode or what the
picture store keeps. That build links the stubs for `maxlength`, colour schemes and pictures that
size their boxes. The code of the limit also ends compositions, so only this build shows that a
field ends them without it.

The hourly unit `android-hybrid-jvm` runs the first command, then the field, window and known-picture tests of the second.

To exercise keyboard recovery and the keys of listboxes and trees with the painted buttons that
ship, build the page of `ChoiceKeysTest` and a desktop library, then run with `-PpaintedFocus`:

```sh
cargo run -p contract -- build host/linux/tests/desktop/choices.contract \
    --target android -o target/android/choices.plan
RUSTFLAGS='--cfg exact_native --cfg exact_android_canvas --cfg exact_android_open_url --cfg exact_focus_groups --cfg exact_choice_keys' \
    cargo build -p exact-android --lib --target-dir target/jni
EXACT_ANDROID_JNI="$PWD/target/jni/debug/libexact_android.so" gradle -p android/hybrid/tests/material \
    --project-cache-dir "$PWD/target/android/gradle" testDebugUnitTest -PpaintedFocus
```

On macOS the library is `libexact_android.dylib`. This run uses the engine's rules on API 36.
The hourly unit builds that library and runs both button hosts.

On API 29, `WindowEdgesTest` changes the mode of a paused activity. Both hosts wait for the
scene in the new mode.

`MinContentTest`, `LineFontsTest`, `LanguageTest`, `OpticalSizesTest` and `SpacedLettersTest` measure
text here too, because they need Android's own line breaker, shaper and fonts.
`DocumentsTest` runs the installed `documents` module here, because it needs Android's own document contract
and URI grants.
`WindowEdgesTest` runs here on API 29 because the window's own decor decides which insets reach the page.

`build.sh` always uses the stub. A host that selects the controls also needs
these inputs:

- the `material-tabs` feature of `exact-android`, which marks the projected
  navigation bar. Without it, every tab list stays drawn;
- Material Components, with the version in `build.gradle`;
- `android:supportsRtl="true"` in the manifest to show tabs from right to left
  and switches that are on at the left. Without it, both stay drawn.
