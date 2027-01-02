//! What the program of an app with native modules links (LLP 1271.008).
use crate::{App, Plan, Standard};
#[cfg(feature = "queries")]
pub use exact_linux::live::Queries;
#[cfg(any(feature = "taskbar-badge", feature = "reminders"))]
pub use exact_windows::badge;
#[cfg(all(windows, feature = "clipboard-rgba"))]
pub use exact_windows::clipboard::write_rgba;
#[cfg(feature = "login-item")]
pub use exact_windows::launched_at_login;
pub use exact_windows::modules::{Context, Fields, Json, Package, Sender, Service};
use exact_windows::modules::{Services, SessionGrants, Target};
#[cfg(feature = "reminders")]
pub use exact_windows::reminders;
/// The app's own window, and the shape that its page keeps.
#[cfg(windows)]
pub use exact_windows::{app_window, copy_screenshot, hold_shape, shaped};
pub use exact_windows_api::Runner;
#[cfg(feature = "authored-tests")]
pub use serde_json;
use std::path::PathBuf;

#[cfg(feature = "query-files")]
pub fn query_files(
    app: &App,
    grants: &'static str,
    other: impl exact_engine_carrier::SourceHost + Send + 'static,
) -> exact_engine_carrier::Files {
    files(crate::file_roots(app), grants, other)
}

#[cfg(feature = "query-files")]
fn files(
    roots: Result<[PathBuf; 3], String>,
    grants: &'static str,
    other: impl exact_engine_carrier::SourceHost + Send + 'static,
) -> exact_engine_carrier::Files {
    use exact_engine_carrier::{Files, Folders};
    Files::new(Box::new(other), move || {
        let [data, cache, tmp] = roots.clone()?;
        Ok(Folders {
            grants: grants.into(),
            data,
            cache,
            tmp,
        })
    })
}

#[cfg(all(windows, feature = "query-secrets"))]
pub fn query_secrets(
    app: &App,
    grants: &'static str,
) -> impl exact_engine_carrier::SourceHost + Send {
    use exact_secrets::windows::WindowsCredentialBackend;
    let space = if app.dev { "dev" } else { "apps" };
    Secrets(
        grants,
        WindowsCredentialBackend::new(format!("Exact:{space}:{}:queries", app.id)),
    )
}

#[cfg(feature = "query-secrets")]
struct Secrets<S>(&'static str, S);

#[cfg(feature = "query-secrets")]
impl<S: exact_secrets::TypedBackend> exact_engine_carrier::SourceHost for Secrets<S> {
    fn give(&mut self, need: exact_engine_carrier::Need) -> exact_engine_carrier::Given {
        use exact_engine_carrier::{Given, Need, Nothing};
        if let Err(why) = need.within(self.0) {
            return Given::Refused(why);
        }
        let serve = || -> Result<Given, exact_secrets::SecretError> {
            match need {
                Need::Read(names) => {
                    let mut values = std::collections::BTreeMap::new();
                    for name in names {
                        if let Some(value) = self.1.read_typed(&name)? {
                            values.insert(name, value);
                        }
                    }
                    Ok(Given::Secrets(values))
                }
                Need::Keep(writes) => {
                    for (name, value) in writes {
                        self.1.write_typed(&name, value.as_deref())?;
                    }
                    Ok(Given::Kept)
                }
                Need::Storage(_) => Ok(Nothing.give(need)),
            }
        };
        serve().unwrap_or_else(|e| Given::Refused(e.to_string()))
    }
}

#[cfg(feature = "queries")]
pub(crate) struct Provider {
    pub names: &'static [&'static str],
    pub worker: Option<Queries>,
}

#[cfg(feature = "queries")]
impl Provider {
    fn new(
        request: crate::Request,
        names: &'static [&'static str],
        queries: impl FnOnce() -> Result<Queries, String>,
    ) -> Result<Self, String> {
        let start_worker = matches!(request, crate::Request::Open | crate::Request::Dev);
        let worker = start_worker.then(queries).transpose()?;
        Ok(Self { names, worker })
    }
}

#[cfg(feature = "queries")]
#[test]
fn verify_checks_names_without_starting_a_worker() {
    let provider = Provider::new(crate::Request::Verify, &["articles"], || {
        panic!("started query worker")
    })
    .unwrap();
    assert_eq!(provider.names, ["articles"]);
}

/// The app's own window or null, for a provider in a library of its own.
#[cfg(windows)]
pub extern "C" fn window() -> *mut std::ffi::c_void {
    app_window().unwrap_or(std::ptr::null_mut())
}
/// The Win32 calls that a provider can make.
#[cfg(windows)]
pub use windows_sys;

