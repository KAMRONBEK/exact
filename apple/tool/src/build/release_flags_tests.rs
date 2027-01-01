//! Release Swift metadata, class registration and stripped iOS export tests (LLP 1258.002 D3).
use super::*;

#[cfg(target_arch = "aarch64")]
#[test]
fn ios_release_provider_keeps_reflection_metadata_and_stripped_exports() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path();
    let pkg = app.join("modules/probe");
    fs::create_dir_all(pkg.join("ios")).unwrap();
    fs::create_dir_all(pkg.join("macos")).unwrap();
    fs::create_dir(pkg.join("previews")).unwrap();
    fs::write(
        pkg.join("previews/seed.swift"),
        r#"#error("A preview fixture entered the release build")"#,
    )
    .unwrap();
    fs::write(
        pkg.join("module.contract"),
        "module:\n  async describe() -> string\n",
    )
    .unwrap();
    let provider_src = r#"import ExactAppModules
import struct ExactModules.CallContext

public struct ProbeRecord {
  public let sku: String
  public let count: Int
  public init(sku: String, count: Int) {
    self.sku = sku
    self.count = count
  }
}

@_cdecl("ios_provider_hook")
public func iosProviderHook() -> Int32 { 73 }

public func inspectProbeFields() -> String {
  Mirror(reflecting: ProbeRecord(sku: "A1", count: 4))
    .children
    .compactMap { $0.label }
    .joined(separator: ",")
}

