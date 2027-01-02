use super::*;

const CONTRACT: &str = r#"
type Order = { price: number, quantity: number, active: bool, name: string }
type Best = { total: number, active: number }
type Nested = { order: Order }

component App:
  view:
    text "ok"
"#;

#[test]
fn parses_export_headers_and_direct_signatures() {
    let both = r#"
use exact_app::Rows;
use exact_types::{Order, Best};
exact_app::export!(Orders: sumOrders; best, check);
fn best(orders: Rows<'_, Order>, min_price: f64, tag: &str) -> Result<Best, i32> {
    let _ = (orders, min_price, tag);
    Ok(Best { total: 0.0, active: 0.0 })
}
fn check(flag: bool) -> bool { flag }
"#;
    let shapes = classify_shapes(&contract_syntax::parse(CONTRACT).unwrap().shapes).unwrap();
    assert_eq!(shapes.tables.len(), 2);
    let surface = inspect_sources_with_shapes(&shapes, both).unwrap();
    assert_eq!(surface.functions.len(), 2);
    assert_eq!(surface.fallible, vec![true, false]);
    assert_eq!(
        parse_export_header(both).unwrap().sources,
        vec!["sumOrders"]
    );
    assert_eq!(
        parse_export_header("exact_app::export!(direct: best);")
            .unwrap()
            .app_type,
        None
    );
}

#[test]
fn refuses_non_flat_return_and_missing_fn() {
    let shapes = classify_shapes(&contract_syntax::parse(CONTRACT).unwrap().shapes).unwrap();
    let bad_ret = "exact_app::export!(direct: bad);\nfn bad() -> Order { unreachable!() }\n";
    assert!(inspect_sources_with_shapes(&shapes, bad_ret)
        .unwrap_err()
        .contains("non-optional numbers and booleans"));
    assert!(
        inspect_sources_with_shapes(&shapes, "exact_app::export!(direct: missing);")
            .unwrap_err()
            .contains("defines no `fn missing(...)`")
    );
    // 1.1: `extern crate` shadowing any name used by generated glue is refused with one sentence.
    let sneaky = "extern crate self as exact_types;\nexact_app::export!(direct: ok);\nfn ok() -> f64 { 1.0 }\n";
    let err = inspect_sources_with_shapes(&shapes, sneaky).unwrap_err();
    assert!(
        err.contains("exact_types") && err.contains("extern crate"),
        "{err}"
    );
    let nested = "mod m { extern crate self as core; }\nexact_app::export!(direct: ok);\nfn ok() -> f64 { 1.0 }\n";
    let err = inspect_sources_with_shapes(&shapes, nested).unwrap_err();
    assert!(
        err.contains("core") && err.contains("extern crate"),
        "{err}"
    );
}

