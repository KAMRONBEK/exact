//! Failing-first verification tests for Apple HTTP and background transfer repairs
//! (LLP 1279 step 5b second pass: items 4, 5, 6, 8, 9, 10, 11, 12, 20, 22, 23).

use super::tests::{collect_hop, load_swift_hooks, read_http_request, NodeServer, HANG};
use super::*;
use exact_grants::{HttpMethod, Origin};
use exact_service_http::{
    now_epoch_ms, HopBody, HopDest, HopEvent, HopRequest, HopTimeout, NetErrorKind,
    TransferDirection, TransferEventKind, TransferSpec, TransferState, ERR_ALREADY_RUNNING,
    TRANSFER_MAX_FINISHED, TRANSFER_TTL_MS,
};
use std::{
    io::{BufReader, Write},
    net::{Ipv4Addr, TcpListener},
    path::Path,
    process::Command,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc, Arc, Mutex,
    },
    time::{Duration, Instant},
};

static BENCH_CA_ENV_LOCK: Mutex<()> = Mutex::new(());

/// The body of a slow reader; `TOTAL` in the script is the same.
const SLOW_READER_BYTES: usize = 64 * 1024 * 1024;
const H2_SLOW_READER_JS: &str = r#"
const fs = require('node:fs');
const http2 = require('node:http2');
const crypto = require('node:crypto');

const leafPem = fs.readFileSync(process.env.LEAF_PEM);
const keyDer = fs.readFileSync(process.env.LEAF_KEY_DER);
const key = crypto.createPrivateKey({ key: keyDer, format: 'der', type: 'pkcs8' }).export({ type: 'pkcs8', format: 'pem' });
const TOTAL = 64 * 1024 * 1024;
const BLOCK = Buffer.alloc(64 * 1024, 0x5A);
let written = 0;

const server = http2.createSecureServer({ key, cert: leafPem, allowHTTP1: false });
server.on('stream', (stream, headers) => {
  const path = headers[':path'];
  if (path === '/written') {
    const body = String(written);
    stream.respond({ ':status': 200, 'content-length': String(body.length) });
    stream.end(body);
    return;
  }
  if (path === '/stream') {
    written = 0;
    stream.respond({ ':status': 200, 'content-length': String(TOTAL) });
    let rem = TOTAL;
    function pump() {
      while (rem > 0) {
        const take = Math.min(rem, BLOCK.length);
        rem -= take;
        written += take;
        if (!stream.write(BLOCK.subarray(0, take))) {
          stream.once('drain', pump);
          return;
        }
      }
      stream.end();
    }
    pump();
    return;
  }
  stream.respond({ ':status': 404, 'content-length': '0' });
  stream.end();
});
server.listen(0, '127.0.0.1', () => {
  console.log('PORT:' + server.address().port);
});
"#;