@MainActor public final class ProbeModule: ExactModule {
  public func describe(context: CallContext, args: LocalProbe_DescribeArgs) async throws -> String {
    precondition(self.context.previewDatabase == nil)
    return self.context.developmentDataDirectory?.path ?? inspectProbeFields()
  }
}
"#;
    fs::write(pkg.join("ios/Provider.swift"), provider_src).unwrap();
    fs::write(pkg.join("macos/Provider.swift"), provider_src).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.probe","name":"Probe"},"packages":["local/probe"]}"#,
    )
    .unwrap();
    let entry = app.join("app.contract");
    fs::write(
        &entry,
        r#"use describe from "local/probe"
component App:
  mutation answer as shape string
  action run:
    send answer = describe()
  view:
    button "Go" press=run

preview "Sample"(setup="probe/seed:memory"):
  App()
"#,
    )
    .unwrap();
    let plan = contract::compile_path(&entry).unwrap();

    // 1. Compile the provider through `Packages::attach` (the exact embedded release path)
    //    and run it on macOS to prove `Mirror` still sees stored fields of a provider model
    //    even while the host and embedded SDK disable reflection metadata.
    let mac_out = app.join("mac-out");
    fs::create_dir(&mac_out).unwrap();
    let mac_sdk = run("xcrun", &strings(&["--sdk", "macosx", "--show-sdk-path"])).unwrap();
    let mac_packages = native_views::local::macos(&plan, app).unwrap();
    let mut mac_sources = Vec::new();
    let mac_links = mac_packages
        .attach(
            &native_views::local::Build {
                out: &mac_out,
                cache: &mac_out,
                resources: &mac_out,
                sdk: &mac_sdk,
                sdk_name: "macosx",
                triple: "arm64-apple-macos14.0",
                has_exact_modules: false,
            },
            &mut mac_sources,
        )
        .unwrap();
    let main_swift = mac_out.join("Main.swift");
    fs::write(
        &main_swift,
        r#"import LocalProbe
@main struct MirrorCheck {
  static func main() {
    print(inspectProbeFields())
  }
}
"#,
    )
    .unwrap();
    let mac_bin = mac_out.join("mirror_check");
    let mut mac_cmd = strings(&[
        "swiftc",
        "-parse-as-library",
        "-Osize",
        "-whole-module-optimization",
        "-sdk",
        &mac_sdk,
        "-target",
        "arm64-apple-macos14.0",
        "-I",
        mac_out.to_str().unwrap(),
        main_swift.to_str().unwrap(),
        "-Xlinker",
        "-dead_strip",
        "-o",
        mac_bin.to_str().unwrap(),
    ]);
    mac_cmd.extend(macos_release_swift_flags(false));
    mac_cmd.extend(mac_links);
    run_swift(&mac_cmd, &mac_out).unwrap();
    assert_eq!(run(mac_bin.to_str().unwrap(), &[]).unwrap(), "sku,count");

    // 2. Compile the same provider for iOS release, link with `release_link_flags`, strip via
    //    `publication::finalize_bundle`, and verify `dyld_info -exports` on the final stripped
    //    iOS executable retains `_ios_provider_hook` (while bare `strip` loses it).
    let ios_out = app.join("ios-out");
    let ios_bundle = ios_out.join("Probe.app");
    fs::create_dir_all(&ios_bundle).unwrap();
    let ios_sdk = run("xcrun", &strings(&["--sdk", "iphoneos", "--show-sdk-path"])).unwrap();
    let ios_packages = native_views::local::ios(&plan, app).unwrap();
    let mut ios_sources = Vec::new();
    let ios_links = ios_packages
        .attach(
            &native_views::local::Build {
                out: &ios_out,
                cache: &ios_out,
                resources: &ios_bundle,
                sdk: &ios_sdk,
                sdk_name: "iphoneos",
                triple: "arm64-apple-ios16.0",
                has_exact_modules: false,
            },
            &mut ios_sources,
        )
        .unwrap();
    // Embedded release SDK omits library evolution (.swiftinterface), while keeping providers intact.
    assert!(!ios_out.join("ExactAppModules.swiftinterface").exists());
    let flags = |worlds| ios_release_link_flags(&ios_packages, &ios_out, worlds).unwrap();
    let (link_flags, hooks) = flags(true);
    assert_eq!(hooks, ["_ios_provider_hook"]);
    assert_eq!(flags(false), (link_flags.clone(), hooks.clone()));
    let ios_main = ios_out.join("IosMain.swift");
    fs::write(
        &ios_main,
        r#"import LocalProbe
@main struct IosHookCheck {
  static func main() {
    _ = inspectProbeFields()
  }
}
"#,
    )
    .unwrap();
    let ios_exe = ios_bundle.join("Probe");
    let mut ios_cmd = strings(&[
        "--sdk",
        "iphoneos",
        "swiftc",
        "-parse-as-library",
        "-Osize",
        "-whole-module-optimization",
        "-sdk",
        &ios_sdk,
        "-target",
        "arm64-apple-ios16.0",
        "-I",
        ios_out.to_str().unwrap(),
        ios_main.to_str().unwrap(),
    ]);
    ios_cmd.extend(macos_release_swift_flags(false));
    ios_cmd.extend(ios_links);
    ios_cmd.extend(link_flags);
    ios_cmd.extend(swift_args(
        "-Xlinker",
        [
            "-dead_strip",
            "-no_adhoc_codesign",
            "-map",
            ios_out.join("link.map").to_str().unwrap(),
        ],
    ));
    ios_cmd.extend(["-o".into(), ios_exe.display().to_string()]);
    run_swift(&ios_cmd, &ios_out).unwrap();

    // Seed: bare `strip` drops exported hooks from the Mach-O dyld export trie, and
    // `verify_stripped_exports` must refuse it.
    let bare_copy = ios_out.join("Probe.bare-stripped");
    fs::copy(&ios_exe, &bare_copy).unwrap();
    run("xcrun", &["strip".into(), bare_copy.display().to_string()]).unwrap();
    let err = publication::verify_stripped_exports(&bare_copy, &hooks)
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("_ios_provider_hook"),
        "expected refusal for stripped export, got: {err}"
    );

    // Production path: `finalize_bundle` keeps `_ios_provider_hook` exported after stripping.
    let entitlements = exact_apple_stamp::plist::Entitlements::new(
        &Default::default(),
        "dev.exact.probe",
        exact_apple_stamp::SdkTarget::Device,
        false,
        false,
        false,
    );
    let product = publication::finalize_bundle(
        &ios_out,
        ios_bundle,
        ios_exe,
        "dev.exact.probe".into(),
        "<plist/>",
        publication::Signing::External((entitlements, &Default::default(), false)),
        &Default::default(),
        &hooks,
        None,
    )
    .unwrap();
    let dyld = run(
        "xcrun",
        &[
            "dyld_info".into(),
            "-exports".into(),
            product.executable.display().to_string(),
        ],
    )
    .unwrap();
    assert!(
        dyld.lines()
            .any(|line| line.split_whitespace().next_back() == Some("_ios_provider_hook")),
        "missing _ios_provider_hook in stripped iOS exports:\n{dyld}"
    );
}

