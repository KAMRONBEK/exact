# Android JVM tests

## App class loader and layout pans

Run these commands from the repository root on macOS with a JDK 17 or newer, Kotlin and Android SDK platform 36. Set `JAVA_HOME` and `ANDROID_HOME` to the JDK and SDK directories.

```sh
RUSTFLAGS='--cfg exact_app_library --cfg exact_app_http --cfg exact_android_open_url --cfg exact_app_code_dev' cargo build -p exact-android --lib --target-dir target
EXACT_ANDROID_JNI="$PWD/target/debug/libexact_android.dylib" cargo test -p exact-android --test jvm_regressions -- --ignored --nocapture --exact app_library::exact_platform_finds_app_class_from_library_native_thread
cargo test -p exact-android --test jvm_regressions pan::
cargo test -p exact-android --test jvm_regressions -- --ignored --nocapture --exact android_hybrid_kotlin_compiles_full_and_stub_and_passes_jvm_regressions
```

The native thread must find `AppOnlySecret` through the app class loader. Keep its classes off the system class path. The Rust pan tests check which code the build selects and which event numbers it sends. The full Kotlin test checks which node receives each movement, release and cancellation.

## Image cache after a scroll

The full Kotlin command above runs `ImageRoomTest`. Its page has 20 pictures and room for eight decoded images. With four pictures per screen, the cache starts with pictures 1 through 8. After a jump to the last picture it must hold 13 through 20 without another download.

When debugging a partial set, check which requests are still in flight. A batch reports the pictures that just arrived. Other decoders may still be working. The test drains the batches and waits for the requests to finish before checking the cache.

## Socket tests

Run the compiled app code and declared stream tests from the repository root with JDK 17 or newer, Kotlin and the Android SDK installed.

```sh
cargo test -p exact-android --test jvm_regressions -- --ignored --nocapture --exact \
  library_http::library_http_repair_tests_verify_step5b_repairs \
  event_streams::a_stream_reaches_the_engine_in_order_and_each_seed_is_refused
```

The compiled app test opens ten WebSockets at a time on loopback. Each wave waits for all ten upgrades and open events. After 30 waves, a further socket has to work while all 300 remain open. Each end checks the socket ID in the text and the close reason. A burst of 301 connects can overflow the operating system's listen queue before the test server accepts them, even when it asks for a larger backlog.

The HTTP test cancels each of 20 redirects from its response callback and waits for the final chunk of each replacement request. The declared stream test stalls a peer after it receives the upgrade request or the start of the TLS handshake. This keeps TLS initialization time out of the wait for the idle event.

## Repeat the two compiled app checks on an emulator

Set `ANDROID_SERIAL` to the serial of a disposable emulator. Set `ANDROID_HOME` to the SDK with platform 36 and build tools 36.0.0, and `KOTLINC` to the Kotlin compiler in its distribution. Run these commands in Bash from the repository root.

```bash
set -e
host=android/hybrid/app/src/main/java/exact/android/appcode
stdlib="$(dirname "$KOTLINC")/../lib/kotlin-stdlib.jar"
platform="$ANDROID_HOME/platforms/android-36/android.jar"
out=$(mktemp -d)
"$KOTLINC" -J-Xmx1G -jvm-target 17 -no-stdlib -no-reflect -cp "$stdlib:$platform" \
  "$host"/Library{Http,HttpUrlPool,HttpEngine,TransferService,Sockets,SocketsCodec}.kt \
  android/hybrid/tests/jvm/LibraryHttp{Test,RepairTest}.kt -d "$out/tests.jar"
"$ANDROID_HOME/build-tools/36.0.0/d8" --min-api 29 --lib "$platform" \
  --output "$out/sockets.jar" "$out/tests.jar" "$stdlib"
adb="$ANDROID_HOME/platform-tools/adb"
jar=/data/local/tmp/exact-sockets.jar
"$adb" -s "$ANDROID_SERIAL" push "$out/sockets.jar" "$jar"
"$adb" -s "$ANDROID_SERIAL" shell "chmod 444 $jar && dalvikvm -cp $jar \
  exact.android.LibraryHttpRepairTest item22_300_open_ws_sockets_plus_one \
  audit_http_worker_interrupt_not_poisoned"
```

A successful run reports 301 WebSockets opened, echoed and closed on both ends, followed by a pass for each check. The same two check names work after `java -cp "$out/tests.jar:$stdlib:$platform" exact.android.LibraryHttpRepairTest` on the JVM.
