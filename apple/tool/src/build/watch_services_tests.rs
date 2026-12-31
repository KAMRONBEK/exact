//! End-to-end watchOS Simulator tests and direct-vs-Exact measurements for all five Step 5d
//! services (`timers`, `life`, `secrets`, `files`, `background`) in Rust and C (LLP 1279 step 5d).

use super::*;
use serde_json::json;
use std::fs;
use std::path::Path;

fn simctl(args: &[&str]) -> String {
    let mut full = vec!["simctl"];
    full.extend_from_slice(args);
    run("xcrun", &strings(&full)).unwrap()
}

fn make_watch_sim(name: &str) -> String {
    let json_cmd = |sub| serde_json::from_str::<Value>(&simctl(&["list", sub, "-j"])).unwrap();
    let runtime = json_cmd("runtimes")["runtimes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["isAvailable"].as_bool() == Some(true))
        .filter_map(|r| r["identifier"].as_str())
        .filter(|id| id.contains("watchOS"))
        .max()
        .expect("installed watchOS simulator runtime")
        .to_owned();
    let devicetype = json_cmd("devicetypes")["devicetypes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|d| d["identifier"].as_str())
        .find(|id| id.contains("Apple-Watch"))
        .expect("installed Apple Watch device type")
        .to_owned();
    let udid = simctl(&["create", name, &devicetype, &runtime])
        .trim()
        .to_owned();
    let _ = simctl(&["boot", &udid]);
    let _ = simctl(&["bootstatus", &udid]);
    udid
}

struct TempWatchSim(String);
impl Drop for TempWatchSim {
    fn drop(&mut self) {
        let _ = run("xcrun", &strings(&["simctl", "shutdown", &self.0]));
        let _ = run("xcrun", &strings(&["simctl", "delete", &self.0]));
    }
}

fn write_minimal_watch_app(dir: &Path, id: &str, name: &str, source_fn: &str, rs: &str) {
    fs::write(dir.join("app.json"), json!({ "app": {"id": id, "name": name}, "watch": {"component": "Wrist", "source": "watch.contract"} }).to_string()).unwrap();
    let c = format!(
        "component Wrist:\n  resource g = {source_fn}() as shape string\n  view:\n    text g\n"
    );
    fs::write(dir.join("watch.contract"), &c).unwrap();
    fs::write(dir.join("app.contract"), &c).unwrap();
    fs::write(dir.join("app.rs"), rs).unwrap();
}

#[test]
fn watch_services_p9_zero_bytes_when_unused_and_grant_checks() {
    let plan_of = |id, name, fn_name, rs| {
        let d = tempfile::tempdir().unwrap();
        write_minimal_watch_app(d.path(), id, name, fn_name, rs);
        let m = contract::Manifest::read(d.path()).unwrap();
        plan(d.path(), &m.watch().unwrap().unwrap(), true)
    };
    let p = plan_of("org.example.watchplain", "WatchPlain", "hello", "use exact_app::Error;\nexact_app::export!(App: hello);\n#[derive(Default)] struct App;\nimpl App { async fn hello(&self) -> Result<String, Error> { Ok(\"hi\".into()) } }\n").unwrap();
    assert!(p.app_code && !p.services.any());

    let err = plan_of("org.example.watchbad", "WatchBad", "check", "use exact_app::{secrets, Error};\nexact_app::export!(App: check);\n#[derive(Default)] struct App;\nimpl App { async fn check(&self) -> Result<String, Error> { let _ = secrets::read(\"token\").await?; Ok(\"ok\".into()) } }\n").err().unwrap();
    assert!(err.to_string().contains("secret.keep"), "{err}");

    let tp = plan_of("org.example.watchtimer", "WatchTimer", "wait", "use exact_app::{sleep, Error};\nuse std::time::Duration;\nexact_app::export!(App: wait);\n#[derive(Default)] struct App;\nimpl App { async fn wait(&self) -> Result<String, Error> { sleep(Duration::from_millis(5)).await; Ok(\"ok\".into()) } }\n").unwrap();
    assert!(
        tp.services.timers
            && !tp.services.life
            && !tp.services.secrets
            && !tp.services.files
            && !tp.services.background
    );
}

const WATCH_CONTRACT_BASE: &str = "component WatchSvc:\n  resource t = runTimers() as shape string else empty()\n  resource l = runLife() as shape string else empty()\n  resource s = runSecrets() as shape string else empty()\n  resource f = runFiles() as shape string else empty()\n  resource b = runBackground() as shape string else empty()\n  resource bg = readBgStatus() as shape string else empty()\n  mutation bgOut as shape string\n  action runBgTickAction:\n    send bgOut = bgTick()\n";

const WATCH_SERVICES_RS: &str = r#"use exact_app::{background, blocking, files, life, now_ms, random_bytes, secrets, sleep, timeout, Error, Instant};
use std::time::Duration;
exact_app::export!(WatchSvcApp: runTimers, runLife, runSecrets, runFiles, runBackground, readBgStatus, bgTick, runBench);
#[derive(Default)] struct WatchSvcApp;
fn med(mut s: Vec<u64>) -> u64 { s.sort_unstable(); s[s.len() / 2] }
impl WatchSvcApp {
    async fn run_timers(&self) -> Result<String, Error> {
        let t0 = Instant::now(); sleep(Duration::from_millis(12)).await; let el = t0.elapsed();
        let to = timeout(Duration::from_millis(5), sleep(Duration::from_secs(5))).await.is_err();
        Ok(format!("TIMERS:{}:{}:{}:{}", el >= Duration::from_millis(10), to, random_bytes(16) != random_bytes(16), now_ms() > 1_700_000_000_000))
    }
    async fn run_life(&self) -> Result<String, Error> {
        let mut strm = exact_app::life();
        let st = match life::state() { life::State::Foreground => "fg", life::State::Background => "bg" };
        let task = life::begin_background_task("watch-flush").await?; let ok = task.id() > 0; task.end();
        let (e1, e2, e3) = (timeout(Duration::from_secs(2), strm.next()).await.ok().flatten(), timeout(Duration::from_secs(2), strm.next()).await.ok().flatten(), timeout(Duration::from_secs(2), strm.next()).await.ok().flatten());
        Ok(format!("LIFE:{st}:{ok}:{e1:?}:{e2:?}:{e3:?}"))
    }
    async fn run_secrets(&self) -> Result<String, Error> {
        secrets::write("token", &vec![b'W'; 72 * 1024]).await?;
        let got = secrets::read("token").await?.unwrap_or_default();
        secrets::delete("token").await?; let gone = secrets::read("token").await?.is_none();
        let denied = matches!(secrets::read("ungranted").await, Err(e) if e.code == "E_DENIED");
        let ko = secrets::keys::KeyOptions::new();
        let (k1, k2) = (secrets::keys::make("hw_key", &ko).await?, secrets::keys::make("hw_peer", &ko).await?);
        let sig = secrets::keys::sign("hw_key", b"watch-challenge", &ko).await?;
        let (s1, s2) = (secrets::keys::agree("hw_key", &k2.public_key, &ko).await?, secrets::keys::agree("hw_peer", &k1.public_key, &ko).await?);
        secrets::keys::delete("hw_key", &ko).await?; let kg = secrets::keys::public_key("hw_key").await?.is_none();
        Ok(format!("SECRETS:big={}:gone={gone}:denied={denied}:pub={}:sig={}:ecdh={}:kgone={kg}", got.len(), k1.public_key.len(), !sig.is_empty(), s1 == s2 && s1.len() == 32))
    }
    async fn run_files(&self) -> Result<String, Error> {
        let dirs = files::dirs().await?; let asset = files::asset_string("watch-probe.txt").await?;
        files::private::write("notes/hello.txt", b"watch-files").await?;
        let rd = files::private::read_string("notes/hello.txt").await?.unwrap_or_default();
        let list = files::private::list("notes").await?.join(","); files::private::remove("notes/hello.txt").await?;
        let mut w = files::watch(&dirs.data, true).await?;
        let nd = dirs.data.join("sub-b20"); let nf = nd.join("watch-ev.txt");
        blocking(move || { std::fs::create_dir_all(&nd)?; std::thread::sleep(Duration::from_millis(80)); std::fs::write(&nf, b"ping") })
            .await.map_err(|e| Error::code("E_THREAD", e.to_string()))?.map_err(|e| Error::code("E_IO", e.to_string()))?;
        let mut watched = false;
        for _ in 0..8 {
            let Some(ev) = timeout(Duration::from_secs(2), w.next()).await.ok().flatten() else { break };
            if ev.path.to_string_lossy().contains("sub-b20") { watched = true; break; }
        }
        let pu = matches!(files::pick(&files::PickOptions::default()).await, Err(e) if e.code == "E_UNSUPPORTED");
        Ok(format!("FILES:asset={asset}:rd={rd}:list={list}:watch={watched}:pick_unsup={pu}"))
    }
    async fn run_background(&self) -> Result<String, Error> {
        let av = background::availability().await?;
        background::register("sync", &background::TaskSpec::refresh("bgTick").earliest(Duration::from_secs(60)).requires_network(true)).await?;
        background::request("sync", &background::RequestSpec::default()).await?;
        background::unregister("sync").await?;
        Ok(format!("BG:{}", av.lifetime))
    }
    async fn read_bg_status(&self) -> Result<String, Error> { Ok(files::private::read_string("bg-status.txt").await?.unwrap_or_else(|| "pending".into())) }
    async fn bg_tick(&self) -> Result<String, Error> { files::private::write("bg-status.txt", b"watch-bg-done").await?; Ok("done".into()) }
    async fn run_bench(&self) -> Result<String, Error> {
        let (val, fp, mut ts, mut ss, mut fs_s, mut ls, mut bs) = (vec![b'S'; 1024], vec![b'F'; 4096], vec![], vec![], vec![], vec![], vec![]);
        for _ in 0..20 { let t0 = Instant::now(); sleep(Duration::from_millis(5)).await; ts.push(t0.elapsed().as_micros() as u64); }
        for _ in 0..20 { let t0 = Instant::now(); secrets::write("token", &val).await?; assert_eq!(secrets::read("token").await?.unwrap_or_default().len(), 1024); ss.push(t0.elapsed().as_micros() as u64); }
        secrets::delete("token").await?;
        for _ in 0..20 { let t0 = Instant::now(); files::private::write("bench.bin", &fp).await?; assert_eq!(files::private::read("bench.bin").await?.unwrap_or_default().len(), 4096); fs_s.push(t0.elapsed().as_micros() as u64); }
        let _ = files::private::remove("bench.bin").await;
        for _ in 0..20 { let t0 = Instant::now(); life::begin_background_task("bench").await?.end(); ls.push(t0.elapsed().as_micros() as u64); }
        let sp = background::TaskSpec::refresh("bgTick").earliest(Duration::from_secs(120));
        for _ in 0..10 { let t0 = Instant::now(); background::register("bench_sync", &sp).await?; background::unregister("bench_sync").await?; bs.push(t0.elapsed().as_micros() as u64); }
        Ok(format!("BENCH:exact_timer_us={} exact_secret_us={} exact_file_us={} exact_life_us={} exact_bg_us={}", med(ts), med(ss), med(fs_s), med(ls), med(bs)))
    }
}
"#;

const WATCH_SERVICES_C: &str = r#"#include "exact_types.h"
typedef struct { int unused; } WatchCApp;
typedef struct { int step; uint8_t pub1[65], pub2[65], s1[32]; size_t p1, p2, s1l; char lt[32]; size_t ltl; } Ctx;
static void free_ctx(void *p) { free(p); }
static void on_timer(exact_call *c, uint64_t t, void *u) { (void)t; (void)u; exact_clock_sample k = exact_clock(exact_call_runtime(c)); exact_answer_runTimers(c, exact_str_from_cstr(k.wall_secs > 1700000000.0 ? "C_TIMERS_OK" : "C_TIMERS_BAD")); }
static void runTimers(WatchCApp *a, exact_call *c) { (void)a; exact_timer_set(c, 10u, on_timer, NULL, NULL); }
static void on_life_task(exact_call *c, const exact_svc_reply *r, void *u) { (void)u; if (r->ok && r->task_id > 0) { exact_life_end_task(exact_call_runtime(c), r->task_id); exact_answer_runLife(c, exact_str_lit("C_LIFE_OK")); } else exact_fail_str(c, r->code, r->message); }
static void runLife(WatchCApp *a, exact_call *c) { (void)a; exact_life_begin_task(c, "c-flush", on_life_task, NULL, NULL); }
static void on_sec(exact_call *c, const exact_svc_reply *r, void *u) {
    Ctx *x = (Ctx *)u;
    if (x->step == 3) { if (r->ok || !exact_str_eq_cstr(r->code, "E_DENIED")) { free(x); exact_answer_runSecrets(c, exact_str_lit("C_SEC_BAD_DENY")); return; } x->step = 4; exact_secret_send(c, EXACT_SECRET_KEY_MAKE, "hw_key", NULL, 0, NULL, 0, on_sec, free_ctx, x); return; }
    if (!r->ok) { free(x); exact_fail_str(c, r->code, r->message); return; }
    if (x->step == 1) { x->step = 2; exact_secret_send(c, EXACT_SECRET_READ, "token", NULL, 0, NULL, 0, on_sec, free_ctx, x); }
    else if (x->step == 2) { if (r->data.length != 72u * 1024u) { free(x); exact_answer_runSecrets(c, exact_str_lit("C_SEC_BAD_LEN")); return; } x->step = 3; exact_secret_send(c, EXACT_SECRET_READ, "ungranted", NULL, 0, NULL, 0, on_sec, free_ctx, x); }
    else if (x->step == 4) { x->p1 = r->data.length <= 65u ? r->data.length : 0u; if (x->p1) memcpy(x->pub1, r->data.data, x->p1); x->step = 5; exact_secret_send(c, EXACT_SECRET_KEY_MAKE, "hw_peer", NULL, 0, NULL, 0, on_sec, free_ctx, x); }
    else if (x->step == 5) { x->p2 = r->data.length <= 65u ? r->data.length : 0u; if (x->p2) memcpy(x->pub2, r->data.data, x->p2); x->step = 6; exact_secret_send(c, EXACT_SECRET_KEY_SIGN, "hw_key", (const uint8_t *)"hi", 2u, NULL, 0, on_sec, free_ctx, x); }
    else if (x->step == 6) { x->step = 7; exact_secret_send(c, EXACT_SECRET_KEY_AGREE, "hw_key", x->pub2, x->p2, NULL, 0, on_sec, free_ctx, x); }
    else if (x->step == 7) { x->s1l = r->data.length <= 32u ? r->data.length : 0u; if (x->s1l) memcpy(x->s1, r->data.data, x->s1l); x->step = 8; exact_secret_send(c, EXACT_SECRET_KEY_AGREE, "hw_peer", x->pub1, x->p1, NULL, 0, on_sec, free_ctx, x); }
    else if (x->step == 8) { bool ok = x->p1 == 65u && x->s1l == 32u && r->data.length == 32u && memcmp(x->s1, r->data.data, 32u) == 0; x->step = ok ? 9 : 99; exact_secret_send(c, EXACT_SECRET_KEY_DELETE, "hw_key", NULL, 0, NULL, 0, on_sec, free_ctx, x); }
    else { int ok = x->step == 9; free(x); exact_answer_runSecrets(c, exact_str_from_cstr(ok ? "C_SECRETS_OK" : "C_SECRETS_BAD")); }
}
static void runSecrets(WatchCApp *a, exact_call *c) { (void)a; Ctx *x = (Ctx *)calloc(1, sizeof(Ctx)); x->step = 1; uint8_t *big = (uint8_t *)malloc(72u * 1024u); memset(big, 'C', 72u * 1024u); exact_secret_send(c, EXACT_SECRET_WRITE, "token", big, 72u * 1024u, NULL, 0, on_sec, free_ctx, x); free(big); }
static void on_file(exact_call *c, const exact_svc_reply *r, void *u) {
    Ctx *x = (Ctx *)u;
    if (x->step == 4) { bool ok = !r->ok && exact_str_eq_cstr(r->code, "E_UNSUPPORTED"); free(x); exact_answer_runFiles(c, exact_str_from_cstr(ok ? "C_FILES_OK" : "C_FILES_BAD_PICK")); return; }
    if (!r->ok) { free(x); exact_fail_str(c, r->code, r->message); return; }
    if (x->step == 1) { x->step = 2; exact_file_send(c, EXACT_FILE_PRIVATE_READ, "c-notes/a.txt", NULL, 0, NULL, 0, on_file, free_ctx, x); }
    else if (x->step == 2) { if (!r->has_data || r->data.length != 6u || memcmp(r->data.data, "c-data", 6u) != 0) { free(x); exact_answer_runFiles(c, exact_str_lit("C_FILES_BAD_RD")); return; } x->step = 3; exact_file_send(c, EXACT_FILE_ASSET, "watch-probe.txt", NULL, 0, NULL, 0, on_file, free_ctx, x); }
    else if (x->step == 3) { if (!r->has_data || r->data.length != 14u || memcmp(r->data.data, "watch-asset-ok", 14u) != 0) { free(x); exact_answer_runFiles(c, exact_str_lit("C_FILES_BAD_ASSET")); return; } x->step = 4; exact_file_send(c, EXACT_FILE_PICK, "", NULL, 0, NULL, 0, on_file, free_ctx, x); }
}
static void runFiles(WatchCApp *a, exact_call *c) { (void)a; Ctx *x = (Ctx *)calloc(1, sizeof(Ctx)); x->step = 1; exact_file_send(c, EXACT_FILE_PRIVATE_WRITE, "c-notes/a.txt", (const uint8_t *)"c-data", 6u, NULL, 0, on_file, free_ctx, x); }
static void on_bg(exact_call *c, const exact_svc_reply *r, void *u) {
    Ctx *x = (Ctx *)u; if (!r->ok) { free(x); exact_fail_str(c, r->code, r->message); return; }
    if (x->step == 1) {
        exact_val_r rd = { r->meta.data, r->meta.length, 0 }; uint32_t n = 0; exact_str lt = { "", 0 };
        if (exact_val_r_list(&rd, &n) && n >= 1u) (void)exact_val_r_str(&rd, &lt);
        x->ltl = lt.len < sizeof(x->lt) ? lt.len : sizeof(x->lt) - 1u; if (x->ltl) memcpy(x->lt, lt.data, x->ltl);
        exact_buf ex; exact_buf_init(&ex); exact_val_w_list(&ex, 5u); exact_val_w_cstr(&ex, "refresh"); exact_val_w_cstr(&ex, "bgTick");
        exact_val_w_some(&ex); exact_val_w_f64(&ex, 60000.0); exact_val_w_bool(&ex, true); exact_val_w_bool(&ex, false);
        x->step = 2; exact_bg_send(c, EXACT_BG_REGISTER, "csync", ex.data, ex.len, on_bg, free_ctx, x); exact_buf_free(&ex);
    } else if (x->step == 2) { x->step = 3; exact_bg_send(c, EXACT_BG_UNREGISTER, "csync", NULL, 0, on_bg, free_ctx, x); }
    else { char out[48]; memcpy(out, "C_BG:", 5u); memcpy(out + 5u, x->lt, x->ltl); exact_str s = { out, 5u + x->ltl }; free(x); exact_answer_runBackground(c, s); }
}
static void runBackground(WatchCApp *a, exact_call *c) { (void)a; Ctx *x = (Ctx *)calloc(1, sizeof(Ctx)); x->step = 1; exact_bg_send(c, EXACT_BG_AVAILABILITY, "", NULL, 0, on_bg, free_ctx, x); }
static void on_read_bg(exact_call *c, const exact_svc_reply *r, void *u) { (void)u; exact_answer_readBgStatus(c, (r->ok && r->has_data && r->data.length > 0) ? (exact_str){ (const char *)r->data.data, r->data.length } : exact_str_lit("pending")); }
static void readBgStatus(WatchCApp *a, exact_call *c) { (void)a; exact_file_send(c, EXACT_FILE_PRIVATE_READ, "bg-status.txt", NULL, 0, NULL, 0, on_read_bg, NULL, NULL); }
static void on_bg_tick(exact_call *c, const exact_svc_reply *r, void *u) { (void)u; if (!r->ok) { exact_fail_str(c, r->code, r->message); return; } exact_answer_bgTick(c, exact_str_lit("done")); }
static void bgTick(WatchCApp *a, exact_call *c) { (void)a; exact_file_send(c, EXACT_FILE_PRIVATE_WRITE, "bg-status.txt", (const uint8_t *)"c-watch-bg-done", 15u, NULL, 0, on_bg_tick, NULL, NULL); }
EXACT_EXPORT(WatchCApp, runTimers, runLife, runSecrets, runFiles, runBackground, readBgStatus, bgTick);
"#;

fn build_watch_bundle_mode(
    app: &Path,
    id: &str,
    name: &str,
    release: bool,
    out: &Path,
) -> (PathBuf, Product) {
    let manifest = contract::Manifest::read(app).unwrap();
    let entry = manifest.watch().unwrap().unwrap();
    let product = plan(app, &entry, !release).unwrap();
    let mut phone = PlistOptions::minimal(id, name);
    phone.executable_name = name.into();
    require_target(true).unwrap();
    let out = std::path::absolute(out).unwrap();
    let watch = Watch {
        entry: &entry,
        product: &product,
        phone: &phone,
        entitlements: None,
        simulator: true,
        release,
        manifest: &manifest,
        app_dir: Some(app),
        artwork: false,
    };
    let bundle = out.join("Watch.app");
    if bundle.exists() {
        fs::remove_dir_all(&bundle).unwrap();
    }
    watch.build(&bundle, &out.join("work"), &out).unwrap();
    (bundle, product)
}

#[cfg(target_os = "macos")]
#[allow(clippy::too_many_arguments)]
fn build_and_run_watch_probe(
    udid: &str,
    plat: &Platform,
    sdk: &str,
    triple: &str,
    bundle_id: &str,
    probe_name: &str,
    bundle: &Path,
    out: &Path,
    prod: &Product,
    swift_source: &str,
) -> String {
    let work = out.join("work");
    let src = work.join(format!("{probe_name}.swift"));
    fs::write(&src, swift_source).unwrap();
    let probe_bundle = work.join(format!("{probe_name}.app"));
    fs::create_dir_all(probe_bundle.join("assets")).unwrap();
    fs::write(
        probe_bundle.join("assets/watch-probe.txt"),
        "watch-asset-ok",
    )
    .unwrap();
    fs::copy(bundle.join("watch.plan"), probe_bundle.join("watch.plan")).unwrap();
    fs::copy(bundle.join("Info.plist"), probe_bundle.join("Info.plist")).unwrap();
    let _ = run(
        "/usr/bin/plutil",
        &strings(&[
            "-replace",
            "CFBundleExecutable",
            "-string",
            probe_name,
            probe_bundle.join("Info.plist").to_str().unwrap(),
        ]),
    );
    let probe_exe = probe_bundle.join(probe_name);
    let archive = session(plat, prod).unwrap();
    let mut args = strings(&["--sdk", plat.sdk]);
    args.extend(swift_link::optimized_module(probe_name, "5", sdk, triple));
    args.extend(strings(&[
        "-D",
        "WATCH_APP_CODE",
        "-D",
        "WATCH_APP_SERVICES",
        "-D",
        "WATCH_APP_BACKGROUND",
        "-I",
        work.to_str().unwrap(),
        "-import-objc-header",
        work.join("Watch.h").to_str().unwrap(),
        work.join("Scene.swift").to_str().unwrap(),
        root()
            .join("apple/watch/WatchDriver.swift")
            .to_str()
            .unwrap(),
        root()
            .join("apple/native-views/LibraryServices.swift")
            .to_str()
            .unwrap(),
        src.to_str().unwrap(),
        archive.to_str().unwrap(),
        work.join("app-code/entry.o").to_str().unwrap(),
        work.join("app-code/AppCode.o").to_str().unwrap(),
        "-Xlinker",
        "-dead_strip",
        "-o",
        probe_exe.to_str().unwrap(),
    ]));
    let empty = contract::Manifest::default();
    let mut ent = exact_apple_stamp::plist::Entitlements::new(
        &empty,
        bundle_id,
        exact_apple_stamp::SdkTarget::Simulator,
        false,
        false,
        false,
    )
    .watch_app(&empty);
    let own = ent.application_identifier.clone();
    ent.keychain_access_groups.push(own);
    let sections = swift_link::entitle_simulator(&mut args, &probe_bundle, true, &ent).unwrap();
    run_swift(&args, out).unwrap();
    sections.remove().unwrap();
    publication::sign_simulator(&probe_bundle).unwrap();
    simctl(&["spawn", udid, probe_exe.to_str().unwrap()])
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "boots a watchOS Simulator, builds release Rust + C Watch apps with all 5 services, runs live probes and direct benchmarks, and deletes the Simulator"]
fn watch_simulator_runs_all_five_services_rust_c_release_and_benchmarks() {
    let sim = TempWatchSim(make_watch_sim("exact-step5d-watch-services"));
    let (udid, plat) = (sim.0.clone(), platform(true));
    let sdk = sdk_tool("xcrun", &strings(&["--sdk", plat.sdk, "--show-sdk-path"])).unwrap();
    let triple = format!("arm64-apple-watchos{MINIMUM_OS}{}", plat.suffix);

    let plain_dir = tempfile::tempdir().unwrap();
    write_minimal_watch_app(
        plain_dir.path(),
        "org.example.watchp9",
        "WatchP9",
        "hello",
        "use exact_app::Error;\nexact_app::export!(App: hello);\n#[derive(Default)] struct App;\nimpl App { async fn hello(&self) -> Result<String, Error> { Ok(\"ok\".into()) } }\n",
    );
    let (plain_bundle, plain_prod) = build_watch_bundle_mode(
        plain_dir.path(),
        "org.example.watchp9",
        "WatchP9",
        true,
        &plain_dir.path().join("out"),
    );
    let plain_exe = plain_bundle.join("WatchP9");
    let plain_bytes = fs::metadata(&plain_exe).unwrap().len();
    assert!(
        !plain_prod.services.any()
            && !run("xcrun", &["nm".into(), plain_exe.display().to_string()])
                .unwrap()
                .contains("exact_library_services_install")
    );
    println!("[WATCH_P9] plain_release_exe_bytes={plain_bytes} services_linked=false");

    let build_svc = |id: &str, name: &str, contract: &str, file: &str, code: &str, rel: bool| {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("assets")).unwrap();
        fs::write(dir.path().join("assets/watch-probe.txt"), "watch-asset-ok").unwrap();
        fs::write(
            dir.path().join("app.json"),
            json!({
                "app": {"id": id, "name": name},
                "grants": ["secret.keep token", "secret.keep hw_key", "secret.keep hw_peer", "background.sync"],
                "background_tasks": [{ "id": "sync", "kind": "refresh", "handler": "bgTick" }],
                "watch": {"component": "WatchSvc", "source": "watch.contract"}
            })
            .to_string(),
        )
        .unwrap();
        fs::write(dir.path().join("watch.contract"), contract).unwrap();
        fs::write(dir.path().join("app.contract"), contract).unwrap();
        fs::write(dir.path().join(file), code).unwrap();
        let out = dir.path().join("out");
        let (bundle, prod) = build_watch_bundle_mode(dir.path(), id, name, rel, &out);
        assert!(
            prod.services.timers
                && prod.services.life
                && prod.services.secrets
                && prod.services.files
                && prod.services.background
        );
        (dir, out, bundle, prod)
    };
    let rs_contract = format!("{WATCH_CONTRACT_BASE}  mutation benchOut as shape string\n  derive benchText = match benchOut {{ case some(v) => v, case none => \"\" }}\n  action runBenchAction:\n    send benchOut = runBench()\n  view:\n    column gap=4:\n      text t\n      text l\n      text s\n      text f\n      text b\n      text bg\n      text benchText\n      button \"Bench\" press=runBenchAction\n");
    let c_contract = format!("{WATCH_CONTRACT_BASE}  view:\n    column gap=4:\n      text t\n      text l\n      text s\n      text f\n      text b\n      text bg\n");

    let (_rs_dir, rs_out, rs_bundle, rs_prod) = build_svc(
        "org.example.watchsvcrs",
        "WatchSvcRs",
        &rs_contract,
        "app.rs",
        WATCH_SERVICES_RS,
        true,
    );
    assert!(rs_bundle.join("assets/watch-probe.txt").is_file());
    run(
        "/usr/bin/codesign",
        &strings(&[
            "--verify",
            "--deep",
            "--strict",
            rs_bundle.to_str().unwrap(),
        ]),
    )
    .unwrap();
    println!(
        "[WATCH_RELEASE] rust_watch_release_exe_bytes={}",
        fs::metadata(rs_bundle.join("WatchSvcRs")).unwrap().len()
    );
    let _ = simctl(&["install", &udid, rs_bundle.to_str().unwrap()]);
    let launched = simctl(&["launch", &udid, "org.example.watchsvcrs.watchkitapp"]);
    println!("[WATCH_RELEASE] launched bundle: {}", launched.trim());
    let _ = run(
        "xcrun",
        &strings(&[
            "simctl",
            "terminate",
            &udid,
            "org.example.watchsvcrs.watchkitapp",
        ]),
    );

    let probe_swift = |header: &str, init_del: &str, on_ready: &str, tag: &str| {
        format!(
            r#"import Foundation
{header}
@main struct WatchProbe {{
  @MainActor static func main() async throws {{
    {init_del}
    var frame = driver.initial!
    let stream = AsyncStream<Void> {{ cont in
      driver.onWake {{ cont.yield(()) }}
      Task.detached {{ for _ in 0..<80 {{ try? await Task.sleep(nanoseconds: 150_000_000); cont.yield(()) }}; cont.finish() }}
    }}
    func ackAll() async throws {{ while let next = try await driver.send(.shown(frame.ack)) {{ frame = next }} }}
    try await ackAll(); if let next = try await driver.send(.library) {{ frame = next; try await ackAll() }}
    var iter = stream.makeAsyncIterator()
    for _ in 0..<80 {{
      let texts = frame.items.map(\.title)
      {on_ready}
      guard await iter.next() != nil else {{ break }}
      if let next = try await driver.send(.library) {{ frame = next; try await ackAll() }}
    }}
    fputs("{tag}_TIMEOUT:\(frame.items.map(\.title))\n", stderr); exit(1)
  }}
}}
"#
        )
    };

    let rs_header = r#"import Security
import WatchKit
import Darwin
func medUs(_ n: Int, _ body: () -> Void) -> UInt64 { var s: [UInt64] = []; for _ in 0..<n { let t0 = DispatchTime.now().uptimeNanoseconds; body(); s.append((DispatchTime.now().uptimeNanoseconds - t0) / 1000) }; s.sort(); return s[s.count / 2] }
func directBench() -> (UInt64, UInt64, UInt64, UInt64, UInt64) {
  let kq = kqueue(); defer { close(kq) }; var seq: UInt = 1
  let dT = medUs(20) { var ev = kevent(ident: seq, filter: Int16(EVFILT_TIMER), flags: UInt16(EV_ADD | EV_ONESHOT), fflags: UInt32(NOTE_CRITICAL | NOTE_USECONDS), data: 5_000, udata: nil); var out = kevent(); _ = kevent(kq, &ev, 1, &out, 1, nil); seq += 1 }
  let payload = Data(repeating: 0x53, count: 1024); let base: [String: Any] = [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: "org.example.watchsvcrs.direct", kSecAttrAccount as String: "bench"]
  SecItemDelete(base as CFDictionary)
  let dS = medUs(20) { SecItemDelete(base as CFDictionary); var add = base; add[kSecValueData as String] = payload; assert(SecItemAdd(add as CFDictionary, nil) == errSecSuccess); var rd = base; rd[kSecReturnData as String] = true; var item: CFTypeRef?; assert(SecItemCopyMatching(rd as CFDictionary, &item) == errSecSuccess && (item as? Data)?.count == 1024) }
  SecItemDelete(base as CFDictionary)
  let dir = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]; try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
  let file = dir.appendingPathComponent("direct-bench.bin"); let fp = Data(repeating: 0x46, count: 4096)
  let dF = medUs(20) { try! fp.write(to: file, options: .atomic); assert((try! Data(contentsOf: file)).count == 4096) }; try? FileManager.default.removeItem(at: file)
  let dL = medUs(20) { let sem = DispatchSemaphore(value: 0); ProcessInfo.processInfo.performExpiringActivity(withReason: "direct-bench") { _ in sem.signal() }; _ = sem.wait(timeout: .now() + .seconds(2)) }
  let dB = medUs(10) { UserDefaults.standard.set(["sync": "bgTick"], forKey: "exact.watch.bg.direct.bench"); UserDefaults.standard.removeObject(forKey: "exact.watch.bg.direct.bench") }
  return (dT, dS, dF, dL, dB)
}
final class ProbeDelegate: ExactWatchServicesDelegate, @unchecked Sendable { var host: ExactLibraryServicesHost?; func attachServicesHost(_ host: ExactLibraryServicesHost) { self.host = host } }"#;
    let rs_init = format!(
        r#"let probeDel = ProbeDelegate()
    let driver = WatchDriver(plan: URL(fileURLWithPath: {:?}), measure: measureText, size: WatchSize(width: 198, height: 242, font: 17), servicesDelegate: probeDel)
    Task {{ try? await Task.sleep(nanoseconds: 150_000_000); probeDel.host?.deliverLifeEvent(2, taskId: 0); try? await Task.sleep(nanoseconds: 50_000_000); probeDel.host?.deliverLifeEvent(1, taskId: 0); try? await Task.sleep(nanoseconds: 30_000_000); probeDel.host?.deliverLifeEvent(1, taskId: 0); try? await Task.sleep(nanoseconds: 50_000_000); probeDel.host?.deliverLifeEvent(2, taskId: 0) }}"#,
        rs_bundle.join("watch.plan").display().to_string()
    );
    let rs_check = r#"if texts.contains(where: { $0.hasPrefix("TIMERS:true:true:true:true") }) && texts.contains("LIFE:fg:true:Some(Background):Some(Foreground):Some(Background)") && texts.contains("SECRETS:big=73728:gone=true:denied=true:pub=65:sig=true:ecdh=true:kgone=true") && texts.contains("FILES:asset=watch-asset-ok:rd=watch-files:list=hello.txt:watch=true:pick_unsup=true") && texts.contains("BG:system-relaunch") {
        print("WATCH_RS_OK:" + texts.joined(separator: "|"))
        guard exactWatchRunBackground(source: "bgTick", cancel: ExactBgCancel()) else { exit(2) }; print("WATCH_RS_BG_WAKE_OK")
        let (dT, dS, dF, dL, dB) = directBench()
        guard let btn = frame.items.first(where: { $0.title == "Bench" })?.target else { exit(3) }
        if let next = try await driver.send(.press(btn)) { frame = next; try await ackAll() }
        var benchLine = ""
        for _ in 0..<80 { if let f = frame.items.map(\.title).first(where: { $0.hasPrefix("BENCH:") }) { benchLine = String(f.dropFirst(6)); break }; guard await iter.next() != nil else { break }; if let next = try await driver.send(.library) { frame = next; try await ackAll() } }
        guard !benchLine.isEmpty else { exit(4) }
        print("WATCH_BENCH direct_timer_us=\(dT) direct_secret_us=\(dS) direct_file_us=\(dF) direct_life_us=\(dL) direct_bg_us=\(dB) \(benchLine)"); return
      }"#;
    let rs_swift = probe_swift(rs_header, &rs_init, rs_check, "WATCH_RS");
    let rs_out_txt = build_and_run_watch_probe(
        &udid,
        &plat,
        &sdk,
        &triple,
        "org.example.watchsvcrs",
        "WatchSvcProbe",
        &rs_bundle,
        &rs_out,
        &rs_prod,
        &rs_swift,
    );
    println!("{rs_out_txt}");
    assert!(
        rs_out_txt.contains("WATCH_RS_OK:")
            && rs_out_txt.contains("WATCH_RS_BG_WAKE_OK")
            && rs_out_txt.contains("WATCH_BENCH ")
    );

    let (_c_dir, c_out, c_bundle, c_prod) = build_svc(
        "org.example.watchsvcc",
        "WatchSvcC",
        &c_contract,
        "app.c",
        WATCH_SERVICES_C,
        false,
    );
    let c_init = format!("let driver = WatchDriver(plan: URL(fileURLWithPath: {:?}), measure: measureText, size: WatchSize(width: 198, height: 242, font: 17))", c_bundle.join("watch.plan").display().to_string());
    let c_check = r#"if texts.contains("C_TIMERS_OK") && texts.contains("C_LIFE_OK") && texts.contains("C_SECRETS_OK") && texts.contains("C_FILES_OK") && texts.contains("C_BG:system-relaunch") { guard exactWatchRunBackground(source: "bgTick", cancel: ExactBgCancel()) else { exit(2) }; print("WATCH_C_OK:" + texts.joined(separator: "|")); return }"#;
    let c_swift = probe_swift("", &c_init, c_check, "WATCH_C");
    let c_out_txt = build_and_run_watch_probe(
        &udid,
        &plat,
        &sdk,
        &triple,
        "org.example.watchsvcc",
        "WatchCSvcProbe",
        &c_bundle,
        &c_out,
        &c_prod,
        &c_swift,
    );
    println!("{c_out_txt}");
    assert!(c_out_txt.contains("WATCH_C_OK:"));
}
