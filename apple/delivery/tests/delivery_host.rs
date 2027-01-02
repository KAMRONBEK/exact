use exact_apple_delivery::{
    activate_with_clock, apply_update_with_clock, exact_delivery_abandon, exact_delivery_activate,
    exact_delivery_apply_update, exact_delivery_close, exact_delivery_crash_marker_mark,
    exact_delivery_crash_marker_release, exact_delivery_crash_marker_retain, exact_delivery_error,
    exact_delivery_has_boot_attempt, exact_delivery_is_staged, exact_delivery_launch_sequence,
    exact_delivery_mark_abnormal_exit, exact_delivery_mark_clean_exit,
    exact_delivery_mark_first_pixel, exact_delivery_mark_healthy, exact_delivery_open,
    exact_delivery_open_asset, exact_delivery_open_bootstrap, exact_delivery_open_with_prior,
    exact_delivery_read_active_asset, exact_delivery_reject_launch,
    exact_delivery_report_unhealthy, exact_delivery_resume, exact_delivery_stage_blob_file,
    exact_delivery_stage_metadata, exact_delivery_status, exact_delivery_suspend, BootstrapTrust,
    HostConfig, SignedUpdateBundle, SignedUpdateMetadata,
};
use exact_delivery::{encode_hex, BinaryEnvelope, Blob, BundleManifest, DeliveryBootstrap, Schema};
use ring::signature::{Ed25519KeyPair, KeyPair};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};
#[cfg(target_os = "macos")]
use std::{
    io::{Read, Write},
    net::TcpListener,
    time::Duration,
};

#[cfg(target_os = "macos")]
#[path = "delivery_host/swift_host.rs"]
mod swift_host;

const DOMAIN: &str = "app.exact.apple";
const CHANNEL: &str = "prod";
const TARGET: &str = "ios-arm64";

fn current_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

struct Keys {
    root: Ed25519KeyPair,
    targets: Ed25519KeyPair,
    timestamp: Ed25519KeyPair,
}

impl Keys {
    fn generate() -> Self {
        let mk = |seed: u8| Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap();
        Self {
            root: mk(31),
            targets: mk(32),
            timestamp: mk(33),
        }
    }
}

