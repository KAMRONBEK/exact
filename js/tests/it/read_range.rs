//! Native Hermes TypeScript tests for `storage.fs.readRange` (#3640).
#![cfg(exact_js_engine)]
use super::storage::{call, Root, GRANTS, NAMESPACES};
use exact_runner::{DataSource, Store};

#[cfg(unix)]
#[test]
fn typescript_read_range_covers_app_bounds_eisdir_expect_and_topics() {
    use std::os::unix::fs::symlink;
    let root = Root::new();
    let data = root.0.join("data");
    let cache = root.0.join("cache");
    std::fs::create_dir_all(data.join("sub")).unwrap();
    std::fs::create_dir_all(&cache).unwrap();
    let boundary = 12_582_900usize;
    let contents: Vec<u8> = (0..boundary + 64)
        .map(|i| (i.wrapping_mul(17) % 251) as u8)
        .collect();
    std::fs::write(data.join("big.bin"), &contents).unwrap();
    std::fs::write(cache.join("secret.bin"), b"secret").unwrap();
    symlink(cache.join("secret.bin"), data.join("link")).unwrap();

    let mut module = root.module();
    module.activate().unwrap();
    let mut store = Store::new(GRANTS, Vec::<(String, Vec<u8>)>::new());
    // `read-range-app` probes `desktop:/note.txt`, which reads process-wide `ROOTS`.
    let answer = {
        let _namespaces = NAMESPACES.lock().unwrap_or_else(|e| e.into_inner());
        call(&mut module, &mut store, "read-range-app", "")
    };
    let hex = |slice: &[u8]| -> String { slice.iter().map(|b| format!("{b:02x}")).collect() };
    let expected = [
        format!("head={}", hex(&contents[..8])),
        format!("mid={}", hex(&contents[131_072..131_080])),
        format!("tail={}", hex(&contents[boundary + 60..])),
        "eof=0".into(),
        "max=0".into(),
        "zero=0".into(),
        format!("expectOk={}", hex(&contents[..4])),
        "staleSize=Unavailable:ECHANGED::".into(),
        "staleTime=Unavailable:ECHANGED::".into(),
        "over=Unavailable:failed::LIMIT".into(),
        "negPos=TypeError".into(),
        "fracPos=TypeError".into(),
        "nanPos=TypeError".into(),
        "hugePos=TypeError".into(),
        "unsafePos=TypeError".into(),
        "negLen=TypeError".into(),
        "fracLen=TypeError".into(),
        "badOpts=TypeError".into(),
        "badExpect=TypeError".into(),
        "unsafeMtime=TypeError".into(),
        "negMtime=Unavailable:ECHANGED::".into(),
        "dir0=Unavailable:EISDIR::".into(),
        "dir4=Unavailable:EISDIR::".into(),
        "link=Unavailable:failed::".into(),
        "trav=Unavailable:failed::".into(),
        "denied=Unavailable:denied::".into(),
        "known=Unavailable:failed:NotSupported:".into(),
        format!("snap={}", hex(&contents[..2])),
        format!("once={}:1", hex(&contents[..2])),
        "throw=boom".into(),
    ]
    .join(" ");
    assert_eq!(answer, expected);

    // Reading an app file via readRange watches its file and parent directory topics.
    let topics = store.take_topics();
    assert!(
        topics.iter().any(|t| t == "app:/data/big.bin"),
        "expected file topic in {topics:?}"
    );
    assert!(
        topics.iter().any(|t| t == "app:/data"),
        "expected parent topic in {topics:?}"
    );
}

#[cfg(unix)]
#[test]
fn typescript_read_range_covers_documents_bundle_and_agent_no_store() {
    use std::os::unix::fs::symlink;
    let root = Root::new();
    let folder = root.0.join("chosen");
    let outside = root.0.join("outside");
    std::fs::create_dir_all(folder.join("sub")).unwrap();
    std::fs::write(&outside, b"secret").unwrap();
    let boundary = 12_582_900usize;
    let mut big = vec![b'A'; boundary + 16];
    big[..4].copy_from_slice(b"HEAD");
    big[boundary + 3..boundary + 9].copy_from_slice(b"TAIL!!");
    let selected_file = folder.join("rom.bin");
    std::fs::write(&selected_file, &big).unwrap();
    std::fs::write(folder.join("sub/child.txt"), b"hello-world").unwrap();
    symlink(&outside, folder.join("link")).unwrap();

    let owner = 9155;
    let selected = exact_data::documents::mint(&selected_file, owner).unwrap();
    let doc_folder = exact_data::documents::mint(&folder, owner).unwrap();

    let mut module = root.module();
    module.set_document_owner(owner);
    module.activate().unwrap();
    let mut store = Store::new(GRANTS, Vec::<(String, Vec<u8>)>::new());
    let answer = call(
        &mut module,
        &mut store,
        "read-range-doc",
        &format!("{selected}|{doc_folder}"),
    );
    assert_eq!(
        answer,
        "sel=TAIL!! child=world ok=HEAD changed=Unavailable:ECHANGED: root=Unavailable:EACCES: root0=Unavailable:EACCES: dir=Unavailable:EISDIR: link=Unavailable:failed: gone=Unavailable:ENOENT: goneLimit=Unavailable:failed:LIMIT limit=Unavailable:failed:LIMIT bad=TypeError"
    );
    exact_data::documents::forget(owner);

    // bundle:/ namespace read through ibex2 Unix roots.
    {
        struct ResetRoots;
        impl Drop for ResetRoots {
            fn drop(&mut self) {
                ibex2::stdlib::fs::set_roots(Default::default());
            }
        }
        let _guard = NAMESPACES.lock().unwrap_or_else(|e| e.into_inner());
        let _reset = ResetRoots;
        let bundle = root.0.join("bundle");
        std::fs::create_dir_all(bundle.join("Resources/shipped")).unwrap();
        std::fs::write(bundle.join("Resources/shipped/asset.bin"), b"01234567").unwrap();
        ibex2::stdlib::fs::set_roots(ibex2::stdlib::fs::Roots {
            home: None,
            bundle: Some(bundle),
            known_folder: None,
        });
        let got = call(
            &mut module,
            &mut store,
            "read-range-one",
            "bundle:/Resources/shipped/asset.bin",
        );
        assert_eq!(got, "ok:2345");
    }

    // Agent drive without a scratch store enforces grants and byte limit before empty-store ENOENT/EISDIR.
    let mut unconfigured =
        exact_js::Module::new(super::storage::HBC.to_vec(), super::storage::APP, GRANTS)
            .with_agent_seed(Some(1));
    unconfigured.set_budget_ms(f64::INFINITY);
    unconfigured.bind(&super::storage::plan());
    unconfigured.activate().unwrap();
    assert_eq!(
        call(&mut unconfigured, &mut store, "read-range-agent", ""),
        "missing=Unavailable:ENOENT: root0=Unavailable:EISDIR: rootSlash=Unavailable:EISDIR: over=Unavailable:failed:LIMIT denied=Unavailable:denied:"
    );
}

