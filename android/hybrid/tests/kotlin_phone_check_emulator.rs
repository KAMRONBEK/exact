//! Builds a standalone release Android APK (`dev.exact.appcode`) written in Kotlin (`app.kt`)
//! with direct functions (`Table`/record/`Unit`/`String`/`DirectError`) called from `app.ts`, a
//! real Maven AAR package (`okhttp:5.5.1`) plus `kotlinx.coroutines`, Android system frameworks
//! (`android.os.Build`, `android.util.Base64`, `androidContext()`), concurrent HTTP, 4,096-row
//! `List<T>` tables, Step 5a services (`timers`, `life`, `secrets` + hardware keys, `files` +
//! `blocking` + `watch`, `background`), Step 5b networking (`http_stream`, `http_upload`,
//! `http_transfer`, `websocket`, `tcp_udp`), and Step 5c services (`packages`, `platform`,
//! `streams`, `refresh`). Leaves the verified release APK in `target/phone-check/android/` and
//! verifies all 20 `PHONE <check> OK:` lines on a freshly created and deleted arm64-v8a Android
//! emulator.

#[path = "../../../tools/browser/cargo.rs"]
mod cargo;

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("canonical repo root")
}

fn sdk_root() -> PathBuf {
    for var in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
        if let Ok(val) = std::env::var(var) {
            let p = PathBuf::from(val);
            if p.is_dir() {
                return p;
            }
        }
    }
    PathBuf::from(std::env::var_os("HOME").expect("HOME")).join("Library/Android/sdk")
}

fn adb_bin() -> PathBuf {
    let bin = sdk_root().join("platform-tools/adb");
    if bin.is_file() {
        bin
    } else {
        PathBuf::from("adb")
    }
}

fn adb(serial: &str, args: &[&str]) -> (bool, String, String) {
    let out = Command::new(adb_bin())
        .arg("-s")
        .arg(serial)
        .args(args)
        .output()
        .expect("invoke adb");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn pick_free_emulator_port() -> u16 {
    let out = Command::new(adb_bin())
        .arg("devices")
        .output()
        .expect("adb devices");
    let text = String::from_utf8_lossy(&out.stdout);
    let mut port = 5574u16;
    while port <= 5598 {
        if !text.contains(&format!("emulator-{port}")) {
            return port;
        }
        port += 2;
    }
    panic!("no free Android emulator port in 5574..=5598:\n{text}");
}

struct OwnedEmulator {
    name: String,
    serial: String,
    avd_ini: PathBuf,
    avd_dir: PathBuf,
    child: Option<Child>,
}

impl OwnedEmulator {
    fn boot_fresh() -> Self {
        let sdk = sdk_root();
        let emu_bin = sdk.join("emulator/emulator");
        assert!(emu_bin.is_file(), "missing {}", emu_bin.display());
        let sys_rel = "system-images/android-36.1/google_apis_playstore/arm64-v8a/";
        assert!(
            sdk.join(sys_rel).is_dir(),
            "missing {}",
            sdk.join(sys_rel).display()
        );

        let home = PathBuf::from(std::env::var_os("HOME").expect("HOME"));
        let avd_root = home.join(".android/avd");
        fs::create_dir_all(&avd_root).unwrap();
        let name = format!("exact_kt_phone_{}", std::process::id());
        let avd_ini = avd_root.join(format!("{name}.ini"));
        let avd_dir = avd_root.join(format!("{name}.avd"));
        fs::create_dir_all(&avd_dir).unwrap();

        fs::write(
            &avd_ini,
            format!(
                "avd.ini.encoding=UTF-8\npath={}\npath.rel=avd/{name}.avd\ntarget=android-36.1\n",
                avd_dir.display()
            ),
        )
        .unwrap();
        fs::write(
            avd_dir.join("config.ini"),
            format!(
                "AvdId={name}\n\
                 PlayStore.enabled=true\n\
                 abi.type=arm64-v8a\n\
                 avd.ini.displayname={name}\n\
                 avd.ini.encoding=UTF-8\n\
                 disk.dataPartition.size=2G\n\
                 fastboot.forceColdBoot=yes\n\
                 fastboot.forceFastBoot=no\n\
                 hw.accelerometer=yes\n\
                 hw.arc=false\n\
                 hw.audioInput=no\n\
                 hw.battery=yes\n\
                 hw.camera.back=emulated\n\
                 hw.camera.front=emulated\n\
                 hw.cpu.arch=arm64\n\
                 hw.cpu.ncore=2\n\
                 hw.dPad=no\n\
                 hw.device.manufacturer=Generic\n\
                 hw.device.name=medium_phone\n\
                 hw.gps=yes\n\
                 hw.gpu.enabled=yes\n\
                 hw.gpu.mode=swiftshader_indirect\n\
                 hw.initialOrientation=portrait\n\
                 hw.keyboard=yes\n\
                 hw.lcd.density=420\n\
                 hw.lcd.height=2400\n\
                 hw.lcd.width=1080\n\
                 hw.mainKeys=no\n\
                 hw.ramSize=2048\n\
                 hw.sdCard=yes\n\
                 hw.trackBall=no\n\
                 image.sysdir.1={sys_rel}\n\
                 sdcard.size=256M\n\
                 showDeviceFrame=no\n\
                 tag.display=Google Play\n\
                 tag.id=google_apis_playstore\n\
                 target=android-36.1\n\
                 vm.heapSize=336\n"
            ),
        )
        .unwrap();

        let port = pick_free_emulator_port();
        let serial = format!("emulator-{port}");
        let child = Command::new(&emu_bin)
            .args([
                "-avd",
                &name,
                "-port",
                &port.to_string(),
                "-no-window",
                "-no-audio",
                "-no-boot-anim",
                "-no-snapshot",
                "-no-snapshot-save",
                "-gpu",
                "swiftshader_indirect",
            ])
            .env("ANDROID_HOME", &sdk)
            .env("ANDROID_SDK_ROOT", &sdk)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn Android emulator");

        let mut owned = Self {
            name,
            serial,
            avd_ini,
            avd_dir,
            child: Some(child),
        };
        owned.wait_boot(Duration::from_secs(240));
        owned
    }

    fn wait_boot(&mut self, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if let Some(child) = self.child.as_mut() {
                if let Ok(Some(status)) = child.try_wait() {
                    panic!("emulator {} exited prematurely with {status}", self.name);
                }
            }
            let (ok, out, _) = adb(&self.serial, &["shell", "getprop", "sys.boot_completed"]);
            if ok && out.trim() == "1" {
                let (pm_ok, pm_out, _) = adb(&self.serial, &["shell", "pm", "path", "android"]);
                if pm_ok && pm_out.contains("package:") {
                    let _ = adb(
                        &self.serial,
                        &["shell", "input", "keyevent", "KEYCODE_WAKEUP"],
                    );
                    let _ = adb(&self.serial, &["shell", "wm", "dismiss-keyguard"]);
                    return;
                }
            }
            thread::sleep(Duration::from_secs(1));
        }
        panic!("timed out waiting for {} ({})", self.name, self.serial);
    }
}

