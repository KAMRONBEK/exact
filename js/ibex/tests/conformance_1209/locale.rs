use super::*;

#[cfg(system_locale)]
#[test]
fn locale_reaches_every_native_realm() {
    let module = compile_module(
        "picker.js",
        r#"
        export function check() {
            const results = ["ja", "en-GB", "zh-Hant", "sr-Latn", "pt"].map(tag => {
                const l = new Intl.Locale(tag).maximize()
                return [l.language, l.script, l.region].join("-") + ":" + l.minimize()
            })
            const l = new Intl.Locale("EN-lATn-gb")
            results.push(l.baseName, l.toString(), new Intl.Locale("iw").language)
            for (const invalid of ["", "en_US", "en--GB", "abcd", "bad-tag", "en-x"]) {
                try { new Intl.Locale(invalid); return invalid }
                catch (e) { if (!(e instanceof RangeError)) return "wrong error" }
            }
            return results.join("|")
        }
        "#,
    )
    .unwrap();
    let expected = Value::str("ja-Jpan-JP:ja|en-Latn-GB:en-GB|zh-Hant-TW:zh-TW|sr-Latn-RS:sr-Latn|pt-Latn-BR:pt|en-Latn-GB|en-Latn-GB|he");
    each_native_realm(&module, |call| {
        for _ in 0..2 {
            assert_eq!(call("check").unwrap(), expected);
        }
    });
    check_restored(&module, expected);
}

#[cfg(system_locale)]
fn check_restored(module: &CompiledModule, expected: Value) {
    let mut engine = IbexEngine::new(EngineConfig::default()).unwrap();
    for _ in 0..2 {
        let outcome = engine.call_stateless(module, "check", &[], None).unwrap();
        assert!(engine.last_used_template());
        assert_eq!(Value::from_bytes(&outcome.value_bytes).unwrap(), expected);
        assert!(engine.release_idle_vm());
    }
}

#[test]
fn locale_links_require_the_global_and_constructor() {
    let selected = |body| {
        !fixed_links(body, StatelessGrants::CLOCK).contains(exact_plan::code_links::NO_LOCALE)
    };
    assert!(!selected("return text.trim()"));
    assert!(!selected("return typeof Intl"));
    assert!(!selected("return text.Locale"));
    let names = |body| {
        !fixed_links(body, StatelessGrants::CLOCK)
            .contains(exact_plan::code_links::NO_DISPLAY_NAMES)
    };
    assert!(!names("return new Intl.Locale(text).language"));
    assert!(!names("return text.DisplayNames"));
    let call = "return new Intl['DisplayNames']('en', {type:'language'}).of(text)";
    assert!(names(call));
    assert!(!selected(call));
    assert!(selected("return new Intl.Locale(text).language"));
    assert!(selected(
        "return new Intl['Locale'](text).maximize().region"
    ));
}

#[cfg(system_locale)]
#[test]
fn locale_keeps_web_prototypes() {
    let module = compile_module(
        "params.js",
        r#"
        export function check() {
            if (new AbortController().signal.aborted) return "aborted"
            const language = new Intl.Locale("ja").language
            const params = new URLSearchParams("lang=" + language)
            const url = new URL("https://example.test/?" + params)
            const headers = new Headers()
            headers.set("Language", url.searchParams.get("lang"))
            return new TextDecoder().decode(new TextEncoder().encode(headers.get("Language")))
        }
    "#,
    )
    .unwrap();
    each_native_realm(&module, |call| {
        assert_eq!(call("check").unwrap(), Value::str("ja"));
    });
    check_restored(&module, Value::str("ja"));
}

#[cfg(system_locale)]
#[test]
fn locale_canonicalizes_and_copies_explicit_subtags() {
    let module = compile_module("tags.js", r#"
        export function check() {
            return ["en-u-ca", "en-u-ca-true-foo", "en-u-ca-gregory", "en-Latn-US", "zh-TW", "iw"].map(tag => {
                const l = new Intl.Locale(new Intl.Locale(tag))
                return [l.toString(), l.script, l.region].join("/")
            }).join("|")
        }
    "#).unwrap();
    each_native_realm(&module, |call| {
        assert_eq!(
            call("check").unwrap(),
            Value::str(
                "en-u-ca//|en-u-ca-true-foo//|en-u-ca-gregory//|en-Latn-US/Latn/US|zh-TW//TW|he//"
            )
        );
    });
}

#[cfg(system_locale)]
#[test]
fn locale_refuses_unsupported_options() {
    let module = compile_module(
        "options.js",
        r#"
        export function check() {
            try { new Intl.Locale(Symbol()); return "symbol" }
            catch (e) { if (!(e instanceof TypeError)) return "wrong type" }
            try { return String(new Intl.Locale("en", {region: "GB"})) }
            catch (e) { if (!(e instanceof TypeError)) return "wrong options error" }
            return new Intl.Locale("en-GB", undefined).region
        }
    "#,
    )
    .unwrap();
    each_native_realm(&module, |call| {
        assert_eq!(call("check").unwrap(), Value::str("GB"));
    });
}

#[cfg(all(feature = "intl", system_locale))]
#[test]
fn locale_and_postcard_formatters_share_intl() {
    use exact_js_intl_pack::{pack_base, PackFilter};
    let blob = pack_base(&PackFilter {
        locales: Some(&["en"]),
        calendars: Some(&["gregory"]),
    })
    .unwrap();
    let mut engine = IbexEngine::new(EngineConfig::default())
        .unwrap()
        .with_intl_postcard(&blob)
        .unwrap();
    for init in ["", "const n = new Intl.NumberFormat('en');"] {
        let source = format!(
            r#"
            {init}
            export function check() {{
                const l = new Intl.Locale("en").maximize()
                return l.region + new Intl.NumberFormat(l.language).format(42)
            }}
        "#
        );
        let module = compile_module("formats.js", &source).unwrap();
        for _ in 0..2 {
            let outcome = engine.call_stateless(&module, "check", &[], None).unwrap();
            assert_eq!(
                Value::from_bytes(&outcome.value_bytes).unwrap(),
                Value::str("US42")
            );
            assert_eq!(engine.last_used_template(), init.is_empty());
            engine.release_idle_vm();
        }
    }
}

#[cfg(target_os = "macos")]
pub(super) fn check_fixed_product(linked: bool) {
    let names = std::env::var("EXACT_EXPECTED_NAMES").unwrap() == "yes";
    assert_eq!(
        (cfg!(system_locale), cfg!(system_display_names)),
        (linked, names)
    );
    let module = compile_module(
        "type.js",
        r#"export function check() {
          if (typeof Intl === "undefined") return ""
          const region = Intl.Locale ? new Intl.Locale("ja").maximize().region : ""
          const name = Intl.DisplayNames ? new Intl.DisplayNames("en",{type:"region"}).of("JP") : ""
          return region + name
        }"#,
    )
    .unwrap();
    let expected = [
        if linked { "JP" } else { "" },
        if names { "Japan" } else { "" },
    ]
    .concat();
    each_native_realm(&module, |call| {
        assert_eq!(call("check").unwrap(), Value::str(&expected));
    });
}