/// Add `packages` to the page that this program was built for. Each package keeps
/// its files in a folder of its own under `folder`.
pub fn link(
    identity: &'static str,
    packages: impl FnOnce() -> Result<Vec<Package>, String>,
    folder: impl FnOnce(&App) -> Option<PathBuf>,
) -> impl FnOnce(&App, &Plan, &mut Standard) -> Result<(), String> {
    link_page(identity, move |_| packages(), folder)
}

fn link_page(
    identity: &'static str,
    packages: impl FnOnce(&Standard) -> Result<Vec<Package>, String>,
    folder: impl FnOnce(&App) -> Option<PathBuf>,
) -> impl FnOnce(&App, &Plan, &mut Standard) -> Result<(), String> {
    move |app, plan, page| {
        if app.providers.as_deref() != Some(identity) {
            return Err(
                "app.exact was built with other native modules. Build the app again.".into(),
            );
        }
        let mut grants = SessionGrants::default();
        for grant in &app.grants {
            grants.allow_manifest_line(grant);
        }
        let folder = folder(app);
        if let Some(artwork) = &mut page.artwork {
            std::sync::Arc::make_mut(artwork).folder = folder.clone();
        }
        let services = Services::start(
            plan,
            packages(page)?,
            grants,
            folder.as_deref(),
            Target::Windows,
        )?;
        page.modules = Some(services);
        Ok(())
    }
}

/// Register only the providers whose compiled libraries supply a decoder.
#[cfg(feature = "provider-images")]
pub fn install_decoders(page: &mut Standard, names: &[&str]) {
    let (Some(artwork), Some(services)) = (&mut page.artwork, &page.modules) else {
        return;
    };
    let mut decoders = Default::default();
    services.add_decoders(&mut decoders, |slug| names.contains(&slug));
    if !decoders.is_empty() {
        let art = std::sync::Arc::make_mut(artwork);
        art.decoders.get_or_insert_with(Default::default).0 = decoders;
    }
}

/// Whether the person works in a window of `process`.
#[cfg(windows)]
pub fn foreground(process: u32) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId,
    };
    let mut owner = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut owner) };
    owner == process
}

/// There is no window here.
#[cfg(not(windows))]
pub fn foreground(_: u32) -> bool {
    false
}

/// Check the library without loading it or running any of the app's code.
fn verify_library(file: &std::path::Path, digest: [u8; 32]) -> std::io::Result<std::fs::File> {
    use sha2::{Digest, Sha256};
    let mut options = std::fs::File::options();
    options.read(true);
    // Keep the verified file open without sharing writes or deletion until the last worker exits.
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1);
    }
    let mut library = options.open(file)?;
    let mut hash = Sha256::new();
    std::io::copy(&mut library, &mut hash)?;
    if hash.finalize()[..] != digest {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "library belongs to another build. Build the app again.",
        ));
    }
    Ok(library)
}

fn verify_libraries(
    program: &std::path::Path,
    libraries: &[(&str, [u8; 32])],
) -> Result<(), String> {
    for (name, digest) in libraries {
        verify_library(&program.with_file_name(name), *digest)
            .map_err(|e| format!("{name}: {e}"))?;
    }
    Ok(())
}

#[cfg(any(test, feature = "portable"))]
fn refuse_link(path: &std::path::Path) -> std::io::Result<()> {
    let meta = match path.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        other => other?,
    };
    #[cfg(windows)]
    let linked = {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0 // FILE_ATTRIBUTE_REPARSE_POINT
    };
    #[cfg(not(windows))]
    let linked = meta.is_symlink();
    if linked {
        return Err(std::io::Error::other(format!(
            "{} redirects the library cache",
            path.display()
        )));
    }
    Ok(())
}

