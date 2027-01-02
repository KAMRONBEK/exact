use super::*;

#[test]
fn seeded_mac_provider_emits_the_module_with_the_object_when_supported() {
    let flag = "-no-emit-module-separately-wmo";
    let flags = |sdk, help| development_flags(sdk, Path::new("cache"), help);
    assert_eq!(
        flags("macosx", "-no-emit-module-separately-wmo-other"),
        ["-Onone"]
    );
    assert_eq!(flags("iphonesimulator", flag), ["-Osize"]);
    assert_eq!(flags("macosx", flag), ["-Onone", flag]);
}

#[cfg(unix)]
#[test]
fn private_imports_keep_the_simulator_graph_in_the_product() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("modules/apple");
    let out = temp.path().join("product");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir(&out).unwrap();
    fs::write(out.join("Scene.h"), "#pragma once").unwrap();
    let provider = root.join("Provider.swift");
    fs::write(&provider, "struct Example {}").unwrap();
    let packages = Packages {
        legacy: vec![provider.clone()],
        legacy_root: Some(root.clone()),
        ..Default::default()
    };
    let jobs = || packages.simulator_jobs(&out, "dev.exact.fixture").unwrap();
    assert!(jobs().is_some());
    for private in ["SDK", "Frameworks"] {
        let path = root.join(private);
        fs::create_dir(&path).unwrap();
        assert!(jobs().is_none());
        fs::remove_dir(path).unwrap();
    }
    for capture in ["#filePath", "#file", "#sourceLocation()"] {
        fs::write(&provider, capture).unwrap();
        assert!(jobs().is_none());
    }
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "builds and links SwiftPM providers against the Mac and iOS SDKs"]
fn seeded_provider_imports_transitive_system_headers() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path();
    let package = app.join("apple/SDK/Lexicon");
    let write = |path: &str, text: &str| {
        let path = package.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    let lexicon = r#"// swift-tools-version: 6.0
import PackageDescription
let package = Package(name: "Lexicon",
  platforms: [.macOS(.v13), .iOS(.v16)],
  products: [.library(name: "Lexicon", targets: ["Lexicon"])],
  dependencies: [.package(path: "Words")],
  targets: [.target(name: "Lexicon", dependencies: ["Words"])])
"#;
    write("Package.swift", lexicon);
    write(
        "Words/Package.swift",
        r#"// swift-tools-version: 6.0
import PackageDescription
let package = Package(name: "Words",
  platforms: [.macOS(.v12), .iOS(.v15)],
  products: [.library(name: "Words", targets: ["Words"])],
  targets: [
    .systemLibrary(name: "CSQL"),
    .target(name: "MacHeaders"), .target(name: "PhoneHeaders"),
    .target(name: "Words", dependencies: [
      "CSQL",
      .target(name: "MacHeaders", condition: .when(platforms: [.macOS])),
      .target(name: "PhoneHeaders", condition: .when(platforms: [.iOS]))
    ], linkerSettings: [.linkedLibrary("sqlite3")])
  ])
"#,
    );
    for name in ["MacHeaders", "PhoneHeaders"] {
        write(
            &format!("Words/Sources/{name}/include/word.h"),
            "typedef int WordID;",
        );
        write(&format!("Words/Sources/{name}/word.c"), "#include <word.h>");
    }
    write(
        "Words/Sources/CSQL/module.modulemap",
        r#"module CSQL [system] { header "shim.h" export * }"#,
    );
    let header = |field: &str| {
        let shim = format!(
            "#include <word.h>
typedef struct {{ WordID {field}; }} Row;
int sqlite3_libversion_number(void);
"
        );
        write("Words/Sources/CSQL/shim.h", &shim);
    };
    write(
        "Words/Sources/Words/Words.swift",
        "import CSQL
public typealias Word = Row
@available(macOS, introduced: 12, obsoleted: 13)
@available(iOS, introduced: 15, obsoleted: 16)
private func legacyVersion() -> Int32 { sqlite3_libversion_number() }
public func version() -> Int32 { legacyVersion() }",
    );
    write(
        "Sources/Lexicon/Lexicon.swift",
        "import Words
@available(macOS 14, iOS 26, *)
public func lookup() -> Word { Word() }
@available(macOS, introduced: 13, obsoleted: 14)
@available(iOS, introduced: 16, obsoleted: 17)
private func packageVersion() -> Int32 { version() }
public func number() -> Int32 { packageVersion() }",
    );
    let source = app.join("Provider.swift");
    fs::write(
        &source,
        "import Lexicon\npublic func readWord() -> Int32 { lookup().spelling + number() }",
    )
    .unwrap();
    let main = app.join("main.swift");
    fs::write(&main, "import LocalWords\nprecondition(readWord() > 0)").unwrap();
    let mut packages = Packages {
        providers: vec![Provider {
            directory: app.to_owned(),
            module: "LocalWords".into(),
            sources: vec![source],
            library: None,
            bindings: String::new(),
            package: "local/cache".into(),
        }],
        lock: app.join("Package.resolved"),
        ..Default::default()
    };

    for (sdk_name, triple, excluded) in [
        ("macosx", "arm64-apple-macos14.0", "PhoneHeaders"),
        (
            "iphonesimulator",
            "arm64-apple-ios26.0-simulator",
            "MacHeaders",
        ),
        ("iphoneos", "arm64-apple-ios26.0", "MacHeaders"),
    ] {
        let out = app.join(sdk_name);
        let sdk = crate::run("xcrun", &strings(&["--sdk", sdk_name, "--show-sdk-path"])).unwrap();
        let ctx = Build {
            out: &out,
            resources: &out,
            cache: app,
            sdk: &sdk,
            sdk_name,
            triple,
            has_exact_modules: false,
        };
        fs::create_dir(&out).unwrap();
        let platform = if sdk_name == "macosx" {
            Target::Macos
        } else {
            Target::Ios
        };
        packages.graph = Default::default();
        packages.graph.select(&app.join(platform.as_str())).unwrap();
        header("spelling");
        if sdk_name == "macosx" {
            write("Package.swift", &lexicon.replace(".v13", ".v15"));
            let err = packages.attach(&ctx, &mut vec![]).unwrap_err();
            assert!(
                err.split("error:").skip(1).any(|message| {
                    message.contains("Lexicon")
                        && message.contains("15.0")
                        && message.contains("14.0")
                }),
                "{err}"
            );
            write("Package.swift", lexicon);
        }
        let mut sources = vec![];
        packages.prepare_editor(app, platform).unwrap();
        let links = packages.attach(&ctx, &mut sources).unwrap();
        let entries = editor_commands(
            &app.join(".exact/build")
                .join(platform.as_str())
                .join("work"),
        );
        let command = &entries[0];
        assert_eq!(
            command["file"],
            serde_json::json!(app.join("Provider.swift").canonicalize().unwrap())
        );
        let args: Vec<String> = serde_json::from_value(command["arguments"].clone()).unwrap();
        assert!(args.windows(2).any(|pair| pair == ["-target", triple]));
        assert!(args.windows(2).any(|pair| pair == ["-sdk", &sdk]));
        typecheck_editor(command, &args);
        assert!(!links.iter().any(|s| s.contains(excluded)), "{links:?}");
        let exe = out.join("Read");
        let driver = strings(&["swiftc", "-sdk", &sdk, "-target", triple]);
        let mut args = driver.clone();
        args.extend(strings(&[
            "-I",
            out.to_str().unwrap(),
            "-swift-version",
            "5",
        ]));
        sources.push(main.clone());
        args.extend(sources.iter().map(|p| p.display().to_string()));
        if sdk_name == "macosx" {
            args.extend(strings(&[
                "-Osize",
                "-whole-module-optimization",
                "-emit-object",
            ]));
            let object =
                swift_link::compile_macos_release(&packages, false, true, &out, args, &links)
                    .unwrap();
            args = driver;
            args.extend(object);
        }
        args.extend(links);
        args.extend(strings(&["-o", exe.to_str().unwrap()]));
        crate::run_swift(&args, app).unwrap();
        if sdk_name == "macosx" {
            crate::run(exe.to_str().unwrap(), &[]).unwrap();
        }
        let develop = || packages.attach_development(&ctx, &mut vec![]);
        develop().unwrap();
        assert!(out.join("ExactRegistration.swiftinterface").is_file());
        header("readings");
        let err = develop().unwrap_err();
        assert!(err.contains("no member 'spelling'"), "{err}");
    }
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "compiles Swift providers with the Mac SDK"]
fn editor_refresh_survives_a_broken_first_provider_and_deselection() {
    let temp = tempfile::tempdir_in(".").unwrap();
    let app = temp.path();
    let out = app.join("compiler work");
    fs::create_dir(&out).unwrap();
    let sdk = crate::run("xcrun", &strings(&["--sdk", "macosx", "--show-sdk-path"])).unwrap();
    let ctx = Build {
        out: &out,
        resources: &out,
        cache: app,
        sdk: &sdk,
        sdk_name: "macosx",
        triple: "arm64-apple-macos14.0",
        has_exact_modules: false,
    };
    let stock = root().join("apps/stocktake/modules/stock");
    let schema = fs::read_to_string(stock.join("module.contract")).unwrap();
    let module = app.join("modules/stock");
    fs::create_dir_all(&module).unwrap();
    fs::write(app.join("app.json"), r#"{"packages":["local/stock"]}"#).unwrap();
    let bindings = |text: &str| {
        fs::write(module.join("module.contract"), text).unwrap();
        let schema = local::interface(app, "local/stock").unwrap();
        codegen::generate_swift6(&schema, "core", "ExactModules")
            .unwrap()
            .content
    };
    let alias = app.join("shared");
    std::os::unix::fs::symlink(&module, &alias).unwrap();
    let source = alias.join("Stock.swift");
    let swift = fs::read_to_string(stock.join("apple/Stock.swift")).unwrap();
    fs::write(
        &source,
        format!("{swift}\nextension StockModule {{ var db: OpaquePointer? {{ context.previewDatabase }} }}\n"),
    )
    .unwrap();
    let mut packages = Packages::default();
    packages.providers.push(Provider {
        directory: module.clone(),
        module: "LocalStock".into(),
        sources: vec![source],
        library: None,
        bindings: bindings(&schema),
        package: "local/stock".into(),
    });
    packages.providers.push(Provider {
        directory: app.to_owned(),
        module: "LocalWords".into(),
        sources: vec![],
        library: None,
        bindings: "struct Words {}".into(),
        package: "local/words".into(),
    });
    let work = app.join(".exact/build/macos/work");
    let build = |packages: &mut Packages| {
        let relative = Path::new(app.file_name().unwrap());
        packages.prepare_editor(relative, Target::Macos)?;
        packages.attach(&ctx, &mut vec![])
    };
    packages
        .attach_swift(&ctx, &mut vec![], None, true)
        .unwrap();
    assert!(!out.join("ExactEditor").exists());
    assert!(!work.exists());
    let link = work.join("ExactEditor/ExactModules/ExactModules.swiftmodule");
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink("wrong", &link).unwrap();
    build(&mut packages).unwrap();
    let entries = editor_commands(&work);
    assert_eq!(entries.len(), 2);
    assert!(link.is_file());
    assert_eq!(
        entries[0]["file"],
        serde_json::json!(module.join("Stock.swift").canonicalize().unwrap())
    );
    let words = app.join("Words.swift");
    fs::write(&words, "struct Words {}").unwrap();
    packages.providers[1].sources.push(words);
    packages.providers[0].bindings = bindings(&schema.replace("change", "delta"));
    packages.providers[1].bindings = "struct UpdatedWords {}".into();
    let error = build(&mut packages).unwrap_err();
    assert!(error.contains("no member 'change'"), "{error}");
    assert!(
        fs::read_to_string(work.join("ExactEditor/LocalWordsBindings.swift"))
            .unwrap()
            .contains("UpdatedWords")
    );
    packages.providers[0].bindings = bindings(&schema);
    assert_eq!(editor_commands(&work).len(), 4);
    for removed in [1, 0] {
        build(&mut packages).unwrap();
        let provider = packages.providers.remove(removed);
        build(&mut packages).unwrap();
        let entries = editor_commands(&work);
        assert_eq!(entries.len(), 2);
        let name = &provider.module;
        assert!(out.join(format!("lib{name}.a")).is_file());
        assert!(out.join(format!("{name}.swiftmodule")).is_file());
        let source = &packages.providers[0].sources[0];
        let previous = fs::read_to_string(source).unwrap();
        fs::write(
            source,
            format!("{previous}\n#if canImport({name})\n#error(\"stale import\")\n#endif\n"),
        )
        .unwrap();
        let args: Vec<String> = serde_json::from_value(entries[0]["arguments"].clone()).unwrap();
        for pair in args.windows(2) {
            if matches!(pair[0].as_str(), "-I" | "-F") {
                assert!(Path::new(&pair[1]).is_absolute(), "{pair:?}");
            }
        }
        let check = |extra: &[&str]| {
            std::process::Command::new(&args[0])
                .args(&args[1..])
                .args(extra)
                .arg("-typecheck")
                .output()
                .unwrap()
        };
        let seeded = check(&["-I", out.to_str().unwrap()]);
        assert!(String::from_utf8_lossy(&seeded.stderr).contains("error: stale import"));
        let clean = check(&[]);
        assert!(
            clean.status.success(),
            "{}",
            String::from_utf8_lossy(&clean.stderr)
        );
        fs::rename(&out, app.join("evicted")).unwrap();
        let clean = check(&[]);
        assert!(
            clean.status.success(),
            "{}",
            String::from_utf8_lossy(&clean.stderr)
        );
        fs::rename(app.join("evicted"), &out).unwrap();
        fs::write(source, previous).unwrap();
        packages.providers.insert(removed, provider);
    }
    fs::remove_file(&link).unwrap();
    fs::write(&link, "keep").unwrap();
    let error = build(&mut packages).unwrap_err();
    let path = link.canonicalize().unwrap();
    assert!(error.contains(path.to_str().unwrap()), "{error}");
    assert_eq!(fs::read_to_string(link).unwrap(), "keep");
    build(&mut Packages::default()).unwrap();
    assert!(editor_commands(&work).is_empty());
}

#[cfg(target_os = "macos")]
fn editor_commands(out: &Path) -> Vec<serde_json::Value> {
    let path = out.join("ExactEditor/compile_commands.json");
    serde_json::from_slice(&fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())))
        .unwrap()
}

