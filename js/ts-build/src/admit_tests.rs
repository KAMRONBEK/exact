#[test]
fn seeded_intl_static_global_member_is_a_reference() {
    assert!(
        super::Bundle::new("globalThis.Intl.DateTimeFormat().format(1)")
            .intl()
            .0
    );
    assert!(!super::Bundle::new("const obj = {}; obj.Intl;").intl().0);
}

#[test]
fn browser_map_rebases_utf16_columns_after_edits() {
    let mut writer = crate::MapWriter::default();
    writer.copy("\u{feff}a𐐀");
    writer.remove(":b\r\n ");
    writer.copy("c");
    writer.remove("!");
    writer.insert("xyz");
    writer.copy("d\u{2028}e\u{2029}f");
    let map = writer.finish("nested/app.ts");
    let mut offsets = [0; 5];
    let mut read = |line: &str| {
        offsets[0] = 0;
        line.split(',')
            .map(|segment| {
                let n = super::decode_segment(segment, &mut offsets).unwrap();
                (offsets[0], (n == 4).then_some((offsets[2], offsets[3])))
            })
            .collect::<Vec<_>>()
    };
    let mut lines = map.mappings.split(';');
    assert_eq!(
        read(lines.next().unwrap()),
        [
            (0, Some((0, 1))),
            (1, Some((0, 2))),
            (3, Some((1, 1))),
            (4, None),
            (7, Some((1, 3))),
        ]
    );
    assert_eq!(read(lines.next().unwrap()), [(0, Some((2, 0)))]);
    assert_eq!(read(lines.next().unwrap()), [(0, Some((3, 0)))]);
    assert!(lines.next().is_none());
}

#[test]
fn erasing_a_type_can_join_two_breaks_into_one_crlf() {
    let mut writer = crate::MapWriter::default();
    writer.copy("\r");
    writer.remove("type Example = string;");
    writer.copy("\nz");
    let map = writer.finish("app.ts");
    let mut offsets = [0; 5];
    let second = map.mappings.strip_prefix(';').unwrap();
    assert_eq!(super::decode_segment(second, &mut offsets), Some(4));
    assert_eq!(offsets, [0, 0, 2, 0, 0]);
}

#[test]
fn private_map_omits_rewritten_code_and_preserves_the_next_location() {
    let source = "const dep = bad;\nfunction run() { return dep; }\nexport {\n  run\n};\n";
    let bundle = super::format_exports(source.replace("bad", "someOtherExpression()")).unwrap();
    let raw = r#"{"version":3,"sources":["app.ts","dep.js"],"sourcesContent":["private","private"],"names":["run","bad"],"mappings":"ACAAC;ADECD,EAAC,A;AAAA"}"#;
    let output = super::private_map(source, &bundle, raw).unwrap();
    let map: serde_json::Value = serde_json::from_str(&output).unwrap();
    assert_eq!(map["mappings"], ";AAECA,EAAC,A");
    assert!(map.get("sourcesContent").is_none());
    let moved = super::format_exports(source.replace("bad", "(\nreplaced)")).unwrap();
    assert!(super::private_map(source, &moved, raw).is_err());
}

#[test]
fn formatted_export_range_counts_bytes_and_preserves_alias_order() {
    let prefix = "const café = 3;\nconst scale = 5;\n";
    let clause = "export { scale as zeta, café as alpha };";
    let suffix = "\n/*! licence */\n";
    let bundle = super::format_exports(format!(
        "{prefix}export {{\n  scale as zeta,\n  café as alpha\n}};{suffix}"
    ))
    .unwrap();
    assert_eq!(&*bundle, format!("{prefix}{clause}{suffix}"));
    let export = bundle.export().unwrap();
    assert_eq!(export.range, prefix.len()..prefix.len() + clause.len());
    assert_eq!(
        export.bindings,
        [
            ("zeta".into(), "scale".into()),
            ("alpha".into(), "café".into())
        ]
    );
}

#[test]
fn seeded_export_range_must_name_the_only_real_clause() {
    let clause = "export { f };";
    let source = format!("const f = () => `\n{clause}\n`;\n{clause}\n/*!\n{clause}\n*/");
    let ranges: Vec<_> = source
        .match_indices(clause)
        .map(|(i, s)| i..i + s.len())
        .collect();
    assert!(super::BundleSource::verify(source.clone(), Some(ranges[1].clone())).is_ok());
    for bad in [
        ranges[0].clone(),
        ranges[2].clone(),
        ranges[1].start + 1..ranges[1].end,
        0..source.len() + 1,
    ] {
        let err = super::BundleSource::verify(source.clone(), Some(bad)).unwrap_err();
        assert_eq!(err.code(), "contract-ts-bundle");
        assert!(err.message.contains("must name the parsed export clause"));
    }
}