#[cfg(any(test, feature = "portable"))]
fn unpack(
    cache: &std::path::Path,
    name: &str,
    digest: [u8; 32],
    bytes: &[u8],
) -> Result<(PathBuf, std::fs::File), String> {
    use sha2::{Digest, Sha256};
    use std::io::Write;
    if Sha256::digest(bytes)[..] != digest {
        return Err(format!("{name} is damaged. Replace the executable."));
    }
    let key: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    let dir = cache.join(key);
    let path = dir.join(name);
    let cached = || -> std::io::Result<_> {
        use std::io::ErrorKind;
        refuse_link(cache)?;
        refuse_link(&dir)?;
        refuse_link(&path)?;
        let replace = match verify_library(&path, digest) {
            Ok(held) => return Ok(held),
            Err(e) if e.kind() == ErrorKind::NotFound => false,
            Err(e) if e.kind() == ErrorKind::InvalidData => true,
            Err(e) => return Err(e),
        };
        std::fs::create_dir_all(&dir)?;
        let mut file = tempfile::NamedTempFile::new_in(&dir)?;
        file.write_all(bytes)?;
        let published = if replace {
            file.persist(&path)
        } else {
            file.persist_noclobber(&path)
        };
        // Another instance may have published and locked the same library first.
        let failure = published.err();
        refuse_link(&path)?;
        verify_library(&path, digest).map_err(|e| failure.map_or(e, |f| f.error))
    };
    let held = cached().map_err(|e| format!("Cannot cache {}: {e}", path.display()))?;
    Ok((path, held))
}

#[cfg(any(test, feature = "portable"))]
fn cache_folder(local: Option<std::ffi::OsString>) -> Result<PathBuf, String> {
    let local = local
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or("LOCALAPPDATA must be an absolute path")?;
    let exact = local.join("Exact");
    refuse_link(&exact).map_err(|e| e.to_string())?;
    Ok(exact.join("libraries"))
}

#[test]
fn portable_cache_requires_absolute_local_app_data() {
    assert!(cache_folder(None).is_err());
    assert!(cache_folder(Some("relative".into())).is_err());
    let root = tempfile::tempdir().unwrap();
    assert_eq!(
        cache_folder(Some(root.path().into())).unwrap(),
        root.path().join("Exact/libraries")
    );
}

#[cfg(feature = "portable")]
pub(crate) fn embedded_library(
    name: &str,
    digest: [u8; 32],
    bytes: &[u8],
) -> Result<(PathBuf, std::fs::File), String> {
    let cache = cache_folder(std::env::var_os("LOCALAPPDATA"))?;
    unpack(&cache, name, digest, bytes)
}

/// Resolve a Rust provider before linking its schema. Workers may live until process exit.
#[cfg(feature = "portable")]
pub fn library(name: &str, digest: [u8; 32], bytes: &[u8]) -> Result<PathBuf, String> {
    let (path, held) = embedded_library(name, digest, bytes)?;
    std::mem::forget(held);
    Ok(path)
}

/// Resolve once per app. A worker can still load the library after its window closes.
#[cfg(any(test, feature = "portable"))]
pub fn shared_library(
    open: impl Fn() -> Result<PathBuf, String>,
) -> impl Fn() -> Result<PathBuf, String> {
    let path = std::sync::OnceLock::new();
    move || path.get_or_init(&open).clone()
}

#[test]
fn a_hundred_windows_share_one_verified_provider_file() {
    use sha2::{Digest, Sha256};
    let root = tempfile::tempdir().unwrap();
    let opened = std::cell::Cell::new(0);
    let library = shared_library(|| {
        let (path, _held) = unpack(
            root.path(),
            "meter.dll",
            Sha256::digest(b"meter").into(),
            b"meter",
        )?;
        opened.set(opened.get() + 1);
        Ok(path)
    });
    let path = library().unwrap();
    for _ in 1..100 {
        assert_eq!(library().unwrap(), path);
    }
    assert_eq!(opened.get(), 1);
}