#[test]
fn item_4_and_5_concurrent_suspend_resume_and_file_download_pool_responsiveness() {
    let hooks = load_swift_hooks();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let s_stop = stop.clone();
    let server = std::thread::spawn(move || {
        let block = vec![0x42u8; 32 * 1024];
        while !s_stop.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
                    let blk = block.clone();
                    std::thread::spawn(move || {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(HANG));
                        let mut writer = stream.try_clone().unwrap();
                        let mut reader = BufReader::new(stream);
                        while let Some((_, path, _, _)) = read_http_request(&mut reader) {
                            if path == "/1b" {
                                if writer
                                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\nx")
                                    .is_err()
                                {
                                    break;
                                }
                            } else if path.starts_with("/stream/") {
                                let total = 1024 * 1024usize;
                                let head =
                                    format!("HTTP/1.1 200 OK\r\nContent-Length: {total}\r\n\r\n");
                                if writer.write_all(head.as_bytes()).is_err() {
                                    break;
                                }
                                let mut rem = total;
                                while rem > 0 {
                                    let n = rem.min(blk.len());
                                    if writer.write_all(&blk[..n]).is_err() {
                                        return;
                                    }
                                    rem -= n;
                                }
                            } else if path == "/file" {
                                let total = 8 * 1024 * 1024usize;
                                let head =
                                    format!("HTTP/1.1 200 OK\r\nContent-Length: {total}\r\n\r\n");
                                if writer.write_all(head.as_bytes()).is_err() {
                                    break;
                                }
                                let mut rem = total;
                                while rem > 0 {
                                    let n = rem.min(blk.len());
                                    if writer.write_all(&blk[..n]).is_err() {
                                        return;
                                    }
                                    rem -= n;
                                }
                            }
                        }
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(2));
                }
                Err(_) => break,
            }
        }
    });

    let client = hooks.default.open_client().unwrap();

    // Item 4: 16 concurrent 1 MiB pull streams racing read_next from independent reader threads
    // against didReceive callbacks must never stall.
    let mut threads = Vec::new();
    for i in 0..16u64 {
        let c = client.clone();
        threads.push(std::thread::spawn(move || {
            let (tx, rx) = mpsc::channel();
            c.start(
                100 + i,
                HopRequest {
                    url: format!("http://127.0.0.1:{port}/stream/{i}"),
                    origin: Origin::new("http", "127.0.0.1", port),
                    method: HttpMethod::Get,
                    headers: Vec::new(),
                    body: HopBody::Empty,
                    dest: HopDest::Stream,
                    timeout: HopTimeout::LimitMs(HANG.as_millis() as u64),
                    writes: false,
                    report_progress: false,
                    tag: 0,
                },
                Arc::new(move |ev| {
                    let _ = tx.send(ev);
                }),
            );
            let mut got = 0usize;
            let deadline = Instant::now() + HANG;
            loop {
                let rem = deadline.saturating_duration_since(Instant::now());
                match rx.recv_timeout(rem).expect("stream stalled!") {
                    HopEvent::Chunk { bytes, done } => {
                        got += bytes.len();
                        if done {
                            break;
                        }
                        if (got / 32768) % 3 == 0 {
                            std::thread::yield_now();
                        }
                        c.read_next(100 + i);
                    }
                    HopEvent::Failed(e) => panic!("stream {i} failed: {}", e.message),
                    _ => {}
                }
            }
            assert_eq!(got, 1024 * 1024);
        }));
    }
    for t in threads {
        t.join().unwrap();
    }

    // Item 5: 8 MiB Dest::File download alongside 30 quick /1b requests.
    let tmp = tempfile::tempdir().unwrap();
    let dest = tmp.path().join("big.bin");
    let (ftx, frx) = mpsc::channel();
    client.start(
        500,
        HopRequest {
            url: format!("http://127.0.0.1:{port}/file"),
            origin: Origin::new("http", "127.0.0.1", port),
            method: HttpMethod::Get,
            headers: Vec::new(),
            body: HopBody::Empty,
            dest: HopDest::File {
                path: dest.to_string_lossy().into_owned(),
            },
            timeout: HopTimeout::LimitMs(HANG.as_millis() as u64),
            writes: false,
            report_progress: false,
            tag: 0,
        },
        Arc::new(move |ev| {
            let _ = ftx.send(ev);
        }),
    );
    for i in 0..30u64 {
        let r = collect_hop(
            &client,
            600 + i,
            HopRequest {
                url: format!("http://127.0.0.1:{port}/1b"),
                origin: Origin::new("http", "127.0.0.1", port),
                method: HttpMethod::Get,
                headers: Vec::new(),
                body: HopBody::Empty,
                dest: HopDest::Stream,
                timeout: HopTimeout::LimitMs(HANG.as_millis() as u64),
                writes: false,
                report_progress: false,
                tag: 0,
            },
            HANG,
        )
        .unwrap();
        assert_eq!(r.body, b"x");
    }
    loop {
        match frx.recv_timeout(HANG).unwrap() {
            HopEvent::FileDone { bytes_written } => {
                assert_eq!(bytes_written, 8 * 1024 * 1024);
                break;
            }
            HopEvent::Failed(e) => panic!("file download failed: {}", e.message),
            _ => {}
        }
    }
    assert_eq!(std::fs::metadata(&dest).unwrap().len(), 8 * 1024 * 1024);

    drop(client);
    stop.store(true, Ordering::Relaxed);
    server.join().unwrap();
}

/// Waits until a sender writes nothing for 1.5 s, and checks that it stopped before half the body.
/// How much it writes first is up to the buffers of the system and how soon the pause reaches them.
fn assert_sender_stops(mut written: impl FnMut() -> usize) {
    let deadline = Instant::now() + HANG;
    let mut before = written();
    loop {
        std::thread::sleep(Duration::from_millis(1500));
        let now = written();
        if now == before {
            break;
        }
        assert!(Instant::now() < deadline, "the sender never stopped");
        before = now;
    }
    assert!(
        before < SLOW_READER_BYTES / 2,
        "a paused reader took {before} of {SLOW_READER_BYTES} bytes"
    );
}