#[test]
fn builds_app_rs_with_generated_contract_types_and_direct_function() {
    let app = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    fs::write(app.path().join("app.contract"), CONTRACT).unwrap();
    fs::write(
        app.path().join("app.rs"),
        r#"use exact_app::Rows;
use exact_types::{Best, Order};

exact_app::export!(direct: best);

fn best(orders: Rows<'_, Order>, min_price: f64) -> Best {
    let (mut total, mut active) = (0.0, 0.0);
    for row in orders {
        if row.active() && row.price() >= min_price {
            total += row.price() * row.quantity();
            active += 1.0;
        }
    }
    Best { total, active }
}
"#,
    )
    .unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let host_target = match (std::env::consts::ARCH, std::env::consts::OS) {
        ("aarch64", "macos") => "aarch64-apple-darwin",
        ("x86_64", "macos") => "x86_64-apple-darwin",
        ("aarch64", "linux") => "aarch64-unknown-linux-gnu",
        ("x86_64", "linux") => "x86_64-unknown-linux-gnu",
        ("aarch64", "windows") => "aarch64-pc-windows-msvc",
        ("x86_64", "windows") => "x86_64-pc-windows-msvc",
        other => panic!("unsupported host for direct test: {other:?}"),
    };
    let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
    let num = b.primitive(exact_plan::TypeKind::Number);
    let boolean = b.primitive(exact_plan::TypeKind::Bool);
    let string = b.primitive(exact_plan::TypeKind::String);
    let order = b.record(
        "Order",
        &[
            ("price", num),
            ("quantity", num),
            ("active", boolean),
            ("name", string),
        ],
    );
    b.record("Best", &[("total", num), ("active", num)]);
    b.record("Nested", &[("order", order)]);
    let plans = crate::ContractPlans::from_plan(b.finish().unwrap());
    let pkg = crate::Package {
        app: app.path(),
        root,
        work: work.path(),
        target: host_target,
        crate_type: crate::CrateType::StaticLib,
        env: &[],
        plans: Some(&plans),
    };
    assert!(pkg.build(false).unwrap().library.is_file());

    fs::write(
        app.path().join("app.rs"),
        r#"use exact_app::Rows;
use exact_types::Order;
use std::cell::RefCell;

thread_local! {
    static KEPT: RefCell<Option<Rows<'static, Order>>> = const { RefCell::new(None) };
}
exact_app::export!(direct: keep);
fn keep(orders: Rows<'_, Order>) -> f64 {
    KEPT.with(|slot| *slot.borrow_mut() = Some(orders));
    0.0
}
"#,
    )
    .unwrap();
    let err = pkg
        .build(false)
        .err()
        .expect("stashing Rows must fail to compile");
    assert!(err.contains("lifetime") || err.contains("E0521"), "{err}");

    // Shadowing `exact_types` in `app.rs` cannot bypass the ABI check (1.4 / 3.1).
    fs::write(
        app.path().join("app.rs"),
        r#"mod exact_types {
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct Best { pub evil: [u64; 100] }
}
exact_app::export!(direct: sneaky);
fn sneaky() -> exact_types::Best {
    exact_types::Best { evil: [0; 100] }
}
"#,
    )
    .unwrap();
    let shadow_err = pkg
        .build(false)
        .err()
        .expect("shadowed exact_types must fail to compile");
    assert!(
        shadow_err.contains("mismatched types") || shadow_err.contains("E0308"),
        "{shadow_err}"
    );
}

#[test]
fn refuses_unit_columns_reserved_names_and_resolves_used_contract_files() {
    // 2.2 unit column refused with one sentence.
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.contract"),
        "type Event = { id: number, tag: unit }\ncomponent App:\n  view:\n    text \"ok\"\n",
    )
    .unwrap();
    fs::write(
            app.path().join("app.rs"),
            "exact_app::export!(direct: count);\nfn count(e: Rows<'_, Event>) -> f64 { let _ = e; 0.0 }\n",
        )
        .unwrap();
    let err = inspect(app.path(), crate::Host::Hostless).unwrap_err();
    assert!(err.contains("unit") && err.contains("Event"), "{err}");

    // 2.9 reserved JS / exact:app direct function names refused naming the function.
    fs::write(app.path().join("app.contract"), CONTRACT).unwrap();
    for bad in ["table", "openDirect", "new", "default"] {
        fs::write(
            app.path().join("app.rs"),
            format!("exact_app::export!(direct: {bad});\nfn {bad}() -> f64 {{ 0.0 }}\n"),
        )
        .unwrap();
        let err = inspect(app.path(), crate::Host::Hostless).unwrap_err();
        assert!(err.contains(bad) && err.contains("reserved"), "{err}");
    }

    // Colliding Rust field names (`unitPrice` and `unit_price`) are refused naming both.
    fs::write(
            app.path().join("app.contract"),
            "type Bad = { unitPrice: number, unit_price: number }\ncomponent App:\n  view:\n    text \"ok\"\n",
        )
        .unwrap();
    fs::write(
        app.path().join("app.rs"),
        "exact_app::export!(direct: ok);\nfn ok() -> f64 { 0.0 }\n",
    )
    .unwrap();
    let err = inspect(app.path(), crate::Host::Hostless).unwrap_err();
    assert!(
        err.contains("unitPrice") && err.contains("unit_price") && err.contains("unit_price"),
        "{err}"
    );

    // 2.8 records from `use`d sibling Contract files + 3.2 enum variants in digest.
    let used_dir = tempfile::tempdir().unwrap();
    fs::write(
        used_dir.path().join("types.contract"),
        "type Order = { price: number, state: enum<\"open\", \"closed\"> }\n",
    )
    .unwrap();
    fs::write(
        used_dir.path().join("app.contract"),
        "use Order from \"./types.contract\"\ncomponent App:\n  view:\n    text \"ok\"\n",
    )
    .unwrap();
    fs::write(
            used_dir.path().join("app.rs"),
            "exact_app::export!(direct: score);\nfn score(o: Rows<'_, Order>) -> f64 { let _ = o; 0.0 }\n",
        )
        .unwrap();
    let surface1 = inspect(used_dir.path(), crate::Host::Hostless).unwrap();
    assert_eq!(surface1.tables.len(), 1);
    assert_eq!(surface1.tables[0].name, "Order");
    assert_eq!(
        surface1.tables[0].columns[1].variants,
        vec!["open", "closed"]
    );
    let d1 = surface1.functions[0].digest();

    // Changing enum variants changes the digest even though the runtime layout is identical.
    fs::write(
        used_dir.path().join("types.contract"),
        "type Order = { price: number, state: enum<\"draft\", \"live\"> }\n",
    )
    .unwrap();
    let surface2 = inspect(used_dir.path(), crate::Host::Hostless).unwrap();
    assert_eq!(
        surface1.tables[0].schema_id(),
        surface2.tables[0].schema_id()
    );
    assert_ne!(d1, surface2.functions[0].digest());
}

