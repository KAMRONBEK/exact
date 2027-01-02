//! The same data source answers resources and mutations on the Apple session worker and in a carrier.
use super::*;
use exact_engine_carrier::{live, Generated, Inputs};
use std::process::Command;

pub use live::Selection;

pub const MAC_STANDALONE: &str = "Live queries from rust.module.package need a standalone macOS build. Run `exact build macos` from source without a host pack.";

pub const IOS_STANDALONE: &str = "Live queries from rust.module.package need a standalone iOS build. Build from source without a host pack (or supply `--store-input` for `--profile app-store`).";

/// The crate that answers live queries. One in `rust/` has fixed answers instead.
/// A drawing-only crate (`export_draw!` without `export!`) beside compiled app code draws its
/// canvas without answering data queries.
pub fn package<'a>(app: &Path, manifest: &'a contract::Manifest) -> Option<&'a str> {
    if app_code::file(app, exact_library_build::Host::Ios).is_some()
        && app_code::drawing_only_module(app)
    {
        return None;
    }
    let package = manifest.json.pointer("/rust/module/package")?.as_str()?;
    unanswered(app).then_some(package)
}

pub use live::unanswered;

pub fn ios(
    app: &Path,
    manifest: &contract::Manifest,
    plan: &exact_plan::Plan,
    origin: bool,
) -> std::result::Result<Option<Box<Selection>>, String> {
    let Some(name) = package(app, manifest).filter(|_| exact_core_plan::has_app_sources(plan))
    else {
        return Ok(None);
    };
    if !manifest.data_actor().is_empty() {
        return Err(
            "Remove dataActor for rust.module.package queries, or implement the actor in app.ts."
                .into(),
        );
    }
    select(app, name, origin).map(Box::new).map(Some)
}

pub fn select(app: &Path, package: &str, origin: bool) -> std::result::Result<Selection, String> {
    let mut selected = live::admit(app, package, origin)?;
    selected.grants = contract::data_grants(app)?;
    Ok(selected)
}

/// A live export names the source even when its implementation is in another module.
pub(crate) fn drawing_module(
    app: &Path,
    queries: Option<&Selection>,
) -> Result<(PathBuf, String, String)> {
    match queries {
        Some(q) => Ok((q.data.clone(), q.package.clone(), q.constructor.clone())),
        None => Ok(exact_engine_carrier::drawing_module(app)?),
    }
}