#[test]
fn macos_release_keeps_private_classes_registered_with_the_objective_c_runtime() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let source = dir.join("main.swift");
    fs::write(
        &source,
        r#"import Foundation
private final class Hidden: NSObject {}
let view: NSObject = Hidden()
print(Bundle(for: type(of: view)) === Bundle.main)
"#,
    )
    .unwrap();
    let app = dir.join("app");
    let mut compile = strings(&[
        "swiftc",
        "-Osize",
        "-whole-module-optimization",
        source.to_str().unwrap(),
        "-Xlinker",
        "-dead_strip",
        "-o",
        app.to_str().unwrap(),
    ]);
    compile.extend(macos_release_swift_flags(false));
    let with = |extra: &[&str]| {
        let mut args = compile.clone();
        args.extend(strings(extra));
        run_swift(&args, dir).unwrap();
        run(app.to_str().unwrap(), &[])
    };
    assert_eq!(with(&[]).unwrap(), "true");
    // Seed: the runtime aborts when it meets an instance whose class is not listed.
    let refused = with(&["-Xfrontend", "-conditional-runtime-records"])
        .unwrap_err()
        .to_string();
    assert!(refused.contains("no class for metaclass"), "{refused}");
}

#[test]
fn exls_preload_skips_later_plan_read_only_when_verified_and_complete() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let apple = super::root().join("apple");
    let carrier = apple.join("transport/Carrier.swift");
    let header = apple.join("transport/Carrier.h");
    let include = apple.join("include");

    // It accepts connections and answers none, so a launch request stays in flight.
    let silent = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    // 1. Plain plan whose launch row fits in EXLS (bit 1 clear).
    let complete_plan = contract::compile(
        &r#"type Item = { id: string }
source load() -> Item[]:
  url "http://127.0.0.1:1/complete"
  timeout 45000
component App:
  resource items = load() as shape Item[] else empty()
  view:
    text "ok"
"#
        .replace(":1/", &format!(":{}/", silent.local_addr().unwrap().port())),
    )
    .unwrap()
    .encode();
    let complete_exls = exact_loader::exls::encode_for_plan(&complete_plan).unwrap();
    let decoded = exact_loader::exls::decode(&complete_exls, Some(&complete_plan), true).unwrap();
    assert!(!decoded.has_route_dependent() && decoded.pre_url_rows.len() == 1);

    // 2. Plan with 16 custom headers + default Accept (17 > EXLS_MAX_HEADERS=16):
    //    EXLS omits the row and sets bit 1 so Carrier must still read the plan.
    let mut header_lines = String::new();
    for i in 0..16 {
        header_lines.push_str(&format!("  header \"X-H{i}\" \"v\"\n"));
    }
    let overflow_plan = contract::compile(&format!(
        "type Item = {{ id: string }}\nsource load() -> Item[]:\n  url \"http://127.0.0.1:1/overflow\"\n{header_lines}component App:\n  resource items = load() as shape Item[] else empty()\n  view:\n    text \"ok\"\n"
    ))
    .unwrap()
    .encode();
    assert_eq!(exact_loader::launch::requests(&overflow_plan, "/").len(), 1);
    let overflow_exls = exact_loader::exls::encode_for_plan(&overflow_plan).unwrap();
    let decoded_over =
        exact_loader::exls::decode(&overflow_exls, Some(&overflow_plan), true).unwrap();
    assert!(decoded_over.has_route_dependent() && decoded_over.pre_url_rows.is_empty());

    fs::write(dir.join("complete.plan"), &complete_plan).unwrap();
    fs::write(dir.join("complete.exls"), &complete_exls).unwrap();
    fs::write(dir.join("overflow.plan"), &overflow_plan).unwrap();
    fs::write(dir.join("overflow.exls"), &overflow_exls).unwrap();

    let stub = dir.join("stub.c");
    fs::write(
        &stub,
        r#"#include <stddef.h>
#include <stdint.h>
#include <stdbool.h>
#include <stdatomic.h>
static _Atomic int launch_decode_calls = 0;
static _Atomic bool sentinel_seen = false;
int probe_take_launch_calls(void) { return atomic_exchange(&launch_decode_calls, 0); }
bool probe_take_sentinel(void) { return atomic_exchange(&sentinel_seen, false); }
void exact_carrier_poll(void *a, void *b, void (*c)(void *, void *, uint32_t), void (*d)(void *, uint64_t)) {}
void exact_carrier_release(void *a) {}
uint64_t exact_carrier_ticket(const void *a) { return 0; }
size_t exact_carrier_body_ceiling(void) { return 1024; }
const uint8_t *exact_carrier_url(const void *a, size_t *n) { *n = 0; return (const uint8_t *)""; }
const uint8_t *exact_carrier_method(const void *a, size_t *n) { *n = 0; return (const uint8_t *)""; }
const uint8_t *exact_carrier_request_body(const void *a, size_t *n) { *n = 0; return NULL; }
size_t exact_carrier_header_count(const void *a) { return 0; }
const uint8_t *exact_carrier_header_name(const void *a, size_t i, size_t *n) { *n = 0; return (const uint8_t *)""; }
const uint8_t *exact_carrier_header_value(const void *a, size_t i, size_t *n) { *n = 0; return (const uint8_t *)""; }
void *exact_carrier_response(uint16_t s) { return NULL; }
void exact_carrier_header(void *a, const char *b, const char *c) {}
void exact_carrier_body(void *a, const uint8_t *b, size_t c) {}
void *exact_carrier_failure(const char *a, uint32_t b) { return NULL; }
const uint8_t *exact_carrier_deliver(void *a, const void *b, void *c, size_t *n) { *n = 8; return (const uint8_t *)"Accepted"; }
const uint8_t *exact_carrier_request_debug(const void *a, size_t *n) { *n = 2; return (const uint8_t *)"{}"; }
const uint8_t *exact_carrier_state(const void *a, size_t *n) { *n = 0; return (const uint8_t *)""; }
void *exact_links_create(void) { return NULL; }
void exact_links_router(void *a) {}
void exact_carrier_debug_free(uint8_t *a, size_t n) {}
void exact_carrier_launch_requests(
    const uint8_t *p, size_t plen, const uint8_t *u, size_t ulen, void *ctx,
    void (*emit)(void *, uint32_t, const uint8_t *, size_t, const uint8_t *, size_t, const uint8_t *, size_t, const uint8_t *, size_t)) {
  (void)p; (void)u; (void)ulen; (void)ctx; (void)emit;
  if (plen == 1) atomic_store(&sentinel_seen, true);
  else atomic_fetch_add(&launch_decode_calls, 1);
}
bool exact_carrier_open_kept(void *a, const uint8_t *b, size_t c, const uint8_t *d, size_t e) { return false; }
const uint8_t *exact_carrier_take_kept(void *a, size_t *n) { *n = 0; return NULL; }
void exact_carrier_free_bytes(uint8_t *a, size_t n) {}
"#,
    )
    .unwrap();
    let (scene_h, _) = scene_headers::scene_headers(false, false, false, false, false, false);
    fs::write(dir.join("Scene.h"), scene_h).unwrap();
    let bridge = dir.join("bridge.h");
    fs::write(
        &bridge,
        format!(
            "#include \"{}\"\nint probe_take_launch_calls(void);\nbool probe_take_sentinel(void);\n",
            header.display()
        ),
    )
    .unwrap();
    let harness = dir.join("main.swift");
    fs::write(
        &harness,
        r#"import Dispatch
import Foundation

@main struct ExlsPreloadCheck {
  static func runCase(exls: URL, earlyPlan: URL?, laterPlan: URL, expectedDecodes: Int, label: String) {
    _ = probe_take_launch_calls()
    let q = DispatchQueue(label: "test.turn")
    let carrier = URLCarrier(queue: q)
    carrier.preload(exlsURL: exls, planURL: earlyPlan)
    carrier.preload(planURL: laterPlan, location: "exact3:///")
    // Enqueue a sentinel planData preload behind `preload(planURL:)` on the same serial `wire`
    // queue so we synchronize on an event rather than sleeping for an arbitrary duration.
    let sentinel = Data([0xFF])
    carrier.preload(planData: sentinel, location: "exact3:///")
    let deadline = Date().addingTimeInterval(5.0)
    var drained = false
    while !drained && Date() < deadline {
      drained = probe_take_sentinel()
      if !drained { Thread.sleep(forTimeInterval: 0.005) }
    }
    precondition(drained, "\(label): the sentinel did not run")
    let actual = Int(probe_take_launch_calls())
    if expectedDecodes == 0 {
      let sent = Mirror(reflecting: carrier).descendant("preloadsByTask") as! [Int: AnyObject]
      let task = Mirror(reflecting: sent.first!.value).descendant("task") as! URLSessionDataTask
      precondition(task.originalRequest!.timeoutInterval == 45, "\(label): the source's timeout")
    }
    carrier.close()
    precondition(
      actual == expectedDecodes,
      "\(label): expected \(expectedDecodes) plan decodes, got \(actual)")
  }

  static func main() {
    let dir = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
    let completePlan = dir.appendingPathComponent("complete.plan")
    let completeExls = dir.appendingPathComponent("complete.exls")
    let overflowPlan = dir.appendingPathComponent("overflow.plan")
    let overflowExls = dir.appendingPathComponent("overflow.exls")
    let missingPlan = dir.appendingPathComponent("missing.plan")

    // Case 1: Verified complete EXLS (bit 1 clear, digest matched) skips later plan decode.
    runCase(
      exls: completeExls, earlyPlan: completePlan, laterPlan: completePlan,
      expectedDecodes: 0, label: "verified-complete")
    // Case 2: Incomplete EXLS (17 headers > 16 limit sets bit 1) still decodes the plan.
    runCase(
      exls: overflowExls, earlyPlan: overflowPlan, laterPlan: overflowPlan,
      expectedDecodes: 1, label: "header-limit-incomplete")
    // Case 3: Unreadable early plan fails closed -> later plan decode MUST run.
    runCase(
      exls: completeExls, earlyPlan: missingPlan, laterPlan: completePlan,
      expectedDecodes: 1, label: "unreadable-early-plan")
    // Case 4: Omitted early plan leaves digest unchecked -> later plan decode MUST run.
    runCase(
      exls: completeExls, earlyPlan: nil, laterPlan: completePlan,
      expectedDecodes: 1, label: "omitted-early-plan")
    // Case 5: Mismatched digest refuses EXLS -> later plan decode MUST run.
    runCase(
      exls: completeExls, earlyPlan: overflowPlan, laterPlan: overflowPlan,
      expectedDecodes: 1, label: "mismatched-digest")
    // Case 6: Later read of a different plan URL is not suppressed.
    runCase(
      exls: completeExls, earlyPlan: completePlan, laterPlan: overflowPlan,
      expectedDecodes: 1, label: "different-later-plan")
    print("EXLS_PRELOAD_CHECK_OK")
  }
}
"#,
    )
    .unwrap();
    let stub_o = dir.join("stub.o");
    let path = |p: &Path| p.display().to_string();
    let mut clang = strings(&["clang", "-c", "-o"]);
    clang.extend([path(&stub_o), path(&stub)]);
    run("xcrun", &clang).unwrap();
    let bin = path(&dir.join("exls_preload_check"));
    let mut swiftc = strings(&["swiftc", "-parse-as-library", "-swift-version", "5", "-I"]);
    swiftc.extend([path(dir), "-I".into(), path(&include)]);
    swiftc.extend(["-import-objc-header".into(), path(&bridge), path(&carrier)]);
    swiftc.push(path(&apple.join("transport/RequestProof.swift")));
    swiftc.extend([path(&harness), path(&stub_o), "-o".into(), bin.clone()]);
    run("xcrun", &swiftc).unwrap();
    let out = run(&bin, &[path(dir)]).unwrap();
    assert_eq!(out, "EXLS_PRELOAD_CHECK_OK");
}

