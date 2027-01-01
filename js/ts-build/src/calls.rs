//! Resolve app source ownership before compiling a desktop TypeScript module.
use super::*;
pub use exact_js_admit::secrets::Reservations;
use native::Publication;

/// Include transitive imports and probes for package resolution in development.
pub fn watch_inputs(dir: &Path) -> BTreeSet<PathBuf> {
    if !dir.join("app.ts").is_file() {
        return BTreeSet::new();
    }
    watch_hoisted_inputs(dir, "app.ts")
}

/// The native watcher resolves both entries independently. Each keeps its own private stage.
#[derive(Default)]
pub struct WatchInputs {
    app: snapshot::StageCache,
    watch: Option<snapshot::StageCache>,
}

impl WatchInputs {
    #[cfg(feature = "watch-counts")]
    pub fn app_scan_hits(&self) -> usize {
        self.app.hits
    }

    pub fn paths(&mut self, dir: &Path, watch_ios: bool) -> BTreeSet<PathBuf> {
        let mut paths = BTreeSet::new();
        let mut collect = |entry, cache: &mut snapshot::StageCache| {
            let mut roots = snapshot::PackageRoots::default();
            if let Ok(mut staged) =
                snapshot::stage_cached(dir, entry, Some(&mut roots), Some(&mut paths), Some(cache))
            {
                let files = std::mem::take(&mut staged.digests);
                cache.keep(staged, files);
            }
        };
        if dir.join("app.ts").is_file() {
            collect("app.ts", &mut self.app);
        }
        if watch_ios && dir.join("watchos.ts").is_file() {
            collect(
                "watchos.ts",
                self.watch.get_or_insert_with(Default::default),
            );
        }
        paths
    }
}

/// Whether `app.ts` reaches `exact:secrets`, which only a host linked with a secret store
/// loads. An entry that does not stage answers false and is reported by the build.
pub fn imports_secrets(dir: &Path) -> bool {
    dir.join("app.ts").is_file()
        && snapshot::stage(dir, "app.ts", None, Some(&mut Default::default()), None)
            .is_ok_and(|staged| staged.work.keeps)
}

/// Whether a module in the bundle needs a streaming response reader.
pub fn imports_reader(dir: &Path) -> bool {
    snapshot::stage(dir, "app.ts", None, Some(&mut Default::default()), None)
        .is_ok_and(|staged| staged.work.reader)
}

/// Whether `app.ts` imports direct functions (`exact:app`) or shared tables (`exact:table`).
pub fn imports_direct(dir: &Path) -> bool {
    dir.join("app.ts").is_file()
        && snapshot::stage(dir, "app.ts", None, Some(&mut Default::default()), None)
            .is_ok_and(|staged| staged.work.runtime_direct_app || staged.work.runtime_table)
}

/// Remove each native source once. An omitted or repeated owner would
/// leave the host and the generated declarations with different routes.
pub fn partition(mut sources: Vec<String>, native: &[String]) -> Result<Vec<String>, String> {
    for name in native {
        let Some(index) = sources.iter().position(|s| s == name) else {
            return Err(format!("contains an unknown or repeated source: {name}"));
        };
        sources.remove(index);
    }
    if !native.is_empty() && sources.is_empty() {
        return Err(
            "must leave at least one source for app.ts. Omit the list for a store-only app.".into(),
        );
    }
    Ok(sources)
}

fn build_mode(release: bool) -> BuildMode {
    if release {
        BuildMode::Release
    } else {
        BuildMode::Development {
            skip_typecheck: false,
        }
    }
}

/// For a Linux app without `dataActor`. Its carrier enforces native confinement and starts each
/// call in a fresh realm (LLP 1192.001 D1).
pub fn compile(
    dir: &Path,
    declarations: &str,
    sources: &[String],
    release: bool,
    env: &PublicEnv,
) -> Result<Vec<u8>, String> {
    compile_with_direct(dir, declarations, sources, release, env, None)
}

/// As [`compile`], also exposing `app.rs` direct functions and Contract tables to `app.ts` via
/// `exact:app` and `exact:table`.
pub fn compile_with_direct(
    dir: &Path,
    declarations: &str,
    sources: &[String],
    release: bool,
    env: &PublicEnv,
    direct: Option<&direct::DirectSurface>,
) -> Result<Vec<u8>, String> {
    compile_app_with(dir, declarations, sources, release, env, &[], None, direct)
        .map_err(String::from)
}

/// For a session without a host. Exact's own Ibex carrier runs the calls there, and it
/// enforces native confinement (LLP 1192.001 D2). With `kept`, the session has a store for
/// `exact:secrets`, and the bytecode carries the `secret.keep` names that `kept` leaves free.
pub fn compile_hostless(
    dir: &Path,
    declarations: &str,
    sources: &[String],
    env: &PublicEnv,
    kept: Option<&Reservations>,
    actor: &[String],
) -> Result<Vec<u8>, String> {
    compile_hostless_with_direct(dir, declarations, sources, env, kept, actor, None)
}