/// A crate of the generated package: its name, its folder and its features.
pub(super) type Linked<'a> = (&'a str, &'a str, &'a [&'a str]);

/// The carrier, and the crates that serve what the source may ask for.
pub(super) fn hosts<'a>(selected: Option<&Selection>) -> Vec<Linked<'a>> {
    let files: &[_] = match selected.is_some_and(Selection::keeps_files) {
        true => &["files"],
        false => &[],
    };
    let mut hosts = vec![("exact-engine-carrier", "engine/carrier", files)];
    if selected.is_some_and(Selection::keeps_secrets) {
        hosts.push(("exact-apple-keychain", "apple/keychain", &["live-queries"]));
    }
    hosts
}

pub(super) const LIBRARY: &str = "exact_query_product";

/// The entry of a generated crate that opens the data source on a session's worker.
pub(super) fn open(selected: &Selection) -> String {
    let make = exact_engine_carrier::construct(&selected.constructor);
    let grants = &selected.grants;
    let app = "exact_apple_session::app_bundle::bundle_identifier()";
    let mut host = match selected.keeps_secrets() {
        true => format!("exact_apple_keychain::KeptQueries::of_app({grants:?}, {app})"),
        false => "exact_engine_carrier::Nothing".into(),
    };
    if selected.keeps_files() {
        let folders = format!("exact_engine_carrier::Folders::of_bundle({grants:?}, {app})");
        host = format!("exact_engine_carrier::Files::new(Box::new({host}), || {folders})");
    }
    format!(
        r#"#[no_mangle]
pub fn exact_open_queries(
    wake: exact_apple_session::mac_calls::QueryWake,
) -> exact_apple_session::mac_calls::Queries {{
    let mut source = exact_engine_carrier::Waking::new({make}, wake);
    let mut host = {host};
    Box::new(move |name, args, waits| {{
        let mut host = exact_engine_carrier::While(&mut host, waits);
        source.answer_with(name, args, &mut host)
    }})
}}
"#
    )
}

pub(super) fn archive_args(target: &str, directory: &str) -> Vec<String> {
    let mut args = strings(&["rustc", "--message-format=json-render-diagnostics"]);
    args.extend(staticlib_args(target, directory, "exact-query-product"));
    for arg in args
        .iter_mut()
        .filter(|arg| **arg == catalogue::RELEASE_CONFIG)
    {
        *arg = canvas::release_config();
    }
    args
}

pub(super) fn command(
    out: &Path,
    target: &Path,
    package: &str,
    piece: &str,
    selected: &Selection,
    args: &mut Vec<String>,
) -> Result<Command> {
    let dir = out.join("query-link");
    fs::create_dir_all(&dir)?;
    let folder = format!("apple/{piece}");
    let mut crates: Vec<Linked> = vec![("exact-apple-session", "apple", &[])];
    if piece != "session" {
        crates.push((package, &folder, &[]));
    }
    crates.extend(hosts(Some(selected)));
    let generated = Generated {
        head: "[package]\nname = \"exact-query-product\"\nversion = \"0.0.0\"\nedition = \"2021\"\n[lib]\npath = \"link.rs\"\n",
        crates: &crates,
    };
    let inputs = Inputs::checkout(&selected.data, &selected.package, &root(), &generated)?;
    let manifest = dir.join("Cargo.toml");
    fs::write(&manifest, inputs.manifest())?;
    let host = package.replace('-', "_");
    let source = format!("extern crate {host};\n{}", open(selected));
    let link = dir.join("link.rs");
    if fs::read(&link).ok().as_deref() != Some(source.as_bytes()) {
        fs::write(link, source)?;
    }
    args.extend([
        "--manifest-path".into(),
        manifest.to_str().ok_or("query path is not UTF-8")?.into(),
    ]);
    let shim = canvas::Shim {
        manifest,
        features: &[],
        data: selected.data.clone(),
        inputs,
    };
    shim.cargo(target, args)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_source_that_keeps_a_secret_links_the_keychain_for_its_grants() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().canonicalize().unwrap().join("app");
        let file = |path: &str, text: &str| {
            let path = app.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        };
        file(
            "app.contract",
            "component App:\n  resource token = token() as shape string\n  view:\n    text token\n",
        );
        file(
            "app.json",
            r#"{"app":{"id":"com.example.keeps","name":"Keeps"},"rust":{"module":{"package":"keeps-logic"}}}"#,
        );
        file("logic/Cargo.toml", "[package]\nname = \"keeps-logic\"\n[lib]\ncrate-type = [\"cdylib\"]\n[dependencies]\nkeeps-data = { path = \"../data\" }\nexact-logic-abi = { path = \"../../sdk/logic/abi\" }\n");
        file(
            "logic/src/lib.rs",
            "exact_logic_abi::export!(keeps_data::Account, keeps_data::Account);\nexact_logic_abi::export_draw!(keeps_data::Account);",
        );
        file("data/Cargo.toml", "[package]\nname = \"keeps-data\"\n[dependencies]\nexact-data-seam = { path = \"../../sdk/data/seam\" }\n");
        let _plan = contract::compile_path(&app.join("app.contract")).unwrap();
        let select = |grants: &str| {
            file(
                "data/src/lib.rs",
                &format!("fn grants(&self) -> &str {{\n    {grants}\n}}\n"),
            );
            select(&app, "keeps-logic", false)
        };
        let keeps = select("\"secret.keep token\"").unwrap();
        assert!(open(&keeps).contains("KeptQueries::of_app(\"secret.keep token\", "));
        let linked = |selected: &Selection| -> Vec<_> {
            let hosts = hosts(Some(selected)).into_iter();
            hosts.map(|(name, _, features)| (name, features)).collect()
        };
        let carrier = "exact-engine-carrier";
        let keychain = ("exact-apple-keychain", &["live-queries"][..]);
        assert_eq!(linked(&keeps), [(carrier, &[][..]), keychain]);
        let both = select("\"secret.keep token\\nfs.write app:/data\"").unwrap();
        let entry = open(&both);
        assert!(
            entry.contains("Files::new(Box::new(exact_apple_keychain::KeptQueries"),
            "{entry}"
        );
        assert_eq!(linked(&both), [(carrier, &["files"][..]), keychain]);
        let plain = select("\"\"").unwrap();
        assert!(open(&plain).contains("exact_engine_carrier::Nothing"));
        assert_eq!(linked(&plain), [(carrier, &[][..])]);
        let refusal = select("GRANTS").unwrap_err();
        assert!(refusal.contains("one string"), "{refusal}");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn rust_queries_report_a_failed_worker_once() {
        let dir = tempfile::tempdir().unwrap();
        let stub = dir.path().join("main.swift");
        std::fs::write(
            &stub,
            r#"
import Foundation
class ScreenController {}
@MainActor class SessionView: NSObject {
  var session: Int? = 1
  var refusals = 0
  func take() { _ = pumpQueries(self) }
  func refuse(_ message: String) { refusals += 1 }
}
protocol AppWorkerOwner {}
class AppWorker {
  class Wake {}
  let wake = Wake()
  let raw = 0
  @MainActor init?(owner: SessionView, app: UnsafeMutableRawPointer?, plan: UnsafeBufferPointer<UInt8>, ibc: Data) {
    if owner.session == 1 { return nil }
  }
  @MainActor func scheduleStreamFrame(_ flush: @escaping @MainActor () -> Bool) {}
}
func exact_mac_calls_pump(_ worker: Int, _ session: Int) -> Bool { false }
func pumpLibraryStreamFrame(_ worker: Int, _ session: Int) -> Bool { true }
func hasPendingLibraryLatestStream(_ worker: Int) -> Bool { false }
for session in [1, 2] {
  let view = SessionView()
  view.session = session
  installIbexCarrier(ScreenController(), view)
  view.take()
  view.take()
  closeIbexCarrierHost(view)
  view.take()
  print(view.refusals)
}
"#,
        )
        .unwrap();
        let bin = dir.path().join("probe");
        assert!(std::process::Command::new("xcrun")
            .args(["swiftc", "-swift-version", "6"])
            .arg(crate::root().join("apple/queries/Queries.swift"))
            .arg(stub)
            .arg("-o")
            .arg(&bin)
            .status()
            .unwrap()
            .success());
        let result = std::process::Command::new(bin).output().unwrap();
        assert!(result.status.success());
        assert_eq!(result.stdout, b"1\n1\n");
    }
}