/// A Swift program that ends in the crash its argument names, inside the Rust it calls. It is linked
/// as a shipping app is, and its handler walks the stack as a crash reporter does.
#[cfg(target_arch = "aarch64")]
fn crashing_program(extra: &[&str]) -> tempfile::TempDir {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let path = |name: &str| dir.join(name).display().to_string();
    fs::create_dir(dir.join("src")).unwrap();
    for (name, text) in [
        (
            "Cargo.toml",
            "[package]\nname = \"crash\"\nversion = \"0.0.0\"\nedition = \"2021\"\n[lib]\ncrate-type = [\"staticlib\"]\n[profile.release]\npanic = \"abort\"\n[workspace]\n",
        ),
        (
            "src/lib.rs",
            r#"use std::{arch::asm, hint::black_box};
#[inline(never)]
fn reads(at: *const u8) -> usize {
    let mut words: Vec<String> = (0..black_box(4)).map(|i| format!("{i}")).collect();
    words.push(format!("{}", unsafe { at.read_volatile() }));
    words.iter().map(String::len).sum()
}
#[no_mangle]
pub extern "C" fn crash(kind: u8) -> usize {
    let bad = black_box(16 as *const u8);
    match kind {
        b'p' => vec![0u8; 4].insert(black_box(8), 0),
        b'r' => return reads(bad) + 1,
        // The frame pointer leads to a record without a caller.
        _ => unsafe {
            asm!("stp xzr, xzr, [sp, #-16]!", "mov x29, sp", "ldrb wzr, [{0}]", in(reg) bad)
        },
    }
    0
}
"#,
        ),
        (
            "walk.h",
            "#include <stddef.h>\n#include <stdint.h>\nvoid walkOnCrash(void);\nsize_t crash(uint8_t kind);\n",
        ),
        (
            "walk.c",
            r#"#include <mach-o/dyld.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <sys/ucontext.h>
#include <unistd.h>
#include <unwind.h>
static _Unwind_Reason_Code frame(struct _Unwind_Context *context, void *unused) {
  printf(" %p", (void *)(_Unwind_GetIP(context) - 1));
  return _URC_NO_REASON;
}
static void stopped(int signal, siginfo_t *info, void *context) {
  printf("%p\n", (void *)_dyld_get_image_header(0));
  _Unwind_Backtrace(frame, 0);
  printf("\n");
  uintptr_t *next = (uintptr_t *)((ucontext_t *)context)->uc_mcontext->__ss.__fp;
  for (; next; next = (uintptr_t *)next[0]) printf(" %p", (void *)((next[1] & 0x7fffffffff) - 1));
  printf("\n");
  fflush(stdout);
  _exit(0);
}
void walkOnCrash(void) {
  struct sigaction action = {.sa_sigaction = stopped, .sa_flags = SA_SIGINFO};
  int signals[] = {SIGABRT, SIGBUS, SIGSEGV};
  for (int i = 0; i < 3; i++) sigaction(signals[i], &action, 0);
}
"#,
        ),
        (
            "main.swift",
            r#"@inline(never)
func callsRust(_ kind: UInt8) -> Int { crash(kind) + 1 }
walkOnCrash()
print(callsRust(CommandLine.arguments[1].utf8.first!))
"#,
        ),
    ] {
        fs::write(dir.join(name), text).unwrap();
    }
    let target = "aarch64-apple-darwin";
    let mut args = strings(&["rustc", "--release", "--lib", "--target", target]);
    args.extend(["--manifest-path".into(), path("Cargo.toml")]);
    args.extend(["--target-dir".into(), path("target")]);
    args.extend(strings(&["--config", catalogue::RELEASE_CONFIG]));
    push_own_std(&mut args, target, false);
    args.extend(strings(extra));
    args.push("--message-format=json".into());
    let cargo = catalogue::device_cargo(&root(), dir, &mut args).unwrap();
    let messages = catalogue::run_recipe_command(&root(), cargo, "cargo", &args).unwrap();
    let archive = messages
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter(|message| message["target"]["name"] == "crash")
        .find_map(|message| message["filenames"][0].as_str().map(String::from))
        .unwrap();
    let mut clang = strings(&["clang", "-c", "-Os", "-o"]);
    clang.extend([path("walk.o"), path("walk.c")]);
    run("xcrun", &clang).unwrap();
    let mut swiftc = strings(&["swiftc", "-g", "-O", "-Xlinker", "-dead_strip"]);
    swiftc.extend(["-import-objc-header".into(), path("walk.h")]);
    swiftc.extend([path("main.swift"), path("walk.o"), archive]);
    swiftc.extend(["-o".into(), path("crash")]);
    run("xcrun", &swiftc).unwrap();
    run("xcrun", &["dsymutil".into(), path("crash")]).unwrap();
    temp
}

