use super::*;
use exact_apple_tool::{ledger, ratchets};

fn check_image_symbols(name: &str, module: &str, map: &[u8], selected: bool) -> Result<()> {
    let symbols = ledger::live_symbols(map)?;
    let mut failures = Vec::new();
    for (entry, expected) in [
        ("_exact_clock_shown_image_result", selected),
        ("_exact_clock_shown_native", false),
    ] {
        if symbols.contains(&entry.as_bytes()) != expected {
            failures.push(format!("{name}: {entry} expected live={expected}"));
        }
    }
    let view_swift = format!("_$s{}{module}14SceneImageViewC", module.len()).into_bytes();
    let view_objc = format!("_TtC{}{module}14SceneImageView", module.len()).into_bytes();
    let loader_swift = format!("_$s{}{module}11ImageLoaderC", module.len()).into_bytes();
    let loader_objc = format!("_TtC{}{module}11ImageLoader", module.len()).into_bytes();
    for (root, swift, objc) in [
        (
            "SceneImageView",
            view_swift.as_slice(),
            view_objc.as_slice(),
        ),
        (
            "ImageLoader",
            loader_swift.as_slice(),
            loader_objc.as_slice(),
        ),
    ] {
        let present = symbols.iter().any(|symbol| {
            symbol.starts_with(swift)
                || symbol
                    .strip_prefix(b"l")
                    .is_some_and(|local| local.starts_with(swift))
                || [
                    b"_OBJC_CLASS_$_".as_slice(),
                    b"_OBJC_METACLASS_$_",
                    b"__METACLASS_DATA_",
                    b"__IVARS_",
                    b"__DATA_",
                ]
                .iter()
                .any(|prefix| symbol.strip_prefix(*prefix) == Some(objc))
        });
        if present != selected {
            failures.push(format!("{name}: {root} expected live={selected}"));
        }
    }
    if symbols.iter().any(|symbol| {
        symbol
            .strip_prefix(view_swift.as_slice())
            .is_some_and(|member| member.starts_with(b"5point6inside4with"))
    }) {
        failures.push(format!("{name}: linked the image-in-control hit override"));
    }
    for root in [
        "enable_accounts",
        "refresh_queries",
        "finds_tab",
        "enter_component",
        "PositionedBox",
        "NativeViewData",
        "apply_text_transform",
        "retained_host_styles",
        "check_sheet",
        "Dialogs5apply",
        "refresh_input_frames",
        "10WireCursor",
    ] {
        if symbols.iter().any(|s| {
            s.starts_with(b"__R") && s.windows(root.len()).any(|part| part == root.as_bytes())
        }) {
            failures.push(format!("{name} linked unused Rust code for {root}"));
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("\n").into())
    }
}

