//! `app.aln` follows all 12 rules of `app-library/fixtures/net_rules.rs`.
#![cfg(unix)]

use exact_library_abi as abi;
use exact_library_build::{find_alien, host_target, test_compiler, Language};
use exact_library_carrier::Library;
use std::ffi::CString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

#[path = "../../fixtures/net_rules.rs"]
mod net_rules;

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
}

fn alien_target(triple: &str) -> &'static str {
    match triple {
        "aarch64-apple-darwin" => "aarch64-apple-darwin",
        "x86_64-apple-darwin" => "x86_64-apple-darwin",
        "aarch64-unknown-linux-gnu" => "aarch64-unknown-linux-gnu",
        "x86_64-unknown-linux-gnu" => "x86_64-unknown-linux-gnu",
        other => panic!("unsupported host triple for alien_net_rules: {other}"),
    }
}

fn alien_stdlib_dir(alien: &Path) -> Option<PathBuf> {
    let dir = alien.parent()?;
    for cand in [dir.join("lib"), dir.parent()?.join("lib")] {
        if cand.is_dir() {
            return Some(cand);
        }
    }
    None
}

const RULES_ALN: &str = r#"(module exact_rules
  (export handle-rule)
  (import exact_app)
  (import exact_pv)

  (def- read-briefly ((t-read Task)) -> Task
    (task-catch
      (task-race
        (task-bind t-read (lambda (v) (task-ok (Some v))))
        (task-bind (sleep 1) (lambda (_) (task-ok (None)))))
      (lambda (_) (task-ok (None)))))

  (def- str-lt-loop ((a str) (b str) (i i64) (na i64) (nb i64)) -> bool
    (if (or (>= i na) (>= i nb))
      (< na nb)
      (let ((ca (char-code-at a i))
            (cb (char-code-at b i)))
        (if (= ca cb)
          (str-lt-loop a b (+ i 1) na nb)
          (< ca cb)))))

  (def- sort-pair ((a str) (b str)) -> str
    (if (str-lt-loop a b 0 (len a) (len b)) (cat a " " b) (cat b " " a)))

  (def- recv-text ((sock WsSocket)) -> Task
    (task-do
      (m <- (ws-recv sock))
      (match m
        ((Ok msg) (task-ok (if (= (WsMsg-kind msg) (WS_TEXT)) (WsMsg-data msg) "none")))
        ((Err _) (task-ok "none")))))

  (def- chunk-text ((stream HttpStream)) -> Task
    (task-do
      (ch <- (http-next-chunk stream))
      (task-ok (if (HttpChunk-has-data ch) (HttpChunk-data ch) "none"))))

  (def- drain-reply ((stream HttpStream)) -> Task
    (task-do
      (ch <- (http-next-chunk stream))
      (if (HttpChunk-done ch) (task-ok nil) (drain-reply stream))))

  (def- drain-pkg-events ((sub-id i64) (acc str)) -> Task
    (task-do
      (ev <- (pkg-sub-next sub-id))
      (let k (PkgEvent-kind ev))
      (cond
        ((= k (PKG_EVENT_ITEM))
         (let ((txt (match (PkgEvent-value ev) ((PvText s) s) (_ ""))))
           (drain-pkg-events sub-id (if (= (len acc) 0) txt (cat acc " " txt)))))
        ((= k (PKG_EVENT_ERROR))
         (let ((c (PkgEvent-code ev)))
           (task-ok (if (= (len acc) 0) c (cat acc " " c)))))
        (t (task-ok acc)))))

  (def- send-code ((ch HttpBodyChannel)) -> Task
    (task-catch
      (task-do (http-upload-send ch "nobody reads this") (task-ok "sent"))
      (lambda (e) (task-ok (AppError-code e)))))

  (def- kind-words-loop ((s str) (i i64) (n i64) (sb strbuf)) -> str
    (if (>= i n)
      (strbuf-to-str sb)
      (let ((c (char-code-at s i)))
        (kind-words-loop s (+ i 1) n
          (strbuf-push-str! sb (if (= c 95) " " (sub s i (+ i 1))))))))

  (def- kind-words ((k i64)) -> str
    (let ((s (net-error-kind-name k)))
      (kind-words-loop s 0 (len s) (strbuf-new (len s)))))

  (def handle-rule ((src str)) -> Task
    (cond
      ((equal src "rules open and keep")
       (task-do
         (sock <- (ws-connect "wss://chat.test/live" nil nil))
         (state-set sock)
         (sleep 3600000)
         (task-ok "")))

      ((equal src "rules read kept")
       (task-do
         (sock <- (state-get))
         (if (null sock) (task-ok "none") (recv-text sock))))

      ((equal src "rules two socket readers")
       (task-do
         (sock <- (ws-connect "wss://chat.test/live" nil nil))
         (pair <- (task-join (recv-text sock) (recv-text sock)))
         (task-ok (sort-pair (car pair) (cdr pair)))))

      ((equal src "rules two reply readers")
       (with-http-stream (http-get "https://api.test/")
         (lambda (reply)
           (task-do
             (res <- (task-join-all (list (chunk-text reply) (chunk-text reply) (sleep 1))))
             (task-ok (sort-pair (car res) (car (cdr res))))))))

      ((equal src "rules stopped read")
       (with-http-stream (http-get "https://api.test/")
         (lambda (reply)
           (task-do
             (_ <- (read-briefly (http-next-chunk reply)))
             (_ <- (sleep 1))
             (chunk-text reply)))))

      ((equal src "rules read in time")
       (with-http-stream (http-get "https://api.test/")
         (lambda (reply)
           (task-do
             (first <- (read-briefly (http-next-chunk reply)))
             (match first
               ((Some ch) (task-ok (if (HttpChunk-has-data ch) (HttpChunk-data ch) "none")))
               ((None) (chunk-text reply)))))))

      ((equal src "rules refused upload")
       (task-do
         (ch <- (http-body-channel))
         (res <- (task-join
                   (send-code ch)
                   (task-do
                     (reply <- (http-open (http-body-stream (http-post "https://api.test/") ch)))
                     (drain-reply reply)
                     (second <- (send-code ch))
                     (task-ok (cons (HttpStream-status reply) second)))))
         (let first (car res))
         (let rest (cdr res))
         (task-ok (cat (number-to-string (car rest)) " " first " " (cdr rest)))))

      ((equal src "rules closed upload")
       (task-do
         (ch <- (http-body-channel))
         (res <- (task-join
                   (send-code ch)
                   (task-do
                     (reply <- (http-open (http-body-stream (http-post "https://api.test/") ch)))
                     (http-upload-close ch)
                     (task-ok (HttpStream-status reply)))))
         (task-ok (cat (number-to-string (cdr res)) " " (car res)))))

      ((equal src "rules package bytes")
       (task-do
         (rep <- (pkg-call "@test/bytes" "send" (PvList (list (PvText "@0"))) (list "to")))
         (if (not (PkgReply-ok rep))
           (task-fail (PkgReply-code rep) (PkgReply-message rep))
           (let ((vs (PkgReply-views rep)))
             (task-ok (if (null vs) "none" (car vs)))))))

      ((equal src "rules package events")
       (with-pkg-sub (pkg-subscribe "@test/bytes" "news" (PvList nil) nil)
         (lambda (sub)
           (task-do
             (_ <- (read-briefly (pkg-sub-next sub)))
             (_ <- (pkg-call "@test/bytes" "go" (PvList nil) nil))
             (drain-pkg-events sub "")))))

      ((equal src "rules stopped event")
       (with-pkg-sub (pkg-subscribe "@test/bytes" "news" (PvList nil) nil)
         (lambda (sub)
           (task-do
             (_ <- (read-briefly (pkg-sub-next sub)))
             (_ <- (sleep 1))
             (ev <- (pkg-sub-next sub))
             (match (PkgEvent-value ev)
               ((PvText s) (task-ok s))
               (_ (task-ok "none")))))))

      ((equal src "rules http error")
       (task-catch
         (task-do
           (_ <- (http-open (http-get "https://api.test/")))
           (task-ok "opened"))
         (lambda (e)
           (task-ok (cat (AppError-code e) " " (kind-words (AppError-kind e)))))))

      ((equal src "rules socket error")
       (task-catch
         (task-do
           (_ <- (ws-connect "wss://chat.test/live" nil nil))
           (task-ok "opened"))
         (lambda (e)
           (task-ok (cat (AppError-code e) " " (kind-words (AppError-kind e)) " "
                         (number-to-string (AppError-status e)))))))

      ((equal src "rules transfer error")
       (task-catch
         (task-do
           (_ <- (transfer-list))
           (task-ok "listed"))
         (lambda (e)
           (task-ok (cat (AppError-code e) " " (kind-words (AppError-kind e)))))))

      (t (task-fail "E_ARGUMENTS" src)))))
