use exact_js_admit::{Bundle, GrantedCapabilities, ModuleOrigin::*};

#[test]
fn method_and_field_keys_keep_shared_admission() {
    for src in [
        r#"({ [flag ? "start" : "stop"]() {} })"#,
        "({ [n - 1]() {} })",
        "({ [Symbol.iterator]() {} })",
        "class C { [k] = 1 }",
        "class C { [k]() {} }",
    ] {
        for origin in [AppAuthored, NodeModules] {
            for bundle in [Bundle::new(src), Bundle::confined_stateless(src).unwrap()] {
                let result = bundle.admit_segment(0..src.len(), origin, Default::default());
                assert!(result.is_ok(), "{src} {origin:?} {result:?}");
            }
        }
    }
}

#[test]
fn app_keys_require_confinement_and_constructor_reads_still_fail() {
    for src in ["x[k]", "({[k]:v})", "x[i] += 1"] {
        assert!(Bundle::new(src)
            .admit_segment(0..src.len(), AppAuthored, Default::default())
            .is_err());
        let (code, report) = Bundle::confined_stateless(src)
            .unwrap()
            .admit_segment(0..src.len(), AppAuthored, Default::default())
            .unwrap();
        assert_eq!(code, src);
        assert_eq!(report.runtime_keys, [1]);
    }
    let nested = "o[k].constructor";
    assert!(Bundle::confined_stateless(nested)
        .unwrap()
        .admit_segment(0..nested.len(), AppAuthored, Default::default())
        .is_err());
    for src in ["o.constructor", "o['constructor']", "o.eval"] {
        let check = |b: Bundle<'_>| {
            b.admit_segment(0..src.len(), AppAuthored, Default::default())
                .unwrap_err()
        };
        assert_eq!(
            check(Bundle::new(src)),
            check(Bundle::confined_stateless(src).unwrap())
        );
    }
}

#[test]
fn key_lists_require_a_locale_provider() {
    let grants = GrantedCapabilities {
        clock: true,
        ..Default::default()
    };
    for src in [
        r#"const methods = ["toLocaleDateString", "toLocaleTimeString"]; new Date(ms)[methods[i]]("fr-FR")"#,
        r#"var methods = ["toString", "toLocaleDateString"]; new Date(ms)[methods[i]]("fr-FR")"#,
        r#"const m = ["toLocaleDateString"]; d[m[i]].call(d, "fr-FR")"#,
        r#"n[["toString", "toLocaleString"][i]]()"#,
        r#"const key = ["toString", "toLocaleString"][i]; key + "=" + n[key]()"#,
    ] {
        let bundle = Bundle::confined_stateless(src).unwrap();
        for origin in [AppAuthored, NodeModules] {
            bundle.admit_segment(0..src.len(), origin, grants).unwrap();
        }
        let finding = bundle.intl().1.expect(src);
        assert!(finding.symbol.starts_with("toLocale"), "{finding:?}");
        assert!(finding.reason.contains("formatDate"));
    }
}

#[test]
fn uncertain_method_lists_need_a_provider() {
    let read = r#"const m = ["toLocaleString"]; n[m[i]]"#;
    assert_eq!(
        Bundle::confined_stateless(read).unwrap().intl(),
        (true, None)
    );
    for src in [
        r#"const m = []; m.push("toLocaleDateString"); d[m[i]]()"#,
        r#"let m = ["toString"]; m = ["toLocaleTimeString"]; d[m[i]]()"#,
        r#"const m = ["toString"]; m[i] = name; const key = m[i]; d[key]()"#,
        r#"const m = ["toString"]; function f(m) { return d[m[i]]() }"#,
        r#"const m = [name]; d[m[i]]()"#,
        "d[k]?.apply(d, args)",
        "d[k]['call'](d)",
        "const Symbol = custom; d[Symbol()]()",
        "Symbol = custom; d[Symbol()]()",
        r#"const Symbol = custom; const key = Symbol.for("x"); d[key]()"#,
    ] {
        let bundle = Bundle::confined_stateless(src).unwrap();
        bundle
            .admit_segment(0..src.len(), NodeModules, Default::default())
            .unwrap();
        assert!(bundle.intl().1.expect(src).reason.contains("formatDate"));
    }
    for src in [
        r#"const m = ["toString", "valueOf"]; const key = m[i]; d[key]()"#,
        r#"var key = Symbol.for("x"); d[key]()"#,
        r#"const m = [name]; d[m[i]]"#,
    ] {
        let bundle = Bundle::confined_stateless(src).unwrap();
        assert_eq!(bundle.intl(), (false, None), "{src}");
    }
}

