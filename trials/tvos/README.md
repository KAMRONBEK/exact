# Focus and Select on tvOS

This trial (LLP 1172.015 E13) runs a standalone scorekeeper or a game with a live score. It uses the Contract compiler, Apple session, generated scene records and Apple snapshot. UIKit owns directional focus, native button actions and the root Menu gesture. The session runs off the main thread and receives the acknowledgement after the display transaction completes.

The experiment covers one fixed viewport, single-line text and system buttons. It leaves device distribution, accessibility qualification, resizing, navigation and general app admission open. To package a game directly, follow the [Apple TV simulator instructions](../../docs/site/pages/platforms/index.md).

## Compile the scorekeeper

From the repository root on an Apple silicon Mac, use the pinned Rust toolchain, Xcode and Python 3. In one shell, compile the score plan. Keep the same shell for the following commands.

```sh
set -eu
export CARGO_TARGET_DIR="$PWD/target"
trial=trials/tvos
host=apple/tvos
mkdir -p target
scene_dir() {
  python3 -c '
import json, sys
rows = map(json.loads, sys.stdin)
out, = [r["out_dir"] for r in rows if r["reason"] == "build-script-executed"
        and "#exact-scene@" in r["package_id"]]
print(out)' < target/score-build.jsonl
}
cargo build --locked -p contract --bin contract
target/debug/contract build "$trial/app.contract" --target tvos -o target/score.plan
```

## Replay the session on the Mac

```sh
cargo rustc --locked -p exact-apple-session --lib --crate-type staticlib \
  --message-format=json-render-diagnostics > target/score-build.jsonl
scene=$(scene_dir)
mkdir -p target/score-mac
cp "$scene/Scene-native.h" target/score-mac/Scene.h
cat "$scene/Scene-native.swift" apple/swift/SnapAreas.swift > target/score-mac/Scene.swift
swiftc -parse-as-library -I target/score-mac -import-objc-header apple/include/Session.h \
  target/score-mac/Scene.swift apple/scene/SceneReads.swift apple/swift/Snapshot.swift "$host/Remote.swift" \
  "$trial/tests/Play.swift" target/debug/libexact_apple_session.a -o target/play-score
target/play-score target/score.plan
```

## Put the score over ChronoBounce

Use an Apple silicon Mac with the Xcode Metal toolchain, XcodeGen and a tvOS simulator runtime. Boot an Apple TV simulator at 1080p and set `TV` to its identifier. Run the compile steps above first to define `scene_dir` and build the Contract compiler.

The game uses the same Metal view and scene lifecycle as iOS. In [game.contract](game.contract), the HUD reads `exactSurface("world")`. Press Right to focus Rewind, then Select to send `postMessage("rewind", "world")`. ChronoBounce adds 50 points and publishes the score. Reset clears it. The host draws the game edge to edge and lays out the HUD inside the safe area.

This simulator example has no motion or haptic output, device archive, layered icon or Top Shelf image.

```sh
triple=aarch64-apple-tvos-sim
rustup target add "$triple"
target/debug/contract build "$trial/game.contract" --target tvos -o target/game.plan
RUSTFLAGS="--cfg exact_apple_world --cfg exact_core_product --cfg exact_core_dynamic" cargo rustc --locked -p exact-apple-session --lib --crate-type staticlib --target "$triple" \
  --message-format=json-render-diagnostics > target/score-build.jsonl
cargo run --locked -p exact-apple-tool --example tvos
scene=$(scene_dir)
cp "$scene/Scene.h" "$scene/Scene.swift" "$trial/project.yml" target/tvos/
cp target/game.plan target/tvos/score.plan
xcodegen generate --spec target/tvos/project.yml
xcodebuild -project target/tvos/Score.xcodeproj -scheme Score -destination "id=$TV" \
  -derivedDataPath target/tvos/build build
xcrun simctl install "$TV" target/tvos/build/Build/Products/Debug-appletvsimulator/Score.app
xcrun simctl launch "$TV" org.exact.trial.score
```

To run the UI test, repeat the `xcodebuild` command with `test` in place of the final `build`. The test reads the drawable size and frame counter from the mounted view. It presses Right and Select, checks the score, leaves with Menu and returns to the same game.

## Launch just the scorekeeper on a simulator

Install a tvOS runtime in Xcode. Boot an Apple TV simulator and set `TV` to its identifier from `xcrun simctl list devices booted`. Continue in the same shell.

```sh
triple=aarch64-apple-tvos-sim
rustup target add "$triple"
cargo rustc --locked -p exact-apple-session --lib --crate-type staticlib --target "$triple" \
  --message-format=json-render-diagnostics > target/score-build.jsonl
scene=$(scene_dir)
app=target/Score.app
mkdir -p "$app"
cp "$host/Info.plist" target/score.plan "$app/"
sdk=$(xcrun --sdk appletvsimulator --show-sdk-path)
xcrun --sdk appletvsimulator swiftc -parse-as-library \
  -target arm64-apple-tvos18.0-simulator -sdk "$sdk" -I "$scene" \
  -import-objc-header apple/include/Session.h "$scene/Scene.swift" \
  apple/scene/SceneReads.swift apple/swift/Snapshot.swift "$host/Remote.swift" "$host/Television.swift" \
  "target/$triple/debug/libexact_apple_session.a" -framework Security \
  -Xlinker -dead_strip -o "$app/Score"
codesign --force --sign - "$app"
xcrun simctl install "$TV" "$app"
xcrun simctl launch "$TV" org.exact.trial.score
```

Start at Home. Press Down and confirm disabled Reset is skipped. Press Right and Select twice. Away stays focused as the score reaches 0–2. Press Down and Select. The score returns to 0–0 and focus leaves Reset. Menu exits to the system.