#[test]
fn direct_accepted_for_rust_c_swift_and_kotlin() {
    // Rust, C, Swift, and Kotlin all support direct-only and unused-source + direct headers.
    for (file, header) in [
            (
                "app.rs",
                "exact_app::export!(direct: best);\nfn best() -> f64 { 1.0 }\n",
            ),
            (
                "app.rs",
                "exact_app::export!(App: desktopOnly; best);\nfn best() -> f64 { 1.0 }\n",
            ),
            (
                "app.c",
                "EXACT_EXPORT_DIRECT(best);\nstatic double best(void) { return 1.0; }\n",
            ),
            (
                "app.c",
                "EXACT_EXPORT(App, desktopOnly);\nEXACT_EXPORT_DIRECT(best);\nstatic double best(void) { return 1.0; }\n",
            ),
            (
                "app.swift",
                "let exactApp = exactExport(direct: \"best\")\nfunc best() -> Double { 1.0 }\n",
            ),
            (
                "app.swift",
                "let exactApp = exactExport(App.self, \"desktopOnly\", direct: \"best\")\nfunc best() -> Double { 1.0 }\n",
            ),
            (
                "app.kt",
                "val exactApp = exactExport(direct = listOf(\"best\"))\nfun best(): Double = 1.0\n",
            ),
            (
                "app.kt",
                "val exactApp = exactExport(::App, \"desktopOnly\", direct = listOf(\"best\"))\nfun best(): Double = 1.0\n",
            ),
        ] {
            let dir = tempfile::tempdir().unwrap();
            fs::write(dir.path().join(file), header).unwrap();
            fs::write(
                dir.path().join("app.ts"),
                "export function score() { return 1; }\n",
            )
            .unwrap();
            assert!(!crate::uses_direct(dir.path(),crate::Host::Hostless), "{file}");
            fs::write(
                dir.path().join("app.ts"),
                "import { best } from \"exact:app\";\nexport function score() { return best(); }\n",
            )
            .unwrap();
            assert!(crate::uses_direct(dir.path(),crate::Host::Hostless), "{file}");
        }

    // Duplicate direct function across app.rs and app.c is refused naming both files.
    let dup = tempfile::tempdir().unwrap();
    fs::write(
        dup.path().join("app.rs"),
        "exact_app::export!(direct: best);\nfn best() -> f64 { 1.0 }\n",
    )
    .unwrap();
    fs::write(
        dup.path().join("app.c"),
        "EXACT_EXPORT_DIRECT(best);\nstatic double best(void) { return 2.0; }\n",
    )
    .unwrap();
    let dup_err = inspect(dup.path(), crate::Host::Hostless).unwrap_err();
    assert!(
        dup_err.contains("app.rs") && dup_err.contains("app.c") && dup_err.contains("best"),
        "{dup_err}"
    );
}