/// The stack of one crash by the unwind tables and by the frame pointers, with the names and lines
/// that the debug symbols give it.
#[cfg(target_arch = "aarch64")]
fn stacks(program: &tempfile::TempDir, crash: &str) -> [String; 2] {
    let binary = program.path().join("crash").display().to_string();
    let walked = run(&binary, &[crash.into()]).unwrap();
    let mut walked = walked.lines();
    let image = walked.next().unwrap();
    [(); 2].map(|()| {
        let addresses = walked
            .next()
            .unwrap_or_default()
            .split_whitespace()
            .map(String::from);
        let mut names = strings(&["atos", "-i", "-arch", "arm64", "-o"]);
        names.extend([format!("{binary}.dSYM"), "-l".into(), image.into()]);
        // The image itself is no caller. Without any address `atos` would read its input.
        names.push(image.into());
        names.extend(addresses);
        run("xcrun", &names).unwrap()
    })
}

#[cfg(target_arch = "aarch64")]
#[test]
#[ignore = "compiles the standard library three times"]
fn a_crash_report_names_the_callers_and_the_lines_of_std() {
    let all = |stack: &str, names: &[&str]| names.iter().all(|name| stack.contains(name));
    let any = |stack: &str, names: &[&str]| names.iter().any(|name| stack.contains(name));
    let callers = ["crash (in crash)", "callsRust"];
    // Lines of `alloc`, where the panic starts, and of `core` and `std`, which end the app.
    let std_lines = ["(mod.rs:", "(panicking.rs:"];

    let shipped = crashing_program(&[]);
    for stack in stacks(&shipped, "panic") {
        assert!(all(&stack, &callers) && all(&stack, &std_lines), "{stack}");
    }
    let [tables, frames] = stacks(&shipped, "read");
    assert!(
        all(&tables, &callers) && tables.contains("reads"),
        "{tables}"
    );
    assert!(all(&frames, &callers), "{frames}");
    // Without the frame pointer of its caller the second walk finds nobody.
    let [_, frames] = stacks(&shipped, "lost frame pointer");
    assert!(!any(&frames, &callers), "{frames}");

    let without_lines = crashing_program(&[
        "--config",
        "profile.release.package.core.debug=false",
        "--config",
        "profile.release.package.alloc.debug=false",
        "--config",
        "profile.release.package.std.debug=false",
    ]);
    for stack in stacks(&without_lines, "panic") {
        assert!(!any(&stack, &std_lines), "{stack}");
    }
    let without_tables =
        crashing_program(&["--config", "build.rustflags=['-Cforce-unwind-tables=no']"]);
    for crash in ["panic", "read"] {
        let [tables, _] = stacks(&without_tables, crash);
        assert!(!any(&tables, &callers), "{tables}");
    }
}