"#;

const ENTRY_ALN: &str = r#"(import exact_pv)
(import exact_turn)
(import exact_rules :as rules)

(def- exact-dispatch ((__app any) (__src str) (__buf str) (__args-pos i64) (__views (list any))) -> any (!ffi !dyn)
  (let ((_ __app) (__ __buf) (___ __args-pos) (____ __views))
    (list (rules/handle-rule __src) (lambda (__sb __v) (pv-w-str __sb __v)) nil nil)))

(def- exact-main-lookup ((__name str)) -> i64
  (let ((_ __name)) -1))

(def entry-main ((__idx i64) (__hptr int) (__aptr int) (__alen int) (__ctx int)) -> i64 (!ffi !dyn)
  (let ((_ __idx) (__ __hptr) (___ __aptr) (____ __alen) (_____ __ctx)) -1))

(def entry-open ((__host int)) -> int (!ffi !dyn)
  (rt-open __host nil exact-dispatch exact-main-lookup))

(def entry-turn ((__app int) (__ev int) (__wk int)) -> i64 (!ffi !dyn)
  (rt-turn __app __ev __wk))

(def entry-release ((__app int)) -> i64 !ffi
  (rt-release __app))

(def entry-close ((__app int)) -> i64 !ffi
  (rt-close __app))