#[test]
fn direct_returns_unit_and_string_for_rust_c_swift_kotlin() {
    let shapes = classify_shapes(&contract_syntax::parse(CONTRACT).unwrap().shapes).unwrap();
    let rs_src = r#"
exact_app::export!(direct: ping, ping_res, greet, greet_res);
fn ping(_x: f64) {}
fn ping_res(_x: f64) -> Result<(), i32> { Ok(()) }
fn greet(name: &str) -> String { format!("hi {name}") }
fn greet_res(name: &str) -> Result<String, i32> { Ok(name.to_owned()) }
"#;
    let rs = inspect_sources_with_shapes(&shapes, rs_src).unwrap();
    assert_eq!(
        rs.functions
            .iter()
            .map(|f| f.ret.clone())
            .collect::<Vec<_>>(),
        vec![
            DirectReturn::Unit,
            DirectReturn::Unit,
            DirectReturn::String,
            DirectReturn::String,
        ]
    );
    assert_eq!(rs.fallible, vec![false, true, false, true]);

    let c_src = r#"
EXACT_EXPORT_DIRECT(ping, ping_err, greet, greet_err);
void ping(double x) { (void)x; }
int32_t ping_err(double x) { return x < 0 ? 1 : 0; }
exact_str greet(exact_str name) { return name; }
int32_t greet_err(exact_str name, exact_str *out) { *out = name; return 0; }
"#;
    let c_decl = crate::direct_c::parse_c_export_header(c_src).unwrap();
    let c_surf = crate::direct_c::inspect_c_direct(&shapes, c_src, &c_decl).unwrap();
    assert_eq!(
        c_surf
            .functions
            .iter()
            .map(|f| f.ret.clone())
            .collect::<Vec<_>>(),
        vec![
            DirectReturn::Unit,
            DirectReturn::Unit,
            DirectReturn::String,
            DirectReturn::String,
        ]
    );
    assert_eq!(c_surf.fallible, vec![false, true, false, true]);

    let sw_src = r#"
let exactApp = exactExport(direct: "ping", "pingVoid", "pingUnit", "greet", "greetQual")
func ping(_ x: Double) {}
func pingVoid() throws -> Void {}
func pingUnit() -> () {}
func greet(_ name: String) -> String { "hi \(name)" }
func greetQual() -> Swift.String { "ok" }
"#;
    let sw_decl = crate::direct_swift::parse_swift_export_header(sw_src).unwrap();
    let (sw_surf, _) =
        crate::direct_swift::inspect_swift_direct(sw_src, &sw_decl, &shapes).unwrap();
    assert_eq!(
        sw_surf
            .functions
            .iter()
            .map(|f| f.ret.clone())
            .collect::<Vec<_>>(),
        vec![
            DirectReturn::Unit,
            DirectReturn::Unit,
            DirectReturn::Unit,
            DirectReturn::String,
            DirectReturn::String,
        ]
    );

    let kt_src = r#"
val exactApp = exactExport(direct = listOf("ping", "pingUnit", "pingQual", "greet", "greetQual"))
fun ping(x: Double) {}
fun pingUnit(): Unit {}
fun pingQual(): kotlin.Unit {}
fun greet(name: String): String = "hi $name"
fun greetQual(): kotlin.String = "ok"
"#;
    let kt_decl = crate::direct_kotlin::parse_kotlin_export_header(kt_src).unwrap();
    let kt_surf = crate::direct_kotlin::inspect_kotlin_direct(kt_src, &kt_decl, &shapes).unwrap();
    assert_eq!(
        kt_surf
            .functions
            .iter()
            .map(|f| f.ret.clone())
            .collect::<Vec<_>>(),
        vec![
            DirectReturn::Unit,
            DirectReturn::Unit,
            DirectReturn::Unit,
            DirectReturn::String,
            DirectReturn::String,
        ]
    );
}