#[test]
#[ignore = "links the image product and its data-only control and reads every ledger group"]
fn feature_bytes_follow_the_image_plan() -> Result<()> {
    let source = root().join("target/image-size-source");
    fs::create_dir_all(&source).unwrap();
    fs::copy(
        root().join("apps/apple-images/app.json"),
        source.join("app.json"),
    )
    .unwrap();
    let authored = fs::read_to_string(root().join("apps/apple-images/app.contract")).unwrap();
    let mut replaced = 0;
    let mut control = String::new();
    let indent = |line: &str| line.len() - line.trim_start().len();
    let mut lines = authored.lines().peekable();
    while let Some(line) = lines.next() {
        if line.trim_start().starts_with("image ") {
            // An element's attributes can go on below it, one level deeper.
            let mut element = line.to_string();
            while let Some(next) = lines.next_if(|next| indent(next) > indent(line)) {
                element += next;
            }
            let size = |name: &str| {
                let mut words = element.split_whitespace();
                words
                    .find_map(|word| word.strip_prefix(name))
                    .unwrap_or("40")
            };
            let (width, height) = (size("width="), size("height="));
            replaced += 1;
            control += &line[..indent(line)];
            control += &format!("view width={width} height={height}\n");
        } else {
            control += line;
            control.push('\n');
        }
    }
    assert!(replaced >= 5, "the control must remove every image kind");
    fs::write(source.join("app.contract"), control).unwrap();
    let mut errors = vec![];
    let mut products = std::collections::BTreeMap::new();
    for (name, path) in [
        ("images-control", source.join("app.contract")),
        ("images", root().join("apps/apple-images/app.contract")),
    ] {
        match build::build_app_core_from(
            Options {
                simulator: false,
                development: false,
                reference: false,
            },
            "apple-images",
            &path,
        ) {
            Ok(product) => {
                let result = ledger::product_link_map(&product).and_then(|map| {
                    check_image_symbols(
                        name,
                        exact_apple_stamp::plist::APP_MODULE,
                        &map,
                        name == "images",
                    )
                });
                // UIKit accepts hover records. Only other presenters need this refusal.
                let hover = b"handlers.hover-event";
                let executable = fs::read(&product.executable).unwrap();
                if executable.windows(hover.len()).any(|s| s == hover) {
                    errors.push(format!("{name} linked another host's hover check"));
                }
                for result in [result, ratchets::check_product(name, &product)] {
                    if let Err(error) = result {
                        errors.push(error.to_string());
                    }
                }
                products.insert(name, product);
            }
            Err(e) => errors.push(format!("{name}: {e}")),
        }
    }
    let out = root().join("target/image-size");
    fs::create_dir_all(&out).unwrap();
    fs::write(
        out.join("products.json"),
        serde_json::to_vec_pretty(&products).unwrap(),
    )
    .unwrap();
    if let (Some(control), Some(product)) = (products.get("images-control"), products.get("images"))
    {
        let groups: std::collections::BTreeSet<_> =
            control.ledger.keys().chain(product.ledger.keys()).collect();
        let deltas: std::collections::BTreeMap<_, _> = groups
            .into_iter()
            .map(|g| {
                (
                    g,
                    i128::from(*product.ledger.get(g).unwrap_or(&0))
                        - i128::from(*control.ledger.get(g).unwrap_or(&0)),
                )
            })
            .collect();
        fs::write(
            out.join("feature.json"),
            serde_json::to_vec_pretty(&deltas).unwrap(),
        )
        .unwrap();
        eprintln!(
            "image feature: executable {:+} bytes; bundle {:+} bytes; control {}, product {}",
            i128::from(product.executable_bytes) - i128::from(control.executable_bytes),
            i128::from(product.bundle_bytes) - i128::from(control.bundle_bytes),
            control.executable_bytes,
            product.executable_bytes
        );
    }
    assert!(errors.is_empty(), "{}", errors.join("\n"));
    Ok(())
}

#[test]
fn image_literals_cannot_supply_or_link_a_class() {
    let map = b"# Symbols:\n0x0\t0x4\t[ 1] _main\n0x4\t0x20\t[ 1] literal string: SceneImageView and ImageLoader\n0x24\t0x40\t[ 1] literal string: _$s10ExactHello14SceneImageViewC5point6inside4with\n";
    let control = check_image_symbols("images-control", "ExactHello", map, false);
    let selected = check_image_symbols("images", "ExactHello", map, true);
    assert!(control.is_ok(), "data-only image control: {control:?}");
    let error = selected.unwrap_err().to_string();
    for root in ["SceneImageView", "ImageLoader"] {
        assert!(
            error.contains(&format!("{root} expected live=true")),
            "{error}"
        );
    }
}