/// As [`compile_hostless`], exposing `app.rs` direct functions and tables via `exact:app` and
/// `exact:table`.
pub fn compile_hostless_with_direct(
    dir: &Path,
    declarations: &str,
    sources: &[String],
    env: &PublicEnv,
    kept: Option<&Reservations>,
    actor: &[String],
    direct: Option<&direct::DirectSurface>,
) -> Result<Vec<u8>, String> {
    let publication = publication(sources, actor)?;
    #[cfg(any(target_os = "macos", windows))]
    let env = &env.clone().with_system_locale();
    app_bytecode_with_env(
        dir,
        declarations,
        sources,
        build_mode(false),
        env,
        publication,
        kept,
        direct,
    )
    .map(|(bytes, _)| bytes)
    .map_err(String::from)
}

/// As [`compile`]. The worker that answers a module call has no HTTP client, and `sends` tells
/// whether the bytecode needs one.
pub fn compile_windows(
    dir: &Path,
    declarations: &str,
    sources: &[String],
    release: bool,
    env: &PublicEnv,
    sends: impl Fn(&[u8]) -> bool,
) -> Result<Vec<u8>, String> {
    compile_windows_with_direct(dir, declarations, sources, release, env, None, sends)
}

/// As [`compile_windows`], also exposing `app.rs` direct functions and Contract tables to `app.ts`
/// via `exact:app` and `exact:table`.
pub fn compile_windows_with_direct(
    dir: &Path,
    declarations: &str,
    sources: &[String],
    release: bool,
    env: &PublicEnv,
    direct: Option<&direct::DirectSurface>,
    sends: impl Fn(&[u8]) -> bool,
) -> Result<Vec<u8>, String> {
    let env = &env.clone().with_system_locale();
    let (bytes, manifest) = app_bytecode_with_env(
        dir,
        declarations,
        sources,
        build_mode(release),
        env,
        Publication::Stateless,
        None,
        direct,
    )?;
    let manifest: BundleManifest = serde_json::from_str(&manifest).map_err(|e| e.to_string())?;
    if manifest.exports.iter().any(|name| name == local::PUMP) && sends(&bytes) {
        return Err("On Windows, app.ts cannot both call a native module and import `exact:http`. Call the module from an action in app.contract, or use a Contract HTTP source.".into());
    }
    Ok(bytes)
}

fn publication(sources: &[String], actor: &[String]) -> Result<Publication<'static>, String> {
    if let Some(name) = actor.iter().find(|name| !sources.contains(name)) {
        return Err(format!("dataActor requires app.ts to own `{name}`. Remove the native provider for this source."));
    }
    Ok(if actor.is_empty() {
        Publication::Stateless
    } else {
        Publication::Actor(&[])
    })
}

/// The native carriers enforce confinement.
pub fn compile_app(
    dir: &Path,
    declarations: &str,
    sources: &[String],
    release: bool,
    env: &PublicEnv,
    actor: &[String],
) -> Result<Vec<u8>, BuildError> {
    compile_app_with(dir, declarations, sources, release, env, actor, None, None)
}

/// As [`compile_app`], for a host with a secret store, also exposing `app.rs` direct functions
/// and Contract tables to `app.ts` via `exact:app` and `exact:table`.
pub fn compile_app_with_direct(
    dir: &Path,
    declarations: &str,
    sources: &[String],
    release: bool,
    env: &PublicEnv,
    actor: &[String],
    reserved: &exact_js_admit::secrets::Reservations,
    direct: Option<&direct::DirectSurface>,
) -> Result<Vec<u8>, BuildError> {
    compile_app_with(
        dir,
        declarations,
        sources,
        release,
        env,
        actor,
        Some(reserved),
        direct,
    )
}

fn compile_app_with(
    dir: &Path,
    declarations: &str,
    sources: &[String],
    release: bool,
    env: &PublicEnv,
    actor: &[String],
    kept: Option<&exact_js_admit::secrets::Reservations>,
    direct: Option<&direct::DirectSurface>,
) -> Result<Vec<u8>, BuildError> {
    let publication = publication(sources, actor)
        .map_err(|message| BuildError::new("contract-ts-exports", message))?;
    app_bytecode_with_env(
        dir,
        declarations,
        sources,
        build_mode(release),
        env,
        publication,
        kept,
        direct,
    )
    .map(|(bytes, _)| bytes)
}

#[test]
fn native_watch_keeps_a_stage_and_scans_for_each_entry() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    for (entry, source) in [("app.ts", "phone"), ("watchos.ts", "watch")] {
        fs::write(root.join(entry), format!("import './{source}';")).unwrap();
        fs::write(root.join(format!("{source}.ts")), "export const n = 1;").unwrap();
    }
    let mut inputs = WatchInputs::default();
    let settled = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
    inputs.app.now = Some(settled);
    inputs.watch.get_or_insert_with(Default::default).now = Some(settled);
    let mut scan = || {
        let paths = inputs.paths(&root, true);
        assert!(paths.contains(&root.join("phone.ts")));
        assert!(paths.contains(&root.join("watch.ts")));
        [&mut inputs.app, inputs.watch.as_mut().unwrap()].map(|cache| {
            (
                std::mem::take(&mut cache.reads),
                std::mem::take(&mut cache.misses),
            )
        })
    };
    assert_eq!(scan(), [(2, 2), (2, 2)]);
    fs::write(root.join("phone.ts"), "export const n = 20;").unwrap();
    assert_eq!(scan(), [(1, 1), (0, 0)]);
    fs::write(root.join("watch.ts"), "export const n = 30;").unwrap();
    assert_eq!(scan(), [(0, 0), (1, 1)]);
}