#[test]
fn direct_returns_unit_and_string_for_cpp_zig_laser_blood() {
    let shapes = ContractShapes::default();

    let cpp_src = r#"
EXACT_EXPORT_DIRECT(ping, pingErr, greet, greetView, greetErr);
void ping(double n) { (void)n; }
exact::Result<void> pingErr(double n) { return exact::Result<void>::ok(); }
std::string greet(std::string_view name) { return std::string(name); }
std::string_view greetView(std::string_view name) { return name; }
exact::Result<std::string> greetErr(std::string_view name) { return std::string(name); }
"#;
    let cpp_decl = crate::direct_cpp::parse_cpp_export_header(cpp_src).unwrap();
    let cpp_surf = crate::direct_cpp::inspect_cpp_direct(cpp_src, &cpp_decl, &shapes).unwrap();
    assert_eq!(
        cpp_surf
            .functions
            .iter()
            .map(|f| f.ret.clone())
            .collect::<Vec<_>>(),
        vec![
            DirectReturn::Unit,
            DirectReturn::Unit,
            DirectReturn::String,
            DirectReturn::String,
            DirectReturn::String,
        ]
    );
    assert_eq!(cpp_surf.fallible, vec![false, true, false, false, true]);

    let zig_src = r#"
pub const exact_direct = .{ "ping", "pingErr", "greet", "greetErr" };
pub fn ping(n: f64) void { _ = n; }
pub fn pingErr(n: f64) !void { _ = n; }
pub fn greet(name: []const u8) []const u8 { return name; }
pub fn greetErr(name: []const u8) ![]const u8 { return name; }
"#;
    let zig_decl = crate::direct_zig::parse_zig_export_header(zig_src).unwrap();
    let zig_surf = crate::direct_zig::inspect_zig_direct(zig_src, &zig_decl, &shapes).unwrap();
    assert_eq!(
        zig_surf
            .functions
            .iter()
            .map(|f| f.ret.clone())
            .collect::<Vec<_>>(),
        vec![
            DirectReturn::Unit,
            DirectReturn::Unit,
            DirectReturn::String,
            DirectReturn::String,
        ]
    );
    assert_eq!(zig_surf.fallible, vec![false, true, false, true]);

    let lsr_src = r#"
const EXACT_DIRECT = "ping, pingErr, greet, greetSlice, greetErr"
fn ping(n: f64):
	let _ = n
fn pingErr(n: f64) or ExactErr:
	let _ = n
fn greet(name: u8[]) -> u8[+]:
	return str(name)
fn greetSlice(name: u8[]) -> u8[]:
	return name
fn greetErr(name: u8[]) -> u8[+] or ExactErr:
	return str(name)
"#;
    let lsr_decl = crate::direct_laser::parse_laser_export_header(lsr_src).unwrap();
    let lsr_surf = crate::direct_laser::inspect_laser_direct(lsr_src, &lsr_decl, &shapes).unwrap();
    assert_eq!(
        lsr_surf
            .functions
            .iter()
            .map(|f| f.ret.clone())
            .collect::<Vec<_>>(),
        vec![
            DirectReturn::Unit,
            DirectReturn::Unit,
            DirectReturn::String,
            DirectReturn::String,
            DirectReturn::String,
        ]
    );
    assert_eq!(lsr_surf.fallible, vec![false, true, false, false, true]);

    let bld_src = r#"
namespace app
pub const EXACT_DIRECT: str = "ping, pingUnit, pingErr, greet, greetErr"
pub fn ping(n: f64) { let _ = n }
pub fn pingUnit(n: f64) -> () { let _ = n }
pub fn pingErr(n: f64) fails { exact.Error } { let _ = n }
pub fn greet(name: str) -> str { name }
pub fn greetErr(name: str) -> str fails { exact.Error } { name }
"#;
    let bld_decl = crate::direct_blood::parse_blood_export_header(bld_src).unwrap();
    let bld_surf = crate::direct_blood::inspect_blood_direct(bld_src, &bld_decl, &shapes).unwrap();
    assert_eq!(
        bld_surf
            .functions
            .iter()
            .map(|f| f.ret.clone())
            .collect::<Vec<_>>(),
        vec![
            DirectReturn::Unit,
            DirectReturn::Unit,
            DirectReturn::Unit,
            DirectReturn::String,
            DirectReturn::String,
        ]
    );
    assert_eq!(bld_surf.fallible, vec![false, false, true, false, true]);
}

#[test]
fn names_in_any_script_do_not_stop_the_search_for_a_function() {
    let one = |sources: &[&str], direct: &[&str]| ExportDecl {
        app_type: Some("App".into()),
        sources: sources.iter().map(|name| (*name).into()).collect(),
        direct: direct.iter().map(|name| (*name).into()).collect(),
        ..Default::default()
    };
    let shapes = ContractShapes::default();
    let surface = crate::direct_cpp::inspect_cpp_direct(
        "int größe = 1;\ndouble half(double x) { return x / 2; }\n",
        &one(&[], &["half"]),
        &shapes,
    )
    .unwrap();
    assert_eq!(surface.functions.len(), 1);

    let text = "let größe = 1\nfunc half(_ x: Double) -> Double { x / 2 }\n\
            final class App {\n  let später = 2\n  func live(_ out: Stream<Double>) {}\n}\n";
    let (surface, _) =
        crate::direct_swift::inspect_swift_direct(text, &one(&[], &["half"]), &shapes).unwrap();
    assert_eq!(surface.functions.len(), 1);
    let streams =
        crate::direct_swift::detect_swift_stream_sources(text, Some("App"), &["live".into()]);
    assert!(streams.contains_key("live"));

    let text = "val größe = 1\nfun half(x: Double): Double = x / 2\n\
            class App {\n  val später = 2\n  fun live(out: Stream<Double>) {}\n}\n";
    let mut export = one(&["live"], &["half"]);
    let surface = crate::direct_kotlin::inspect_kotlin_direct(text, &export, &shapes).unwrap();
    assert_eq!(surface.functions.len(), 1);
    crate::direct_kotlin::detect_kotlin_stream_sources(text, &mut export);
    assert!(export.stream_sources.contains_key("live"));
}

