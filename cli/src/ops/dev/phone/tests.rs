use super::*;
use std::net::TcpListener;

#[test]
fn a_phone_needs_a_unicast_address_for_the_mac() {
    for ip in ["0.0.0.0", "255.255.255.255", "224.0.0.1", "bad"] {
        let reason = lan_address(ip).unwrap_err().to_string();
        assert!(reason.contains("EXACT_IOS_DEV_ADDRESS"), "{ip}: {reason}");
    }
    let local = Ipv4Addr::LOCALHOST;
    assert_eq!(lan_address(&local.to_string()).unwrap(), local);
}

#[test]
fn phone_requires_a_target_and_the_device_signing_inputs() {
    let app = tempfile::tempdir().unwrap();
    fs::write(app.path().join("app.contract"), "").unwrap();
    for (args, expected) in [
        ("ios --phone", "--device"),
        ("web --phone", "dev ios"),
        ("ios --phone --sim probe", "--sim"),
        ("ios --phone --device probe", "--sign-identity"),
        (
            "ios --phone --device probe --sign-identity cert",
            "--provisioning-profile",
        ),
        ("ios --phone --device probe --sign-identity cert --provisioning-profile app --provisioning-profile widget", "one --provisioning-profile"),
        ("ios --device probe", "--phone"),
        ("ios --phone --once", "--once"),
    ] {
        let args = std::iter::once("dev")
            .chain(args.split_whitespace())
            .map(String::from)
            .collect::<Vec<_>>();
        let (_, request) = crate::parse::parse(&crate::grammar(), &args, app.path()).unwrap();
        let result = run(&request);
        assert!(
            result.findings.iter().any(|d| d.message.contains(expected)),
            "{args:?}: {:?}",
            result.findings
        );
    }
}

#[test]
fn the_key_bar_names_only_the_keys_that_act_on_the_phone() {
    let named = |key: &str| KEYS.contains(&format!("{key} "));
    for key in ["r", "?", "q"] {
        assert!(named(key) && acts(key.as_bytes()[0]), "{key}");
    }
    for key in ["w", "i", "I", "m", "a", "l"] {
        assert!(!acts(key.as_bytes()[0]), "{key}");
        assert!(!KEYS.contains(&format!(" {key} ")), "{key}");
    }
}

#[cfg(target_os = "macos")]
fn build_client(work: &TempDir, sources: &[&str]) -> PathBuf {
    let sdk = Command::new("xcrun")
        .args(["--sdk", "macosx", "--show-sdk-path"])
        .output()
        .unwrap();
    let sdk = String::from_utf8(sdk.stdout).unwrap();
    let ios = Path::new(sdk.trim()).join("System/iOSSupport");
    let bin = work.path().join("client");
    let arch = std::env::consts::ARCH.replace("aarch64", "arm64");
    let built = Command::new("xcrun")
        .args([
            "swiftc",
            "-parse-as-library",
            "-D",
            "ALERTS",
            "-sdk",
            sdk.trim(),
        ])
        .args(["-target", &format!("{arch}-apple-ios17.0-macabi")])
        .arg("-Fsystem")
        .arg(ios.join("System/Library/Frameworks"))
        .arg("-L")
        .arg(ios.join("usr/lib"))
        .arg("../apple/phone/SaveConnection.swift")
        .args(sources)
        .arg("-o")
        .arg(&bin)
        .output()
        .unwrap();
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    bin
}

#[cfg(target_os = "macos")]
#[test]
fn a_phone_revision_waits_for_the_worker_after_the_frame_is_ready() {
    let work = tempfile::tempdir().unwrap();
    let bin = build_client(
        &work,
        &[
            "../apple/phone/PhoneRevisions.swift",
            "src/ops/dev/phone/PhoneRevisionsTest.swift",
        ],
    );
    assert!(Command::new(bin).status().unwrap().success());
}

