use exact_js_api::{
    CompiledModule, EngineConfig, ExecutionMode, JsEngine, RuntimeFault, StatelessGrants,
};
use exact_js_ibex::{ActorState, IbexActorRuntime, IbexEngine};
use exact_js_ibex_compile::compile_module;
use exact_plan::Value;

fn run_standalone(source: &str) -> Value {
    use exact_js_ibex_compile::{compile_app_entry, AppEntry};

    let AppEntry::Standalone(bytes) = compile_app_entry(source).unwrap() else {
        panic!("the entry has no runtime imports");
    };
    let module = compile_module("app.ts", source).unwrap();
    assert_eq!(bytes, module.bytes);
    let mut engine = IbexEngine::new(EngineConfig::default()).unwrap();
    let out = engine.call_stateless(&module, "run", &[], None).unwrap();
    Value::from_bytes(&out.value_bytes).unwrap()
}

#[test]
fn standalone_app_closures_keep_literal_resource_bindings() {
    for (prefix, declaration) in [("", "using"), ("async ", "await using")] {
        let source = format!(
            "export {prefix}function run() {{
                {declaration} x = null;
                const read = () => x;
                return read() === null;
            }}"
        );
        assert_eq!(run_standalone(&source), Value::Bool(true), "{declaration}");
    }
}

#[test]
fn float64_array_and_map_agree_on_nan_bytes() {
    let result = run_standalone(
        r#"
        export function run() {
            const values = new Float64Array([0 / 0, -(0 / 0)]);
            const bits = a => new BigUint64Array(a.buffer).join();
            return bits(values) === bits(values.map(x => x));
        }
        "#,
    );
    assert_eq!(result, Value::Bool(true));
}

#[test]
fn ibex3_enforces_typeof_process_undefined_and_disables_eval_and_function() {
    let module = compile_module(
        "confinement.js",
        r#"
export function checkConfinement() {
    const processAbsent = typeof process === "undefined";
    let evalBlocked = false;
    try { eval("1 + 1"); } catch (_e) { evalBlocked = true; }
    let fnBlocked = false;
    try { new Function("return 1")(); } catch (_e) { fnBlocked = true; }
    let fetchAbsent = typeof fetch === "undefined";
    let xhrAbsent = typeof XMLHttpRequest === "undefined";
    let idbAbsent = typeof indexedDB === "undefined";
    return processAbsent && evalBlocked && fnBlocked && fetchAbsent && xhrAbsent && idbAbsent;
}
"#,
    )
    .expect("compile confinement module");

    let mut engine = IbexEngine::new(EngineConfig::default()).unwrap();
    let outcome = engine
        .call_stateless(&module, "checkConfinement", &[], None)
        .expect("call checkConfinement");
    assert_eq!(
        Value::from_bytes(&outcome.value_bytes).unwrap(),
        Value::Bool(true)
    );
}