impl Drop for OwnedEmulator {
    fn drop(&mut self) {
        let _ = adb(&self.serial, &["emu", "kill"]);
        if let Some(mut child) = self.child.take() {
            let deadline = Instant::now() + Duration::from_secs(15);
            while Instant::now() < deadline {
                if child.try_wait().ok().flatten().is_some() {
                    break;
                }
                thread::sleep(Duration::from_millis(200));
            }
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = fs::remove_file(&self.avd_ini);
        let _ = fs::remove_dir_all(&self.avd_dir);
    }
}

fn find_cached_gradle_bin() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let dists = home.join(".gradle/wrapper/dists");
    let entries = fs::read_dir(&dists).ok()?;
    for e in entries.flatten() {
        for hash in fs::read_dir(e.path()).into_iter().flatten().flatten() {
            for inner in fs::read_dir(hash.path()).into_iter().flatten().flatten() {
                let bin = inner.path().join("bin");
                if bin.join("gradle").is_file() {
                    return Some(bin);
                }
            }
        }
    }
    None
}

const CONTRACT: &str = r#"type Order = {
  price: number,
  quantity: number,
  active: bool,
  name: string,
}

type DirectSummary = {
  amount: number,
  count: number,
}

type Price = {
  amount: number,
  currency: string,
}

type ProbeLine = {
  id: string,
  line: string,
}

component App:
  state streamIds: string[] = ["a", "bb"]
  resource directCheck = checkDirect(50) as shape string else empty()
  resource auto = runAuto(directCheck) as shape ProbeLine[] else empty()
  resource livePrice = streamPrice() as shape Price
  resource liveTicks = streamTicks() as shape number
  resource liveRows = streamRows() as shape Order[] else empty()
  resource liveBytes = streamBytes() as shape string else empty()
  resource liveCounts = streamCount(id) for id in streamIds as shape number
  resource liveSilent = streamSilent() as shape number
  resource streamsCheck = checkStreams(`${livePrice.amount}:${livePrice.currency}|${liveTicks}|${liveRows.length}|${liveBytes}|${liveCounts.join(",")}|${failed(liveSilent)}`) as shape string else empty()
  resource refreshVal = readRefresh() as shape string else empty()
  resource done = reportAllDone(auto.length, streamsCheck, refreshVal) as shape string else empty()
  mutation bgRefreshOut as shape string
  mutation bgProcessOut as shape string
  action runBgRefresh:
    send bgRefreshOut = bgRefresh()
  action runBgProcess:
    send bgProcessOut = bgProcess()
  view:
    scroll width="100%" height="100%":
      column gap=8 padding=16:
        text "Exact Kotlin App Code Phone Check"
        text done
        for row in auto key=row.id:
          text row.line
"#;

const APP_TS: &str = r#"import { summarizeDirect, pingDirect, greetDirect, checkDirectErr } from "exact:app";
import { table } from "exact:table";

export function checkDirect(least: number): string {
  const orders = table.Order([
    { price: 20, quantity: 3, active: true, name: "cheap" },
    { price: 55, quantity: 2, active: true, name: "alpha" },
    { price: 80, quantity: 1, active: false, name: "off" },
    { price: 60, quantity: 3, active: true, name: "beta" },
  ]);
  const out = summarizeDirect(orders, least);
  const voidVal = pingDirect(3);
  const g1 = greetDirect("héllo");
  const g2 = greetDirect("");
  let caught = false;
  try {
    checkDirectErr(-1);
  } catch {
    caught = true;
  }
  if (
    out.amount !== 290 ||
    out.count !== 2 ||
    voidVal !== undefined ||
    g1 !== "hi:héllo" ||
    g2 !== "" ||
    !caught
  ) {
    return `WRONG: amount=${out.amount} count=${out.count} void=${typeof voidVal} g1=${g1} g2len=${g2.length} caught=${caught}`;
  }
  return `amount=${out.amount} count=${out.count} void=ok greet=${g1} err=${caught}`;
}
"#;

const APP_JSON: &str = r#"{
  "name": "PhoneCheckKotlin",
  "app": {
    "id": "dev.exact.appcode",
    "name": "PhoneCheckKotlin"
  },
  "host": {
    "android": { "minSdkVersion": 29 }
  },
  "packages": ["@exact/device"],
  "permissions": {
    "android.permission.ACCESS_NETWORK_STATE": "Read network connectivity state for device package checks."
  },
  "grants": [
    "net.fetch http://127.0.0.1:18421",
    "net.websocket ws://127.0.0.1:18424",
    "secret.keep phone_secret",
    "secret.keep enclave_key",
    "secret.keep peer_key",
    "background.sync"
  ],
  "background_tasks": [
    { "id": "refresh", "kind": "refresh", "handler": "bgRefresh" },
    { "id": "process", "kind": "processing", "handler": "bgProcess" }
  ],
  "code": {
    "kotlin": {
      "dependencies": [
        "com.squareup.okhttp3:okhttp:5.5.1"
      ],
      "manifestPlaceholders": {
        "phoneCheckKey": { "env": "EXACT_PHONE_CHECK_KT_KEY" }
      }
    }
  }
}"#;

const APP_KT: &str = r#"import android.content.Context
import android.os.Build
import android.os.Looper
import android.util.Base64
import android.util.Log
import exact.app.*
import exact.packages.Device
import exact.types.*
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.InputStream
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.ServerSocket
import java.net.Socket as JvmSocket
import java.security.MessageDigest
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.OkHttpClient
import kotlin.time.Duration.Companion.milliseconds

fun summarizeDirect(orders: Rows<Order>, least: Double): DirectSummary {
    var amount = 0.0
    var count = 0.0
    for (row in orders) {
        if (row.active && row.price >= least) {
            amount += row.price * row.quantity
            count += 1.0
        }
    }
    return DirectSummary(amount = amount, count = count)
}

fun pingDirect(n: Double) {}

fun greetDirect(name: String): String = if (name.isEmpty()) "" else "hi:$name"

fun checkDirectErr(x: Double) {
    if (x < 0.0) throw DirectError(7)
}

private fun emit(line: String) {
    Log.i("EXACT_PHONE", line)
}