fn sha256(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn hex_bytes(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn key_id(pair: &Ed25519KeyPair) -> String {
    encode_hex(sha256(pair.public_key().as_ref()))
}

fn sign_envelope(payload: &str, signer: &Ed25519KeyPair) -> String {
    let sig = signer.sign(payload.as_bytes());
    format!(
        "{payload}\n---\nsig {} {}\n",
        key_id(signer),
        hex_bytes(sig.as_ref())
    )
}

/// Preserves the 64-hex `key_id` intact and flips one hex nibble inside the 128-hex signature.
fn flip_signature_nibble(envelope: &str) -> String {
    let (payload, sig_block) = envelope.split_once("\n---\n").unwrap();
    let mut parts = sig_block.trim().split(' ');
    let tag = parts.next().unwrap();
    let kid = parts.next().unwrap();
    let sig_hex = parts.next().unwrap();
    assert_eq!(tag, "sig");
    assert_eq!(kid.len(), 64);
    assert_eq!(sig_hex.len(), 128);
    let flipped = if sig_hex.starts_with('0') { '1' } else { '0' };
    format!("{payload}\n---\nsig {kid} {flipped}{}\n", &sig_hex[1..])
}

fn build_root(keys: &Keys, version: u64, issued_at: u64) -> String {
    let rk = format!(
        "{} {}",
        key_id(&keys.root),
        hex_bytes(keys.root.public_key().as_ref())
    );
    let tk = format!(
        "{} {}",
        key_id(&keys.targets),
        hex_bytes(keys.targets.public_key().as_ref())
    );
    let ts = format!(
        "{} {}",
        key_id(&keys.timestamp),
        hex_bytes(keys.timestamp.public_key().as_ref())
    );
    let body = format!(
        "exact-trust-v1:root\n\
         domain {DOMAIN}\n\
         channel {CHANNEL}\n\
         version {version}\n\
         issued_at {issued_at}\n\
         expires_at {}\n\
         freshness automated:86400\n\
         max_targets_validity 86400\n\
         root_threshold 1\n\
         root_keys 1\n\
         {rk}\n\
         targets_threshold 1\n\
         targets_keys 1\n\
         {tk}\n\
         timestamp_threshold 1\n\
         timestamp_keys 1\n\
         {ts}",
        issued_at + 86_400 * 90
    );
    sign_envelope(&body, &keys.root)
}

fn build_timestamp(keys: &Keys, sequence: u64, issued_at: u64, targets: &str) -> String {
    let targets_sha = encode_hex(sha256(targets.as_bytes()));
    let body = format!(
        "exact-trust-v1:timestamp\n\
         domain {DOMAIN}\n\
         channel {CHANNEL}\n\
         timestamp_seq {sequence}\n\
         issued_at {issued_at}\n\
         expires_at {}\n\
         targets_sequence {sequence}\n\
         targets_sha256 {targets_sha}",
        issued_at + 3_600
    );
    sign_envelope(&body, &keys.timestamp)
}

fn build_signed_bundle(
    keys: &Keys,
    sequence: u64,
    issued_at: u64,
    plan_bytes: &[u8],
) -> SignedUpdateBundle {
    build_release(keys, sequence, issued_at, plan_bytes, None)
}

fn build_release(
    keys: &Keys,
    sequence: u64,
    issued_at: u64,
    plan_bytes: &[u8],
    bytecode: Option<&[u8]>,
) -> SignedUpdateBundle {
    let mut assets = BTreeMap::new();
    let mut blobs = BTreeMap::new();
    let mut add = |name: &str, bytes: &[u8]| {
        let sha256 = sha256(bytes);
        assets.insert(
            name.to_owned(),
            Blob {
                sha256,
                bytes: bytes.len() as u64,
            },
        );
        blobs.insert(encode_hex(sha256), bytes.to_vec());
    };
    add("app.plan", plan_bytes);
    add("plan.bin", plan_bytes);
    if plan_bytes == b"swift-v2" {
        add(
            "assets/icon.png",
            include_bytes!("../../tool/tests/navigation/panes/assets/mark.png"),
        );
        add("ExactImages/assets/star.svg.png", b"one");
        add("ExactImages/assets/star.svg.3x.png", b"three");
        add("ExactImages/assets/moon.svg.png", b"one");
    }
    if sequence != 3 {
        add("assets/mark.png", plan_bytes);
    }
    if let Some(bytes) = bytecode {
        add("app.ibc", bytes);
    }
    let manifest = BundleManifest {
        target: TARGET.to_string(),
        runtime_abi: 1,
        plan_format: 1,
        grants: BTreeSet::new(),
        linked_capabilities: BTreeSet::new(),
        schema: Schema {
            min_read: 1,
            max_read: 2,
            writes: 1,
        },
        assets,
        plan_requirements: None,
    };
    let manifest_text = serde_json::to_string(&manifest).unwrap();
    let manifest_sha = encode_hex(sha256(manifest_text.as_bytes()));
    let targets_body = format!(
        "exact-trust-v1:targets\n\
         domain {DOMAIN}\n\
         channel {CHANNEL}\n\
         sequence {sequence}\n\
         issued_at {issued_at}\n\
         expires_at {}\n\
         target {TARGET}\n\
         commit {:040x}\n\
         manifest_sha256 {manifest_sha}\n\
         manifest_bytes {}",
        issued_at + 3_600,
        sequence,
        manifest_text.len()
    );
    let targets = sign_envelope(&targets_body, &keys.targets);
    let timestamp = build_timestamp(keys, sequence, issued_at, &targets);
    SignedUpdateBundle {
        root_chain: Vec::new(),
        timestamp: Some(timestamp),
        targets,
        manifest: manifest_text,
        blobs,
    }
}

fn forge_bundle_signature(
    keys: &Keys,
    bundle: &SignedUpdateBundle,
    seq: u64,
    issued_at: u64,
) -> SignedUpdateBundle {
    let forged_targets = flip_signature_nibble(&bundle.targets);
    let timestamp = build_timestamp(keys, seq, issued_at, &forged_targets);
    SignedUpdateBundle {
        root_chain: bundle.root_chain.clone(),
        timestamp: Some(timestamp),
        targets: forged_targets,
        manifest: bundle.manifest.clone(),
        blobs: bundle.blobs.clone(),
    }
}

fn make_config(
    store_dir: &Path,
    embedded_dir: &Path,
    keys: &Keys,
    base_now: u64,
    embedded_plan: &[u8],
) -> Vec<u8> {
    fs::create_dir_all(embedded_dir).unwrap();
    fs::write(embedded_dir.join("app.plan"), embedded_plan).unwrap();
    let mut embedded_assets = BTreeMap::new();
    embedded_assets.insert(
        "app.plan".to_string(),
        Blob {
            sha256: sha256(embedded_plan),
            bytes: embedded_plan.len() as u64,
        },
    );
    let cfg = HostConfig {
        store_root: store_dir.join("delivery-store"),
        embedded_dir: embedded_dir.to_path_buf(),
        envelope: BinaryEnvelope {
            target: TARGET.to_string(),
            runtime_abi: 1,
            plan_format: 1,
            grants: BTreeSet::new(),
            linked_capabilities: BTreeSet::new(),
            min_schema_version: 1,
            embedded_bundle_id: "apple-v1".to_string(),
            plan_format_contract: None,
        },
        embedded_schema: Schema {
            min_read: 1,
            max_read: 2,
            writes: 1,
        },
        embedded_assets,
        bootstrap: BootstrapTrust {
            domain: DOMAIN.to_string(),
            channel: CHANNEL.to_string(),
            root_version: 1,
            root_text: build_root(keys, 1, base_now),
            targets_seq_floor: 0,
            time_floor: base_now,
        },
        schema_version: 1,
    };
    serde_json::to_vec(&cfg).unwrap()
}

#[cfg(target_os = "macos")]
struct MockServer {
    base_url: String,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

#[cfg(target_os = "macos")]
impl MockServer {
    fn start(routes: BTreeMap<String, (u16, Vec<u8>, Option<String>)>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);
        let handle = thread::spawn(move || {
            let mut published = false;
            while !stop_flag.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        let mut req = [0u8; 2048];
                        let n = stream.read(&mut req).unwrap_or(0);
                        let first = std::str::from_utf8(&req[..n])
                            .unwrap_or("")
                            .lines()
                            .next()
                            .unwrap_or("");
                        let path = first.split_whitespace().nth(1).unwrap_or("/");
                        let path =
                            if path == "/live.json" && std::mem::replace(&mut published, true) {
                                "/metadata.json"
                            } else {
                                path
                            };
                        if let Some((status, body, location)) = routes.get(path) {
                            let loc_hdr = location
                                .as_ref()
                                .map(|l| format!("Location: {l}\r\n"))
                                .unwrap_or_default();
                            let header = format!(
                                "HTTP/1.1 {status} OK\r\n{loc_hdr}Content-Length: {}\r\nConnection: close\r\n\r\n",
                                body.len()
                            );
                            let _ = stream.write_all(header.as_bytes());
                            let _ = stream.write_all(body);
                            let _ = stream.flush();
                        } else {
                            let _ = stream.write_all(
                                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                            );
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            base_url: format!("http://{addr}"),
            stop,
            handle: Some(handle),
        }
    }

    fn shutdown(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

#[cfg(target_os = "macos")]
impl Drop for MockServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

unsafe fn read_c_bytes<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if len == 0 {
        &[]
    } else {
        std::slice::from_raw_parts(ptr, len)
    }
}

unsafe fn last_error_string(h: *mut std::ffi::c_void) -> String {
    let mut len = 0;
    let ptr = exact_delivery_error(h, &mut len);
    String::from_utf8_lossy(read_c_bytes(ptr, len)).into_owned()
}

#[test]
fn apple_c_abi_handles_null_and_empty_inputs_without_ub() {
    let tmp = tempfile::tempdir().unwrap();
    let keys = Keys::generate();
    let base_now = current_unix_secs() - 60;
    let cfg = make_config(
        tmp.path(),
        &tmp.path().join("embedded"),
        &keys,
        base_now,
        b"plan-v1",
    );

    unsafe {
        // Null handle must fail cleanly across every entry point.
        let (mut p, mut n) = (std::ptr::null(), 99);
        assert!(!exact_delivery_status(std::ptr::null_mut(), &mut p, &mut n));
        assert!(p.is_null() && n == 0);
        assert!(!exact_delivery_open_asset(
            std::ptr::null_mut(),
            std::ptr::null(),
            0,
            &mut p,
            &mut n
        ));
        assert!(!exact_delivery_mark_first_pixel(std::ptr::null_mut(), 0));
        assert!(!exact_delivery_mark_healthy(std::ptr::null_mut(), 0));
        assert!(!exact_delivery_mark_abnormal_exit(std::ptr::null_mut(), 0));
        assert!(!exact_delivery_mark_clean_exit(std::ptr::null_mut()));
        assert!(exact_delivery_crash_marker_retain(std::ptr::null_mut()).is_null());
        assert!(!exact_delivery_crash_marker_mark(std::ptr::null(), 0));
        exact_delivery_crash_marker_release(std::ptr::null_mut());
        assert!(!exact_delivery_suspend(std::ptr::null_mut()));
        assert!(!exact_delivery_resume(std::ptr::null_mut()));
        assert!(!exact_delivery_abandon(std::ptr::null_mut()));
        assert!(!exact_delivery_reject_launch(std::ptr::null_mut()));
        assert!(!exact_delivery_report_unhealthy(
            std::ptr::null_mut(),
            std::ptr::null(),
            0,
            0,
            &mut p,
            &mut n
        ));
        assert!(!exact_delivery_apply_update(
            std::ptr::null_mut(),
            std::ptr::null(),
            0,
            base_now
        ));
        let mut err_len = 7;
        assert!(exact_delivery_error(std::ptr::null_mut(), &mut err_len).is_null());
        assert_eq!(err_len, 0);
        exact_delivery_close(std::ptr::null_mut());

        // Null pointer + zero length on open_asset / report_unhealthy must not trigger UB.
        let h = exact_delivery_open(cfg.as_ptr(), cfg.len());
        assert!(!exact_delivery_open_asset(
            h,
            std::ptr::null(),
            0,
            &mut p,
            &mut n
        ));
        assert!(!exact_delivery_open_asset(
            h,
            std::ptr::null(),
            4,
            &mut p,
            &mut n
        ));
        assert!(last_error_string(h).contains("null pointer"));
        assert!(exact_delivery_report_unhealthy(
            h,
            std::ptr::null(),
            0,
            0,
            &mut p,
            &mut n
        ));
        assert!(!exact_delivery_report_unhealthy(
            h,
            std::ptr::null(),
            3,
            0,
            &mut p,
            &mut n
        ));
        assert!(last_error_string(h).contains("null pointer"));

        {
            use exact_apple_delivery::exact_delivery_check_stage;
            extern "C" fn accept(_: *const u8, _: usize, _: *const u8, _: usize) -> bool {
                true
            }
            let failed = exact_delivery_open(std::ptr::null(), 0);
            let reason = last_error_string(failed);
            let digest = [b'0'; 64];
            for handle in [std::ptr::null_mut(), failed] {
                assert!(!exact_delivery_check_stage(
                    handle,
                    1,
                    digest.as_ptr(),
                    64,
                    false,
                    false,
                    accept
                ));
            }
            assert_eq!(last_error_string(failed), reason);
            exact_delivery_close(failed);
            assert!(!exact_delivery_check_stage(
                h,
                1,
                digest.as_ptr(),
                63,
                false,
                false,
                accept
            ));
            assert!(last_error_string(h).contains("invalid manifest_sha256 hex"));
        }

        assert!(!exact_apple_delivery::exact_delivery_stage_bundle(
            h,
            std::ptr::null(),
            4,
            base_now,
            &mut p,
            &mut n
        ));
        assert!(p.is_null() && n == 0);
        assert!(last_error_string(h).contains("null pointer"));

        // Zero host clock must be loudly refused.
        let v2 = build_signed_bundle(&keys, 2, base_now + 10, b"plan-v2");
        let v2_json = serde_json::to_vec(&v2).unwrap();
        assert!(!exact_delivery_apply_update(
            h,
            v2_json.as_ptr(),
            v2_json.len(),
            0
        ));
        assert!(last_error_string(h).contains("clock") || last_error_string(h).contains("Clock"));

        // Attacker-supplied bundle.now must be refused by deny_unknown_fields.
        let mut with_now: serde_json::Value = serde_json::to_value(&v2).unwrap();
        with_now["now"] = serde_json::json!(base_now + 10);
        let with_now_bytes = serde_json::to_vec(&with_now).unwrap();
        assert!(!exact_delivery_apply_update(
            h,
            with_now_bytes.as_ptr(),
            with_now_bytes.len(),
            base_now + 10
        ));
        assert!(last_error_string(h).contains("unknown field"));

        exact_delivery_close(h);
    }
}

/// A clock that reads `valid` while the recovery's pin is free and `expired` once it is held:
/// activation pins the recovery while it verifies it, and holds the pin until it commits.
/// `pinned` records that the clock was read with the pin held.
fn recovery_clock(
    pin: &Path,
    valid: u64,
    expired: u64,
    pinned: &Arc<AtomicBool>,
) -> impl FnOnce() -> Option<u64> {
    let (pin, pinned) = (pin.to_path_buf(), pinned.clone());
    move || {
        let held = fs::File::open(&pin).unwrap().try_lock().is_err();
        pinned.store(held, Ordering::SeqCst);
        Some(if held { expired } else { valid })
    }
}

/// Metadata valid when a bridge is entered that expires while activation verifies the
/// recovery is refused, and the healthy release stays selected: both bridges read the clock
/// when activation asks for it, after the recovery is verified.
#[test]
fn metadata_expiring_during_recovery_verification_is_refused_at_activation() {
    let tmp = tempfile::tempdir().unwrap();
    let keys = Keys::generate();
    let now = current_unix_secs();
    let cfg = make_config(
        tmp.path(),
        &tmp.path().join("embedded"),
        &keys,
        now - 120,
        b"plan-v1",
    );
    let launch = |expected: u64| unsafe {
        let h = exact_delivery_open(cfg.as_ptr(), cfg.len());
        let (mut p, mut n) = (std::ptr::null(), 0);
        assert!(exact_delivery_status(h, &mut p, &mut n));
        let status: serde_json::Value = serde_json::from_slice(read_c_bytes(p, n)).unwrap();
        assert_eq!(status["sequence"], expected);
        h
    };
    // v2 becomes the healthy release a candidate falls back to.
    let v2 = build_signed_bundle(&keys, 2, now - 60, b"plan-v2");
    let v2_json = serde_json::to_vec(&v2).unwrap();
    let pin = tmp
        .path()
        .join("delivery-store/releases")
        .join(encode_hex(sha256(v2.manifest.as_bytes())))
        .join("pin");
    unsafe {
        let h = exact_delivery_open(cfg.as_ptr(), cfg.len());
        assert!(exact_delivery_apply_update(
            h,
            v2_json.as_ptr(),
            v2_json.len(),
            now
        ));
        exact_delivery_close(h);
    }
    let v3 = build_signed_bundle(&keys, 3, now - 30, b"plan-v3");
    let v3_json = serde_json::to_vec(&v3).unwrap();
    let (valid, expired) = (now - 30 + 3_590, now - 30 + 3_610);
    let pinned = Arc::new(AtomicBool::new(false));
    unsafe {
        let h = launch(2);
        assert!(exact_delivery_mark_first_pixel(h, 1_000));
        assert!(exact_delivery_mark_healthy(h, 31_000));
        // Suspending drops this launch's pin on v2: only activation's recovery pin holds it.
        assert!(exact_delivery_suspend(h));
        let meta_json = serde_json::to_vec(&SignedUpdateMetadata {
            root_chain: v3.root_chain.clone(),
            timestamp: v3.timestamp.clone(),
            targets: v3.targets.clone(),
            manifest: v3.manifest.clone(),
        })
        .unwrap();
        let (mut p, mut n) = (std::ptr::null(), 0);
        assert!(
            exact_delivery_stage_metadata(
                h,
                meta_json.as_ptr(),
                meta_json.len(),
                now,
                &mut p,
                &mut n
            ),
            "{}",
            last_error_string(h)
        );
        let staged: serde_json::Value = serde_json::from_slice(read_c_bytes(p, n)).unwrap();
        let seq = staged["sequence"].as_u64().unwrap();
        let manifest_sha = staged["manifest_sha256"].as_str().unwrap().to_string();
        for blob in staged["missing_blobs"].as_array().unwrap() {
            let digest = blob["sha256"].as_str().unwrap();
            let file = tmp.path().join(format!("download-{digest}"));
            fs::write(&file, &v3.blobs[digest]).unwrap();
            let path = file.display().to_string();
            assert!(exact_delivery_stage_blob_file(
                h,
                seq,
                manifest_sha.as_ptr(),
                manifest_sha.len(),
                digest.as_ptr(),
                digest.len(),
                path.as_ptr(),
                path.len(),
            ));
        }
        let clock = recovery_clock(&pin, valid, expired, &pinned);
        assert!(!activate_with_clock(
            h,
            seq,
            manifest_sha.as_ptr(),
            manifest_sha.len(),
            clock
        ));
        let streamed = last_error_string(h);
        assert!(streamed.contains("Expired"), "{streamed}");
        assert!(
            pinned.swap(false, Ordering::SeqCst),
            "read with the recovery pinned"
        );

        let clock = recovery_clock(&pin, valid, expired, &pinned);
        assert!(!apply_update_with_clock(
            h,
            v3_json.as_ptr(),
            v3_json.len(),
            now,
            clock
        ));
        let inline = last_error_string(h);
        assert!(inline.contains("Expired"), "{inline}");
        assert!(
            pinned.load(Ordering::SeqCst),
            "read with the recovery pinned"
        );
        exact_delivery_close(h);
    }
    unsafe {
        let h = launch(2);
        assert!(exact_delivery_suspend(h));
        let at_valid = || Some(valid);
        assert!(
            apply_update_with_clock(h, v3_json.as_ptr(), v3_json.len(), now, at_valid),
            "{}",
            last_error_string(h)
        );
        exact_delivery_close(h);
        exact_delivery_close(launch(3));
    }
}

#[cfg(feature = "refusals")]
unsafe fn refusal(h: *mut std::ffi::c_void, reason: &str, seq: u64) {
    let (mut actual, mut n) = (0, 0);
    let p = exact_apple_delivery::exact_delivery_refused(h, &mut actual, &mut n);
    assert_eq!((read_c_bytes(p, n), actual), (reason.as_bytes(), seq));
}

#[test]
fn apple_delivery_c_abi_lifecycle_crash_marker_rollback_and_seeded_refusals() {
    let tmp = tempfile::tempdir().unwrap();
    let keys = Keys::generate();
    let base_now = current_unix_secs() - 120;
    let cfg = make_config(
        tmp.path(),
        &tmp.path().join("embedded"),
        &keys,
        base_now,
        b"plan-v1",
    );

    #[cfg(feature = "refusals")]
    let fail_write = |h| {
        let path = tmp.path().join("delivery-store/refused.json");
        let backup = path.with_extension("saved");
        if path.exists() {
            fs::rename(&path, &backup).unwrap();
        }
        fs::create_dir(&path).unwrap();
        unsafe { exact_apple_delivery::exact_delivery_transfer_failed(h, 0, true, false) };
        fs::remove_dir(&path).unwrap();
        if backup.exists() {
            fs::rename(backup, path).unwrap();
        }
        unsafe { refusal(h, "storage", 0) };
    };

    // 1. Launch embedded -> verify embedded asset -> refuse genuine forged Ed25519 signature -> stage v2 via two-phase streaming.
    unsafe {
        let h = exact_delivery_open(cfg.as_ptr(), cfg.len());
        let (mut p, mut n) = (std::ptr::null(), 0);
        assert!(exact_delivery_status(h, &mut p, &mut n));
        let status: serde_json::Value = serde_json::from_slice(read_c_bytes(p, n)).unwrap();
        assert_eq!(status["kind"], "embedded");

        let name = b"app.plan";
        assert!(exact_delivery_open_asset(
            h,
            name.as_ptr(),
            name.len(),
            &mut p,
            &mut n
        ));
        assert_eq!(read_c_bytes(p, n), b"plan-v1");

        #[cfg(feature = "refusals")]
        {
            refusal(h, "", 0);
            fail_write(h);
            assert!(exact_delivery_report_unhealthy(
                h,
                b"fault".as_ptr(),
                5,
                100,
                &mut p,
                &mut n
            ));
            refusal(h, "storage", 0);
        }
        // W1 seeded refusal: flip one nibble in the 128-hex Ed25519 signature (keeping key_id intact & recomputing timestamp).
        let valid_v2 = build_signed_bundle(&keys, 2, base_now + 10, b"plan-forged");
        let forged = forge_bundle_signature(&keys, &valid_v2, 2, base_now + 10);
        let forged_json = serde_json::to_vec(&forged).unwrap();
        assert!(
            !exact_delivery_apply_update(h, forged_json.as_ptr(), forged_json.len(), base_now + 10),
            "forged Ed25519 signature must be refused"
        );
        let err = last_error_string(h);
        assert!(
            err.contains("InsufficientSignatures"),
            "expected InsufficientSignatures refusal, got: {err}"
        );

        #[cfg(feature = "refusals")]
        refusal(h, "signature", 0);
        // Two-phase streaming update for v2: verify bounded metadata first, then stage missing blob, then activate.
        let v2 = build_signed_bundle(&keys, 2, base_now + 20, b"plan-v2");
        let meta = SignedUpdateMetadata {
            root_chain: v2.root_chain.clone(),
            timestamp: v2.timestamp.clone(),
            targets: v2.targets.clone(),
            manifest: v2.manifest.clone(),
        };
        let meta_json = serde_json::to_vec(&meta).unwrap();
        assert!(exact_delivery_stage_metadata(
            h,
            meta_json.as_ptr(),
            meta_json.len(),
            base_now + 20,
            &mut p,
            &mut n
        ));
        let staged: serde_json::Value = serde_json::from_slice(read_c_bytes(p, n)).unwrap();
        let seq = staged["sequence"].as_u64().unwrap();
        let manifest_sha = staged["manifest_sha256"].as_str().unwrap();
        for blob in staged["missing_blobs"].as_array().unwrap() {
            let digest = blob["sha256"].as_str().unwrap();
            let file = tmp.path().join(format!("download-{digest}"));
            let path = file.display().to_string();
            // A truncated download is refused against the signed length; the full file stages.
            fs::write(&file, &v2.blobs[digest][1..]).unwrap();
            let stage = |path: &str| {
                exact_delivery_stage_blob_file(
                    h,
                    seq,
                    manifest_sha.as_ptr(),
                    manifest_sha.len(),
                    digest.as_ptr(),
                    digest.len(),
                    path.as_ptr(),
                    path.len(),
                )
            };
            assert!(!stage(&path), "a truncated blob file must be refused");
            #[cfg(feature = "refusals")]
            refusal(h, "content", 2);
            assert!(!stage(""), "an empty blob path must be refused");
            fs::write(&file, &v2.blobs[digest]).unwrap();
            assert!(stage(&path), "{}", last_error_string(h));
        }
        assert!(exact_delivery_activate(
            h,
            seq,
            manifest_sha.as_ptr(),
            manifest_sha.len()
        ));
        assert_eq!(
            exact_delivery_launch_sequence(h),
            0,
            "activation keeps the embedded plan running"
        );
        assert_eq!(picture(h).unwrap(), None);
        exact_delivery_close(h);
    }

    // 2. Two armed pre-pixel exits of v2: the first counts as abnormal, so only the host's
    // OsTermination classification of the second keeps v2 from being demoted.
    let launch_v2 = |resume_first: bool| unsafe {
        let h = exact_delivery_open(cfg.as_ptr(), cfg.len());
        let (mut p, mut n) = (std::ptr::null(), 0);
        assert!(exact_delivery_status(h, &mut p, &mut n));
        let status: serde_json::Value = serde_json::from_slice(read_c_bytes(p, n)).unwrap();
        assert_eq!(status["kind"], "staged");
        assert_eq!(status["sequence"], 2);
        assert_eq!(exact_delivery_launch_sequence(h), 2);
        if resume_first {
            assert!(exact_delivery_suspend(h));
            assert!(exact_delivery_resume(h));
        }
        exact_delivery_close(h);
        status["boot_id"].as_u64().unwrap()
    };
    launch_v2(true);
    let v2_boot_id = launch_v2(false);

    unsafe {
        let h = exact_delivery_open_with_prior(cfg.as_ptr(), cfg.len(), v2_boot_id);
        let (mut p, mut n) = (std::ptr::null(), 0);
        assert!(exact_delivery_status(h, &mut p, &mut n));
        let status: serde_json::Value = serde_json::from_slice(read_c_bytes(p, n)).unwrap();
        assert_eq!(
            status["sequence"], 2,
            "an OS termination of the matching boot must not count toward demotion"
        );
        let name = b"app.plan";
        assert!(exact_delivery_open_asset(
            h,
            name.as_ptr(),
            name.len(),
            &mut p,
            &mut n
        ));
        assert_eq!(read_c_bytes(p, n), b"plan-v2");

        assert!(exact_delivery_mark_first_pixel(h, 1_000));
        assert!(!exact_delivery_mark_healthy(h, 5_000));
        assert!(exact_delivery_mark_healthy(h, 31_000));

        // W1 seeded refusal: downgraded sequence below floor 2 is refused.
        let downgrade = build_signed_bundle(&keys, 1, base_now + 30, b"plan-old");
        let down_json = serde_json::to_vec(&downgrade).unwrap();
        assert!(!exact_delivery_apply_update(
            h,
            down_json.as_ptr(),
            down_json.len(),
            base_now + 30
        ));

        #[cfg(feature = "refusals")]
        refusal(h, "sequence", 1);
        // Stage signed v3.
        let v3 = build_signed_bundle(&keys, 3, base_now + 40, b"plan-v3-bad");
        let v3_json = serde_json::to_vec(&v3).unwrap();
        assert!(exact_delivery_apply_update(
            h,
            v3_json.as_ptr(),
            v3_json.len(),
            base_now + 40
        ));
        assert_eq!(picture(h).unwrap().as_deref(), Some(&b"plan-v2"[..]));
        exact_delivery_close(h);
    }

    // 3. Two post-first-pixel crashes written through a retained crash-marker handle, from
    // another thread while the session handle is in use and after it is closed, roll back to v2.
    for attempt in 0..2 {
        unsafe {
            let h = exact_delivery_open(cfg.as_ptr(), cfg.len());
            let (mut p, mut n) = (std::ptr::null(), 0);
            assert!(exact_delivery_status(h, &mut p, &mut n));
            let status: serde_json::Value = serde_json::from_slice(read_c_bytes(p, n)).unwrap();
            assert_eq!(status["sequence"], 3, "attempt {attempt} launches v3");
            assert_eq!(picture(h).unwrap(), None);
            let marker = exact_delivery_crash_marker_retain(h) as usize;
            assert_ne!(marker, 0);
            let writer = thread::spawn(move || {
                (0..200).all(|_| exact_delivery_crash_marker_mark(marker as *const _, 500))
            });
            for _ in 0..200 {
                assert!(exact_delivery_status(h, &mut p, &mut n));
            }
            assert!(
                writer.join().unwrap(),
                "pre-pixel marks write while the session works"
            );
            assert!(exact_delivery_mark_first_pixel(h, 1_000));
            exact_delivery_close(h);
            assert!(
                exact_delivery_crash_marker_mark(marker as *const _, 2_500),
                "a retained marker writes after its session handle is closed"
            );
            exact_delivery_crash_marker_release(marker as *mut _);
        }
    }

    // 4. Third launch automatically rolls back to healthy v2; stage v4 and test report_unhealthy updates live status & asset!
    unsafe {
        let h = exact_delivery_open(cfg.as_ptr(), cfg.len());
        let (mut p, mut n) = (std::ptr::null(), 0);
        assert!(exact_delivery_status(h, &mut p, &mut n));
        let status: serde_json::Value = serde_json::from_slice(read_c_bytes(p, n)).unwrap();
        assert_eq!(status["kind"], "staged");
        assert_eq!(status["sequence"], 2);
        #[cfg(feature = "refusals")]
        refusal(h, "boot", 3);
        let v4 = build_signed_bundle(&keys, 4, base_now + 50, b"plan-v4");
        let v4_json = serde_json::to_vec(&v4).unwrap();
        assert!(exact_delivery_apply_update(
            h,
            v4_json.as_ptr(),
            v4_json.len(),
            base_now + 50
        ));
        exact_delivery_close(h);
    }

    unsafe {
        let h = exact_delivery_open(cfg.as_ptr(), cfg.len());
        let (mut p, mut n) = (std::ptr::null(), 0);
        assert!(exact_delivery_mark_first_pixel(h, 1_000));
        assert!(exact_delivery_is_staged(h));
        assert!(exact_delivery_has_boot_attempt(h));
        #[cfg(feature = "refusals")]
        fail_write(h);
        assert!(!exact_delivery_reject_launch(h));
        #[cfg(feature = "refusals")]
        refusal(h, "storage", 0);
        let why = b"render-fault";
        assert_eq!(picture(h).unwrap().as_deref(), Some(&b"plan-v4"[..]));
        // The name is still listed. Damage to its blob cannot permit bundle fallback.
        let file = tmp
            .path()
            .join("delivery-store/blobs")
            .join(encode_hex(sha256(b"plan-v4")));
        fs::write(&file, b"plan-v5").unwrap();
        assert!(picture(h).is_err());
        fs::write(file, b"plan-v4").unwrap();
        assert!(exact_delivery_report_unhealthy(
            h,
            why.as_ptr(),
            why.len(),
            2_000,
            &mut p,
            &mut n
        ));
        let demoted: serde_json::Value = serde_json::from_slice(read_c_bytes(p, n)).unwrap();
        assert_eq!(demoted["sequence"], 2);
        assert_eq!(picture(h).unwrap().as_deref(), Some(&b"plan-v2"[..]));
        #[cfg(feature = "refusals")]
        refusal(h, "boot", 4);

        // Immediately after demotion, status_json and open_asset must reflect recovered v2!
        assert!(exact_delivery_status(h, &mut p, &mut n));
        let after: serde_json::Value = serde_json::from_slice(read_c_bytes(p, n)).unwrap();
        assert_eq!(after["kind"], "staged");
        assert_eq!(after["sequence"], 2);
        assert!(after["boot_id"].is_null());
        assert!(!exact_delivery_has_boot_attempt(h));
        let name = b"app.plan";
        assert!(exact_delivery_open_asset(
            h,
            name.as_ptr(),
            name.len(),
            &mut p,
            &mut n
        ));
        assert_eq!(read_c_bytes(p, n), b"plan-v2");

        // Second report_unhealthy with active == Staged(_) and boot_id == None must fail with StaleBoot!
        assert!(!exact_delivery_report_unhealthy(
            h,
            why.as_ptr(),
            why.len(),
            2_500,
            &mut p,
            &mut n
        ));
        assert!(last_error_string(h).contains("stale"));
        exact_delivery_close(h);
    }

    #[cfg(feature = "refusals")]
    unsafe {
        let h = exact_delivery_open(cfg.as_ptr(), cfg.len());
        let v5 =
            serde_json::to_vec(&build_signed_bundle(&keys, 5, base_now + 60, b"plan-v5")).unwrap();
        assert!(exact_delivery_apply_update(
            h,
            v5.as_ptr(),
            v5.len(),
            base_now + 60
        ));
        exact_delivery_close(h);
        let h = exact_delivery_open(cfg.as_ptr(), cfg.len());
        fail_write(h);
        assert!(exact_delivery_reject_launch(h));
        refusal(h, "boot", 5);
        exact_delivery_close(h);
    }

    // 5. Verify unified author-facing delivery.json bootstrap open works via C ABI.
    let emb_dir = tmp.path().join("unified-emb");
    fs::create_dir_all(&emb_dir).unwrap();
    fs::write(emb_dir.join("hello.plan"), b"unified-plan-v1").unwrap();
    let bootstrap = DeliveryBootstrap {
        domain: DOMAIN.to_string(),
        channel: CHANNEL.to_string(),
        origin: "https://updates.exact.example/update.json".to_string(),
        root_version: 1,
        root_text: build_root(&keys, 1, base_now),
        targets_seq_floor: 0,
        time_floor: base_now,
        target: TARGET.to_string(),
        runtime_abi: 1,
        plan_format: 1,
        schema_version: 1,
        grants: BTreeSet::new(),
        linked_capabilities: BTreeSet::new(),
        min_schema_version: Some(1),
        embedded_bundle_id: Some("apple-unified".to_string()),
    };
    let bs_json = serde_json::to_vec(&bootstrap).unwrap();
    let mut ea = BTreeMap::new();
    ea.insert(
        "hello.plan",
        Blob {
            sha256: sha256(b"unified-plan-v1"),
            bytes: 15,
        },
    );
    let ea_json = serde_json::to_vec(&ea).unwrap();
    let u_store = tmp.path().join("unified-store").display().to_string();
    let u_emb = emb_dir.display().to_string();
    unsafe {
        let h = exact_delivery_open_bootstrap(
            bs_json.as_ptr(),
            bs_json.len(),
            u_store.as_ptr(),
            u_store.len(),
            u_emb.as_ptr(),
            u_emb.len(),
            ea_json.as_ptr(),
            ea_json.len(),
            0,
        );
        let (mut p, mut n) = (std::ptr::null(), 0);
        let name = b"hello.plan";
        assert!(exact_delivery_open_asset(
            h,
            name.as_ptr(),
            name.len(),
            &mut p,
            &mut n
        ));
        assert_eq!(read_c_bytes(p, n), b"unified-plan-v1");
        assert!(exact_delivery_mark_clean_exit(h));
        exact_delivery_close(h);
    }

    // 6. An expired embedded root still launches offline; a forged one refuses with its reason.
    let open = |bootstrap: &DeliveryBootstrap, store: &str| unsafe {
        let json = serde_json::to_vec(bootstrap).unwrap();
        exact_delivery_open_bootstrap(
            json.as_ptr(),
            json.len(),
            store.as_ptr(),
            store.len(),
            u_emb.as_ptr(),
            u_emb.len(),
            ea_json.as_ptr(),
            ea_json.len(),
            0,
        )
    };
    let expired = DeliveryBootstrap {
        root_text: build_root(&keys, 1, base_now - 86_400 * 100),
        time_floor: 0,
        ..bootstrap.clone()
    };
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    assert!(DeliveryBootstrap::parse_and_validate(&serde_json::to_vec(&expired).unwrap()).is_err());
    let expired_store = tmp.path().join("expired-store").display().to_string();
    unsafe {
        let h = open(&expired, &expired_store);
        let (mut p, mut n) = (std::ptr::null(), 0);
        let name = b"hello.plan";
        assert!(
            exact_delivery_open_asset(h, name.as_ptr(), name.len(), &mut p, &mut n),
            "an expired embedded root must launch the embedded release: {}",
            last_error_string(h)
        );
        assert_eq!(read_c_bytes(p, n), b"unified-plan-v1");
        exact_delivery_close(h);
    }
    let forged = DeliveryBootstrap {
        root_text: flip_signature_nibble(&bootstrap.root_text),
        ..bootstrap.clone()
    };
    let forged_store = tmp.path().join("forged-store").display().to_string();
    unsafe {
        let h = open(&forged, &forged_store);
        let (mut p, mut n) = (std::ptr::null(), 0);
        assert!(!exact_delivery_status(h, &mut p, &mut n));
        assert!(last_error_string(h).contains("InsufficientSignatures"));
        exact_delivery_close(h);
    }

    // 7. Headless read_active_asset returns embedded plan before updates, staged plan after
    //    activation, and never records a UI boot attempt.
    unsafe extern "C" fn capture(ctx: *mut std::ffi::c_void, ptr: *const u8, len: usize) {
        let out = &mut *(ctx as *mut Vec<u8>);
        out.clear();
        if !ptr.is_null() && len > 0 {
            out.extend_from_slice(std::slice::from_raw_parts(ptr, len));
        }
    }
    let bg_store = tmp.path().join("bg-active-store").display().to_string();
    let read_active = |name: &[u8]| -> Option<Vec<u8>> {
        let mut out = Vec::new();
        let ok = unsafe {
            exact_delivery_read_active_asset(
                bs_json.as_ptr(),
                bs_json.len(),
                bg_store.as_ptr(),
                bg_store.len(),
                u_emb.as_ptr(),
                u_emb.len(),
                ea_json.as_ptr(),
                ea_json.len(),
                name.as_ptr(),
                name.len(),
                (&mut out as *mut Vec<u8>).cast(),
                Some(capture),
            )
        };
        ok.then_some(out)
    };
    assert_eq!(
        read_active(b"hello.plan").as_deref(),
        Some(&b"unified-plan-v1"[..])
    );

    // Install and activate a signed update with a different hello.plan.
    let v2_bytes = b"unified-plan-v2-updated";
    let v2_sha = sha256(v2_bytes);
    let v2_manifest = BundleManifest {
        target: TARGET.to_string(),
        runtime_abi: 1,
        plan_format: 1,
        grants: BTreeSet::new(),
        linked_capabilities: BTreeSet::new(),
        schema: Schema {
            min_read: 1,
            max_read: 2,
            writes: 1,
        },
        assets: BTreeMap::from([(
            "hello.plan".to_owned(),
            Blob {
                sha256: v2_sha,
                bytes: v2_bytes.len() as u64,
            },
        )]),
        plan_requirements: None,
    };
    let v2_manifest_json = serde_json::to_string(&v2_manifest).unwrap();
    let v2_manifest_sha = encode_hex(sha256(v2_manifest_json.as_bytes()));
    let v2_targets = sign_envelope(
        &format!(
            "exact-trust-v1:targets\ndomain {DOMAIN}\nchannel {CHANNEL}\nsequence 2\n\
             issued_at {base_now}\nexpires_at {}\ntarget {TARGET}\ncommit {:040x}\n\
             manifest_sha256 {v2_manifest_sha}\nmanifest_bytes {}",
            base_now + 3_600,
            2,
            v2_manifest_json.len(),
        ),
        &keys.targets,
    );
    let v2_bundle = SignedUpdateBundle {
        root_chain: Vec::new(),
        timestamp: Some(build_timestamp(&keys, 2, base_now, &v2_targets)),
        targets: v2_targets,
        manifest: v2_manifest_json,
        blobs: BTreeMap::from([(encode_hex(v2_sha), v2_bytes.to_vec())]),
    };
    let v2_json = serde_json::to_vec(&v2_bundle).unwrap();
    unsafe {
        let h = exact_delivery_open_bootstrap(
            bs_json.as_ptr(),
            bs_json.len(),
            bg_store.as_ptr(),
            bg_store.len(),
            u_emb.as_ptr(),
            u_emb.len(),
            ea_json.as_ptr(),
            ea_json.len(),
            0,
        );
        assert!(
            exact_delivery_apply_update(h, v2_json.as_ptr(), v2_json.len(), base_now + 60),
            "{}",
            last_error_string(h)
        );
        assert!(exact_delivery_mark_clean_exit(h));
        exact_delivery_close(h);
    }
    // Headless reads see v2 repeatedly without demoting it.
    for _ in 0..4 {
        assert_eq!(read_active(b"hello.plan").as_deref(), Some(&v2_bytes[..]));
    }
    // Subsequent UI launch still sees v2 staged with sequence 2 (not demoted by background wakes).
    unsafe {
        let h = exact_delivery_open_bootstrap(
            bs_json.as_ptr(),
            bs_json.len(),
            bg_store.as_ptr(),
            bg_store.len(),
            u_emb.as_ptr(),
            u_emb.len(),
            ea_json.as_ptr(),
            ea_json.len(),
            0,
        );
        assert!(exact_delivery_is_staged(h));
        assert_eq!(exact_delivery_launch_sequence(h), 2);
        exact_delivery_close(h);
    }
}

unsafe fn picture(h: *mut std::ffi::c_void) -> Result<Option<Vec<u8>>, String> {
    let name = b"assets/mark.png";
    unsafe extern "C" fn receive(ctx: *mut std::ffi::c_void, ptr: *const u8, len: usize) {
        *ctx.cast::<Option<Vec<u8>>>() = Some(read_c_bytes(ptr, len).to_vec());
    }
    let mut bytes = None;
    if exact_apple_delivery::exact_delivery_read_picture(
        h,
        name.as_ptr(),
        name.len(),
        std::ptr::addr_of_mut!(bytes).cast(),
        Some(receive),
    ) {
        Ok(bytes)
    } else {
        Err(last_error_string(h))
    }
}