/// Admission passes a read of a foreign host global behind its own `typeof` guard
/// (LLP 1192 D3) because the guard is false in every native realm. A realm that
/// defined one of these names would run the read.
#[test]
fn seeded_no_native_realm_defines_a_foreign_host_global() {
    // The names `js/admit` classifies as foreign host globals, then one that exists.
    let names = [
        "window",
        "document",
        "process",
        "global",
        "self",
        "top",
        "parent",
        "frames",
        "opener",
        "content",
        "navigator",
        "localStorage",
        "Array",
    ];
    let probes = names.map(|n| format!(r#"typeof {n} !== "undefined" ? {n}.length : "absent""#));
    let source = format!(
        "export function read() {{ return [{}].join(); }}",
        probes.join(", ")
    );
    let module = compile_module("guards.js", &source).unwrap();
    let expected = Value::str(&format!("{}1", "absent,".repeat(12)));

    let mut engine = IbexEngine::new(EngineConfig::default()).unwrap();
    let stateless = engine.call_stateless(&module, "read", &[], None).unwrap();
    assert_eq!(Value::from_bytes(&stateless.value_bytes).unwrap(), expected);

    let mut actor =
        IbexActorRuntime::new(EngineConfig::default(), 1, ExecutionMode::StatefulActor, [])
            .unwrap();
    let instance = actor.instance();
    let (_, turn) = actor
        .call_turn(&instance, &module, "read", &[], None)
        .unwrap();
    assert_eq!(Value::from_bytes(&turn.value_bytes).unwrap(), expected);
}

/// `typeof X.member` evaluates `X`, so it throws where `X` is absent, and admission
/// treats it as a read of `X` (LLP 1192 D3). `compile_module` refuses only the four
/// browser names, so a probe of `process` compiles and shows what the runtime does.
#[test]
fn seeded_typeof_of_a_member_evaluates_an_absent_global() {
    let read = "export function read() { return typeof navigator.userAgent; }";
    assert!(matches!(
        compile_module("probe.js", read),
        Err(RuntimeFault::ForbiddenGlobal { name }) if name == "navigator"
    ));
    let module = compile_module(
        "probes.js",
        r#"
export function member() { return typeof process.env; }
export function bare() { return typeof process; }
export function guarded() {
    return typeof navigator !== "undefined" && typeof navigator.userAgent === "string";
}
"#,
    )
    .unwrap();
    each_native_realm(&module, |call| {
        let fault = call("member").unwrap_err().to_string();
        assert!(
            fault.contains("ReferenceError: process is not defined"),
            "{fault}"
        );
        assert_eq!(call("bare").unwrap(), Value::str("undefined"));
        assert_eq!(call("guarded").unwrap(), Value::Bool(false));
    });
}

/// A package function that reads a refused global, and a package that probes
/// `typeof X.member` of an absent one, are admitted with the read replaced by a throw
/// (LLP 1192 D3). These sources are that rewrite as `js/admit` emits it
/// (`seeded_ungranted_globals_and_lazy_trap_rewrite` holds the text). The error names
/// the global, it is the `ReferenceError` a read of an absent global raises, and a
/// trap that is not reached changes nothing.
#[test]
fn seeded_a_trapped_read_throws_an_error_that_names_the_global() {
    let module = compile_module(
        "trapped.js",
        r#"
export function read() {
    return new function(){throw new ReferenceError("Native code may not read `navigator`")}().userAgent;
}
export function caught() {
    try {
        return { window: new function(){throw new ReferenceError("Native code may not read `window`")}(), ok: 1 };
    } catch (error) {
        return error instanceof ReferenceError ? error.message : "another error";
    }
}
export function unreached(flag) {
    return flag ? new function(){throw new ReferenceError("Native code may not read `navigator`")}().userAgent : "safe";
}
let kind = "absent";
if (typeof navigator !== "undefined") {
    kind = typeof new function(){throw new ReferenceError("Native code may not read `navigator`")}().userAgent;
}
export function topLevel() { return kind; }
"#,
    )
    .unwrap();
    each_native_realm(&module, |call| {
        let fault = call("read").unwrap_err().to_string();
        assert!(
            fault.contains("ReferenceError: Native code may not read `navigator`"),
            "{fault}"
        );
        let message = Value::str("Native code may not read `window`");
        assert_eq!(call("caught").unwrap(), message);
        assert_eq!(call("unreached").unwrap(), Value::str("safe"));
        assert_eq!(call("topLevel").unwrap(), Value::str("absent"));
    });
}

/// `js/admit` writes the trap, and the same source runs with the grant that the error names.
#[test]
fn seeded_a_trapped_call_names_a_grant_only_if_the_grant_admits_it() {
    use exact_js_admit::{Bundle, GrantedCapabilities, ModuleOrigin};
    let run = |read: &str, grants: StatelessGrants| {
        let src = format!("export function run() {{ return typeof {read}; }}");
        let bundle = Bundle::confined_stateless(&src).unwrap();
        let admitted = GrantedCapabilities {
            clock: grants.clock,
            crypto_random: grants.crypto_random,
            timers: false,
        };
        let (text, _) = bundle
            .admit_segment(0..src.len(), ModuleOrigin::NodeModules, admitted)
            .unwrap();
        let module = compile_module("package.js", &text)
            .unwrap()
            .with_grants(grants);
        let mut engine = IbexEngine::new(EngineConfig::default()).unwrap();
        engine
            .call_stateless(&module, "run", &[], None)
            .map(|out| Value::from_bytes(&out.value_bytes).unwrap())
            .map_err(|fault| fault.to_string())
    };
    for (read, name, grants, kind) in [
        ("Date.now()", "clock", StatelessGrants::CLOCK, "number"),
        ("new Date()", "clock", StatelessGrants::CLOCK, "object"),
        (
            "Math.random()",
            "crypto.random",
            StatelessGrants::CRYPTO_RANDOM,
            "number",
        ),
        (
            "crypto.randomUUID()",
            "crypto.random",
            StatelessGrants::CRYPTO_RANDOM,
            "string",
        ),
        (
            "crypto.getRandomValues(new Uint8Array(4))",
            "crypto.random",
            StatelessGrants::CRYPTO_RANDOM,
            "object",
        ),
    ] {
        let fault = run(read, StatelessGrants::default()).unwrap_err();
        let named = format!("without the `{name}` grant");
        assert!(fault.contains(&named), "{read}: {fault}");
        assert_eq!(run(read, grants), Ok(Value::str(kind)), "{read}");
    }
    for read in ["navigator.userAgent.length", "crypto.subtle.encrypt()"] {
        for grants in [StatelessGrants::default(), StatelessGrants::BOTH] {
            let fault = run(read, grants).unwrap_err();
            assert!(fault.contains("Native code may not read"), "{fault}");
            assert!(!fault.contains("grant"), "{fault}");
        }
    }
}

/// Calls exports of `module` without arguments on the stateless engine, then on an actor.
fn each_native_realm(
    module: &CompiledModule,
    check: impl Fn(&mut dyn FnMut(&str) -> Result<Value, RuntimeFault>),
) {
    let mut engine = IbexEngine::new(EngineConfig::default()).unwrap();
    check(&mut |name| {
        let outcome = engine.call_stateless(module, name, &[], None)?;
        Ok(Value::from_bytes(&outcome.value_bytes).unwrap())
    });
    let mut actor =
        IbexActorRuntime::new(EngineConfig::default(), 1, ExecutionMode::StatefulActor, [])
            .unwrap();
    let instance = actor.instance();
    check(&mut |name| {
        let (_, turn) = actor.call_turn(&instance, module, name, &[], None)?;
        Ok(Value::from_bytes(&turn.value_bytes).unwrap())
    });
}

#[test]
fn seeded_url_search_updates_the_same_params_and_both_serializations() {
    let module = compile_module(
        "query.js",
        r#"
        const url = new URL("https://example.test/items?old=1#part");
        const params = url.searchParams;
        export function assign() {
            url.search = "page=2";
            return [url.search, url.href, url.toString(), params === url.searchParams,
                    params.get("page"), params.has("old")].join("|");
        }
        export function edit() {
            const saved = Object.freeze(params);
            url.href = "https://example.test/new?q=a%20b";
            saved.append("page", "2");
            url.hash = "end";
            const changed = url.href;
            url.search = { toString() { url.pathname = "/next"; return "??key=value"; } };
            return [changed, url.href, saved.get("?key")].join("|");
        }
        export function refused() {
            url.href = "https://example.test/items?page=2#part";
            try {
                url.search = "a=b&".repeat(65537);
                return "accepted";
            } catch (error) {
                return [error.name, url.href, params.get("page")].join("|");
            }
        }
        export function replace() {
            url.search = "?q=a b#c&q=+";
            const before = [url.search, params.getAll("q").join(",")];
            url.search = "?";
            const empty = [url.search, url.href, params.size];
            url.search = "";
            return [...before, ...empty, url.href, params.size].join("|");
        }
        "#,
    )
    .unwrap();
    each_native_realm(&module, |call| {
        let href = "https://example.test/items?page=2#part";
        assert_eq!(
            call("assign").unwrap(),
            Value::str(&format!("?page=2|{href}|{href}|true|2|false"))
        );
        assert_eq!(
            call("edit").unwrap(),
            Value::str(concat!(
                "https://example.test/new?q=a+b&page=2#end|",
                "https://example.test/next??key=value#end|value"
            ))
        );
        assert_eq!(
            call("refused").unwrap(),
            Value::str(&format!("RangeError|{href}|2"))
        );
        assert_eq!(
            call("replace").unwrap(),
            Value::str(concat!(
                "?q=a%20b%23c&q=+|a b#c, ||https://example.test/items?#part|0|",
                "https://example.test/items#part|0"
            ))
        );
    });
}

#[test]
fn seeded_url_keeps_query_bytes_until_params_change() {
    let module = compile_module(
        "encoding.js",
        r#"
        export function read() {
            const url = new URL("https://example.test/items?q=a%20b%2Bc~&flag&empty=");
            const params = url.searchParams;
            const before = [url.href, url.toString(), params.toString(), url.toJSON()];
            params.set("empty", "a b");
            const after = [url.href, url.toString(), url.search];
            params.delete("empty");
            params.delete("q");
            params.delete("flag");
            return [...before, ...after, url.href].join("|");
        }
        "#,
    )
    .unwrap();
    let base = "https://example.test/items";
    let original = format!("{base}?q=a%20b%2Bc~&flag&empty=");
    let form = "q=a+b%2Bc%7E&flag=&empty=";
    let changed = format!("{base}?{form}a+b");
    let expected =
        format!("{original}|{original}|{form}|{original}|{changed}|{changed}|?{form}a+b|{base}");
    each_native_realm(&module, |call| {
        assert_eq!(call("read").unwrap(), Value::str(&expected));
    });
}

#[test]
fn ibex3_beta_sdk_pkce_sha256_and_validation_run_deterministically() {
    let module = compile_module(
        "beta_sdk.js",
        r#"
export async function pkceAndValidate(input) {
    if (typeof input !== "string" || input.length < 3) {
        return "invalid";
    }
    const bytes = new Uint8Array(input.length);
    for (let i = 0; i < input.length; i++) bytes[i] = input.charCodeAt(i);
    const digest = await crypto.subtle.digest("SHA-256", bytes);
    const view = new Uint8Array(digest);
    const uuid = crypto.randomUUID();
    return view.length === 32 && uuid.length === 36 ? uuid : "bad";
}
"#,
    )
    .expect("compile beta sdk module")
    .with_grants(StatelessGrants::CRYPTO_RANDOM);

    let cfg = EngineConfig {
        agent_seed: Some(0x1209_0001),
        ..EngineConfig::default()
    };
    let mut e1 = IbexEngine::new(cfg.clone()).unwrap();
    let mut e2 = IbexEngine::new(cfg).unwrap();
    let o1 = e1
        .call_stateless(
            &module,
            "pkceAndValidate",
            &[Value::str("notes-verifier")],
            None,
        )
        .unwrap();
    let o2 = e2
        .call_stateless(
            &module,
            "pkceAndValidate",
            &[Value::str("notes-verifier")],
            None,
        )
        .unwrap();
    assert_eq!(
        o1.value_bytes, o2.value_bytes,
        "seeded verify runs must be deterministic"
    );
    assert_eq!(o1.entropy_draws, 1);
}

#[test]
fn seeded_actor_runtime_fences_epoch_grants_timers_build_taint_and_shutdown() {
    let module = compile_module(
        "actor.js",
        r#"
export function readRand() { return Math.random(); }
export function readClock() { return Date.now(); }
export function echo(x) { return x; }
"#,
    )
    .unwrap()
    .with_grants(StatelessGrants::BOTH);

    // BuildBake refuses both sources of nondeterminism (LLP 1209.001 D1).
    let mut baker = IbexActorRuntime::new(
        EngineConfig {
            agent_seed: Some(7),
            ..EngineConfig::default()
        },
        1,
        ExecutionMode::BuildBake,
        [],
    )
    .unwrap();
    let bake = baker.instance();
    assert!(matches!(
        baker.call_turn(&bake, &module, "readRand", &[], None),
        Err(RuntimeFault::ForbiddenGlobal { .. })
    ));
    assert!(matches!(
        baker.call_turn(&bake, &module, "readClock", &[], None),
        Err(RuntimeFault::ForbiddenGlobal { .. })
    ));
    assert!(baker
        .call_turn(&bake, &module, "echo", &[Value::Number(42.0)], None)
        .is_ok());

    // StatefulActor enforces origin grants, epoch fencing, deterministic timers, and D4 shutdown.
    let mut actor = IbexActorRuntime::new(
        EngineConfig {
            agent_seed: Some(99),
            ..EngineConfig::default()
        },
        5,
        ExecutionMode::StatefulActor,
        ["https://api.notes.example".into()],
    )
    .unwrap();
    assert!(actor
        .check_origin_grant("https://api.notes.example/v1/notes")
        .is_ok());
    assert!(actor
        .check_origin_grant("https://api.notes.example:443/v1/notes")
        .is_ok());
    assert!(actor
        .check_origin_grant("HTTPS://API.NOTES.EXAMPLE/v1/notes")
        .is_ok());
    assert!(matches!(
        actor.check_origin_grant("https://api.notes.example:8443/v1/notes"),
        Err(RuntimeFault::ForbiddenGlobal { .. })
    ));
    assert!(matches!(
        actor.check_origin_grant("https://evil.example/steal"),
        Err(RuntimeFault::ForbiddenGlobal { .. })
    ));

    // Allowed origins themselves are normalized on construction (uppercase + default port).
    let norm_actor = IbexActorRuntime::new(
        EngineConfig::default(),
        6,
        ExecutionMode::StatefulActor,
        ["HTTPS://API.NOTES.EXAMPLE:443".into()],
    )
    .unwrap();
    assert!(norm_actor
        .check_origin_grant("https://api.notes.example/v1")
        .is_ok());
    let queued = norm_actor.instance();
    assert!(matches!(
        actor.call_turn(&queued, &module, "echo", &[Value::Number(1.0)], None),
        Err(RuntimeFault::EngineRetired { .. })
    ));

    let active = actor.instance();
    actor.begin_shutdown();
    assert_eq!(actor.state(), ActorState::Closed);
    assert_eq!(actor.live_vm_count(), 0);
    assert!(matches!(
        actor.call_turn(&active, &module, "echo", &[Value::Number(1.0)], None),
        Err(RuntimeFault::EngineRetired { .. })
    ));
}

#[test]
fn seeded_stateless_calls_require_the_matching_grant() {
    // Compile below admission so every refusal must come from the runtime.
    let module = compile_module(
        "doors.js",
        r#"
        const now = Date.now;
        const uuid = crypto.randomUUID;
        export function pure() { return new Date(Date.UTC(1970,0,1)).getTime() + Date.parse("1970-01-01"); }
        export function clock() { return now(); }
        export function date() { return Date(); }
        export function construct() { return new Date().getTime(); }
        export function internal() { return __ibex_now_ms(); }
        export function random() { return Math.random(); }
        export function id() { return uuid(); }
        export function bytes() { return crypto.getRandomValues(new Uint8Array(1))[0]; }
        export async function digest() {
            return (await crypto.subtle.digest("SHA-256", new Uint8Array(1))).byteLength;
        }
    "#,
    )
    .unwrap();
    let mut engine = IbexEngine::new(EngineConfig::default())
        .unwrap()
        .with_fixed_now_ms(123);
    for grants in [
        StatelessGrants::CLOCK,
        StatelessGrants::CRYPTO_RANDOM,
        StatelessGrants::default(),
    ] {
        let app = module.clone().with_grants(grants);
        let pure = engine.call_stateless(&app, "pure", &[], None).unwrap();
        assert_eq!(
            Value::from_bytes(&pure.value_bytes).unwrap(),
            Value::Number(0.0)
        );
        assert_eq!((pure.clock_reads, pure.entropy_draws), (0, 0));
        for (name, clock) in [
            ("clock", true),
            ("date", true),
            ("construct", true),
            ("internal", true),
            ("random", false),
            ("id", false),
            ("bytes", false),
            ("digest", false),
        ] {
            let result = engine.call_stateless(&app, name, &[], None);
            let allowed = if clock {
                grants.clock
            } else {
                grants.crypto_random
            };
            if allowed {
                let out = result.unwrap();
                assert_eq!(out.clock_reads, u64::from(clock), "{name}");
                assert_eq!(
                    out.entropy_draws,
                    u64::from(!clock && name != "digest"),
                    "{name}"
                );
            } else {
                let err = result.expect_err(name);
                let grant = if clock { "clock" } else { "crypto.random" };
                assert!(err.to_string().contains(grant), "{name}: {err}");
            }
            assert!(engine.last_used_template());
        }
    }
}

#[test]
fn seeded_denial_precedes_initialization_effects_and_preserves_entropy() {
    let config = EngineConfig {
        agent_seed: Some(7),
        grant_limit: Some(StatelessGrants::CLOCK),
        ..Default::default()
    };
    let mut limited = IbexEngine::new(config.clone())
        .unwrap()
        .with_fixed_now_ms(12);
    let app = compile_module(
        "init.js",
        r#"
        const start = Date.now();
        const buf = new Uint8Array([42]);
        let refused = 0;
        try { crypto.getRandomValues(buf); } catch { refused++; }
        try { crypto.randomUUID(); } catch { refused++; }
        try { Math.random(); } catch { refused++; }
        export function run() { return start === Date.now() && refused === 3 && buf[0] === 42; }
    "#,
    )
    .unwrap()
    .with_grants(StatelessGrants::BOTH);
    let mut no_clock = IbexEngine::new(EngineConfig {
        grant_limit: Some(StatelessGrants::CRYPTO_RANDOM),
        ..config.clone()
    })
    .unwrap();
    let err = no_clock
        .verify_callable_exports(&app, &["run".into()])
        .unwrap_err();
    assert!(err.to_string().contains("clock"), "{err}");
    let out = limited.call_stateless(&app, "run", &[], None).unwrap();
    assert!(!limited.last_used_template());
    assert_eq!(
        Value::from_bytes(&out.value_bytes).unwrap(),
        Value::Bool(true)
    );
    assert_eq!((out.clock_reads, out.entropy_draws), (2, 0));

    let mut engine = IbexEngine::new(EngineConfig {
        grant_limit: None,
        ..config
    })
    .unwrap();
    let mut control = IbexEngine::new(engine.config().clone()).unwrap();
    let module = compile_module(
        "uuid.js",
        "export function run() { return crypto.randomUUID(); }",
    )
    .unwrap();
    assert!(engine.call_stateless(&module, "run", &[], None).is_err());
    let granted = module.with_grants(StatelessGrants::CRYPTO_RANDOM);
    assert_eq!(
        engine.call_stateless(&granted, "run", &[], None).unwrap(),
        control.call_stateless(&granted, "run", &[], None).unwrap()
    );
}

#[cfg(any(target_vendor = "apple", target_os = "android", target_os = "linux"))]
#[test]
fn seeded_local_dates_follow_the_device_clock() {
    // Isolate TZ from other tests and from the system zone cache.
    const CHILD: &str = "EXACT_TEST_DATE_ZONE";
    let Ok(zone) = std::env::var(CHILD) else {
        for zone in ["Asia/Singapore", "America/New_York"] {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "seeded_local_dates_follow_the_device_clock"])
                .env(CHILD, zone)
                .env("TZ", zone)
                .output()
                .unwrap();
            let log = String::from_utf8_lossy(&output.stdout);
            assert!(
                output.status.success() && log.contains("1 passed"),
                "{zone} {log}{}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        return;
    };

    let module = compile_module(
        "app.ts",
        r#"
        export function read(instant: string) {
            const d = new Date(instant);
            return [d.getHours(), d.getUTCHours(), -d.getTimezoneOffset()].join(",");
        }
        export function live() {
            const d = new Date();
            return d.getHours() === (d.getUTCHours() + 8) % 24 && d.getTimezoneOffset() === -480;
        }
        export function transitions() {
            const skipped = new Date(2024, 2, 10, 2, 30);
            const later = new Date("2024-03-10T04:30:00");
            const repeated = new Date(2024, 10, 3, 1, 30);
            return [skipped, later, repeated].map(d => d.toISOString()).join(",");
        }
        "#,
    )
    .unwrap();
    let app = module.clone().with_grants(StatelessGrants::CLOCK);
    let mut engine = IbexEngine::new(EngineConfig::default()).unwrap();
    let call = |engine: &mut IbexEngine, name, args: &[Value]| {
        let result = engine.call_stateless(&app, name, args, None).unwrap();
        assert!(engine.last_used_template());
        Value::from_bytes(&result.value_bytes).unwrap()
    };
    if zone == "Asia/Singapore" {
        let local = package(
            r#"
            function zone(key) {
                const D = Reflect.get(globalThis, "Date");
                const d = new D(2024, 0, 1);
                return [d.getTime(), d[key](), d.toString().includes("GMT+0800 (GMT+08:00)")].join("|");
            }
            const init = zone(["get", "TimezoneOffset"].join(""));
            export function run(key) { return init + "/" + zone(key); }
        "#,
        );
        for (grants, expected, reads) in [
            (StatelessGrants::default(), "1704067200000|0|false", 0),
            (StatelessGrants::CLOCK, "1704038400000|-480|true", 8),
        ] {
            let module = local.clone().with_grants(grants);
            for _ in 0..2 {
                let out = engine
                    .call_stateless(&module, "run", &[Value::str("getTimezoneOffset")], None)
                    .unwrap();
                assert_eq!(
                    Value::from_bytes(&out.value_bytes).unwrap(),
                    Value::str(&format!("{expected}/{expected}"))
                );
                // Local construction, explicit offset, formatted offset and zone name.
                assert_eq!(out.clock_reads, reads);
                assert_eq!(engine.last_used_template(), !grants.clock);
            }
        }
        let evening = [Value::str("2026-12-17T11:17:00Z")];
        assert_eq!(call(&mut engine, "read", &evening), Value::str("19,11,480"));
        assert_eq!(call(&mut engine, "live", &[]), Value::Bool(true));
        engine.set_fixed_now_ms(Some(0));
        assert_eq!(call(&mut engine, "read", &evening), Value::str("11,11,0"));
        engine.set_fixed_now_ms(None);
        let pure = engine
            .call_stateless(&module, "read", &evening, None)
            .unwrap();
        assert_eq!(pure.clock_reads, 0);
        assert_eq!(
            Value::from_bytes(&pure.value_bytes).unwrap(),
            Value::str("11,11,0")
        );

        let init = compile_module(
            "init.ts",
            r#"const hour = new Date("2026-12-17T11:17:00Z").getHours();
               export function run() { return hour; }"#,
        )
        .unwrap()
        .with_grants(StatelessGrants::CLOCK);
        for _ in 0..2 {
            let result = engine.call_stateless(&init, "run", &[], None).unwrap();
            assert_eq!(
                Value::from_bytes(&result.value_bytes).unwrap(),
                Value::Number(19.)
            );
            assert!(!engine.last_used_template());
            assert_eq!(result.clock_reads, 1);
        }
    } else {
        // The spring gap and autumn fold, on both sides of the transition.
        for (instant, expected) in [
            ("2024-03-10T06:59:59.999Z", "1,6,-300"),
            ("2024-03-10T07:00:00Z", "3,7,-240"),
            ("2024-11-03T05:30:00Z", "1,5,-240"),
            ("2024-11-03T06:30:00Z", "1,6,-300"),
        ] {
            assert_eq!(
                call(&mut engine, "read", &[Value::str(instant)]),
                Value::str(expected)
            );
        }
        assert_eq!(
            call(&mut engine, "transitions", &[]),
            Value::str(
                "2024-03-10T07:30:00.000Z,2024-03-10T08:30:00.000Z,2024-11-03T05:30:00.000Z"
            )
        );
        assert_eq!(engine.template_captures(), 1);
    }
}

#[test]
fn seeded_url_keeps_the_authority_when_components_change() {
    let module = compile_module(
        "authority.js",
        r#"
        export function check() {
            const out = [];
            for (const href of ["https://xn--/", "http://a.b.c.xn--pokxncvks/"]) {
                out.push(URL.canParse(href));
                try { out.push(new URL(href).href); } catch (e) { out.push(e.name); }
            }
            const drive = new URL("/C:/", "file://host/");
            out.push(drive.href, drive.host);
            const u = new URL("https://a.test:8443/items");
            u.port = "\n\t";
            out.push(u.href, u.port);
            u.protocol = "file:";
            out.push(u.protocol);
            u.port = "";
            u.hostname = "xn--";
            out.push(u.hostname, u.origin);
            u.host = "xn--";
            u.protocol = "file:";
            out.push(u.protocol, u.href, u.origin);
            const path = new URL("foo:/p");
            path.pathname = "//p";
            out.push(path.href, path.host, path.pathname);
            const opaque = new URL("data:space ?query");
            opaque.search = "";
            out.push(opaque.href, new URL("///a", "https://b/").href);
            return out.join("|");
        }
        "#,
    )
    .unwrap();
    each_native_realm(&module, |call| {
        assert_eq!(
            call("check").unwrap(),
            Value::str(concat!(
            "true|https://xn--/|true|http://a.b.c.xn--pokxncvks/|file://host/C:/|host|",
            "https://a.test:8443/items|8443|https:|xn--|https://xn--|file:|file://xn--/items|null|",
            "foo:/.//p||//p|data:space%20|https://a/"
        ))
        );
    });
}

#[test]
fn url_relative_to_an_xn_base_in_its_own_scheme_keeps_the_ascii_host() {
    let module = compile_module(
        "relative.js",
        r#"
        export function check() {
            const base = "http://xn--abc.com/a/b";
            const out = [];
            for (const text of ["http:/c", "http:c", "HTTP:c", "/c", "c?d", "http://xn__abc.com/x", "https:/c"]) {
                const u = new URL(text, base);
                out.push(u.href, u.host, u.origin);
            }
            out.push(new URL("http:c", "http://xn--abc.com:8080/a/b").host);
            for (const text of ["http:xn__abc.com", "http:/\t/xn__abc.com/x", "/\t/xn__abc.com/x", "http:\\c", "ht\ntp:c"]) {
                out.push(new URL(text, base).href);
            }
            const file = "file://xn--abc.com/a/b";
            for (const text of ["file:c", "/c", "file://xn__abc.com/x"]) {
                out.push(new URL(text, file).href);
            }
            return out.join("|");
        }
        "#,
    )
    .unwrap();
    each_native_realm(&module, |call| {
        assert_eq!(
            call("check").unwrap(),
            Value::str(concat!(
                "http://xn--abc.com/c|xn--abc.com|http://xn--abc.com|",
                "http://xn--abc.com/a/c|xn--abc.com|http://xn--abc.com|",
                "http://xn--abc.com/a/c|xn--abc.com|http://xn--abc.com|",
                "http://xn--abc.com/c|xn--abc.com|http://xn--abc.com|",
                "http://xn--abc.com/a/c?d|xn--abc.com|http://xn--abc.com|",
                "http://xn__abc.com/x|xn__abc.com|http://xn__abc.com|",
                "https://c/|c|https://c|xn--abc.com:8080|",
                "http://xn--abc.com/a/xn__abc.com|http://xn__abc.com/x|http://xn__abc.com/x|",
                "http://xn--abc.com/c|http://xn--abc.com/a/c|",
                "file://xn--abc.com/a/c|file://xn--abc.com/c|file://xn__abc.com/x"
            ))
        );
    });
}

#[test]
fn an_xn_host_parses_after_any_number_of_slashes() {
    let module = compile_module(
        "slashes.js",
        r#"
        export function check() {
            const out = [];
            const read = (text, base) => {
                const ok = URL.canParse(text, base);
                try { out.push(new URL(text, base).href); } catch (e) { out.push(e.name); }
                if (ok !== (out.at(-1) !== "TypeError")) out.push("canParse differs");
            };
            for (const slashes of ["", "/", "//", "///", "\\", "/\t/"]) {
                for (const base of [undefined, "http://a.test/x/y", "https://a.test/x/y"]) {
                    read(`https:${slashes}xn--b.com/c`, base);
                }
            }
            read(" ht\ntps:/u:p@XN--:81/c?q=//z");
            read("\\/xn--b.com/c:d", "file:///x");
            for (const host of ["xn--b.com:99999", "xn--b.com:x", "xn--b^.com", "xn--b%.com"]) {
                read(`https:/${host}/c`);
            }
            return out.join("|");
        }
        "#,
    )
    .unwrap();
    each_native_realm(&module, |call| {
        assert_eq!(
            call("check").unwrap(),
            Value::str(concat!(
                "https://xn--b.com/c|https://xn--b.com/c|https://a.test/x/xn--b.com/c|",
                "https://xn--b.com/c|https://xn--b.com/c|https://a.test/xn--b.com/c|",
                "https://xn--b.com/c|https://xn--b.com/c|https://xn--b.com/c|",
                "https://xn--b.com/c|https://xn--b.com/c|https://xn--b.com/c|",
                "https://xn--b.com/c|https://xn--b.com/c|https://a.test/xn--b.com/c|",
                "https://xn--b.com/c|https://xn--b.com/c|https://xn--b.com/c|",
                "https://u:p@xn--:81/c?q=//z|file://xn--b.com/c:d|",
                "TypeError|TypeError|TypeError|TypeError"
            ))
        );
    });
}

fn fixed_links(body: &str, grants: StatelessGrants) -> String {
    use exact_plan::code_links::NO_STATELESS_PROFILE;

    let source = format!("export function check(key, text) {{ {body} }}");
    let module = compile_module("use.js", &source)
        .unwrap()
        .with_grants(grants);
    let ordinary = exact_js_ibex::links::for_module(&module.bytes);
    let profiled = exact_js_ibex::links::for_module(&module.confined_stateless().bytes);
    assert_eq!(ordinary, format!("{profiled}{NO_STATELESS_PROFILE}"));
    profiled
}

#[test]
fn seeded_url_links_cover_indirect_global_access() {
    use exact_plan::code_links;
    let selected = |body| !fixed_links(body, StatelessGrants::CLOCK).contains(code_links::NO_URL);
    assert!(!selected("return String(key)"));
    assert!(!selected("return Math.max(key, new Date(0).getTime())"));
    assert_eq!(exact_js_ibex::links::for_module(b""), "");
    assert!(selected("return new URL(key).href"));
    assert!(selected("return new URLSearchParams(key).size"));
    assert!(selected(r"return new U\u0052L(key).href"));
    assert!(selected(
        "const scope = globalThis; return new scope[key]('a')"
    ));
    assert!(selected(
        "const pick = scope => new scope[key]('a'); return pick(globalThis)"
    ));
}

#[test]
fn seeded_normalize_links_follow_the_name() {
    use exact_plan::code_links;
    let selected =
        |body| !fixed_links(body, StatelessGrants::CLOCK).contains(code_links::NO_NORMALIZE);
    assert!(!selected("return text.trim()"));
    assert!(!selected("return new URL(text).href"));
    assert!(selected("return text.normalize('NFD')"));
    assert!(selected(r"return text.norm\u0061lize()"));
    assert!(selected(
        "const { normalize } = String.prototype; return normalize.call(text)"
    ));
    assert!(selected(
        "return ['trim', 'normalize'].map(name => text[name]())"
    ));
}

#[test]
fn normalize_reaches_every_native_realm() {
    let module = compile_module(
        "normalize.js",
        r#"
        export function check() {
            return ["e\u0301".normalize(), "\u00e9".normalize("NFD").length,
                    "\uff11".normalize("NFKC")].join("|");
        }
        "#,
    )
    .unwrap();
    each_native_realm(&module, |call| {
        for _ in 0..2 {
            assert_eq!(call("check").unwrap(), Value::str("\u{e9}|2|1"));
        }
    });
    // A new VM takes the method from the template.
    let mut engine = IbexEngine::new(EngineConfig::default()).unwrap();
    for _ in 0..2 {
        let outcome = engine.call_stateless(&module, "check", &[], None).unwrap();
        let answer = Value::from_bytes(&outcome.value_bytes).unwrap();
        assert_eq!(answer, Value::str("\u{e9}|2|1"));
        assert!(engine.release_idle_vm());
    }
}

/// The next test runs this one in a build with the links of a fixed product.
#[test]
#[ignore = "a_fixed_build_holds_normalize_only_for_a_program_that_names_it runs it"]
fn the_realms_have_the_expected_normalize() {
    let expected = std::env::var("EXACT_EXPECTED_NORMALIZE").unwrap_or("function".into());
    let module = compile_module(
        "type.js",
        "export function check() { return typeof ''.normalize; }",
    )
    .unwrap();
    each_native_realm(&module, |call| {
        assert_eq!(call("check").unwrap(), Value::str(&expected));
    });
    if std::env::var_os("EXACT_EXPECTED_NORMALIZE").is_some() {
        #[cfg(target_os = "macos")]
        locale::check_fixed_product(expected == "function");
        // Both fixed products use raw bytecode.
        assert!(matches!(
            exact_js_ibex::verify_ibc_bytes(&module.confined_stateless().bytes),
            Err(RuntimeFault::InvalidBytecode { .. })
        ));
    }
}

#[test]
fn a_fixed_build_holds_normalize_only_for_a_program_that_names_it() {
    use exact_plan::code_links::{header, NO_DIGEST, NO_URL};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let target = root.join("target/ibex-links");
    std::fs::create_dir_all(&target).unwrap();
    let path = target.join("links.rs");
    for (call, expected, names) in [
        ("text.trim()", "undefined", "no"),
        (
            "new Intl.Locale(text.normalize()).language",
            "function",
            "no",
        ),
        (
            "new Intl.DisplayNames('en', {type:'region'}).of(text)",
            "undefined",
            "yes",
        ),
    ] {
        let source = format!("export function check(text) {{ return {call}; }}");
        let module = compile_module("use.js", &source).unwrap();
        let selected = exact_js_ibex::links::for_module(&module.bytes);
        // The other tests in this binary need URL and digest bindings.
        let omitted = selected.replace(NO_URL, "").replace(NO_DIGEST, "");
        std::fs::write(&path, [header(false), &omitted].concat()).unwrap();
        let output = std::process::Command::new(env!("CARGO"))
            .args(["test", "--locked", "--offline", "-p", "exact-js-ibex"])
            .args(["--test", "conformance_1209", "--target-dir"])
            .arg(&target)
            .args(["--", "--ignored", "--exact"])
            .arg("the_realms_have_the_expected_normalize")
            .current_dir(&root)
            .env("EXACT_CORE_LINKS", &path)
            .env("EXACT_EXPECTED_NORMALIZE", expected)
            .env("EXACT_EXPECTED_NAMES", names)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && text.contains("1 passed"),
            "{call}: {text}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn seeded_digest_links_require_a_granted_call() {
    use exact_plan::code_links::{NO_DIGEST, NO_NORMALIZE, NO_URL};
    let links = |body: &str, grants| {
        fixed_links(body, grants)
            .replace(NO_NORMALIZE, "")
            .replace(exact_plan::code_links::NO_LOCALE, "")
            .replace(exact_plan::code_links::NO_DISPLAY_NAMES, "")
    };
    let crypto = StatelessGrants::CRYPTO_RANDOM;
    let digest = "return crypto.subtle.digest(key, new Uint8Array(1))";
    assert!(links(digest, StatelessGrants::CLOCK).contains(NO_DIGEST));
    assert_eq!(links(digest, crypto), NO_URL);
    assert_eq!(links("return new URL(key).href", crypto), NO_DIGEST);
    let random = links("return crypto.randomUUID()", crypto);
    assert!(random.contains(NO_DIGEST) && random.contains(NO_URL));
    assert_eq!(links("return globalThis[key]", crypto), "");
}

/// Exercise the carrier below admission. A compiler diagnostic cannot prove
/// that a package sees the same restrictions as its caller (LLP 1192.001 D1).
fn package(source: &str) -> CompiledModule {
    exact_js_ibex_compile::compile_module_graph(
        "app.mjs",
        &[
            ("app.mjs", r#"export * from "fixture";"#),
            ("fixture", source),
        ],
    )
    .unwrap()
}

#[test]
fn seeded_package_string_compilation_requires_the_profile_denial() {
    let source = r#"
        function check(key) {
            const errors = [];
            function denied(label, fn, reason) {
                try { fn(""); errors.push(label + " succeeded"); }
                catch (e) {
                    if (!(e instanceof TypeError) || !e.message.includes(reason))
                        errors.push(label + ": " + e);
                }
            }
            denied("eval", eval, "capability-lockdown mode");
            const reason = "capability-safe mode";
            denied("Function", Function, reason);
            denied("empty probe", () => new Function(""), reason);
            const own = Function.prototype.call.bind(Object.prototype.hasOwnProperty);
            if (!own({ a: 1 }, "a") || own({}, "a")) errors.push("bound call");
            for (const fn of [function plain(){}, async function task(){},
                              function* iter(){}, async function* stream(){}]) {
                const proto = Object.getPrototypeOf(fn);
                const proxy = new Proxy(fn, { get(target, k) { return target[k]; } });
                denied(fn.name + " member", fn[key], reason);
                denied(fn.name + " reflect", Reflect.get(fn, key), reason);
                denied(fn.name + " descriptor", Object.getOwnPropertyDescriptor(proto, key).value, reason);
                denied(fn.name + " descriptors", Object.getOwnPropertyDescriptors(proto)[key].value, reason);
                denied(fn.name + " proxy", proxy[key], reason);
                [fn].forEach(f => denied(fn.name + " callback", f[key], reason));
            }
            if (!Object.isFrozen(Object.prototype)) errors.push("unfrozen");
            return errors.join(",");
        }
        const init = check(["con", "structor"].join(""));
        let calls = 0;
        export function run(k) { return [init, check(k), ++calls].join("|"); }
    "#;
    for fresh in [false, true] {
        let prefix = if fresh { "Date.now();" } else { "" };
        let module = package(&format!("{prefix}{source}")).with_grants(StatelessGrants::CLOCK);
        for disable_eval in [true, false] {
            let mut engine = IbexEngine::new(EngineConfig {
                disable_eval,
                ..Default::default()
            })
            .unwrap()
            .with_fixed_now_ms(7);
            for n in 1..=2 {
                let out = engine
                    .call_stateless(&module, "run", &[Value::str("constructor")], None)
                    .unwrap();
                let result = Value::from_bytes(&out.value_bytes).unwrap();
                if disable_eval {
                    assert_eq!(result, Value::str("||1"));
                } else {
                    let parts: Vec<_> = result.as_str().unwrap().split('|').collect();
                    assert!(
                        parts[0].starts_with("eval: ") && parts[0] == parts[1],
                        "{parts:?}"
                    );
                }
                assert_eq!(out.clock_reads, u64::from(fresh));
                assert_eq!(engine.template_captures(), u64::from(!fresh));
                assert_eq!(engine.template_resets(), if fresh { 0 } else { n });
                assert_eq!(engine.fresh_fallbacks(), if fresh { n } else { 0 });
            }
        }
    }
}

#[test]
fn seeded_package_effects_match_the_active_grants() {
    use exact_data_crypto::{format_uuid, AgentStream};
    let source = r#"
        async function read(stage) {
            const pick = (o, k) => Reflect.get(o, k);
            const date = pick(globalThis, "Date");
            const buf = new Uint8Array([42, 43]);
            const results = [];
            async function observe(run, grant) {
                try { results.push(await run()); }
                catch (e) {
                    if (!String(e.message).includes(grant + " grant")) throw e;
                    results.push("denied");
                }
            }
            for (const f of [pick(date, "now"), () => date() === new date(12000).toString(),
                             () => new date().getTime(), pick(globalThis, "__ibex_now_ms")])
                await observe(f, "clock");
            const random = pick(Math, "random");
            await observe(() => { const n = random(); return n >= 0 && n < 1; }, "crypto.random");
            await observe(() => pick(crypto, "getRandomValues")(buf) === buf, "crypto.random");
            results.push(buf.join(","));
            await observe(pick(crypto, "randomUUID"), "crypto.random");
            const digest = pick(crypto.subtle, "digest");
            await observe(async () => new Uint8Array(await digest("SHA-256", new Uint8Array())).join(","), "crypto.random");
            for (const k of ["log", "info", "warn", "error"]) pick(console, k)(stage);
            for (const k of ["performance", "fetch", "WebSocket", "EventSource", "setTimeout",
                             "setInterval", "XMLHttpRequest", "indexedDB", "importScripts", "print"]) {
                if (typeof pick(globalThis, k) !== "undefined") results.push(k);
            }
            return results.join("|");
        }
        const init = AT_INIT;
        export async function run() { return (await init) + await read("call"); }
    "#;
    let digest = exact_data_crypto::digest(exact_data_crypto::Sha::Sha256, &[])
        .iter()
        .map(u8::to_string)
        .collect::<Vec<_>>()
        .join(",");
    for initialize in [false, true] {
        let start = if initialize {
            r#"read("init")"#
        } else {
            r#""""#
        };
        let module = package(&source.replace("AT_INIT", start))
            .with_grants(StatelessGrants::BOTH)
            .confined_stateless();
        for grants in [
            StatelessGrants::default(),
            StatelessGrants::CLOCK,
            StatelessGrants::CRYPTO_RANDOM,
            StatelessGrants::BOTH,
        ] {
            let mut engine = IbexEngine::new(EngineConfig {
                agent_seed: Some(7),
                grant_limit: Some(grants),
                ..Default::default()
            })
            .unwrap()
            .with_fixed_now_ms(12000);
            let mut stream = AgentStream::new(7, "typescript");
            for _ in 0..2 {
                let out = engine.call_stateless(&module, "run", &[], None).unwrap();
                let mut expected = String::new();
                let mut lines = vec![];
                for stage in if initialize {
                    &["init", "call"][..]
                } else {
                    &["call"][..]
                } {
                    expected.push_str(if grants.clock {
                        "12000|true|12000|12000|"
                    } else {
                        "denied|denied|denied|denied|"
                    });
                    if grants.crypto_random {
                        stream.fill(&mut [0; 8]);
                        let mut buf = [0; 2];
                        stream.fill(&mut buf);
                        let mut uuid = [0; 16];
                        stream.fill(&mut uuid);
                        expected.push_str(&format!(
                            "true|true|{},{}|{}|{digest}",
                            buf[0],
                            buf[1],
                            format_uuid(uuid)
                        ));
                    } else {
                        expected.push_str("denied|denied|42,43|denied|denied");
                    }
                    lines
                        .extend(["log", "info", "warn", "error"].map(|k| format!("[{k}] {stage}")));
                }
                assert_eq!(
                    Value::from_bytes(&out.value_bytes).unwrap(),
                    Value::str(&expected),
                    "{grants:?}"
                );
                assert_eq!(out.console_lines, lines);
                let times = 1 + u64::from(initialize);
                assert_eq!(out.clock_reads, times * 4 * u64::from(grants.clock));
                assert_eq!(
                    out.entropy_draws,
                    times * 3 * u64::from(grants.crypto_random)
                );
                assert_eq!(engine.last_used_template(), !initialize);
            }
        }
    }
}

#[test]
fn seeded_package_local_calls_require_a_declared_operation() {
    use exact_js_ibex::IbexAppCarrier;
    use exact_plan::{builder::PlanBuilder, TypeKind};
    // Always leave a request pending so the host can observe the entire
    // queue, even if the guest catches a denial.
    let module = package(
        r#"
        function request(key) {
            const send = Reflect.get(globalThis, key);
            try { return send("local/test#read", "{}"); }
            catch (e) {
                if (e.message !== "undeclared operation local/test#read") throw e;
                return "denied";
            }
        }
        const init = request(["__exact", "turn", "host"].join("_"));
        export function run(key) {
            const call = request(key);
            __exact_turn_host("local/test#wait", "{}");
            if (init !== "denied" ? init !== "1" || call !== "2" : call !== "denied")
                throw Error("unexpected replies");
            return new Promise(() => {});
        }
        export function __exactLocalPump() { return false; }
    "#,
    );
    for allowed in [false, true] {
        let mut b = PlanBuilder::new(0, 0);
        let text = b.primitive(TypeKind::String);
        b.source("run", &[text], text);
        for (name, send) in [("read", allowed), ("wait", true)] {
            let id = b.source(name, &[], text);
            b.module(id, ("test", "local/test"), name, send, false, "", "", "");
        }
        let carrier = IbexAppCarrier::from_plan(
            b.finish().unwrap(),
            module.bytes.clone(),
            EngineConfig::default(),
        )
        .unwrap();
        for _ in 0..2 {
            let args = Value::list(vec![Value::str("__exact_turn_host")]).to_bytes();
            let mut call = carrier.start_local_call("run", &args);
            assert_eq!(call.take_reply(), None);
            let ops: Vec<_> = call
                .take_requests()
                .into_iter()
                .map(|r| r.operation)
                .collect();
            let expected: &[&str] = if allowed {
                &["read", "read", "wait"]
            } else {
                &["wait"]
            };
            assert_eq!(ops, expected);
        }
    }
}

#[test]
fn seeded_confined_dictionary_preserves_data_keys_and_receivers() {
    let module = package(
        r#"
        export function run(name, index) {
            const symbol = Symbol();
            let conversions = 0;
            const key = { [Symbol.toPrimitive]() { conversions++; return name; } };
            const table = { [key]: 1, [symbol]() { return this[name]; } };
            const defined = conversions;
            table[key] += [2, 3][index];
            return [table[name], table[symbol](), defined, conversions].join(",");
        }
    "#,
    );
    // ECMA-262 GetValue saves the converted key in the reference used by PutValue.
    for module in [module.clone(), module.confined_stateless()] {
        let mut engine = IbexEngine::new(EngineConfig::default()).unwrap();
        for (name, index, expected) in [("constructor", 0., "3,3,1,2"), ("require", 1., "4,4,1,2")]
        {
            let out = engine
                .call_stateless(
                    &module,
                    "run",
                    &[Value::str(name), Value::Number(index)],
                    None,
                )
                .unwrap();
            assert_eq!(
                Value::from_bytes(&out.value_bytes).unwrap(),
                Value::str(expected)
            );
            assert_eq!(
                (out.clock_reads, out.entropy_draws, out.console_lines.len()),
                (0, 0, 0)
            );
        }
    }
}

#[test]
fn seeded_view_name_reads_and_crypto_probe() {
    let source = r#"
        const c = typeof globalThis === 'object' && 'crypto' in globalThis ? globalThis.crypto : void 0;
        function isBytes(a) {
            return a instanceof Uint8Array || ArrayBuffer.isView(a) && a.constructor.name === 'Uint8Array';
        }
        export function run() {
            let trace = '';
            const view = new Uint16Array(1);
            const ordinary = isBytes(view);
            Object.defineProperty(view, 'constructor', { get() {
                trace += 'c';
                return { get name() { trace += 'n'; return 'Uint8Array' } };
            } });
            function next() { trace += 'v'; return view }
            return [isBytes(new Uint8Array(1)), isBytes({}), ordinary, isBytes(next()), trace,
                c && typeof c.getRandomValues].join();
        }
    "#;
    exact_js_ibex_compile::compile_app_entry(source).unwrap();
    let module = compile_module("view.js", source).unwrap();
    let mut engine = IbexEngine::new(EngineConfig::default()).unwrap();
    let out = engine.call_stateless(&module, "run", &[], None).unwrap();
    assert_eq!(
        Value::from_bytes(&out.value_bytes).unwrap(),
        Value::str("true,false,false,true,vcn,function")
    );
    assert_eq!(out.entropy_draws, 0);
}

#[path = "conformance_1209/locale.rs"]
mod locale;

#[test]
fn seeded_confined_app_uses_its_table_without_reading_the_browser() {
    use exact_js_admit::{Bundle, ModuleOrigin};
    let src = r#"
        const labels = {fr: "Bonjour"};
        function label(code) {
            if (typeof window === "undefined") return labels[code] ?? code;
            return window.open(code, "_blank", "noopener");
        }
        export function read() { return ["fr", "de"].map(label).join(" "); }
        export function browser() { return globalThis.document.cookie.split(";"); }
    "#;
    let bundle = Bundle::confined_native(src, true).unwrap();
    let (text, report) = bundle
        .admit_segment(0..src.len(), ModuleOrigin::AppAuthored, Default::default())
        .unwrap();
    assert_eq!(report.runtime_keys.len(), 1);
    let module = compile_module("labels.js", &text).unwrap().confined_actor();
    each_native_realm(&module, |call| {
        assert_eq!(call("read").unwrap(), Value::str("Bonjour de"));
        let fault = call("browser").unwrap_err().to_string();
        assert!(
            fault.contains("ReferenceError: Native code may not read `globalThis.document`"),
            "{fault}"
        );
    });
}
