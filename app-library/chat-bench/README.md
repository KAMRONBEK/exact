# Chat data timings

Start the release app and read the lines beginning with `PHONE` in the app log.
The Android tag is `ChatTiming`. Both builds use `dev.exact.appcode`. Install one
comparison at a time on a device. The app uses its own loopback server on port
18443 and needs no external service.

From the repository root, stage one platform beside the common files. The SDK
builds one companion language at a time.

```sh
out="$PWD/target/chat"
cd app-library/chat-bench
for host in ios android; do
  mkdir -p ".exact/$host"
  cp app.contract app.rs app.json Cargo.toml Cargo.lock "$host"/* ".exact/$host/"
done
(cd .exact/ios && exact build ios --sdk device --unsigned --release --out "$out/iphone")
(cd .exact/android && exact build android --abis arm64-v8a --release --out "$out/apk")
```

Sign the iPhone app with a development profile for this identifier before installing.
For a Simulator build use `--sdk simulator` and omit `--unsigned`.

## What each line measures

`ios/Platform.swift` and `android/Platform.kt` call the platform directly.
Only the entry files import Exact. The binding hands each program a
directory and displays their answers. Rust uses ordinary file reads on a worker,
then the secret, socket and HTTP services. Preparation writes both inputs and
starts the peer before either clock starts. The platform goes first, followed by
Rust, in the same process. File caches may be warm.

- **open** reads a 6,400,000-byte table of 100,000 fixed-width UTF-8 rows.
- **search** scans the body column and checks that one row starts with
  `cobalt-harbor`.
- **frame** starts at open and includes formatting the newest 50 rows, search
  and delivery to the same virtual list. It ends at the second display callback
  after the answer. This estimates presentation and excludes launch. The list
  empties between the two readings.
- **secret** writes and reads a sample value. The direct Android path creates
  an Android Keystore key. The service can reuse a key.
- **socket** includes the handshake and checking 10,000 numbered text frames.
  Swift uses URLSession. Kotlin reads this peer's fixed, unfragmented frames
  on a buffered Socket. It handles only this workload. The additional
  `rust-direct` reading uses tungstenite on a Rust worker and bypasses the host
  service. On Android, `connect_ms` is the part of the total spent opening
  the socket. Report the two Rust paths separately.
- **picture** uploads a 2500 by 2000 RGBA file and checks the server's receipt
  for 20,000,000 bytes. The upload takes a file, with no raster decoding.

Restart the process to repeat. Keep the raw readings and the host load. A line
with `ERROR`, a missing operation or a wrong count invalidates that comparison.