#[test]
fn symbol_keys_cannot_select_a_formatter() {
    for src in ["d[Symbol()]()", "const k = Symbol('x'); d[k].call(d)"] {
        let bundle = Bundle::confined_stateless(src).unwrap();
        bundle
            .admit_segment(0..src.len(), NodeModules, Default::default())
            .unwrap();
        assert_eq!(bundle.intl(), (false, None), "{src}");
    }
}

#[test]
fn confined_data_and_disabled_compiler_stay_in_the_guest() {
    for src in [
        "const own = Function.prototype.call.bind(Object.prototype.hasOwnProperty)",
        "const apply = Function.prototype.apply",
        "const bind = Function.prototype.bind",
        "try { new Function('') } catch {}",
        "function probe(){try { return new Function(''), !0 } catch { return !1 }}",
        "function probe(){let F = Function; return new F('')}",
        "var t; (t = globalThis).__zod_globalConfig ?? (t.__zod_globalConfig = {});",
        "const registry = globalThis.__zod_globalRegistry",
        "globalThis.Object.entries(fields)",
        "globalThis.Object.fromEntries(entries)",
    ] {
        let run = |bundle: Bundle<'_>, origin| {
            bundle
                .admit_segment(0..src.len(), origin, Default::default())
                .map(|(_, report)| report.runtime_keys)
        };
        assert!(run(Bundle::new(src), NodeModules).is_err());
        assert!(run(Bundle::confined_stateless(src).unwrap(), AppAuthored).is_err());
        assert_eq!(
            run(Bundle::confined_stateless(src).unwrap(), NodeModules).unwrap(),
            [1],
            "{src}"
        );
    }
    for src in [
        "new Function('')",
        "try { new Function('return 1') } catch {}",
        "try { new Function(code) } catch {}",
        "try { returnValue(new Function('')) } catch {}",
        "try { new Function('') } finally {}",
        "try { function f(){ new Function('') } } catch {}",
        "Function('')",
        "const alias = Function",
        "use(Function)",
        "Function['prototype'].call",
        "Function.prototype['apply']",
        "Function.prototype.call = f",
        "Function.prototype",
        "Function.call(null, code)",
        "function probe(){return Function('')}",
        "function probe(){let F = Function; return F}",
        "const registry = globalThis.crypto",
        "const object = globalThis.Object",
        "const f = globalThis.Object.entries",
        "globalThis.Object.entries = f",
        "globalThis.Object.entries(globalThis)",
        "globalThis.Object.setPrototypeOf(x,y)",
        "const clock = globalThis.__ibex_now_ms",
        "const t = globalThis; t.__zod_globalConfig",
        "globalThis.__zod_globalConfig()",
        "var t; (t = globalThis).__zod_globalRegistry ?? (t.crypto = {});",
        "var t; (t = globalThis).__zod_globalConfig ?? (t.__zod_globalConfig = {}); leak(t)",
        "function f(t){ (t = globalThis).__zod_globalConfig ?? (t.__zod_globalConfig = {}) }",
    ] {
        assert!(
            Bundle::confined_stateless(src)
                .unwrap()
                .admit_segment(0..src.len(), NodeModules, Default::default())
                .is_err(),
            "{src}"
        );
    }
}

#[test]
fn private_arrow_dispatch_needs_no_locale_provider() {
    let dispatch =
        "const f = () => 1, g = x => () => x, table = {a: f, b: g(2), c: () => 3}; table[k]?.()";
    assert_eq!(
        Bundle::confined_stateless(dispatch).unwrap().intl(),
        (false, None)
    );
    for src in [
        "const t = {a: () => 1}; leak(t); t[k]()",
        "const t = {a: f}; t[k]()",
        "const t = {a() {return this}}; t[k]()",
        "const t = {__proto__: x}; t[k]()",
        "const t = {a: () => 1}; t[k].call(n)",
        "const t = { ...obj }; t[k]()",
    ] {
        Bundle::confined_stateless(src)
            .unwrap()
            .intl()
            .1
            .expect(src);
    }
}

#[test]
fn an_actor_traps_only_a_packages_deferred_global_fetch() {
    use exact_js_admit::check_actor_globals;
    let src = "class Client { debug() { fetch(url) } send(fetch) { fetch(url) } }";
    let bundle = Bundle::confined_native(src, true).unwrap();
    let run = |origin| {
        bundle
            .admit_segment(0..src.len(), origin, Default::default())
            .unwrap()
            .0
    };
    let package = run(NodeModules);
    assert!(package.contains("may not read `fetch`"));
    assert!(package.contains("send(fetch) { fetch(url) }"));
    check_actor_globals(&package).unwrap();
    assert!(check_actor_globals(&run(AppAuthored)).is_err());
    for probe in ["typeof fetch", "typeof (fetch)", "typeof ((fetch))"] {
        let src =
            format!("const present = {probe} === 'function'; function has() {{ return {probe} }}");
        let bundle = Bundle::confined_native(&src, true).unwrap();
        for origin in [AppAuthored, NodeModules] {
            let (text, _) = bundle
                .admit_segment(0..src.len(), origin, Default::default())
                .unwrap();
            assert_eq!(text, src);
            check_actor_globals(&text).unwrap();
        }
    }
    for src in [
        "fetch(url)",
        "new EventSource(url)",
        "typeof fetch(url)",
        "typeof fetch.name",
        "typeof (fetch).name",
        "typeof (fetch(url))",
        "typeof fetch && fetch(url)",
    ] {
        let bundle = Bundle::confined_native(src, true).unwrap();
        let (text, _) = bundle
            .admit_segment(0..src.len(), NodeModules, Default::default())
            .unwrap();
        assert!(check_actor_globals(&text).is_err());
    }
}