#[test]
fn item_6_slow_reader_holds_sender_back_over_h1_and_h2() {
    let hooks = load_swift_hooks();

    // Part A: HTTP/1.1 slow reader (1 chunk, then 2 full seconds of nothing).
    {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let total_bytes = SLOW_READER_BYTES;
        let written = Arc::new(AtomicUsize::new(0));
        let w_srv = written.clone();
        let srv = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let _ = read_http_request(&mut reader);
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {total_bytes}\r\nConnection: close\r\n\r\n"
            );
            stream.write_all(head.as_bytes()).unwrap();
            let block = vec![0x5Au8; 64 * 1024];
            let mut sent = 0usize;
            while sent < total_bytes {
                let n = (total_bytes - sent).min(block.len());
                if stream.write_all(&block[..n]).is_err() {
                    break;
                }
                sent += n;
                w_srv.store(sent, Ordering::SeqCst);
            }
        });

        let client = hooks.default.open_client().unwrap();
        let (tx, rx) = mpsc::channel();
        client.start(
            1,
            HopRequest {
                url: format!("http://127.0.0.1:{port}/stream"),
                origin: Origin::new("http", "127.0.0.1", port),
                method: HttpMethod::Get,
                headers: Vec::new(),
                body: HopBody::Empty,
                dest: HopDest::Stream,
                timeout: HopTimeout::None,
                writes: false,
                report_progress: false,
                tag: 0,
            },
            Arc::new(move |ev| {
                let _ = tx.send(ev);
            }),
        );
        let mut got = 0usize;
        loop {
            match rx.recv_timeout(HANG).unwrap() {
                HopEvent::Head { status, .. } => assert_eq!(status, 200),
                HopEvent::Chunk { bytes, done } => {
                    assert!(!done);
                    got += bytes.len();
                    break;
                }
                other => panic!("unexpected event: {other:?}"),
            }
        }
        assert_sender_stops(|| written.load(Ordering::SeqCst));
        assert!(rx.try_recv().is_err(), "a paused H1 reader got a chunk");
        loop {
            client.read_next(1);
            match rx.recv_timeout(HANG).unwrap() {
                HopEvent::Chunk { bytes, done } => {
                    got += bytes.len();
                    if done {
                        break;
                    }
                }
                other => panic!("unexpected H1 drain event: {other:?}"),
            }
        }
        assert_eq!(got, total_bytes);
        drop(client);
        srv.join().unwrap();
    }

    // Part B: HTTP/2 over TLS slow reader (1 chunk, then 2 full seconds of nothing).
    {
        let _ca_guard = BENCH_CA_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        let tls_dir = manifest.join("../host/linux/tests/fixtures/tls");
        let ca_der = tls_dir.join("local-ca.der");
        unsafe {
            std::env::set_var("EXACT_BENCH_CA_DER", ca_der.to_str().unwrap());
        }
        let server = NodeServer::start(H2_SLOW_READER_JS);
        let port = server.port;

        let client = hooks.default.open_client().unwrap();
        let (tx, rx) = mpsc::channel();
        client.start(
            2,
            HopRequest {
                url: format!("https://127.0.0.1:{port}/stream"),
                origin: Origin::new("https", "127.0.0.1", port),
                method: HttpMethod::Get,
                headers: Vec::new(),
                body: HopBody::Empty,
                dest: HopDest::Stream,
                timeout: HopTimeout::None,
                writes: false,
                report_progress: false,
                tag: 0,
            },
            Arc::new(move |ev| {
                let _ = tx.send(ev);
            }),
        );
        let mut got = 0usize;
        loop {
            match rx.recv_timeout(HANG).unwrap() {
                HopEvent::Head { status, .. } => assert_eq!(status, 200),
                HopEvent::Chunk { bytes, done } => {
                    assert!(!done);
                    got += bytes.len();
                    break;
                }
                HopEvent::Failed(e) => panic!("H2 stream failed: {}", e.message),
                _ => {}
            }
        }
        let mut req_id = 2;
        let query_written = || -> usize {
            req_id += 1;
            let count_reply = collect_hop(
                &client,
                req_id,
                HopRequest {
                    url: format!("https://127.0.0.1:{port}/written"),
                    origin: Origin::new("https", "127.0.0.1", port),
                    method: HttpMethod::Get,
                    headers: Vec::new(),
                    body: HopBody::Empty,
                    dest: HopDest::Stream,
                    timeout: HopTimeout::Idle,
                    writes: false,
                    report_progress: false,
                    tag: 0,
                },
                HANG,
            )
            .unwrap();
            std::str::from_utf8(&count_reply.body)
                .unwrap()
                .parse()
                .unwrap()
        };
        assert_sender_stops(query_written);
        assert!(rx.try_recv().is_err(), "a paused H2 reader got a chunk");

        loop {
            client.read_next(2);
            match rx.recv_timeout(HANG).unwrap() {
                HopEvent::Chunk { bytes, done } => {
                    got += bytes.len();
                    if done {
                        break;
                    }
                }
                HopEvent::Failed(e) => panic!("H2 drain failed: {}", e.message),
                _ => {}
            }
        }
        assert_eq!(got, SLOW_READER_BYTES);

        drop(client);
    }
}

#[test]
fn item_8_transfers_exclude_backup_and_relocate_paths_inside_container() {
    let hooks = load_swift_hooks();
    let home = std::env::var("HOME").expect("HOME set");
    let test_root = std::path::PathBuf::from(&home).join(format!(
        "Library/Application Support/exact-test-reloc-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&test_root);
    let store_dir = test_root.join("exact-transfers");
    let dest_path = test_root.join("private/saved.bin");
    std::fs::create_dir_all(dest_path.parent().unwrap()).unwrap();

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let srv = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let _ = read_http_request(&mut reader);
        let _ = stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nitem");
    });

    let sid = format!("exact.test.item8.{}", std::process::id());
    let mgr =
        AppleTransferBackend::open(hooks.transfers, &sid, store_dir.to_str().unwrap()).unwrap();
    let (tx, rx) = mpsc::channel();
    mgr.set_listener(Arc::new(move |u| {
        let _ = tx.send(u);
    }));
    mgr.start(TransferSpec {
        id: "reloc-1".into(),
        direction: TransferDirection::Download,
        method: HttpMethod::Get,
        url: format!("http://127.0.0.1:{port}/f"),
        headers: Vec::new(),
        file_path: dest_path.to_string_lossy().into_owned(),
        user_initiated: None,
    })
    .unwrap();
    loop {
        let ev = rx.recv_timeout(HANG).unwrap();
        if ev.id == "reloc-1" && ev.kind == TransferEventKind::Completed {
            break;
        }
    }
    drop(mgr);
    srv.join().unwrap();

    // 1. Store directory and manifest must have com.apple.metadata:com_apple_backup_excludeItem.
    let manifest_path = store_dir.join("exact-bg-transfers.json");
    let xattr_out = Command::new("xattr")
        .arg("-l")
        .arg(&store_dir)
        .output()
        .unwrap();
    let xattr_text = String::from_utf8_lossy(&xattr_out.stdout);
    assert!(
        xattr_text.contains("com_apple_backup_excludeItem"),
        "store_dir missing isExcludedFromBackup xattr: {xattr_text}"
    );

    // 2. Manifest JSON must store path relative to container root (HOME), not the absolute HOME prefix.
    let manifest_text = std::fs::read_to_string(&manifest_path).unwrap();
    assert!(
        !manifest_text.contains(&home),
        "manifest persisted absolute container root `{home}`: {manifest_text}"
    );
    assert!(
        manifest_text.contains("relativeFilePath"),
        "manifest missing relativeFilePath: {manifest_text}"
    );

    // 3. Reopening resolves the relative path back to dest_path.
    let mgr2 = AppleTransferBackend::open(
        hooks.transfers,
        &format!("{sid}.r2"),
        store_dir.to_str().unwrap(),
    )
    .unwrap();
    let info = mgr2.status("reloc-1").unwrap().unwrap();
    assert_eq!(
        std::fs::canonicalize(&info.file_path).unwrap(),
        std::fs::canonicalize(&dest_path).unwrap()
    );
    drop(mgr2);
    let _ = std::fs::remove_dir_all(&test_root);
}