(export-c "exact_alien_entry_open" entry-open ((host c-ptr)) -> c-ptr)
(export-c "exact_alien_entry_turn" entry-turn ((app c-ptr) (ev c-ptr) (wk c-ptr)) -> i32 :on-error -1)
(export-c "exact_alien_entry_release" entry-release ((app c-ptr)) -> void)
(export-c "exact_alien_entry_close" entry-close ((app c-ptr)) -> void)
(export-c "exact_alien_entry_main" entry-main ((idx i32) (handles c-ptr) (arg c-ptr) (len u64) (ctx c-ptr)) -> i32 :on-error -1)
"#;

const BRIDGE_C: &str = r#"#include "exact_alien_bridge.h"

static const uint8_t exact_alien_exports_bytes_[] = { 6, 0, 0, 0, 0 };

static const exact_library exact_alien_library_ = {
    EXACT_LIBRARY_VERSION,
    sizeof(exact_library),
    { exact_alien_exports_bytes_, sizeof(exact_alien_exports_bytes_) },
    NULL,
    0u,
    exact_alien_open_,
    exact_alien_turn_,
    exact_alien_release_,
    exact_alien_close_,
    exact_alien_drop_view_,
};

__attribute__((visibility("default")))
const exact_library *exact_library_alien(const exact_platform *platform) {
    (void)platform;
    (void)exact_alien_alien_lib_init();
    return &exact_alien_library_;
}
"#;