#[test]
fn seeded_deferred_browser_reads_throw_only_when_reached() {
    let src = r#"function popup(url) {
        if (typeof window === "undefined") return false;
        return window.open(url) && globalThis.document.cookie.split(";") && navigator.locks.request(url);
    }"#;
    for actor in [false, true] {
        let bundle = Bundle::confined_native(src, actor).unwrap();
        let (code, report) = bundle
            .admit_segment(0..src.len(), AppAuthored, Default::default())
            .unwrap();
        assert_eq!(report.admitted_traps.len(), 3);
        assert!(code.contains("typeof window"));
        for name in ["window", "globalThis.document", "navigator"] {
            assert!(code.contains(&format!("may not read `{name}`")), "{code}");
        }
    }
    let methods = r#"
        const read = () => globalThis.document.cookie;
        const page = { read() { return globalThis["document"].cookie } };
        class Page { read() { return globalThis.document.cookie } }
    "#;
    let (_, report) = Bundle::confined_stateless(methods)
        .unwrap()
        .admit_segment(0..methods.len(), AppAuthored, Default::default())
        .unwrap();
    assert_eq!(report.admitted_traps.len(), 3);
    assert!(
        report.admitted_traps.iter().all(|trap| trap.in_function),
        "{report:?}"
    );
    for src in [
        "const url = window.location",
        "(() => document.cookie)()",
        "function f() { return Date.now() }",
        "function f() { return globalThis.crypto }",
        "function f() { return globalThis[key] }",
        "function f() { return [...frames] }",
        "function f() { window = {} }",
        "function f() { return window[eval(k)] }",
    ] {
        assert!(
            Bundle::confined_stateless(src)
                .unwrap()
                .admit_segment(0..src.len(), AppAuthored, Default::default())
                .is_err(),
            "{src}"
        );
    }
}

#[test]
fn seeded_dispatch_requires_every_call_to_rule_out_a_formatter() {
    let dispatch = "const call = (load, key) => async (...args) => (await load())[key](...args);";
    let src = format!(r#"{dispatch} const read = call(load, "read"), save = call(load, "save");"#);
    assert_eq!(
        Bundle::confined_stateless(&src).unwrap().intl(),
        (false, None)
    );
    for extra in [
        "call(load, name)",
        "call(load, 'toLocaleString')",
        "call(...args, 'read')",
        "leak(call)",
        "export {call}",
    ] {
        let changed = format!("{src} {extra}");
        assert!(
            Bundle::confined_stateless(&changed)
                .unwrap()
                .intl()
                .1
                .is_some(),
            "{changed}"
        );
    }
}

#[test]
fn seeded_constructor_bindings_end_at_their_lexical_scope() {
    for src in [
        "const wrap = (params, constructor) => key => constructor(key, params)",
        "function f(make){ const constructor = make; return constructor() }",
        "function f(make){ constructor = make; var constructor; return constructor() }",
    ] {
        let bundle = Bundle::confined_stateless(src).unwrap();
        assert!(
            bundle
                .admit_segment(0..src.len(), NodeModules, Default::default())
                .is_ok(),
            "{src}"
        );
    }
    for src in [
        "function f(constructor){} constructor()",
        "function f(){ { let constructor = make; } constructor() }",
        "function f(x = constructor){ var constructor = make }",
        "function f({constructor}){ return constructor }",
        "const {constructor: make} = obj",
        "function f(constructor){ ({constructor} = obj) }",
        "function f(constructor){ return x['constructor'] }",
    ] {
        let bundle = Bundle::confined_stateless(src).unwrap();
        assert!(
            bundle
                .admit_segment(0..src.len(), NodeModules, Default::default())
                .is_err(),
            "{src}"
        );
    }
    let src = "function f(constructor){ return ({}).constructor }";
    let err = Bundle::new(src)
        .admit_segment(0..src.len(), NodeModules, Default::default())
        .unwrap_err();
    assert!(err.findings.iter().any(|f| f.symbol == ".constructor"));
}