#[test]
fn item_9_duplicate_running_transfer_id_refused_with_already_running() {
    let hooks = load_swift_hooks();
    let tmp = tempfile::tempdir().unwrap();
    let store_dir = tmp.path().join("store");
    let dest = tmp.path().join("slow.bin");

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let release = Arc::new(AtomicBool::new(false));
    let rel_srv = release.clone();
    let srv = std::thread::spawn(move || {
        let deadline = Instant::now() + HANG;
        while !rel_srv.load(Ordering::Relaxed) && Instant::now() < deadline {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let _ = read_http_request(&mut reader);
                    let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n12345");
                    let _ = stream.flush();
                    while !rel_srv.load(Ordering::Relaxed) && Instant::now() < deadline {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    let _ = stream.write_all(b"67890");
                    break;
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
    });

    let sid = format!("exact.test.item9.{}", std::process::id());
    let mgr =
        AppleTransferBackend::open(hooks.transfers, &sid, store_dir.to_str().unwrap()).unwrap();
    mgr.start(TransferSpec {
        id: "dup-1".into(),
        direction: TransferDirection::Download,
        method: HttpMethod::Get,
        url: format!("http://127.0.0.1:{port}/slow"),
        headers: Vec::new(),
        file_path: dest.to_string_lossy().into_owned(),
        user_initiated: None,
    })
    .unwrap();

    let dup_err = mgr
        .start(TransferSpec {
            id: "dup-1".into(),
            direction: TransferDirection::Download,
            method: HttpMethod::Get,
            url: format!("http://127.0.0.1:{port}/slow"),
            headers: Vec::new(),
            file_path: dest.to_string_lossy().into_owned(),
            user_initiated: None,
        })
        .expect_err("duplicate running transfer id must be refused");
    assert_eq!(dup_err.code, ERR_ALREADY_RUNNING, "got err: {dup_err:?}");

    let _ = mgr.cancel("dup-1");
    release.store(true, Ordering::Relaxed);
    drop(mgr);
    let _ = srv.join();
}

#[test]
fn item_10_forget_prunes_old_records_and_marks_orphaned_running_failed() {
    let hooks = load_swift_hooks();
    let tmp = tempfile::tempdir().unwrap();
    let store_dir = tmp.path().join("store");
    std::fs::create_dir_all(&store_dir).unwrap();

    let now = now_epoch_ms();
    let mut seed = Vec::new();
    // Stale record older than 7 days.
    seed.push(serde_json::json!({
        "id": "stale-8d",
        "direction": "download",
        "method": "GET",
        "url": "http://127.0.0.1/old",
        "filePath": "/tmp/old.bin",
        "state": "completed",
        "bytesDone": 5,
        "updatedAtMs": now.saturating_sub(TRANSFER_TTL_MS + 86_400_000)
    }));
    // Orphaned running record with no live OS URLSessionTask.
    seed.push(serde_json::json!({
        "id": "orphan-run",
        "direction": "download",
        "method": "GET",
        "url": "http://127.0.0.1/orphan",
        "filePath": "/tmp/orphan.bin",
        "state": "running",
        "bytesDone": 10,
        "updatedAtMs": now
    }));
    // 260 recent completed records (exceeds 256 cap).
    for i in 0..260u64 {
        seed.push(serde_json::json!({
            "id": format!("bulk-{i:03}"),
            "direction": "download",
            "method": "GET",
            "url": format!("http://127.0.0.1/{i}"),
            "filePath": format!("/tmp/b-{i}.bin"),
            "state": "completed",
            "bytesDone": 1,
            "updatedAtMs": now.saturating_sub(1_000_000) + i * 100
        }));
    }
    std::fs::write(
        store_dir.join("exact-bg-transfers.json"),
        serde_json::to_vec(&seed).unwrap(),
    )
    .unwrap();

    let sid = format!("exact.test.item10.{}", std::process::id());
    let t0 = Instant::now();
    let mgr =
        AppleTransferBackend::open(hooks.transfers, &sid, store_dir.to_str().unwrap()).unwrap();
    // Item 12: open must return immediately without blocking on getAllTasks semaphore.
    assert!(
        t0.elapsed() < Duration::from_secs(2),
        "open blocked for {:?}",
        t0.elapsed()
    );

    // Stale >7d record was pruned.
    assert!(
        mgr.status("stale-8d").unwrap().is_none(),
        "8-day-old finished record should be pruned"
    );

    // Orphaned running record transitioned to Failed.
    let orphan = mgr
        .status("orphan-run")
        .unwrap()
        .expect("orphan-run record must remain as failed");
    assert_eq!(
        orphan.state,
        TransferState::Failed,
        "orphaned running record without live OS task must become failed"
    );

    // Finished records pruned to <= TRANSFER_MAX_FINISHED (256).
    let all = mgr.list().unwrap();
    let finished_count = all.iter().filter(|r| !r.state.is_active()).count();
    assert!(
        finished_count <= TRANSFER_MAX_FINISHED,
        "finished_count={finished_count} exceeds {TRANSFER_MAX_FINISHED}"
    );
    // Newest record still present; forget removes it cleanly.
    assert!(mgr.status("bulk-259").unwrap().is_some());
    assert!(
        mgr.forget("bulk-259").unwrap(),
        "forget must return true for finished record"
    );
    assert!(mgr.status("bulk-259").unwrap().is_none());
    assert!(
        !mgr.forget("bulk-259").unwrap(),
        "second forget must return false"
    );

    drop(mgr);
}

#[test]
fn item_11_upload_reply_persists_across_relaunch_and_404_download_fails() {
    let hooks = load_swift_hooks();
    let tmp = tempfile::tempdir().unwrap();
    let store_dir = tmp.path().join("store");
    let up_file = tmp.path().join("up.txt");
    std::fs::write(&up_file, b"upload-body-bytes").unwrap();
    let dl_404_file = tmp.path().join("keep.bin");
    std::fs::write(&dl_404_file, b"preserve-me").unwrap();
    let dl_404_new = tmp.path().join("absent.bin");

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let srv = std::thread::spawn(move || {
        for _ in 0..3 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let (_, path, _, _) = read_http_request(&mut reader).unwrap();
            if path == "/upload" {
                let body = r#"{"saved":true}"#;
                let resp = format!(
                    "HTTP/1.1 201 Created\r\nX-Upload-Id: u-99\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes());
            } else {
                let _ = stream.write_all(
                    b"HTTP/1.1 404 Not Found\r\nX-Why: missing\r\nContent-Length: 9\r\nConnection: close\r\n\r\nnot found",
                );
            }
        }
    });

    let sid = format!("exact.test.item11.{}", std::process::id());
    let mgr =
        AppleTransferBackend::open(hooks.transfers, &sid, store_dir.to_str().unwrap()).unwrap();
    let (tx, rx) = mpsc::channel();
    mgr.set_listener(Arc::new(move |u| {
        let _ = tx.send(u);
    }));

    // 1. Background upload must deliver and persist status, headers, and reply body.
    mgr.start(TransferSpec {
        id: "up-1".into(),
        direction: TransferDirection::Upload,
        method: HttpMethod::Put,
        url: format!("http://127.0.0.1:{port}/upload"),
        headers: Vec::new(),
        file_path: up_file.to_string_lossy().into_owned(),
        user_initiated: None,
    })
    .unwrap();
    let deadline = Instant::now() + HANG;
    loop {
        let ev = rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap();
        if ev.id == "up-1" && ev.kind == TransferEventKind::Completed {
            assert_eq!(ev.status, Some(201));
            assert!(
                ev.response_headers
                    .iter()
                    .any(|(k, v)| k.eq_ignore_ascii_case("x-upload-id") && v == "u-99"),
                "missing X-Upload-Id in event: {:?}",
                ev.response_headers
            );
            assert_eq!(
                ev.response_body.as_deref(),
                Some(br#"{"saved":true}"#.as_slice())
            );
            break;
        }
        assert_ne!(ev.kind, TransferEventKind::Failed, "upload failed: {ev:?}");
    }

    // 2. Background downloads returning 404 must FAIL and leave destination files untouched.
    for (id, path) in [("dl-404-a", &dl_404_file), ("dl-404-b", &dl_404_new)] {
        mgr.start(TransferSpec {
            id: id.into(),
            direction: TransferDirection::Download,
            method: HttpMethod::Get,
            url: format!("http://127.0.0.1:{port}/missing"),
            headers: Vec::new(),
            file_path: path.to_string_lossy().into_owned(),
            user_initiated: None,
        })
        .unwrap();
        let deadline = Instant::now() + HANG;
        loop {
            let ev = rx
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .unwrap();
            if ev.id == id && ev.kind != TransferEventKind::Progress {
                assert_eq!(
                    ev.kind,
                    TransferEventKind::Failed,
                    "404 download {id} must fail, got {ev:?}"
                );
                assert_eq!(ev.status, Some(404));
                break;
            }
        }
    }
    assert_eq!(std::fs::read(&dl_404_file).unwrap(), b"preserve-me");
    assert!(!dl_404_new.exists());
    drop(mgr);

    // 3. Reopen manager (fresh launch): upload reply status, headers, and body must still be there!
    let mgr2 = AppleTransferBackend::open(
        hooks.transfers,
        &format!("{sid}.relaunch"),
        store_dir.to_str().unwrap(),
    )
    .unwrap();
    let up = mgr2.status("up-1").unwrap().unwrap();
    assert_eq!(up.state, TransferState::Completed);
    assert_eq!(up.status, Some(201));
    assert!(
        up.response_headers
            .iter()
            .any(|(k, v)| k.eq_ignore_ascii_case("x-upload-id") && v == "u-99"),
        "missing X-Upload-Id after relaunch: {:?}",
        up.response_headers
    );
    assert_eq!(
        up.response_body.as_deref(),
        Some(br#"{"saved":true}"#.as_slice())
    );
    let dl = mgr2.status("dl-404-a").unwrap().unwrap();
    assert_eq!(dl.state, TransferState::Failed);
    assert_eq!(dl.status, Some(404));

    drop(mgr2);
    srv.join().unwrap();
}

#[test]
fn item_20_http_error_kinds_classify_timeout_refused_dns_and_tls() {
    let hooks = load_swift_hooks();
    let client = hooks.default.open_client().unwrap();

    // 1. Timeout.
    let silent_listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let silent_port = silent_listener.local_addr().unwrap().port();
    silent_listener.set_nonblocking(true).unwrap();
    let silent_stop = Arc::new(AtomicBool::new(false));
    let ss = silent_stop.clone();
    let silent_srv = std::thread::spawn(move || {
        while !ss.load(Ordering::Relaxed) {
            match silent_listener.accept() {
                Ok((_s, _)) => {
                    while !ss.load(Ordering::Relaxed) {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    break;
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });
    let err = collect_hop(
        &client,
        1,
        HopRequest {
            url: format!("http://127.0.0.1:{silent_port}/slow"),
            origin: Origin::new("http", "127.0.0.1", silent_port),
            method: HttpMethod::Get,
            headers: Vec::new(),
            body: HopBody::Empty,
            dest: HopDest::Stream,
            timeout: HopTimeout::LimitMs(150),
            writes: false,
            report_progress: false,
            tag: 0,
        },
        HANG,
    )
    .err()
    .expect("timeout request must fail");
    assert_eq!(
        err.kind,
        NetErrorKind::Timeout,
        "expected Timeout, got {err:?}"
    );
    silent_stop.store(true, Ordering::Relaxed);
    let _ = silent_srv.join();

    // 2. Connection refused -> NoConnection.
    // Use privileged port 1 on loopback so parallel tests opening hundreds of ephemeral ports
    // cannot rebind the port between close and connect.
    let unused_port: u16 = 1;
    let err = collect_hop(
        &client,
        2,
        HopRequest {
            url: format!("http://127.0.0.1:{unused_port}/"),
            origin: Origin::new("http", "127.0.0.1", unused_port),
            method: HttpMethod::Get,
            headers: Vec::new(),
            body: HopBody::Empty,
            dest: HopDest::Stream,
            timeout: HopTimeout::LimitMs(HANG.as_millis() as u64),
            writes: false,
            report_progress: false,
            tag: 0,
        },
        HANG,
    )
    .err()
    .expect("refused port must fail");
    assert_eq!(
        err.kind,
        NetErrorKind::NoConnection,
        "expected NoConnection, got {err:?}"
    );

    // 3. Unresolvable DNS -> NameNotFound.
    let err = collect_hop(
        &client,
        3,
        HopRequest {
            url: "http://no-such-host.exact-step5b.invalid/".into(),
            origin: Origin::new("http", "no-such-host.exact-step5b.invalid", 80),
            method: HttpMethod::Get,
            headers: Vec::new(),
            body: HopBody::Empty,
            dest: HopDest::Stream,
            timeout: HopTimeout::LimitMs(HANG.as_millis() as u64),
            writes: false,
            report_progress: false,
            tag: 0,
        },
        HANG,
    )
    .err()
    .expect("bad DNS must fail");
    assert_eq!(
        err.kind,
        NetErrorKind::NameNotFound,
        "expected NameNotFound, got {err:?}"
    );

    // 4. Untrusted TLS certificate -> Tls.
    let _ca_guard = BENCH_CA_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    unsafe {
        std::env::remove_var("EXACT_BENCH_CA_DER");
    }
    let server = NodeServer::start(H2_SLOW_READER_JS);
    let tls_port = server.port;

    let err = collect_hop(
        &client,
        4,
        HopRequest {
            url: format!("https://127.0.0.1:{tls_port}/written"),
            origin: Origin::new("https", "127.0.0.1", tls_port),
            method: HttpMethod::Get,
            headers: Vec::new(),
            body: HopBody::Empty,
            dest: HopDest::Stream,
            timeout: HopTimeout::LimitMs(HANG.as_millis() as u64),
            writes: false,
            report_progress: false,
            tag: 0,
        },
        HANG,
    )
    .err()
    .expect("untrusted TLS must fail");
    assert_eq!(err.kind, NetErrorKind::Tls, "expected Tls, got {err:?}");

    drop(client);
}

#[test]
fn item_7_transfers_host_handles_cold_wake_and_warm_attach() {
    let hooks = load_swift_hooks();
    let tmp = tempfile::tempdir().unwrap();
    let id = format!("exact.test.item7.{}", std::process::id());
    let dir = tmp.path().to_str().unwrap();
    let ok =
        unsafe { (hooks.test_bg_session_wake)(id.as_ptr(), id.len(), dir.as_ptr(), dir.len()) };
    assert!(
        ok,
        "ExactLibraryTransfersHost cold wake + warm attach check failed"
    );
}

#[test]
fn a_window_starts_a_transfer_while_one_of_a_closed_window_runs() {
    let hooks = load_swift_hooks();
    let tmp = tempfile::tempdir().unwrap();
    let id = format!("exact.test.reopen.{}", std::process::id());
    let dir = tmp.path().to_str().unwrap();
    let server = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let url = format!("http://{}/", server.local_addr().unwrap());
    std::thread::spawn(move || {
        let mut held = Vec::new();
        for stream in server.incoming() {
            let mut stream = stream.unwrap();
            let request = read_http_request(&mut BufReader::new(stream.try_clone().unwrap()));
            if request.is_some_and(|(_, path, ..)| path != "/held") {
                let reply = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok";
                stream.write_all(reply).unwrap();
            } else {
                held.push(stream);
            }
        }
    });
    let ok = unsafe {
        (hooks.test_bg_session_reopen)(
            id.as_ptr(),
            id.len(),
            dir.as_ptr(),
            dir.len(),
            url.as_ptr(),
            url.len(),
        )
    };
    assert!(ok, "a later transfer did not finish");
}

#[test]
fn item_22_300_open_http_streams_do_not_block_301st_request() {
    let _alone = crate::MANY_CONNECTIONS
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let hooks = load_swift_hooks();
    // Use socket2 with backlog 1024 so 300 simultaneous loopback SYNs are never dropped by
    // macOS's default listen(fd, 128) backlog.
    let sock = socket2::Socket::new(
        socket2::Domain::IPV4,
        socket2::Type::STREAM,
        Some(socket2::Protocol::TCP),
    )
    .unwrap();
    sock.set_reuse_address(true).unwrap();
    sock.bind(&std::net::SocketAddr::from((Ipv4Addr::LOCALHOST, 0)).into())
        .unwrap();
    sock.listen(1024).unwrap();
    let listener: TcpListener = sock.into();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let release = Arc::new(AtomicBool::new(false));
    let stop = Arc::new(AtomicBool::new(false));
    let s_rel = release.clone();
    let s_stop = stop.clone();
    let server = std::thread::spawn(move || {
        while !s_stop.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
                    let rel = s_rel.clone();
                    std::thread::spawn(move || {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(HANG));
                        let mut writer = stream.try_clone().unwrap();
                        let mut reader = BufReader::new(stream);
                        if let Some((_, path, _, _)) = read_http_request(&mut reader) {
                            if path == "/fast" {
                                let _ = writer.write_all(
                                    b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 4\r\nConnection: close\r\n\r\nfast",
                                );
                            } else {
                                let _ = writer.write_all(
                                    b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n2\r\nhi\r\n",
                                );
                                let _ = writer.flush();
                                let deadline = Instant::now() + HANG;
                                while !rel.load(Ordering::Relaxed) && Instant::now() < deadline {
                                    std::thread::sleep(Duration::from_millis(15));
                                }
                                let _ = writer.write_all(b"0\r\n\r\n");
                            }
                        }
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(_) => break,
            }
        }
    });

    let client = hooks.default.open_client().unwrap();
    let heads = Arc::new(AtomicUsize::new(0));
    let (htx, hrx) = mpsc::channel();
    for i in 0..300u64 {
        let h = heads.clone();
        let tx = htx.clone();
        client.start(
            1 + i,
            HopRequest {
                url: format!("http://127.0.0.1:{port}/hold/{i}"),
                origin: Origin::new("http", "127.0.0.1", port),
                method: HttpMethod::Get,
                headers: Vec::new(),
                body: HopBody::Empty,
                dest: HopDest::Stream,
                timeout: HopTimeout::None,
                writes: false,
                report_progress: false,
                tag: 0,
            },
            Arc::new(move |ev| {
                if matches!(ev, HopEvent::Head { .. }) {
                    if h.fetch_add(1, Ordering::AcqRel) + 1 == 300 {
                        let _ = tx.send(());
                    }
                }
            }),
        );
    }
    hrx.recv_timeout(HANG)
        .expect("300 open streams did not all receive Head (hit per-host connection cap!)");

    // Request #301 must complete immediately while all 300 streams remain open!
    let fast = collect_hop(
        &client,
        1000,
        HopRequest {
            url: format!("http://127.0.0.1:{port}/fast"),
            origin: Origin::new("http", "127.0.0.1", port),
            method: HttpMethod::Get,
            headers: Vec::new(),
            body: HopBody::Empty,
            dest: HopDest::Stream,
            timeout: HopTimeout::LimitMs(HANG.as_millis() as u64),
            writes: false,
            report_progress: false,
            tag: 0,
        },
        HANG,
    )
    .expect("301st request was blocked by 300 open streams");
    assert_eq!(fast.status, 200);
    assert_eq!(fast.body, b"fast");

    release.store(true, Ordering::Relaxed);
    drop(client);
    stop.store(true, Ordering::Relaxed);
    server.join().unwrap();
}

#[test]
fn item_23_foreground_upload_and_download_emit_progress() {
    let hooks = load_swift_hooks();
    let tmp = tempfile::tempdir().unwrap();
    let up_path = tmp.path().join("up.bin");
    let down_path = tmp.path().join("down.bin");
    let payload: Vec<u8> = (0..512 * 1024).map(|i| (i % 251) as u8).collect();
    std::fs::write(&up_path, &payload).unwrap();

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let expected = payload.clone();
    let srv = std::thread::spawn(move || {
        for _ in 0..3 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let (_, path, _, body) = read_http_request(&mut reader).unwrap();
            if path == "/down" {
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    expected.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&expected);
            } else {
                assert_eq!(body.len(), expected.len());
                let _ = stream.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
                );
            }
        }
    });

    let client = hooks.default.open_client().unwrap();

    // 1. File upload progress.
    let up_prog = Arc::new(Mutex::new(Vec::<(u64, Option<u64>)>::new()));
    let up_p = up_prog.clone();
    let (tx, rx) = mpsc::channel();
    let c = client.clone();
    client.start(
        1,
        HopRequest {
            url: format!("http://127.0.0.1:{port}/up-file"),
            origin: Origin::new("http", "127.0.0.1", port),
            method: HttpMethod::Put,
            headers: Vec::new(),
            body: HopBody::File {
                path: up_path.to_string_lossy().into_owned(),
                start: 0,
                length: None,
            },
            dest: HopDest::Stream,
            timeout: HopTimeout::Idle,
            writes: true,
            report_progress: true,
            tag: 0,
        },
        Arc::new(move |ev| match ev {
            HopEvent::Progress {
                upload: true,
                bytes_done,
                bytes_total,
            } => up_p.lock().unwrap().push((bytes_done, bytes_total)),
            HopEvent::Chunk { done: true, .. } => {
                let _ = tx.send(Ok(()));
            }
            HopEvent::Chunk { done: false, .. } => c.read_next(1),
            HopEvent::Failed(e) => {
                let _ = tx.send(Err(e.message));
            }
            _ => {}
        }),
    );
    rx.recv_timeout(HANG).unwrap().unwrap();
    let samples = up_prog.lock().unwrap().clone();
    assert!(
        !samples.is_empty() && samples.last().unwrap().0 == payload.len() as u64,
        "missing file upload progress: {samples:?}"
    );

    // 2. Streaming body upload progress.
    let st_prog = Arc::new(Mutex::new(Vec::<(u64, Option<u64>)>::new()));
    let st_p = st_prog.clone();
    let (tx, rx) = mpsc::channel();
    let c = client.clone();
    let sent = Arc::new(AtomicUsize::new(0));
    let pay_c = payload.clone();
    client.start(
        2,
        HopRequest {
            url: format!("http://127.0.0.1:{port}/up-stream"),
            origin: Origin::new("http", "127.0.0.1", port),
            method: HttpMethod::Put,
            headers: Vec::new(),
            body: HopBody::Stream {
                length: Some(payload.len() as u64),
            },
            dest: HopDest::Stream,
            timeout: HopTimeout::Idle,
            writes: true,
            report_progress: true,
            tag: 0,
        },
        Arc::new(move |ev| match ev {
            HopEvent::BodyWant { max_bytes } => {
                let at = sent.load(Ordering::Relaxed);
                if at < pay_c.len() {
                    let take = (pay_c.len() - at).min(max_bytes.max(65536));
                    sent.store(at + take, Ordering::Relaxed);
                    c.push_body(2, pay_c[at..at + take].to_vec(), at + take >= pay_c.len());
                } else {
                    c.push_body(2, Vec::new(), true);
                }
            }
            HopEvent::Progress {
                upload: true,
                bytes_done,
                bytes_total,
            } => st_p.lock().unwrap().push((bytes_done, bytes_total)),
            HopEvent::Chunk { done: true, .. } => {
                let _ = tx.send(Ok(()));
            }
            HopEvent::Chunk { done: false, .. } => c.read_next(2),
            HopEvent::Failed(e) => {
                let _ = tx.send(Err(e.message));
            }
            _ => {}
        }),
    );
    rx.recv_timeout(HANG).unwrap().unwrap();
    let samples = st_prog.lock().unwrap().clone();
    assert!(
        !samples.is_empty() && samples.last().unwrap().0 == payload.len() as u64,
        "missing streaming upload progress: {samples:?}"
    );

    // 3. Direct file download progress.
    let dl_prog = Arc::new(Mutex::new(Vec::<(u64, Option<u64>)>::new()));
    let dl_p = dl_prog.clone();
    let (tx, rx) = mpsc::channel();
    client.start(
        3,
        HopRequest {
            url: format!("http://127.0.0.1:{port}/down"),
            origin: Origin::new("http", "127.0.0.1", port),
            method: HttpMethod::Get,
            headers: Vec::new(),
            body: HopBody::Empty,
            dest: HopDest::File {
                path: down_path.to_string_lossy().into_owned(),
            },
            timeout: HopTimeout::Idle,
            writes: false,
            report_progress: true,
            tag: 0,
        },
        Arc::new(move |ev| match ev {
            HopEvent::Progress {
                upload: false,
                bytes_done,
                bytes_total,
            } => dl_p.lock().unwrap().push((bytes_done, bytes_total)),
            HopEvent::FileDone { bytes_written } => {
                let _ = tx.send(Ok(bytes_written));
            }
            HopEvent::Failed(e) => {
                let _ = tx.send(Err(e.message));
            }
            _ => {}
        }),
    );
    let written = rx.recv_timeout(HANG).unwrap().unwrap();
    assert_eq!(written, payload.len() as u64);
    let samples = dl_prog.lock().unwrap().clone();
    assert!(
        !samples.is_empty()
            && samples.last().unwrap().0 == payload.len() as u64
            && samples.last().unwrap().1 == Some(payload.len() as u64),
        "missing file download progress: {samples:?}"
    );

    drop(client);
    srv.join().unwrap();
}