/// The entry of the program that the build generates.
pub fn main(
    runner: Runner,
    identity: &'static str,
    #[cfg(not(feature = "toast-activation"))] packages: impl Fn() -> Result<Vec<Package>, String> + Sync,
    #[cfg(feature = "toast-activation")] packages: impl Fn(reminders::Activation) -> Result<Vec<Package>, String>
        + Sync,
    libraries: &[(&str, [u8; 32])],
    #[cfg(feature = "portable")] embedded: &[u8],
    #[cfg(all(feature = "portable", feature = "app-code"))] app_code: &[u8],
    #[cfg(feature = "provider-images")] decoders: &[&str],
    #[cfg(feature = "surfaces")] digest: [u8; 32],
    #[cfg(all(feature = "portable", feature = "surfaces"))] surface: &[u8],
    #[cfg(any(
        feature = "clipboard-image",
        feature = "clipboard-read-image",
        feature = "clipboard-read-text",
        feature = "clipboard-rich",
        feature = "clipboard-kinds"
    ))]
    _clipboard: &'static [u8],
    #[cfg(feature = "queries")] names: &'static [&'static str],
    #[cfg(feature = "queries")] queries: fn(&App) -> Result<Queries, String>,
) {
    #[cfg(feature = "toast-activation")]
    let activation = reminders::Activation::default();
    #[cfg(feature = "reminders")]
    let reminding = std::sync::OnceLock::new();
    #[cfg(windows)]
    let folder = |app: &App| crate::folder(app).ok();
    #[cfg(not(windows))]
    let folder = |_: &App| None;
    #[cfg(feature = "portable")]
    let embedded = Some(embedded);
    #[cfg(not(feature = "portable"))]
    let embedded = None;
    #[cfg(all(feature = "portable", feature = "app-code"))]
    let app_code = Some(app_code);
    #[cfg(not(all(feature = "portable", feature = "app-code")))]
    let app_code = None;
    crate::start(
        runner,
        embedded,
        app_code,
        move |request, app, plan, page| {
            if embedded.is_none() && request == crate::Request::Verify && !libraries.is_empty() {
                let program = std::env::current_exe().map_err(|e| e.to_string())?;
                verify_libraries(&program, libraries)?;
            }
            #[cfg(feature = "surfaces")]
            {
                #[cfg(feature = "portable")]
                let library = embedded_library("surface.dll", digest, surface)?;
                #[cfg(not(feature = "portable"))]
                let library = {
                    let file = std::env::current_exe()
                        .map_err(|e| e.to_string())?
                        .with_file_name("surface.dll");
                    let held =
                        verify_library(&file, digest).map_err(|e| format!("surface.dll: {e}"))?;
                    (file, held)
                };
                page.surface = Some(library.into());
            }
            // Each window has packages of its own.
            #[cfg(feature = "toast-activation")]
            let packages = || packages(activation.clone());
            #[cfg(feature = "reminders")]
            let packages = || -> Result<Vec<Package>, String> {
                let linked = packages()?;
                if !exact_windows::app_windows::uses(plan) {
                    return Ok(linked);
                }
                Ok(linked
                    .into_iter()
                    .map(|p| p.for_window(&reminding))
                    .collect())
            };
            #[cfg(all(
                any(
                    feature = "clipboard-image",
                    feature = "clipboard-read-image",
                    feature = "clipboard-read-text",
                    feature = "clipboard-rich",
                    feature = "clipboard-kinds"
                ),
                windows
            ))]
            let load = link_page(
                identity,
                |_page| {
                    let mut linked = packages()?;
                    #[cfg(any(feature = "clipboard-image", feature = "clipboard-read-image"))]
                    let art = _page.artwork.clone().ok_or("missing clipboard pictures")?;
                    linked.push(Package::linked(_clipboard, move || {
                        Box::new(exact_windows::clipboard::ClipboardService::new(
                            #[cfg(any(
                                feature = "clipboard-image",
                                feature = "clipboard-read-image"
                            ))]
                            art,
                        ))
                    })?);
                    Ok(linked)
                },
                folder,
            );
            #[cfg(not(all(
                any(
                    feature = "clipboard-image",
                    feature = "clipboard-read-image",
                    feature = "clipboard-read-text",
                    feature = "clipboard-rich",
                    feature = "clipboard-kinds"
                ),
                windows
            )))]
            let load = link(identity, &packages, folder);
            load(app, plan, page)?;
            #[cfg(feature = "reminders")]
            if let Some(modules) = &page.modules {
                modules.together(&reminding);
            }
            #[cfg(feature = "toast-activation")]
            {
                page.activation = Some(activation.clone());
            }
            #[cfg(feature = "provider-images")]
            install_decoders(page, decoders);
            #[cfg(feature = "queries")]
            {
                page.queries = Some(Box::new(Provider::new(request, names, || queries(app))?));
            }
            Ok(())
        },
    );
}

#[cfg(feature = "surfaces")]
#[test]
fn verify_surface_requires_the_library_of_this_build() {
    use sha2::{Digest, Sha256};
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("surface.dll");
    let digest = Sha256::digest(b"this build").into();
    assert_eq!(
        verify_library(&file, digest).unwrap_err().kind(),
        std::io::ErrorKind::NotFound
    );
    std::fs::write(&file, b"this build").unwrap();
    drop(verify_library(&file, digest).unwrap());
    std::fs::write(&file, b"that build").unwrap();
    assert!(verify_library(&file, digest)
        .unwrap_err()
        .to_string()
        .contains("another build"));
}