#[test]
fn unused_image_symbols_are_refused_in_the_live_map() {
    let map = "# Symbols:\n0x0\t0x4\t[ 1] _main\n";
    let roots = "0x4\t0x4\t[ 1] _OBJC_CLASS_$__TtC10ExactHello14SceneImageView\n0x8\t0x4\t[ 1] _$s10ExactHello11ImageLoaderCMa\n0xc\t0x4\t[ 1] _exact_clock_shown_image_result\n";
    check_image_symbols(
        "images-control",
        "ExactHello",
        format!("{map}# Dead Stripped Symbols:\n{roots}").as_bytes(),
        false,
    )
    .unwrap();
    let live = format!("{map}0x4\t0x4\t[ 1] __RNvNtC1x11check_sheet\n");
    let error =
        check_image_symbols("images-control", "ExactHello", live.as_bytes(), false).unwrap_err();
    assert!(error.to_string().contains("check_sheet"));
    let selected = format!("{map}{roots}");
    check_image_symbols("images", "ExactHello", selected.as_bytes(), true).unwrap();
    for root in [
        "_exact_clock_shown_native",
        "__Renable_accounts",
        "__Rrefresh_queries",
        "__RNativeViewData",
        "__Rapply_text_transform",
    ] {
        let live = format!("{selected}0x10\t0x4\t[ 1] {root}\n");
        assert!(check_image_symbols("images", "ExactHello", live.as_bytes(), true).is_err());
    }
    let error = check_image_symbols("images-control", "ExactHello", selected.as_bytes(), false)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("SceneImageView expected live=false"),
        "{error}"
    );
    assert!(error.contains("ImageLoader expected live=false"), "{error}");
}

#[test]
#[ignore = "links both release image publishers against the device catalogues"]
fn image_lists_link_placement_answers_to_their_publisher() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("app.contract");
    fs::write(
        &source,
        include_str!("../../../images/tests/scroll/placement.contract")
            .replace("list virtualized", "list id=\"feed\" virtualized")
            .replace(
                "count = count + 2",
                "count = count + 2\n    scrollIntoView(\"feed\", 18, block=\"start\")",
            ),
    )
    .unwrap();
    fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"id":"com.example.feed","name":"Feed"}}"#,
    )
    .unwrap();
    let options = Options {
        simulator: false,
        development: false,
        reference: false,
    };
    for companion in [true, false] {
        let product = if companion {
            build::build_app_from(options, "image-placement", &source)?
        } else {
            build::build_app_core_from(options, "image-placement", &source)?
        };
        let map = ledger::product_link_map(&product)?;
        let symbols = ledger::live_symbols(&map)?;
        let linked = |name: &str| symbols.contains(&name.as_bytes());
        assert!(linked("_exact_clock_shown_place_lists"));
        assert_eq!(linked("_exact_images_clock_shown_placed"), companion);
        assert_eq!(linked("_exact_clock_shown_placed"), !companion);
        assert_eq!(linked("_exact_images_snapshot_row"), companion);
        assert!(linked("_exact_clock_shown_take_host_commands"));
        assert_eq!(
            linked("_exact_images_clock_shown_acknowledge_host_commands"),
            companion
        );
        assert_eq!(
            linked("_exact_clock_shown_acknowledge_host_commands"),
            !companion
        );
    }
    Ok(())
}

#[test]
#[ignore = "compares stripped device Core Hello with its parent revision"]
fn stripped_hello_adds_zero_placement_bytes() -> Result<()> {
    let baseline: u64 = std::env::var("EXACT_PLACEMENT_HELLO_BASELINE")
        .expect("supply the parent's device Core Hello executable_bytes")
        .parse()
        .unwrap();
    let hello = build::build_core(Options {
        simulator: false,
        development: false,
        reference: false,
    })?;
    let map = ledger::product_link_map(&hello)?;
    check_image_symbols("hello", "Hello", &map, false)?;
    for symbol in ledger::live_symbols(&map)? {
        let name = String::from_utf8_lossy(symbol);
        for root in [
            "ListPlacement",
            "ScrollPlacement",
            "exact_list_index",
            "exact_scroll_placement",
            "placement_observation",
            "_place_lists",
            "_shown_placed",
            "_exact_images_",
        ] {
            assert!(!name.contains(root), "Hello linked {name}");
        }
    }
    assert_eq!(
        hello.executable_bytes, baseline,
        "stripped device Hello changed"
    );
    Ok(())
}