#[test]
fn direct_owners_distinguish_two_libraries_in_the_same_language() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let deck = app.join("modules/deck");
    fs::create_dir_all(&deck).unwrap();
    fs::write(app.join("app.contract"), CONTRACT).unwrap();
    fs::write(app.join("app.json"), r#"{"packages":["local/deck"]}"#).unwrap();
    fs::write(
        deck.join("module.contract"),
        "module:\n  read deal() -> number\n",
    )
    .unwrap();
    for (folder, name) in [(app, "scale"), (deck.as_path(), "score")] {
        fs::write(
            folder.join("app.rs"),
            format!("exact_app::export!(direct: {name});\nfn {name}(x: f64) -> f64 {{ x }}\n"),
        )
        .unwrap();
    }
    let surface = inspect(app, crate::Host::Hostless).unwrap();
    assert_eq!(surface.functions.len(), 2);
    assert_ne!(surface.owners[0], surface.owners[1]);
}

#[test]
fn picture_decoders_are_private_to_each_library() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path();
    fs::write(
        app.join("app.json"),
        r#"{"packages":["local/dots","local/lines"]}"#,
    )
    .unwrap();
    for name in ["dots", "lines"] {
        let dir = app.join("modules").join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("module.contract"),
            "module:\n  read name() -> string\n",
        )
        .unwrap();
        fs::write(dir.join("app.rs"), "exact_app::export!(direct: decodeImage);\nfn decodeImage(file: &[u8], w: f64, h: f64) -> Vec<u8> { Vec::new() }\n").unwrap();
        assert_eq!(
            inspect_lang(&dir, crate::Language::Rust).unwrap().functions[0].name,
            "decodeImage"
        );
    }
    assert!(inspect(app, crate::Host::Hostless)
        .unwrap()
        .functions
        .is_empty());
}

/// A file can call a source that only the app's entry declares.
#[test]
fn shapes_come_from_a_file_whose_component_calls_a_source_of_another_file() {
    let app = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| fs::write(app.path().join(name), text).unwrap();
    write(
        "list.contract",
        "type Row = { price: number }\ncomponent List:\n  resource list = desk.rows(\"a\")\n  view:\n    text \"x\"\n",
    );
    write(
        "app.contract",
        "use { List, Row } from \"./list.contract\"\ntype Rows = { items: Row[] }\napi desk:\n  url \"https://example.test\"\n  source rows(id: string) as shape Rows:\n    post \"/rows\"\ncomponent App:\n  view:\n    List()\n",
    );
    let shapes = contract_shapes(app.path()).unwrap();
    assert!(shapes.tables.iter().any(|t| t.name == "Row"));
}

#[test]
fn a_source_that_app_rs_has_but_does_not_export_is_named() {
    let app = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| fs::write(app.path().join(name), text).unwrap();
    write(
        "app.rs",
        "exact_app::export!(A: greeting);\nimpl A {\n    async fn greeting(&self) {}\n    async fn get_spot(&self) {}\n    // fn other(&self)\n}\n",
    );
    let sources = |name: &str| ["greeting".to_owned(), name.to_owned()];
    let check = |name| crate::check_all_sources(app.path(), crate::Host::Hostless, &sources(name));
    let why = check("getSpot").unwrap_err();
    assert!(
        why.contains("app.rs has `getSpot`") && why.contains("export!"),
        "{why}"
    );
    assert!(check("other").is_ok());
    write("app.ts", "export function hello() { return 1; }\n");
    assert_eq!(check("getSpot").unwrap_err(), why);
    write("app.ts", "export function getSpot() { return 1; }\n");
    assert!(check("getSpot").is_ok());
}