#[test]
fn admission_refusal_maps_back_to_source_location_and_hints_dynamic_indexing() {
    let bundle = "export function pick(k) {\n  return map[k];\n}\n";
    // Line 0 -> app.ts:1:1, Line 1 -> app.ts:5:10 (source 0, line delta +4 -> line 5, col 10)
    // VLQ: line 0 = AAAA (0,0,0,0); line 1 = AAIA (0,0,+4,0) -> line 5, col 1
    let map = r#"{"version":3,"sources":["app.ts"],"names":[],"mappings":"AAAA;AAIA"}"#;
    let err =
        super::admit_bundle_with_origins(bundle, map, &["app.ts"], Default::default()).unwrap_err();
    assert_eq!(err.code(), "contract-ts-admission");
    let loc = err.location.as_ref().expect("source-mapped location");
    assert_eq!(loc.file, std::path::Path::new("app.ts"));
    assert_eq!(loc.line, 5);
    for hint in ["app.ts:5:1", "switch", "Map.get(k)", "list[+i]"] {
        assert!(err.message.contains(hint), "{err}");
    }
}

#[test]
fn a_line_has_the_place_of_its_first_word() {
    let bundle = "function run() {\n\u{a0} x();\n}\n";
    // The second line starts with a mapping to line 1, and its first word has one to line 2.
    let map = r#"{"version":3,"sources":["app.ts"],"mappings":"AAAA;AAAA,EACE,CAAC"}"#;
    let lines: Vec<_> = bundle.split_inclusive('\n').collect();
    let (_, places) = super::decode_line_origins(map, &lines, &["app.ts"]).unwrap();
    let second = places[1].as_ref().unwrap();
    assert_eq!((second.line, second.col), (2, 3));
}

#[test]
fn local_browser_names_are_not_host_access() {
    let map = r#"{"version":3,"sources":["app.ts"],"names":[],"mappings":"AAAA"}"#;
    let admit =
        |src: &str| super::admit_bundle_with_origins(src, map, &["app.ts"], Default::default());
    let local =
        "function label(parent, content) { const self = content; const top = self; return { parent, top }; }";
    assert_eq!(admit(local).unwrap().0, local);
    let mixed = format!("{local} function outside() {{ return parent; }}");
    assert!(admit(&mixed).unwrap_err().message.contains("parent"));
    assert!(admit("function part(parent) { return parent;").is_err());
}

#[path = "sdk_refusals_tests.rs"]
mod sdk;

#[test]
fn stateless_counts_runtime_keys_without_rewriting_the_bundle() {
    let src =
        "all[name];\nx?.[k];\nconst obj = { [k]: x[k] };\nfor (let i = 0; i < 4; i++) x[i]++;\n";
    let inputs = [
        "node_modules/app/a.js",
        "node_modules/generated/b.js",
        "node_modules/@scope/pkg/c.js",
        "app.ts",
    ];
    let map = serde_json::json!({"version":3,"sources":inputs,"mappings":"AAAA;ACAA;ACAA;ACAA"})
        .to_string();
    let (output, analysis, _) = super::admit(
        src,
        &map,
        &inputs,
        Default::default(),
        &Default::default(),
        super::Publication::Stateless,
        false,
    )
    .unwrap();
    assert_eq!(output, src);
    assert_eq!(
        analysis.runtime_keys,
        [
            ("node_modules/app".into(), 1),
            ("node_modules/generated".into(), 1),
            ("node_modules/@scope/pkg".into(), 2),
        ]
        .into()
    );
}

#[test]
fn confined_app_and_generated_keys_share_the_app_count() {
    let inputs = ["node_modules/pkg/index.js", "app.ts"];
    for mapping in ["AAAA;ACAA", "AAAA;A", "AAAA;"] {
        let map = serde_json::json!({"version":3,"sources":inputs,"mappings":mapping}).to_string();
        let check = |publication| {
            super::admit(
                "const n = 1;\no[key];",
                &map,
                &inputs,
                Default::default(),
                &Default::default(),
                publication,
                false,
            )
        };
        use super::Publication::*;
        for publication in [Stateless, Actor(&[])] {
            assert_eq!(check(publication).unwrap().1.runtime_keys["app"], 1);
        }
        for publication in [Shared, SharedActor] {
            assert!(check(publication).is_err());
        }
    }
}