#[cfg(target_os = "macos")]
fn typecheck_editor(command: &serde_json::Value, args: &[String]) {
    let output = std::process::Command::new(&args[0])
        .current_dir(command["directory"].as_str().unwrap())
        .args(&args[1..])
        .arg("-typecheck")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "builds a SwiftPM host macro for Mac and iOS providers"]
fn shared_provider_expands_a_package_macro() {
    let temp = tempfile::tempdir_in(".").unwrap();
    let app = temp.path();
    let package = app.join("apple/SDK/Lexicon");
    let plugin = package.join("Sources/WordMacro/main.swift");
    fs::create_dir_all(plugin.parent().unwrap()).unwrap();
    fs::create_dir_all(package.join("Sources/Lexicon")).unwrap();
    fs::write(
        package.join("Package.swift"),
        r#"// swift-tools-version: 6.0
import PackageDescription
import CompilerPluginSupport
let package = Package(name: "Lexicon",
  platforms: [.macOS(.v14), .iOS(.v16)],
  products: [.library(name: "Lexicon", targets: ["Lexicon"])],
  targets: [.macro(name: "WordMacro"), .target(name: "Lexicon", dependencies: ["WordMacro"])])
"#,
    )
    .unwrap();
    fs::write(
        package.join("Sources/Lexicon/Word.swift"),
        r#"@freestanding(expression)
public macro word() -> Int = #externalMacro(module: "WordMacro", type: "Word")
"#,
    )
    .unwrap();
    // Speak Swift's length-prefixed plugin protocol so the fixture needs no network checkout.
    let implementation = include_str!("../../../tests/native_views/WordMacro.swift");
    let source = app.join("apple/Words.swift");
    fs::write(
        &source,
        "import Lexicon\npublic func query() -> Int { #word() }",
    )
    .unwrap();
    for (sdk_name, triple, folder) in [
        ("macosx", "arm64-apple-macos14.0", "macos"),
        ("iphonesimulator", "arm64-apple-ios26.0-simulator", "ios"),
    ] {
        let out = app.join(folder);
        let bundle = out.join("Words.app");
        fs::create_dir_all(&bundle).unwrap();
        let sdk = crate::run("xcrun", &strings(&["--sdk", sdk_name, "--show-sdk-path"])).unwrap();
        let ctx = Build {
            out: &out,
            resources: &bundle,
            cache: app,
            sdk: &sdk,
            sdk_name,
            triple,
            has_exact_modules: false,
        };
        let make_packages = || {
            let mut packages = Packages {
                providers: vec![Provider {
                    directory: app.join(folder),
                    module: "LocalWords".into(),
                    sources: vec![source.clone()],
                    library: None,
                    bindings: String::new(),
                    package: "local/words".into(),
                }],
                lock: app.join("Package.resolved"),
                ..Default::default()
            };
            packages.graph.select(&app.join(folder)).unwrap();
            packages
        };
        let mut packages = make_packages();
        let platform = if folder == "ios" {
            Target::Ios
        } else {
            Target::Macos
        };
        packages
            .prepare_editor(Path::new(app.file_name().unwrap()), platform)
            .unwrap();
        fs::write(&plugin, implementation).unwrap();
        let key = || {
            let work = tempfile::tempdir().unwrap();
            make_packages()
                .link_inputs(app, work.path(), "iphonesimulator")
                .unwrap()
                .unwrap()
        };
        let before = (folder == "ios").then(key);
        let mut sources = vec![];
        let links = packages.attach(&ctx, &mut sources).unwrap();
        assert!(!links.iter().any(|a| a.contains("WordMacro")));
        let entries = editor_commands(&app.join(".exact/build").join(folder).join("work"));
        let command = &entries[0];
        let args: Vec<String> = serde_json::from_value(command["arguments"].clone()).unwrap();
        typecheck_editor(command, &args);
        if folder == "ios" {
            let widget = out.join("Widget");
            let extension = widget.join("Words.appex");
            fs::create_dir_all(&extension).unwrap();
            let build = Build {
                out: &widget,
                resources: &extension,
                ..ctx
            };
            let mut args = strings(&[
                "swiftc",
                "-application-extension",
                "-sdk",
                &sdk,
                "-target",
                triple,
            ]);
            packages
                .attach_widget_product("Lexicon", &build, &mut args)
                .unwrap();
            let main = widget.join("main.swift");
            fs::write(&main, "import Lexicon\nprecondition(#word() == 42)").unwrap();
            let executable = extension.join("Words");
            args.extend(strings(&[
                main.to_str().unwrap(),
                "-o",
                executable.to_str().unwrap(),
            ]));
            crate::run_swift(&args, app).unwrap();
            assert!(executable.is_file());
            assert_eq!(fs::read_dir(extension).unwrap().count(), 1);
        }
        let main = app.join("main.swift");
        fs::write(&main, "import LocalWords\nprecondition(query() == 42)").unwrap();
        sources.push(main);
        let exe = bundle.join("Words");
        let mut args = strings(&[
            "swiftc",
            "-sdk",
            &sdk,
            "-target",
            triple,
            "-I",
            out.to_str().unwrap(),
            "-o",
            exe.to_str().unwrap(),
        ]);
        args.extend(sources.iter().map(|p| p.display().to_string()));
        args.extend(links);
        crate::run_swift(&args, app).unwrap();
        assert!(exe.is_file());
        assert_eq!(fs::read_dir(&bundle).unwrap().count(), 1);
        if folder == "macos" {
            crate::run(exe.to_str().unwrap(), &[]).unwrap();
        }
        packages.attach_development(&ctx, &mut vec![]).unwrap();
        fs::write(&plugin, implementation.replace("42", "missingWord")).unwrap();
        if let Some(before) = before {
            assert_ne!(before, key());
        }
        let err = packages.attach_development(&ctx, &mut vec![]).unwrap_err();
        assert!(err.contains("missingWord"), "{err}");
    }
}