private fun record(name: String, detail: String, ok: Boolean): ProbeLine {
    val line = if (ok) "PHONE $name OK: $detail" else "PHONE $name WRONG: $detail"
    emit(line)
    return ProbeLine(id = name, line = line)
}

private data class ParsedHttp(val path: String, val headers: Map<String, String>, val body: ByteArray)

private fun readExactBytes(inp: InputStream, count: Int): ByteArray? {
    val buf = ByteArray(count)
    var off = 0
    while (off < count) {
        val n = inp.read(buf, off, count - off)
        if (n <= 0) return null
        off += n
    }
    return buf
}

private fun readLineCrlf(inp: InputStream): String? {
    val out = ByteArrayOutputStream()
    var prev = -1
    while (true) {
        val b = inp.read()
        if (b < 0) return if (out.size() == 0) null else out.toString("UTF-8")
        if (prev == '\r'.code && b == '\n'.code) {
            val bytes = out.toByteArray()
            return String(bytes, 0, bytes.size - 1, Charsets.UTF_8)
        }
        out.write(b)
        prev = b
    }
}

private fun readHttpRequest(inp: InputStream): ParsedHttp? {
    val first = readLineCrlf(inp) ?: return null
    val parts = first.split(' ')
    val path = if (parts.size >= 2) parts[1] else "/"
    val headers = HashMap<String, String>()
    while (true) {
        val line = readLineCrlf(inp) ?: break
        if (line.isEmpty()) break
        val idx = line.indexOf(':')
        if (idx > 0) {
            headers[line.substring(0, idx).trim().lowercase()] = line.substring(idx + 1).trim()
        }
    }
    val te = headers["transfer-encoding"]?.lowercase() ?: ""
    val body: ByteArray = if (te.contains("chunked")) {
        val decoded = ByteArrayOutputStream()
        while (true) {
            val szLine = readLineCrlf(inp) ?: break
            val sz = szLine.substringBefore(';').trim().toIntOrNull(16) ?: 0
            if (sz == 0) {
                readLineCrlf(inp)
                break
            }
            val chunk = readExactBytes(inp, sz) ?: break
            decoded.write(chunk)
            readLineCrlf(inp)
        }
        decoded.toByteArray()
    } else {
        val cl = headers["content-length"]?.toIntOrNull() ?: 0
        if (cl > 0) readExactBytes(inp, cl) ?: ByteArray(0) else ByteArray(0)
    }
    return ParsedHttp(path, headers, body)
}

private fun startLoopbackHttpServer(port: Int): ServerSocket {
    val server = ServerSocket()
    server.reuseAddress = true
    server.bind(InetSocketAddress(InetAddress.getByName("127.0.0.1"), port), 64)
    val t = Thread {
        try {
            while (!server.isClosed) {
                val sock = server.accept()
                val worker = Thread {
                    try {
                        val req = readHttpRequest(sock.getInputStream()) ?: return@Thread
                        val out = sock.getOutputStream()
                        when {
                            req.path.startsWith("/k/") -> {
                                Thread.sleep(10)
                                out.write("HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".toByteArray())
                            }
                            req.path == "/stream" -> {
                                out.write("HTTP/1.1 200 OK\r\nX-Mode: chunked\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n".toByteArray())
                                out.flush()
                                for (part in listOf("alpha-", "beta-", "gamma")) {
                                    val chunk = "${part.length.toString(16)}\r\n$part\r\n"
                                    out.write(chunk.toByteArray())
                                    out.flush()
                                    Thread.sleep(5)
                                }
                                out.write("0\r\n\r\n".toByteArray())
                            }
                            req.path == "/stream-up" -> {
                                val text = "stream-ok:${req.body.decodeToString()}"
                                out.write("HTTP/1.1 201 Created\r\nContent-Length: ${text.toByteArray().size}\r\nConnection: close\r\n\r\n$text".toByteArray())
                            }
                            req.path == "/file-up" -> {
                                val text = "file-ok:${req.body.decodeToString()}"
                                out.write("HTTP/1.1 200 OK\r\nContent-Length: ${text.toByteArray().size}\r\nConnection: close\r\n\r\n$text".toByteArray())
                            }
                            req.path == "/range-up" -> {
                                val text = "range-ok:${req.body.decodeToString()}"
                                out.write("HTTP/1.1 200 OK\r\nContent-Length: ${text.toByteArray().size}\r\nConnection: close\r\n\r\n$text".toByteArray())
                            }
                            req.path == "/download" -> {
                                val text = "saved-payload"
                                out.write("HTTP/1.1 200 OK\r\nContent-Length: ${text.length}\r\nConnection: close\r\n\r\n$text".toByteArray())
                            }
                            req.path == "/archive.bin" -> {
                                val text = "archive-bytes-phone"
                                out.write("HTTP/1.1 200 OK\r\nContent-Length: ${text.length}\r\nConnection: close\r\n\r\n$text".toByteArray())
                            }
                            else -> {
                                out.write("HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".toByteArray())
                            }
                        }
                        out.flush()
                    } catch (_: Throwable) {
                    } finally {
                        try { sock.close() } catch (_: Throwable) {}
                    }
                }
                worker.isDaemon = true
                worker.start()
            }
        } catch (_: Throwable) {
        }
    }
    t.isDaemon = true
    t.start()
    return server
}