#[test]
fn stateless_still_checks_receivers_keys_values_and_nested_operations() {
    use super::{Bundle, ModuleOrigin::*};
    assert!(Bundle::confined_stateless("x[k]; if (").is_err());
    for expression in [
        "x[eval(k)]",
        "x[Function(k)]",
        "x[require(k)]",
        "x[import(k)]",
        "window[k]",
        "globalThis[k]",
        "Date.now()[k]",
        "x[Math.random()]",
        "({ [k]: require })",
        "x[k]['eval']",
        "x[k].require",
        "const { [k]: value } = x",
    ] {
        let src = format!("{expression};");
        for origin in [AppAuthored, NodeModules] {
            let check = |bundle: Bundle<'_>| {
                bundle
                    .admit_segment(0..src.len(), origin, Default::default())
                    .is_err()
            };
            assert!(check(Bundle::new(&src)), "strict {src} {origin:?}");
            assert!(
                check(Bundle::confined_stateless(&src).unwrap()),
                "stateless {src} {origin:?}"
            );
        }
    }
}

#[test]
fn confined_packages_can_read_constructors_and_define_data_properties() {
    use super::{Bundle, ModuleOrigin::*};
    for src in [
        "obj.constructor",
        "obj?.constructor.name",
        "new date.constructor(n)",
        "function Decimal() {} Decimal.prototype = {constructor: Decimal}",
        "x[k].constructor",
    ] {
        assert!(Bundle::new(src)
            .admit_segment(0..src.len(), NodeModules, Default::default())
            .is_err());
        let (unchanged, report) = Bundle::confined_stateless(src)
            .unwrap()
            .admit_segment(0..src.len(), NodeModules, Default::default())
            .unwrap();
        assert_eq!(unchanged, src);
        assert_eq!(
            report.runtime_keys.len(),
            if src.starts_with("x[") { 2 } else { 1 }
        );
    }
    for src in [
        "x.constructor = 1",
        "++x.constructor",
        "delete (x?.constructor)",
        "({ k: x.constructor } = y)",
        "[x.constructor] = y",
        "for (x.constructor of y) {}",
        "const {constructor: c} = x",
        "({constructor})",
        "({constructor: Function})",
        "({constructor: constructor})",
        "x['constructor']",
        "x.constructor.Function",
        "Function.constructor",
        "eval.constructor",
        "globalThis.constructor",
    ] {
        let bundle = Bundle::confined_stateless(src).unwrap();
        assert!(
            bundle
                .admit_segment(0..src.len(), NodeModules, Default::default())
                .is_err(),
            "{src}"
        );
    }
}

#[test]
fn stateless_dependency_random_probe_requires_the_app_grant() {
    use super::{Bundle, GrantedCapabilities, ModuleOrigin::*};
    let src = "function clone() { return Math.random() * 0x20000000000000; }";
    let grant = GrantedCapabilities {
        crypto_random: true,
        ..Default::default()
    };
    let bundle = Bundle::confined_stateless(src).unwrap();
    let (code, report) = bundle
        .admit_segment(0..src.len(), NodeModules, grant)
        .unwrap();
    assert_eq!(code, src);
    assert_eq!(report.bridged_e14[0].symbol, "Math.random");
    assert_eq!(report.runtime_keys, [1]);
    for (bundle, grants) in [(&bundle, Default::default()), (&Bundle::new(src), grant)] {
        let (code, report) = bundle
            .admit_segment(0..src.len(), NodeModules, grants)
            .unwrap();
        assert_ne!(code, src);
        assert_eq!(report.admitted_traps[0].symbol, "Math.random");
    }
    assert!(bundle
        .admit_segment(0..src.len(), AppAuthored, grant)
        .is_err());
    for src in [
        "const f = Math.random",
        "Math.random = f",
        "Math['random']()",
        "Math?.random()",
        "Math.random?.()",
    ] {
        assert!(
            Bundle::confined_stateless(src)
                .unwrap()
                .admit_segment(0..src.len(), NodeModules, grant)
                .is_err(),
            "{src}"
        );
    }
}

#[test]
fn stateless_runtime_keys_do_not_grant_a_cached_crypto_call() {
    use super::{Bundle, GrantedCapabilities, ModuleOrigin::NodeModules};
    let src = r#"
        var c = typeof globalThis == "object" && "crypto" in globalThis ? globalThis.crypto : void 0;
        const bytes = c.getRandomValues(table[key]);
    "#;
    let bundle = Bundle::confined_stateless(src).unwrap();
    let check = |crypto_random| {
        bundle.admit_segment(
            0..src.len(),
            NodeModules,
            GrantedCapabilities {
                crypto_random,
                ..Default::default()
            },
        )
    };
    let denied = check(false).unwrap_err();
    assert_eq!(denied.findings[0].symbol, "crypto.getRandomValues");
    let (_, granted) = check(true).unwrap();
    assert_eq!(granted.bridged_e14.len(), 1);
    assert_eq!(granted.runtime_keys.len(), 1);
}