#[test]
fn seeded_verification_requires_every_rust_library_from_this_build() {
    use sha2::{Digest, Sha256};
    let folder = tempfile::tempdir().unwrap();
    let program = folder.path().join("Meter.exe");
    let files = [
        ("exact_module_first.dll", Sha256::digest(b"first").into()),
        ("exact_module_meter.dll", Sha256::digest(b"meter").into()),
    ];
    std::fs::write(folder.path().join(files[0].0), b"first").unwrap();
    let meter = folder.path().join(files[1].0);
    let failure = || verify_libraries(&program, &files).unwrap_err();
    assert!(failure().contains("exact_module_meter.dll"));
    std::fs::write(&meter, b"other").unwrap();
    assert!(failure().contains("another build"));
    std::fs::write(&meter, b"meter").unwrap();
    verify_libraries(&program, &files).unwrap();
}

#[test]
fn seeded_portable_libraries_ignore_neighbors_and_refuse_substitutions() {
    use sha2::{Digest, Sha256};
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("surface.dll");
    let digest = Sha256::digest(b"meter").into();
    std::fs::write(&file, b"unrelated").unwrap();
    let cache = root.path().join("cache");
    let open = || unpack(&cache, "surface.dll", digest, b"meter");
    let (path, held) = open().unwrap();
    #[cfg(windows)]
    assert!(std::fs::write(&path, b"locked").is_err());
    drop(held);
    assert_eq!(std::fs::read(&file).unwrap(), b"unrelated");
    assert_eq!(std::fs::read(&path).unwrap(), b"meter");
    drop(open().unwrap());
    std::fs::write(&path, b"other").unwrap();
    drop(open().unwrap());
    assert_eq!(std::fs::read(&path).unwrap(), b"meter");
    assert!(unpack(&cache, "provider.dll", digest, b"damaged").is_err());
}

#[cfg(unix)]
#[test]
fn portable_cache_refuses_links_even_with_matching_contents() {
    use sha2::{Digest, Sha256};
    let root = tempfile::tempdir().unwrap();
    let open = || {
        unpack(
            root.path(),
            "surface.dll",
            Sha256::digest(b"meter").into(),
            b"meter",
        )
    };
    let (path, _) = open().unwrap();
    let other = root.path().join("other");
    std::fs::rename(&path, &other).unwrap();
    std::os::unix::fs::symlink(&other, &path).unwrap();
    assert!(open().is_err());
}

#[cfg(windows)]
#[test]
fn portable_cache_refuses_a_junction() {
    use sha2::{Digest, Sha256};
    let root = tempfile::tempdir().unwrap();
    let cache = root.path().join("cache");
    let other = root.path().join("other");
    std::fs::create_dir(&other).unwrap();
    assert!(std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(&cache)
        .arg(&other)
        .status()
        .unwrap()
        .success());
    let digest = Sha256::digest(b"meter").into();
    assert!(unpack(&cache, "surface.dll", digest, b"meter").is_err());
    assert_eq!(std::fs::read_dir(other).unwrap().count(), 0);
}

#[cfg(all(test, feature = "query-files", feature = "query-secrets"))]
#[test]
fn queries_serve_only_declared_names_and_paths() {
    use exact_engine_carrier::{Given, Need, SourceHost};
    const GRANTS: &str = "secret.keep token\nfs.read app:/data/note.txt";
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    std::fs::create_dir(&data).unwrap();
    std::fs::write(data.join("note.txt"), "note").unwrap();
    let secrets = Secrets(GRANTS, exact_secrets::OAuthMemoryStore::new());
    let mut host = files(
        Ok([data, root.path().join("cache"), root.path().join("tmp")]),
        GRANTS,
        secrets,
    );
    let keep = |key: &str| Need::Keep(vec![(key.into(), Some("sample".into()))]);
    assert!(matches!(host.give(keep("other")), Given::Refused(why) if why.contains("other")));
    assert_eq!(host.give(keep("token")), Given::Kept);
    assert_eq!(
        host.give(Need::Read(vec!["token".into()])),
        Given::Secrets([("token".into(), "sample".into())].into())
    );
    assert_eq!(
        host.give(Need::Keep(vec![("token".into(), None)])),
        Given::Kept
    );
    assert_eq!(
        host.give(Need::Read(vec!["token".into()])),
        Given::Secrets(Default::default())
    );
    let mut read = |path| {
        let request = serde_json::json!({"op":"fs.readFile","args":{"path":path}});
        let Given::Stored(text) = host.give(Need::Storage(request.to_string())) else {
            panic!()
        };
        serde_json::from_str::<serde_json::Value>(&text).unwrap()
    };
    assert_eq!(read("app:/data/note.txt")["base64"], "bm90ZQ==");
    assert!(read("app:/data/private")["error"]
        .as_str()
        .unwrap()
        .contains("not granted"));
}