#[cfg(unix)]
#[test]
fn typescript_read_range_agent_uses_host_grant_set_for_multi_slash_doc_and_native_paths() {
    use ibex2::stdlib::fs::{set_roots, Roots};
    struct ResetRoots;
    impl Drop for ResetRoots {
        fn drop(&mut self) {
            set_roots(Roots::default());
        }
    }
    const AGENT_HBC: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/read-range-agent.hbc"));
    const AGENT_GRANTS: &str = "fs.read app:/data//games\nfs.read app:/cache//\nfs.read bundle:/Resources/shipped\nfs.read home:/allowed\n";
    let mut module = exact_js::Module::new(
        AGENT_HBC.to_vec(),
        "dev.exact.read-range-agent",
        AGENT_GRANTS,
    )
    .with_agent_seed(Some(1));
    module.set_budget_ms(f64::INFINITY);
    module.bind(&super::storage::plan());
    module.activate().unwrap();
    let mut store = Store::new(AGENT_GRANTS, Vec::<(String, Vec<u8>)>::new());

    // Well-known folders defer to ibex2's `run_known` without touching disk or
    // journaling an agent refusal: NotSupportedError when unavailable, denied when installed.
    {
        let _namespaces = NAMESPACES.lock().unwrap_or_else(|e| e.into_inner());
        let _reset = ResetRoots;
        set_roots(Roots::default());
        assert_eq!(
            call(&mut module, &mut store, "desktop", ""),
            "desktop=Unavailable:failed:NotSupported: desktopOver=Unavailable:failed:NotSupported:"
        );
        set_roots(Roots {
            home: None,
            bundle: None,
            known_folder: Some(std::sync::Arc::new(|_| {
                panic!("readRange on a well-known folder must never touch the resolver or disk")
            })),
        });
        assert_eq!(
            call(&mut module, &mut store, "desktop", ""),
            "desktop=Unavailable:denied:: desktopOver=Unavailable:denied::"
        );
    }
    assert!(
        DataSource::take_logs(&mut module)
            .iter()
            .all(|line| !line.contains("refused (agent)")),
        "desktop:/ refusals must not journal agent no-store refusal"
    );

    let answer = call(&mut module, &mut store, "check", "");
    assert_eq!(
        answer,
        [
            "multiOver=Unavailable:failed::LIMIT",
            "multiMiss=Unavailable:ENOENT::",
            "trailMiss=Unavailable:ENOENT::",
            "rootZero=Unavailable:EISDIR::",
            "rootSlash=Unavailable:EISDIR::",
            "rootOver=Unavailable:failed::LIMIT",
            "outside=Unavailable:denied::",
            "bundleOver=Unavailable:failed::LIMIT",
            "bundleMiss=Unavailable:ENOENT::",
            "bundleDeniedOver=Unavailable:denied::",
            "bundleDenied=Unavailable:denied::",
            "bundleRootDenied=Unavailable:denied::",
            "bundleTrav=Unavailable:failed::",
            "bundleNul=Unavailable:failed::",
            "homeOver=Unavailable:failed::LIMIT",
            "homeMiss=Unavailable:ENOENT::",
            "homeDeniedOver=Unavailable:denied::",
            "homeDenied=Unavailable:denied::",
            "homeDot=Unavailable:failed::",
            "homeTrav=Unavailable:failed::",
            "docOver=Unavailable:denied::",
            "docMiss=Unavailable:denied::",
            "nativeOver=Unavailable:denied::",
            "nativeMiss=Unavailable:denied::",
            "relOver=Unavailable:failed::",
            "relMiss=Unavailable:failed::",
        ]
        .join(" ")
    );
}