fn compiled_table_ptr() -> Option<usize> {
    static PTR: OnceLock<Option<usize>> = OnceLock::new();
    *PTR.get_or_init(|| {
        if !test_compiler(Language::Alien) {
            return None;
        }
        let alien = find_alien(&[]).expect("EXACT_ALIEN / alien must be available");
        let root = repo_root();
        let sdk_dir = root.join("app-library/alien");
        let dir = tempfile::Builder::new()
            .prefix("exact-alien-net-rules-")
            .tempdir()
            .unwrap()
            .keep();
        let stage = dir.join("stage");
        fs::create_dir_all(&stage).unwrap();

        fs::copy(
            sdk_dir.join("exact_plat_native.aln"),
            stage.join("exact_plat.aln"),
        )
        .unwrap();
        for name in [
            "exact_abi.aln",
            "exact_pv.aln",
            "exact_slab.aln",
            "exact_json.aln",
            "exact_app.aln",
            "exact_rt.aln",
            "exact_net.aln",
            "exact_svc.aln",
            "exact_step.aln",
            "exact_turn.aln",
        ] {
            fs::copy(sdk_dir.join(name), stage.join(name)).unwrap();
        }
        fs::write(stage.join("exact_rules.aln"), RULES_ALN).unwrap();
        let entry_aln = stage.join("exact_entry.aln");
        fs::write(&entry_aln, ENTRY_ALN).unwrap();

        let triple = host_target();
        let atarget = alien_target(&triple);
        let entry_o = dir.join("entry.o");
        let mut cmd = Command::new(&alien);
        cmd.args([
            "--target",
            atarget,
            "--lib",
            "-O1",
            "--hidden",
            "--lib-prefix",
            "exact_alien_",
            "--function-sections",
        ]);
        if atarget == "aarch64-apple-darwin" {
            cmd.args(["--minos", "14.0"]);
        }
        if let Some(stdlib) = alien_stdlib_dir(&alien) {
            cmd.arg("--lib-dir").arg(stdlib);
        }
        cmd.arg("--lib-dir")
            .arg(&stage)
            .arg("--out-obj")
            .arg(&entry_o)
            .arg("--file")
            .arg(&entry_aln);
        let out = cmd.output().unwrap();
        assert!(
            out.status.success(),
            "compile alien net_rules failed:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );

        let bridge_c = dir.join("bridge.c");
        let bridge_o = dir.join("bridge.o");
        fs::write(&bridge_c, BRIDGE_C).unwrap();
        let cc = Command::new("cc")
            .args(["-std=c11", "-c", "-O1", "-fPIC"])
            .arg("-I")
            .arg(root.join("app-library/abi/include"))
            .arg("-I")
            .arg(&sdk_dir)
            .arg(&bridge_c)
            .arg("-o")
            .arg(&bridge_o)
            .output()
            .unwrap();
        assert!(
            cc.status.success(),
            "compile alien bridge failed:\n{}",
            String::from_utf8_lossy(&cc.stderr)
        );

        let ext = if cfg!(target_os = "macos") {
            "dylib"
        } else {
            "so"
        };
        let dylib = dir.join(format!("libalien_net_rules.{ext}"));
        let mut ld = Command::new("cc");
        ld.args(["-shared", "-O1"]).arg(&entry_o).arg(&bridge_o);
        if cfg!(target_os = "macos") {
            ld.args([
                "-Wl,-dead_strip",
                "-Wl,-exported_symbol,_exact_library_alien",
            ]);
        } else {
            ld.args(["-Wl,--gc-sections", "-lm", "-ldl", "-lpthread"]);
        }
        ld.arg("-o").arg(&dylib);
        let ld_out = ld.output().unwrap();
        assert!(
            ld_out.status.success(),
            "link alien net_rules failed:\n{}",
            String::from_utf8_lossy(&ld_out.stderr)
        );

        let c_path = CString::new(dylib.to_string_lossy().as_bytes()).unwrap();
        let c_sym = CString::new("exact_library_alien").unwrap();
        unsafe {
            let handle = libc::dlopen(c_path.as_ptr(), libc::RTLD_NOW | libc::RTLD_NODELETE);
            assert!(!handle.is_null(), "dlopen alien net_rules failed");
            let sym = libc::dlsym(handle, c_sym.as_ptr());
            assert!(!sym.is_null(), "dlsym exact_library_alien failed");
            let entry: extern "C" fn(*const abi::Platform) -> *const abi::Library =
                std::mem::transmute(sym);
            let tbl = entry(&abi::Platform::NONE);
            assert!(!tbl.is_null(), "exact_library_alien returned null");
            Some(tbl as usize)
        }
    })
}

fn library() -> Option<Library> {
    let ptr = compiled_table_ptr()?;
    Some(unsafe { Library::new(ptr as *const abi::Library) }.unwrap())
}

net_rules::net_rules!(optional library:
    open_socket_outlives_its_call
    connecting_socket_closes_with_its_call
    two_tasks_read_one_socket
    two_tasks_read_one_reply
    stopped_read_leaves_the_reply_open
    time_limit_loses_no_bytes
    reply_that_ends_first_ends_the_upload
    closed_upload_ends_a_waiting_send
    package_bytes_travel_beside_the_value
    package_events_wait_for_a_reader
    stopped_event_read_still_unsubscribes
    errors_have_the_same_codes
);