/// Runs a Cargo command with the settings and the published compiler wrapper of a device build.
/// The defects census reads the command from the call, so it stays one literal.
fn run_by_device_recipe(command: &str) {
    let target = std::env::var_os("CARGO_TARGET_DIR").unwrap_or_else(|| "target".into());
    let target = root().join(target);
    let (cargo_args, test_args) = command.split_once(" -- ").unwrap();
    let mut args: Vec<_> = cargo_args.split(' ').skip(1).map(String::from).collect();
    args.extend(strings(&["--target-dir", target.to_str().unwrap()]));
    args.extend(strings(&["--config", catalogue::RELEASE_CONFIG, "--"]));
    args.extend(test_args.split(' ').map(String::from));
    let snapshots = target.join("device-link-inputs");
    let mut cargo = catalogue::device_cargo(&root(), &snapshots, &mut args).unwrap();
    let status = cargo.current_dir(root()).args(&args).status().unwrap();
    assert!(status.success(), "{command}: {status}");
}

/// Runs `engine/core-cost`'s deciding readings on the engine that the device recipe compiles.
#[test]
#[ignore = "compiles the engine by the device recipe and reads retired instructions; run alone"]
fn the_shipping_engine_keeps_its_deciding_bounds() {
    run_by_device_recipe(
        "cargo test --locked --release -p exact-core-cost --test deciding -- --ignored --skip hold_for_profile --test-threads=1 --nocapture",
    );
    core_product::dynamic_recipe_compiles_the_engine_on_the_host();
}