/// The client of the phone host, linked for this Mac with the scene of `PhoneSavesTest.swift`.
#[cfg(target_os = "macos")]
#[test]
fn the_client_reconnects_and_waits_for_its_scene() {
    let work = tempfile::tempdir().unwrap();
    let bin = build_client(
        &work,
        &[
            "../apple/phone/SessionSaves.swift",
            "../apple/phone/PhoneSaves.swift",
            "src/ops/dev/phone/PhoneSavesTest.swift",
        ],
    );
    assert!(Command::new(&bin)
        .arg("--fragments")
        .status()
        .unwrap()
        .success());

    struct Client(std::process::Child);
    impl Drop for Client {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let mut pair = pair::Pair::bind(Ipv4Addr::LOCALHOST).unwrap();
    fs::write(
        work.path().join("ExactPhone.json"),
        pair.configuration().unwrap(),
    )
    .unwrap();
    let address = pair.listener.local_addr().unwrap();
    // The first attempts find no listener, as when the Mac sleeps.
    pair.listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let _client = Client(Command::new(&bin).spawn().unwrap());
    thread::sleep(Duration::from_secs(2));
    pair.listener = TcpListener::bind(address).unwrap();
    pair.listener.set_nonblocking(true).unwrap();

    let save = |plan: &str, sites: &[u8]| {
        let parts = [plan.as_bytes(), sites];
        let bytes = parts.map(|part| [&(part.len() as u32).to_be_bytes(), part].concat());
        pair.connect(10)?.publish(bytes.concat())
    };
    drop(pair.connect(30).unwrap());
    save("large", &vec![42; 5 * 1024 * 1024]).unwrap();
    save("no sites", b"").unwrap();
    save("dialog", b"sites").unwrap();
    // The scene goes away while this save waits for its presentation.
    thread::sleep(Duration::from_millis(700));
    let error = save("gone", b"sites").unwrap_err().to_string();
    assert!(error.contains("The scene closed."), "{error}");
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "needs Xcode and a booted, disposable EXACT_PHONE_SIMULATOR"]
fn phone_saves_on_the_standalone_host() {
    let sim = std::env::var("EXACT_PHONE_SIMULATOR").unwrap();
    let simctl = |args: &[&str]| {
        let output = Command::new("xcrun")
            .arg("simctl")
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    };
    let work = tempfile::tempdir().unwrap();
    let dir = work.path();
    let label = || {
        let file = dir.join("screen.png");
        simctl(&["io", &sim, "screenshot", file.to_str().unwrap()]);
        let data = fs::read(file).unwrap();
        let mut reader = png::Decoder::new(io::Cursor::new(data))
            .read_info()
            .unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        let frame = reader.next_frame(&mut pixels).unwrap();
        // Compare the text below the status bar independently of changes to the clock.
        let rows = frame.height as usize;
        exact_toolchain::digest(&pixels[rows / 16 * frame.line_size..rows / 4 * frame.line_size])
    };
    let app = dir.join("hello");
    fs::create_dir(&app).unwrap();
    fs::copy("../apps/hello/app.json", app.join("app.json")).unwrap();
    let source = fs::read_to_string("../apps/hello/app.contract").unwrap();
    let save = |label: &str| {
        fs::write(
            app.join("app.contract"),
            source.replace("Hello world", label),
        )
        .unwrap()
    };
    let hello = Path::new("../apps/hello").canonicalize().unwrap();
    let args = [
        "dev",
        "ios",
        "--phone",
        "--device",
        &sim,
        "--sign-identity",
        "cert",
        "--provisioning-profile",
        "profile",
    ]
    .map(String::from);
    let (_, mut request) = crate::parse::parse(&crate::grammar(), &args, &hello).unwrap();
    check(&request).unwrap();
    let build = |request: &Request| {
        Phone::build(request, SdkTarget::Simulator, Ipv4Addr::LOCALHOST).unwrap()
    };
    let pack = |phone: &Phone| match &phone.host {
        Host::Template(template, _) => template.pack.clone(),
        Host::Whole(_) => panic!("hello runs on the prebuilt phone host"),
    };
    let written = |phone: &Phone| {
        let manifest = pack(phone).join("apple/manifest.json");
        fs::metadata(manifest).unwrap().modified().unwrap()
    };
    let mut phone = build(&request);
    let built_at = written(&phone);
    // Edit a private copy so a run never writes into the checkout.
    request.cwd = app.clone();
    save("Hello rebuilt");
    let rebuilt = build(&request);
    assert_eq!(pack(&phone), pack(&rebuilt));
    assert_eq!(built_at, written(&rebuilt));
    assert_ne!(phone.pair.identity, rebuilt.pair.identity);
    assert_ne!(phone.pair.key, rebuilt.pair.key);
    let bundle = phone.bundle.to_str().unwrap().to_owned();
    let id = phone.identifier.clone();
    simctl(&["install", &sim, &bundle]);
    simctl(&["launch", &sim, &id]);
    drop(phone.pair.connect(30).unwrap());
    // While the Mac is idle, the phone drops a connection and others stay without an owner.
    let address = phone.pair.listener.local_addr().unwrap();
    let hello = [&phone.pair.identity[..], &[0; 32]].concat();
    let stale: Vec<_> = (0..4)
        .map(|_| {
            let mut stream = std::net::TcpStream::connect(address).unwrap();
            stream.write_all(&hello).unwrap();
            stream
        })
        .collect();
    thread::sleep(Duration::from_secs(2));
    simctl(&["terminate", &sim, &id]);
    let launch = simctl(&["launch", &sim, &id]);
    thread::sleep(Duration::from_secs(40));
    save("Hello again");
    let start = Instant::now();
    phone.save(&request, || false).unwrap();
    eprintln!("saved past stale connections in {:?}", start.elapsed());
    drop(stale);
    let pid = launch.trim().split_once(": ").unwrap().1.parse().unwrap();
    eprintln!("launched {launch}");
    let accept = |pair: &pair::Pair| {
        let until = Instant::now() + Duration::from_secs(30);
        loop {
            match pair.listener.accept() {
                Ok((stream, _)) => return pair.prove(stream),
                Err(_) if Instant::now() < until => thread::sleep(Duration::from_millis(50)),
                Err(error) => return Err(error.into()),
            }
        }
    };
    phone.pair.identity[0] ^= 1;
    let error = accept(&phone.pair).err().unwrap();
    assert!(error.to_string().contains("another launch"), "{error}");
    phone.pair.identity[0] ^= 1;
    phone.pair.key[0] ^= 1;
    let error = accept(&phone.pair).err().unwrap();
    assert!(
        error.to_string().contains("before proving its key"),
        "{error}"
    );
    phone.pair.key[0] ^= 1;
    drop(accept(&phone.pair).unwrap());
    let initial = label();
    save("Hello phone");
    phone.save(&request, || false).unwrap();
    thread::sleep(Duration::from_secs(40));
    phone.save(&request, || false).unwrap();
    assert!(super::super::pid_alive(pid));
    let displayed = label();
    assert_ne!(initial, displayed);
    fs::write(
        app.join("app.contract"),
        source.replace("    text", "    column:\n      text"),
    )
    .unwrap();
    let error = phone.save(&request, || false).unwrap_err().to_string();
    eprintln!("{error}");
    assert!(error.contains("rebuild"));
    assert!(super::super::pid_alive(pid));
    assert_eq!(label(), displayed);
    save("Still running");
    phone.save(&request, || false).unwrap();
    assert!(super::super::pid_alive(pid));
    assert_ne!(label(), displayed);
    eprintln!("applied both saves under PID {pid}");
}
