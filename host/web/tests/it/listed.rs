//! Listed input-origin boot refusal on the web host (LLP 1133.002 D14).

use super::TestDir;
use exact_web::{Host, HostError};

#[test]
fn listed_input_is_refused_at_wasm_boot_while_scalar_input_boots() {
    exact_web::link(exact_web::Linked::CORE);
    let dir = TestDir::new("exact-web-boot-listed");
    let pkg = dir.join("node_modules/@scratch/listed");
    std::fs::create_dir_all(&pkg).unwrap();
    std::fs::write(
        pkg.join("package.json"),
        r#"{"name":"@scratch/listed","version":"1.0.0","exports":{".":"./exact.json"}}"#,
    )
    .unwrap();
    let src = dir.join("app.contract");
    std::fs::write(
        &src,
        "use peek from \"@scratch/listed\"\ncomponent A\n  resource r = peek() as shape string\n  view\n    text r\n",
    )
    .unwrap();
    std::fs::write(
        pkg.join("exact.json"),
        r#"{"kind":"interface","name":"@scratch/listed","names":[{"source":"peek","answers":"string","origin":{"input":["window"]}}]}"#,
    )
    .unwrap();
    let listed = contract::compile_path(&src).unwrap().encode();
    let refused = Host::boot(&listed, (), Default::default(), "/").map(|_| ());
    assert!(
        matches!(
            &refused,
            Err(HostError::Runner(exact_runner::RunnerError::InvalidModuleSettings { module, reason }))
                if module == "@scratch/listed.peek" && reason.contains("[web-listed-input]")
        ),
        "{refused:?}"
    );
    std::fs::write(
        pkg.join("exact.json"),
        r#"{"kind":"interface","name":"@scratch/listed","names":[{"source":"peek","answers":"string","origin":"input"}]}"#,
    )
    .unwrap();
    let scalar = contract::compile_path(&src).unwrap().encode();
    assert!(Host::boot(&scalar, (), Default::default(), "/").is_ok());
}

#[test]
fn resident_refusal_preserves_active_scrub_preview_for_restore() {
    let dir = TestDir::new("exact-web-dev-listed-scrub");
    let pkg = dir.join("node_modules/@scratch/listed");
    std::fs::create_dir_all(&pkg).unwrap();
    std::fs::write(
        pkg.join("package.json"),
        r#"{"name":"@scratch/listed","version":"1.0.0","exports":{".":"./exact.json"}}"#,
    )
    .unwrap();
    let decl = pkg.join("exact.json");
    let write_stamped = |path: &std::path::Path, text: &str, secs: u64| {
        std::fs::write(path, text).unwrap();
        let at = std::time::SystemTime::now() + std::time::Duration::from_secs(secs);
        std::fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(at)
            .unwrap();
    };
    std::fs::write(
        &decl,
        r#"{"kind":"interface","name":"@scratch/listed","names":[{"source":"peek","answers":"string","origin":"input"}]}"#,
    )
    .unwrap();
    let forma = "forma t\n\ntheme\n  ink = #111111\n  page = #ffffff\n";
    std::fs::write(dir.join("app.forma"), forma).unwrap();
    let src = dir.join("app.contract");
    let out = dir.join("app.plan");
    std::fs::write(
        &src,
        "use peek from \"@scratch/listed\"\ncomponent App\n  resource r = peek() as shape string\n  view\n    column background-color=\"page\"\n      text r color=\"ink\"\n",
    )
    .unwrap();

    let mut session = exact_web::dev::Session::new(&src, &out);
    session.poll::<()>().expect("initial build").unwrap();
    let good_plan = std::fs::read(&out).unwrap();

    // Preview #222222 over committed #111111, then edit package origin to listed.
    let (preview, _) = session
        .scrub::<()>(forma.replace("#111111", "#222222"))
        .unwrap();
    assert_eq!(preview.unwrap().tokens[0].value, "#222222ff");
    write_stamped(
        &decl,
        r#"{"kind":"interface","name":"@scratch/listed","names":[{"source":"peek","answers":"string","origin":{"input":["window"]}}]}"#,
        2,
    );
    let err = session
        .poll::<()>()
        .expect("package edit triggers rebuild")
        .unwrap_err();
    assert!(err.contains("web-listed-input"), "{err}");
    assert_eq!(std::fs::read(&out).unwrap(), good_plan);

    // Restore must still emit a batch returning from #222222 to committed #111111.
    let (back, committed) = session
        .restore()
        .expect("active scrub preview must survive refused build");
    let back = back.expect("restore batch must return to #111111");
    assert_eq!(back.tokens[0].value, "#111111ff");
    assert_eq!(back.design, committed.design);

    // A released scrub whose subsequent build is refused must also preserve preview state for restore.
    write_stamped(
        &decl,
        r#"{"kind":"interface","name":"@scratch/listed","names":[{"source":"peek","answers":"string","origin":"input"}]}"#,
        3,
    );
    let (preview2, _) = session
        .scrub::<()>(forma.replace("#111111", "#333333"))
        .unwrap();
    assert_eq!(preview2.unwrap().tokens[0].value, "#333333ff");
    session.release();
    write_stamped(
        &decl,
        r#"{"kind":"interface","name":"@scratch/listed","names":[{"source":"peek","answers":"string","origin":{"input":["window","shortcut"]}}]}"#,
        4,
    );
    let err2 = session
        .poll::<()>()
        .expect("second listed edit triggers rebuild")
        .unwrap_err();
    assert!(err2.contains("web-listed-input"), "{err2}");
    let (back2, _) = session
        .restore()
        .expect("released scrub must survive refused build");
    assert_eq!(
        back2.expect("restore to #111111").tokens[0].value,
        "#111111ff"
    );
}