#[cfg(all(system_locale, system_display_names))]
#[test]
fn locale_picker_resolves_names_and_preserves_options_in_every_realm() {
    let module = compile_module(
        "picker.js",
        r#"
        const locales = ["qaa", new Intl.Locale("en-u-nu-latn"), "de"]
        const names = new Intl.DisplayNames(locales, {type:"language"})
        export function check() {
            const l = new Intl.Locale("ja").maximize()
            const r = new Intl.DisplayNames(locales, {type:"region"})
            const c = new Intl.DisplayNames(locales, {type:"currency"})
            const s = new Intl.DisplayNames(locales, {type:"script"})
            const o = names.resolvedOptions()
            o.locale = "de"
            return [names.of(l.language),r.of(l.region),s.of(l.script),c.of("jpy"),
                names.resolvedOptions().locale,o.style,o.type,o.fallback,o.languageDisplay,
                "languageDisplay" in c.resolvedOptions(),r.of("QM"),c.of("QQQ")].join("|")
        }
    "#,
    )
    .unwrap();
    let expected = Value::str(
        "Japanese|Japan|Japanese|Japanese Yen|en|long|language|code|dialect|false|QM|QQQ",
    );
    each_native_realm(&module, |call| assert_eq!(call("check").unwrap(), expected));
    check_restored(&module, expected);
}

#[cfg(system_display_names)]
#[test]
fn locale_names_negotiate_the_whole_list_and_distinguish_missing_codes() {
    let module = compile_module("options.js", r#"
        export function check() {
            const D = Intl.DisplayNames
            const a = []
            for (const [type, code] of [["region","QM"],["language","qaa"],["script","Qaaa"],["currency","QQQ"]]) {
                const n = new D("en", {type, fallback:"none", style:"short"})
                a.push(n.of(code) === undefined, n.resolvedOptions().style)
            }
            const locales = { length:3, 0:"qaa", 2:"de-AT-u-nu-latn" }
            const n = new D(locales, {type:"language", localeMatcher:"lookup",
                languageDisplay:"standard", style:"narrow"})
            const o = n.resolvedOptions()
            return a.concat([n.of("ja"),o.locale,o.languageDisplay,o.style,
                new D("zh-TW", {type:"region"}).resolvedOptions().locale,
                D.supportedLocalesOf(["qaa","DE","de","fr-u-nu-latn"]).join(",")]).join("|")
        }
    "#).unwrap();
    each_native_realm(&module, |call| {
        assert_eq!(call("check").unwrap(), Value::str("true|short|true|short|true|short|true|short|Japanisch|de-AT|standard|narrow|zh-TW|de,fr-u-nu-latn"));
    });
}

#[cfg(system_display_names)]
#[test]
fn locale_names_reject_bad_arguments_and_propagate_getter_errors() {
    let module = compile_module(
        "errors.js",
        r#"
        export function check() {
            const D = Intl.DisplayNames
            const n = new D("en", {type:"region"})
            const failures = []
            function expect(cls, f) {
                try { f(); failures.push("returned") }
                catch (e) { if (!(e instanceof cls)) failures.push(e.name) }
            }
            for (const f of [() => D("en",{type:"region"}), () => new D("en"),
                () => new D("en",{}), () => new D(null,{type:"script"}),
                () => new D(["de",3],{type:"language"}), () => n.of(Symbol()),
                () => n.of.call({}, "US"), () => n.resolvedOptions.call({})]) expect(TypeError, f)
            for (const key of ["style","type","fallback","localeMatcher","languageDisplay"])
                expect(RangeError, () => new D("en", {type:"region", [key]:"bad"}))
            for (const [type, code] of [["region","USA"],["language","en-x-private"],
                    ["script","latin"],["currency","€€€"]])
                expect(RangeError, () => new D("en",{type, fallback:"none"}).of(code))
            for (const tag of ["de_AT", "en-t-12", "en-t-de-abc", "en-t-h0", "en-t-abcd"])
                expect(RangeError, () => new D(["en",tag],{type:"language"}))
            expect(SyntaxError, () => new D("en",{get type(){throw new SyntaxError()}}))
            return failures.join("|")
        }
    "#,
    )
    .unwrap();
    each_native_realm(&module, |call| {
        assert_eq!(call("check").unwrap(), Value::str(""))
    });
}