private fun startLoopbackWsServer(port: Int): ServerSocket {
    val server = ServerSocket()
    server.reuseAddress = true
    server.bind(InetSocketAddress(InetAddress.getByName("127.0.0.1"), port), 4)
    val t = Thread {
        try {
            server.use { srv ->
                srv.accept().use { sock ->
                    val inp = sock.getInputStream()
                    val out = sock.getOutputStream()
                    val req = readHttpRequest(inp) ?: return@use
                    val key = req.headers["sec-websocket-key"] ?: return@use
                    val sha = MessageDigest.getInstance("SHA-1")
                        .digest((key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").toByteArray())
                    val accept = Base64.encodeToString(sha, Base64.NO_WRAP)
                    out.write(
                        ("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n" +
                            "Sec-WebSocket-Accept: $accept\r\nSec-WebSocket-Protocol: chat.v1\r\n\r\n").toByteArray()
                    )
                    out.flush()
                    fun sendFrame(opcode: Int, payload: ByteArray) {
                        out.write(0x80 or opcode)
                        if (payload.size < 126) {
                            out.write(payload.size)
                        } else {
                            out.write(126)
                            out.write((payload.size ushr 8) and 0xff)
                            out.write(payload.size and 0xff)
                        }
                        out.write(payload)
                        out.flush()
                    }
                    fun readFrame(): Pair<Int, ByteArray>? {
                        val hdr = readExactBytes(inp, 2) ?: return null
                        val op = hdr[0].toInt() and 0x0f
                        val masked = (hdr[1].toInt() and 0x80) != 0
                        var len = hdr[1].toInt() and 0x7f
                        if (len == 126) {
                            val ext = readExactBytes(inp, 2) ?: return null
                            len = ((ext[0].toInt() and 0xff) shl 8) or (ext[1].toInt() and 0xff)
                        }
                        val mask = if (masked) (readExactBytes(inp, 4) ?: return null) else ByteArray(4)
                        val payload = if (len == 0) ByteArray(0) else (readExactBytes(inp, len) ?: return null)
                        if (masked) {
                            for (i in payload.indices) {
                                payload[i] = (payload[i].toInt() xor mask[i and 3].toInt()).toByte()
                            }
                        }
                        return Pair(op, payload)
                    }
                    sendFrame(0x1, "hi-1".toByteArray())
                    val m = readFrame()
                    if (m != null && m.first == 0x1) {
                        sendFrame(0x1, ("echo:" + m.second.decodeToString()).toByteArray())
                    }
                    val c = readFrame()
                    if (c != null && c.first == 0x8) {
                        sendFrame(0x8, c.second)
                    }
                }
            }
        } catch (_: Throwable) {
        }
    }
    t.isDaemon = true
    t.start()
    return server
}

class App {
    private var cached: Table<ProbeLine>? = null
    private var keptOrders: Table<Order>? = null
    private var priceFeed: Stream<Price>? = null
    private var httpServer: ServerSocket? = null
    private var refreshCount: Int = 1
    private var autoPassedCount: Int = 0
    private var reportedStreams = false
    private var reportedRefresh = false
    private var reportedAllDone = false

    suspend fun bgRefresh(): String {
        Files.Private.write("bg-log.txt", "refresh@${nowMs()}")
        return "bg-refresh-ok"
    }

    suspend fun bgProcess(): String {
        Files.Private.write("bg-log.txt", "process@${nowMs()}")
        return "bg-process-ok"
    }

    suspend fun streamPrice(out: Stream<Price>) {
        out.send(Price(amount = 10.0, currency = "USD"))
        sleepMs(5L)
        out.send(Price(amount = 30.0, currency = "USD"))
        priceFeed = out.keepOpen()
    }

    suspend fun streamTicks(out: EveryStream<Double>) {
        for (n in 1..5) {
            out.send(n.toDouble())
        }
        out.close()
    }

    suspend fun streamRows(out: Stream<Table<Order>>) {
        val b = TableBuilder(Order, 2)
        b.push(Order(price = 10.0, quantity = 1.0, active = true, name = "alpha"))
        b.push(Order(price = 20.0, quantity = 2.0, active = true, name = "beta"))
        out.send(b.finish())
        out.close()
    }

    suspend fun streamBytes(out: Stream<Bytes>) {
        out.send(Bytes("stream-bytes-ok"))
        out.close()
    }

    suspend fun streamCount(id: String, out: EveryStream<Double>) {
        for (n in 1..(id.length + 2)) {
            out.send(n.toDouble())
        }
    }

    suspend fun streamSilent(out: Stream<Double>) {}

    fun checkStreams(summary: String): String {
        if (summary == "30:USD|5|2|c3RyZWFtLWJ5dGVzLW9r|3,4|true") {
            if (!reportedStreams) {
                reportedStreams = true
                record("streams", summary, true)
            }
            return "ok"
        }
        return ""
    }

    fun readRefresh(): String {
        if (refreshCount >= 2 && !reportedRefresh) {
            reportedRefresh = true
            record("refresh", "count=$refreshCount", true)
        }
        return "count:$refreshCount"
    }

    fun reportAllDone(autoLen: Double, streamsStatus: String, refreshStatus: String): String {
        if (autoLen.toInt() == 18 && streamsStatus == "ok" && refreshStatus == "count:2") {
            if (!reportedAllDone) {
                reportedAllDone = true
                val totalPassed = autoPassedCount + 2
                emit("PHONE ALL_DONE OK: $totalPassed/20")
            }
            return "done"
        }
        return "running"
    }

    suspend fun runAuto(directCheck: String): Table<ProbeLine> {
        if (directCheck.isEmpty()) return Table.empty(ProbeLine)
        cached?.let { return it }

        if (httpServer == null) {
            httpServer = startLoopbackHttpServer(18421)
        }

        val lines = ArrayList<ProbeLine>(18)
        lines.add(probeTables())
        lines.add(probeConcurrent())
        lines.add(record("direct", directCheck, ok = !directCheck.startsWith("WRONG:")))
        lines.add(probePackage())
        lines.add(probeFramework())
        lines.add(probeTimers())
        lines.add(probeLife())
        lines.add(probeSecret())
        lines.add(probeEnclave())
        lines.add(probeFiles())
        lines.add(probeBackground())
        lines.add(probeHttpStream())
        lines.add(probeHttpUpload())
        lines.add(probeHttpTransfer())
        lines.add(probeWebSocket())
        lines.add(probeTcpUdp())
        lines.add(probePackages())
        lines.add(probePlatform())

        autoPassedCount = lines.count { it.line.contains(" OK: ") }

        // Trigger refresh from a background OS thread using Refresher.
        refreshCount = 2
        val handle = refresher()
        val refresherThread = Thread {
            Thread.sleep(10)
            handle.refresh("readRefresh")
        }
        refresherThread.isDaemon = true
        refresherThread.start()

        val out = Table.fromList(ProbeLine, lines)
        cached = out
        return out
    }

    private fun probeTables(): ProbeLine = try {
        val b = TableBuilder(Order, 4096)
        for (i in 0 until 4096) {
            b.push(
                Order(
                    price = (i % 97).toDouble(),
                    quantity = (1 + (i % 13)).toDouble(),
                    active = i % 3 != 0,
                    name = "order-$i",
                )
            )
        }
        val tbl = b.finish()
        var sum = 0.0
        for (row in tbl) {
            if (row.active) sum += row.price * row.quantity
        }
        val kept = tbl.filter { it.active && it.price > 50.0 }.sortedBy { it.name }
        keptOrders = tbl
        val ed = tbl.edit()
        ed.set(0, Order(price = 100.0, quantity = 2.0, active = true, name = "edited"))
        val updated = ed.finish()
        val detachedRows: Rows<Order> = run {
            val tmp = TableBuilder(Order, 1)
            tmp.push(Order(price = 7.0, quantity = 3.0, active = true, name = "kept-row"))
            tmp.finish().rows()
        }
        val ok = tbl is List<Order> && tbl is RandomAccess && sum.toLong() == 913039L &&
            kept.size == 1288 && keptOrders!![0].name == "order-0" && updated[0].name == "edited" &&
            detachedRows[0].name == "kept-row"
        record("tables", "rows=${tbl.size} sum=${sum.toLong()} kept=${kept.size} edited=${updated[0].name} detached=${detachedRows[0].name}", ok)
    } catch (t: Throwable) {
        record("tables", "${t.javaClass.simpleName}: ${t.message}", false)
    }

    private suspend fun probeConcurrent(): ProbeLine = try {
        val n = 12
        val t0 = ExactInstant.now()
        val okCount = coroutineScope {
            (0 until n).map { i ->
                async {
                    val reply = Http.get("http://127.0.0.1:18421/k/$i").send()
                    reply.status == 200 && reply.text() == "ok"
                }
            }.awaitAll().count { it }
        }
        val elapsedMs = t0.elapsedMilliseconds()
        record("concurrent", "in_flight=$n ok=$okCount/$n elapsed=${elapsedMs}ms", okCount == n)
    } catch (t: Throwable) {
        record("concurrent", "${t.javaClass.simpleName}: ${t.message}", false)
    }

    private fun probePackage(): ProbeLine = try {
        val domain = "https://exact.example.co.uk/check".toHttpUrl().topPrivateDomain()
        val client = OkHttpClient()
        val protocols = client.protocols.size
        val ok = domain == "example.co.uk" && protocols >= 2
        record("package", "okhttp_domain=$domain protocols=$protocols", ok)
    } catch (t: Throwable) {
        record("package", "${t.javaClass.simpleName}: ${t.message}", false)
    }

    private fun probeFramework(): ProbeLine = try {
        val ctx = androidContext<Context>()
        val encoded = Base64.encodeToString("exact-kotlin".toByteArray(), Base64.NO_WRAP)
        val decoded = String(Base64.decode(encoded, Base64.DEFAULT))
        val appInfo = ctx.packageManager.getApplicationInfo(
            ctx.packageName,
            android.content.pm.PackageManager.GET_META_DATA,
        )
        val metaVal = appInfo.metaData?.getString("dev.exact.PHONE_CHECK_KEY") ?: ""
        val largeHeap = (appInfo.flags and android.content.pm.ApplicationInfo.FLAG_LARGE_HEAP) != 0
        val ok = ctx.packageName == "dev.exact.appcode" && Build.VERSION.SDK_INT >= 29 &&
            decoded == "exact-kotlin" && metaVal == "kotlin-env-key-ok" && largeHeap
        record("framework", "api=${Build.VERSION.SDK_INT} pkg=${ctx.packageName} b64=$decoded meta=$metaVal largeHeap=$largeHeap", ok)
    } catch (t: Throwable) {
        record("framework", "${t.javaClass.simpleName}: ${t.message}", false)
    }

    private suspend fun probeTimers(): ProbeLine = try {
        val t0 = ExactInstant.now()
        sleep(10.milliseconds)
        val sleptMs = t0.elapsedMilliseconds()
        val iv = interval(4.milliseconds)
        iv.next()
        iv.next()
        var timedOut = false
        try {
            withTimeout(5.milliseconds) { sleep(5000.milliseconds) }
        } catch (_: ExactTimeoutException) {
            timedOut = true
        }
        val r1 = randomBytes(32)
        val r2 = randomBytes(32)
        val now = nowMs()
        val distinct = !r1.contentEquals(r2)
        val ok = timedOut && r1.size == 32 && distinct && now > 1_600_000_000_000L
        record("timers", "sleep=${sleptMs}ms timeout=$timedOut rand=$distinct now=$now", ok)
    } catch (t: Throwable) {
        record("timers", "${t.javaClass.simpleName}: ${t.message}", false)
    }

    private suspend fun probeLife(): ProbeLine = try {
        val st = Life.state()
        val stream = Life.events()
        stream.close()
        val bgNote = try {
            val task = Life.beginBackgroundTask("phone-check-flush")
            task.end()
            "ok"
        } catch (e: ExactError) {
            if (e.code == "E_UNSUPPORTED") "refused_E_UNSUPPORTED" else throw e
        }
        record("life", "state=$st bgTask=$bgNote", true)
    } catch (t: Throwable) {
        record("life", "${t.javaClass.simpleName}: ${t.message}", false)
    }

    private suspend fun probeSecret(): ProbeLine = try {
        val payload = ByteArray(80 * 1024) { 0xA5.toByte() }
        val opts = Secrets.Options(accessible = Secrets.Accessible.WHEN_UNLOCKED_THIS_DEVICE_ONLY)
        Secrets.write("phone_secret", payload, opts)
        val got = Secrets.read("phone_secret", opts)
        Secrets.delete("phone_secret", opts)
        val gone = Secrets.read("phone_secret", opts) == null
        val matched = got != null && got.contentEquals(payload)
        record("secret", "bytes=${got?.size ?: 0} match=$matched deleted=$gone", matched && gone)
    } catch (t: Throwable) {
        record("secret", "${t.javaClass.simpleName}: ${t.message}", false)
    }

    private suspend fun probeEnclave(): ProbeLine = try {
        val opts = Secrets.Keys.KeyOptions(accessible = Secrets.Accessible.WHEN_UNLOCKED_THIS_DEVICE_ONLY)
        val k1 = Secrets.Keys.make("enclave_key", opts)
        val k2 = Secrets.Keys.make("peer_key", opts)
        val sig = Secrets.Keys.sign("enclave_key", "exact-kotlin".toByteArray(), opts)
        val s1 = Secrets.Keys.agree("enclave_key", k2.publicKey, opts)
        val s2 = Secrets.Keys.agree("peer_key", k1.publicKey, opts)
        Secrets.Keys.delete("enclave_key", opts)
        Secrets.Keys.delete("peer_key", opts)
        val ecdh = s1.contentEquals(s2) && s1.size == 32
        val ok = k1.publicKey.size == 65 && sig.isNotEmpty() && ecdh
        record("enclave", "hw=${k1.hardwareBacked} strongbox=${k1.strongBox} pub=${k1.publicKey.size}B sig=${sig.size}B ecdh=$ecdh", ok)
    } catch (t: Throwable) {
        record("enclave", "${t.javaClass.simpleName}: ${t.message}", false)
    }

    private suspend fun probeFiles(): ProbeLine = try {
        val dirs = Files.dirs()
        val asset = Files.assetString("probe.txt").trim()
        val file = File(dirs.data, "blocking-probe.txt")
        val written = blocking {
            file.writeText("blocking-ok")
            file.readText()
        }
        Files.Private.write("auto-private.txt", "private-ok")
        val priv = Files.Private.readString("auto-private.txt") ?: ""
        Files.Private.remove("auto-private.txt")

        val watchDir = File(dirs.temp, "watch-probe")
        watchDir.mkdirs()
        val watcher = Files.watch(watchDir.absolutePath, recursive = false)
        val touch = File(watchDir, "ping-${nowMs()}.txt")
        blocking { touch.writeText("ping") }
        val sawEvent = try {
            withTimeout(2000.milliseconds) { watcher.next() != null }
        } catch (_: ExactTimeoutException) {
            false
        }
        watcher.close()
        val ok = asset == "exact-phone-check-asset-v1" && written == "blocking-ok" &&
            priv == "private-ok" && sawEvent
        record("files", "asset=$asset blocking=$written private=$priv watch=$sawEvent", ok)
    } catch (t: Throwable) {
        record("files", "${t.javaClass.simpleName}: ${t.message}", false)
    }

    private suspend fun probeBackground(): ProbeLine = try {
        val avail = Background.availability()
        Background.register(
            "refresh",
            Background.TaskSpec.refresh(source = "bgRefresh", earliestMs = 15L * 60L * 1000L, requiresNetwork = true),
        )
        Background.register(
            "process",
            Background.TaskSpec.processing(source = "bgProcess", earliestMs = 15L * 60L * 1000L, requiresPower = true),
        )
        Background.request("refresh", Background.RequestSpec(earliestMs = 1L))
        record("background", "lifetime=${avail.lifetime} reason=${avail.reason} registered=true", true)
    } catch (t: Throwable) {
        record("background", "${t.javaClass.simpleName}: ${t.message}", false)
    }

    private suspend fun probeHttpStream(): ProbeLine = try {
        val reply = Http.get("http://127.0.0.1:18421/stream").open()
        val mode = reply.header("x-mode") ?: ""
        val sb = StringBuilder()
        var chunks = 0
        reply.use { r ->
            while (true) {
                val part = r.chunk() ?: break
                chunks += 1
                sb.append(part.decodeToString())
            }
        }
        val body = sb.toString()
        val ok = reply.status == 200 && mode == "chunked" && body == "alpha-beta-gamma" && chunks >= 1
        record("http_stream", "status=${reply.status} mode=$mode chunks=$chunks body=$body", ok)
    } catch (t: Throwable) {
        record("http_stream", "${t.javaClass.simpleName}: ${t.message}", false)
    }

    private suspend fun probeHttpUpload(): ProbeLine = try {
        val dirs = Files.dirs()
        val (tx, body) = Http.bodyChannel()
        spawn {
            tx.use {
                it.send("{\"part\":\"A-")
                it.send("B\"}")
            }
        }
        var progressEvents = 0
        val r1 = Http.post("http://127.0.0.1:18421/stream-up")
            .bodyStream(body)
            .onProgress { progressEvents += 1 }
            .send()
        val t1 = r1.text()

        val upFile = File(dirs.data, "phone-up.txt")
        blocking { upFile.writeText("{\"v\":123456}") }
        val r2 = Http.put("http://127.0.0.1:18421/file-up").bodyFile(upFile.absolutePath).send()
        val t2 = r2.text()

        val r3 = Http.put("http://127.0.0.1:18421/range-up")
            .bodyFileRange(upFile.absolutePath, 5L, 6L)
            .send()
        val t3 = r3.text()

        val dlFile = File(dirs.data, "phone-saved.txt")
        val saved = Http.get("http://127.0.0.1:18421/download").saveToFile(dlFile.absolutePath)
        val dlText = blocking { dlFile.readText() }
        val ok = r1.status == 201 && t1 == "stream-ok:{\"part\":\"A-B\"}" &&
            r2.status == 200 && t2 == "file-ok:{\"v\":123456}" &&
            r3.status == 200 && t3 == "range-ok:123456" &&
            saved.status == 200 && saved.bytesWritten == 13L && dlText == "saved-payload"
        record("http_upload", "stream=${r1.status} file=$t2 range=$t3 saved=${saved.bytesWritten}B progress=$progressEvents", ok)
    } catch (t: Throwable) {
        record("http_upload", "${t.javaClass.simpleName}: ${t.message}", false)
    }

    private suspend fun probeHttpTransfer(): ProbeLine = try {
        val dirs = Files.dirs()
        val dest = File(dirs.data, "bg-archive.bin")
        var finalStatus = 0
        var finalBytes = 0L
        Http.transferEvents().use { events ->
            val info = Http.backgroundDownload("http://127.0.0.1:18421/archive.bin", dest.absolutePath)
                .id("bg-phone-1")
                .start()
            if (info.state == Http.TransferState.COMPLETED) {
                finalStatus = info.status ?: 200
                finalBytes = info.bytesDone
            } else {
                val res = withTimeout(20000.milliseconds) {
                    var donePair: Pair<Int, Long>? = null
                    while (donePair == null) {
                        val ev = events.next() ?: throw ExactError.code("E_TRANSFER", "transfer stream ended")
                        when (ev) {
                            is Http.TransferEvent.Completed -> if (ev.id == "bg-phone-1") {
                                donePair = Pair(ev.status, ev.bytesDone)
                            }
                            is Http.TransferEvent.Failed -> if (ev.id == "bg-phone-1") {
                                throw ExactError.code("E_TRANSFER", ev.message)
                            }
                            else -> {}
                        }
                    }
                    donePair
                }
                finalStatus = res.first
                finalBytes = res.second
            }
        }
        val hasBg = Http.backgroundTransfers().any { it.id == "bg-phone-1" }
        val content = blocking { dest.readText() }
        val forgot = Http.forgetBackgroundTransfer("bg-phone-1")
        val ok = finalStatus == 200 && finalBytes == 19L && hasBg && content == "archive-bytes-phone" && forgot
        record("http_transfer", "id=bg-phone-1 status=$finalStatus bytes=$finalBytes body=$content forgot=$forgot", ok)
    } catch (t: Throwable) {
        val snap = runCatching {
            Http.backgroundTransfer("bg-phone-1")?.let {
                " state=${it.state} status=${it.status} bytes=${it.bytesDone}/${it.bytesTotal} err=${it.error}"
            } ?: " snap=null"
        }.getOrDefault("")
        record("http_transfer", "${t.javaClass.simpleName}: ${t.message}$snap", false)
    }

    private suspend fun probeWebSocket(): ProbeLine = try {
        startLoopbackWsServer(18424)
        val sock = Socket.connect("ws://127.0.0.1:18424/live")
            .protocol("chat.v1")
            .open()
        val proto = sock.protocol
        val (tx, rx) = sock.split()
        val first = (rx.recv() as? Socket.Message.Text)?.text ?: ""
        tx.sendText("ping-from-app")
        val second = (rx.recv() as? Socket.Message.Text)?.text ?: ""
        val closed = tx.close(4001, "done")
        val ok = proto == "chat.v1" && first == "hi-1" && second == "echo:ping-from-app" &&
            closed.code == 4001 && closed.reason == "done" && closed.clean
        record("websocket", "proto=$proto first=$first second=$second close=${closed.code}:${closed.reason}:clean=${closed.clean}", ok)
    } catch (t: Throwable) {
        record("websocket", "${t.javaClass.simpleName}: ${t.message}", false)
    }

    private suspend fun probeTcpUdp(): ProbeLine = try {
        val tcp = blocking {
            val loopback = InetAddress.getLoopbackAddress()
            val srv = ServerSocket(0, 2, loopback)
            val port = srv.localPort
            val served = AtomicReference("")
            val w = Thread {
                srv.use { s ->
                    s.accept().use { c ->
                        val b = ByteArray(64)
                        val n = c.getInputStream().read(b)
                        if (n > 0) {
                            val reply = "echo:" + String(b, 0, n, Charsets.UTF_8)
                            c.getOutputStream().write(reply.toByteArray())
                            c.getOutputStream().flush()
                            served.set(reply)
                        }
                    }
                }
            }
            w.start()
            val got = JvmSocket(loopback, port).use { c ->
                c.getOutputStream().write("hello-tcp".toByteArray())
                c.getOutputStream().flush()
                val b = ByteArray(64)
                val n = c.getInputStream().read(b)
                if (n > 0) String(b, 0, n, Charsets.UTF_8) else ""
            }
            w.join()
            if (got == served.get()) got else "mismatch"
        }
        val udp = blocking {
            val loopback = InetAddress.getLoopbackAddress()
            DatagramSocket(0, loopback).use { srv ->
                DatagramSocket(0, loopback).use { cli ->
                    val msg = "hello-udp".toByteArray()
                    cli.send(DatagramPacket(msg, msg.size, loopback, srv.localPort))
                    val rx = ByteArray(64)
                    val p = DatagramPacket(rx, rx.size)
                    srv.receive(p)
                    val out = ("udp:" + String(p.data, 0, p.length, Charsets.UTF_8)).toByteArray()
                    srv.send(DatagramPacket(out, out.size, p.address, p.port))
                    val rp = DatagramPacket(rx, rx.size)
                    cli.receive(rp)
                    String(rp.data, 0, rp.length, Charsets.UTF_8)
                }
            }
        }
        val ok = tcp == "echo:hello-tcp" && udp == "udp:hello-udp"
        record("tcp_udp", "tcp=$tcp udp=$udp", ok)
    } catch (t: Throwable) {
        record("tcp_udp", "${t.javaClass.simpleName}: ${t.message}", false)
    }

    private suspend fun probePackages(): ProbeLine = try {
        val (info, net) = coroutineScope {
            val a = async { Device.getInfo() }
            val b = async { Device.getNetwork() }
            Pair(a.await(), b.await())
        }
        val ok = info.os.isNotEmpty() && info.arch.isNotEmpty() && info.logicalCpus >= 1.0 &&
            net.connection.rawValue.isNotEmpty()
        record("packages", "os=${info.os} arch=${info.arch} cpus=${info.logicalCpus.toInt()} net=${net.connection.rawValue}", ok)
    } catch (t: Throwable) {
        record("packages", "${t.javaClass.simpleName}: ${t.message}", false)
    }

    private suspend fun probePlatform(): ProbeLine = try {
        val res = Platform.mainThread { handles ->
            val onMain = Looper.myLooper() == Looper.getMainLooper()
            val isAndroid = handles.kind == PlatformKind.ANDROID
            val hasApp = handles.application != null
            val hasAct = handles.activity != null
            val ok = onMain && isAndroid && hasApp && hasAct
            Pair(ok, "main=$onMain kind=${handles.kind} app=$hasApp act=$hasAct")
        }
        record("platform", res.second, res.first)
    } catch (t: Throwable) {
        record("platform", "${t.javaClass.simpleName}: ${t.message}", false)
    }
}

val exactApp = exactExport(
    ::App,
    "runAuto",
    "bgRefresh",
    "bgProcess",
    "streamPrice",
    "streamTicks",
    "streamRows",
    "streamBytes",
    "streamCount",
    "streamSilent",
    "checkStreams",
    "readRefresh",
    "reportAllDone",
    direct = listOf("summarizeDirect", "pingDirect", "greetDirect", "checkDirectErr"),
)
"#;

#[test]
#[ignore = "builds standalone release Kotlin Android APK (dev.exact.appcode) in target/phone-check/android and verifies all 20 checks on a fresh emulator"]
fn kotlin_standalone_release_phone_check_on_android_emulator() {
    let root = repo_root();
    let tools = cargo::artifacts(Command::new("cargo").args([
        "build",
        "--offline",
        "--manifest-path",
        root.join("Cargo.toml").to_str().unwrap(),
        "--profile",
        "host-dev",
        "--bins",
        "-p",
        "exact-android-tool",
        "-p",
        "contract",
        "-p",
        "exact-core-link",
        "-p",
        "exact-js-ts-build",
    ]));
    let tool_bin = &tools["exact-android-tool"];

    let dir = tempfile::tempdir().unwrap();
    let app_dir = dir.path().join("phone-check-kotlin");
    let work_dir = dir.path().join("work");
    fs::create_dir_all(app_dir.join("assets")).unwrap();
    fs::create_dir_all(&work_dir).unwrap();
    fs::write(
        app_dir.join("assets/probe.txt"),
        "exact-phone-check-asset-v1\n",
    )
    .unwrap();
    fs::write(app_dir.join("app.json"), APP_JSON).unwrap();
    fs::write(app_dir.join("app.contract"), CONTRACT).unwrap();
    fs::write(app_dir.join("app.ts"), APP_TS).unwrap();
    fs::write(app_dir.join("app.kt"), APP_KT).unwrap();
    fs::write(
        app_dir.join("AndroidManifest.xml"),
        r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android">
  <application android:largeHeap="true">
    <meta-data android:name="dev.exact.PHONE_CHECK_KEY" android:value="${phoneCheckKey}" />
  </application>
</manifest>
"#,
    )
    .unwrap();

    // 1. Resolve Maven dependencies and write kotlin.lock.json.
    let tmp_so = work_dir.join("dev-lock.so");
    let lock_out = Command::new(tool_bin)
        .args(["build-app-code"])
        .arg(&app_dir)
        .arg(&work_dir)
        .args(["aarch64-linux-android", "29", "dev"])
        .arg(&tmp_so)
        .env("EXACT_ROOT", &root)
        .env("EXACT_PHONE_CHECK_KT_KEY", "kotlin-env-key-ok")
        .output()
        .expect("resolve kotlin.lock.json");
    assert!(
        lock_out.status.success(),
        "lock resolution failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&lock_out.stdout),
        String::from_utf8_lossy(&lock_out.stderr),
    );
    assert!(app_dir.join("kotlin.lock.json").is_file());

    let ts_tools_dir = ts_tools(dir.path(), &tools["exact-ts-build"]);

    // 2. Build & verify release APK directly into target/phone-check/android/PhoneCheckKotlin.apk.
    let out_dir = root.join("target/phone-check/android");
    fs::create_dir_all(&out_dir).unwrap();
    let out_apk = out_dir.join("PhoneCheckKotlin.apk");
    let extra_gradle = find_cached_gradle_bin();
    let mut build_cmd = Command::new(root.join("android/hybrid/build.sh"));
    build_cmd
        .arg(&app_dir)
        .args([
            "--abis",
            "arm64-v8a",
            "--profile",
            "release",
            "--core",
            "--out",
        ])
        .arg(&out_apk)
        .env("EXACT_APP_CODE_WORK", &work_dir)
        .env("EXACT_TS_TOOLS_DIR", &ts_tools_dir)
        .env("EXACT_PHONE_CHECK_KT_KEY", "kotlin-env-key-ok");
    if let Some(p) = extra_gradle.as_deref() {
        let cur = std::env::var("PATH").unwrap_or_default();
        build_cmd.env("PATH", format!("{}:{cur}", p.display()));
    }
    let build_out = build_cmd.output().expect("run android/hybrid/build.sh");
    assert!(
        build_out.status.success(),
        "release APK build failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&build_out.stdout),
        String::from_utf8_lossy(&build_out.stderr),
    );
    assert!(out_apk.is_file(), "missing {}", out_apk.display());
    eprintln!("staged release Android APK at {}", out_apk.display());

    // 3. Install and run on a freshly created and deleted Android emulator.
    let expected_checks = [
        "tables",
        "concurrent",
        "direct",
        "package",
        "framework",
        "timers",
        "life",
        "secret",
        "enclave",
        "files",
        "background",
        "http_stream",
        "http_upload",
        "http_transfer",
        "websocket",
        "tcp_udp",
        "packages",
        "platform",
        "streams",
        "refresh",
    ];
    let pkg_id = "dev.exact.appcode";
    let emu = OwnedEmulator::boot_fresh();
    let _ = adb(&emu.serial, &["uninstall", pkg_id]);
    let (ok, out, err) = adb(&emu.serial, &["install", "-r", out_apk.to_str().unwrap()]);
    assert!(ok, "adb install failed:\n{out}\n{err}");
    let _ = adb(&emu.serial, &["logcat", "-c"]);
    let activity = format!("{pkg_id}/exact.android.ExactActivity");
    let (sok, sout, serr) = adb(
        &emu.serial,
        &["shell", "am", "start", "-W", "-n", &activity],
    );
    assert!(sok, "am start failed:\n{sout}\n{serr}");

    let deadline = Instant::now() + Duration::from_secs(90);
    let mut results: BTreeMap<String, String> = BTreeMap::new();
    let mut done = false;
    while Instant::now() < deadline {
        let (_, log, _) = adb(
            &emu.serial,
            &["logcat", "-d", "-s", "EXACT_PHONE:I", "AndroidRuntime:E"],
        );
        if log.contains("FATAL EXCEPTION") {
            panic!("Kotlin phone-check crashed on emulator:\n{log}");
        }
        for line in log.lines() {
            if let Some(pos) = line.find("PHONE ") {
                let clean = line[pos..].trim().to_owned();
                let parts: Vec<&str> = clean.split_whitespace().collect();
                if parts.len() >= 3 {
                    if parts[1] == "ALL_DONE" {
                        done = true;
                    } else {
                        results.insert(parts[1].to_owned(), clean);
                    }
                }
            }
        }
        if done {
            break;
        }
        thread::sleep(Duration::from_millis(500));
    }
    let all_ok = done
        && expected_checks.iter().all(|check| {
            results
                .get(*check)
                .is_some_and(|line| line.starts_with(&format!("PHONE {check} OK:")))
        });
    if !all_ok {
        let (_, jobs, _) = adb(&emu.serial, &["shell", "dumpsys", "jobscheduler"]);
        for line in jobs.lines() {
            if line.contains(pkg_id) || line.contains("LibraryTransfer") || line.contains("5452") {
                eprintln!("[jobscheduler] {line}");
            }
        }
        let (_, conn, _) = adb(&emu.serial, &["shell", "dumpsys", "connectivity"]);
        for line in conn.lines().take(35) {
            eprintln!("[connectivity] {line}");
        }
        let (_, errs, _) = adb(&emu.serial, &["logcat", "-d", "*:W"]);
        for line in errs.lines() {
            if line.contains(pkg_id)
                || line.contains("LibraryTransfer")
                || line.contains("JobScheduler")
                || line.contains("EXACT_PHONE")
            {
                eprintln!("[logcat:W] {line}");
            }
        }
    }
    let _ = adb(&emu.serial, &["shell", "am", "force-stop", pkg_id]);
    let _ = adb(&emu.serial, &["uninstall", pkg_id]);

    for check in expected_checks {
        if let Some(line) = results.get(check) {
            println!("{line}");
        }
    }
    assert!(done, "did not observe PHONE ALL_DONE; got: {results:?}");
    for check in expected_checks {
        let line = results
            .get(check)
            .unwrap_or_else(|| panic!("missing PHONE {check} line; got: {results:?}"));
        assert!(
            line.starts_with(&format!("PHONE {check} OK:")),
            "check {check} failed on Android emulator: {line}"
        );
    }
}

fn ts_tools(dir: &std::path::Path, driver: &std::path::Path) -> PathBuf {
    let ts_tools_dir = dir.join("ts-tools");
    fs::create_dir_all(ts_tools_dir.join("bin")).unwrap();
    let cached_ts_tools =
        PathBuf::from(std::env::var_os("HOME").expect("HOME")).join(".cache/exact/ts-tools");
    if let Ok(entries) = fs::read_dir(&cached_ts_tools) {
        for entry in entries.flatten() {
            let dst = ts_tools_dir.join(entry.file_name());
            if !dst.exists() {
                #[cfg(unix)]
                let _ = std::os::unix::fs::symlink(entry.path(), &dst);
            }
        }
    }
    fs::copy(driver, ts_tools_dir.join("bin/exact-ts-build")).expect("stage exact-ts-build");

    ts_tools_dir
}

#[path = "kotlin_phone_check_emulator/manifest.rs"]
mod manifest;
