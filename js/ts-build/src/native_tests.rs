use super::*;

#[test]
fn staged_content_and_compiler_inputs_control_reuse_across_roots() {
    let dir = tempfile::tempdir().unwrap();
    let paths = [dir.path().join("one"), dir.path().join("two")];
    for app in &paths {
        fs::create_dir(app).unwrap();
        fs::write(
            app.join("app.ts"),
            "import {name} from './data'; export function title(){return name}",
        )
        .unwrap();
        fs::write(app.join("data.ts"), "export const name='one'").unwrap();
    }
    let tools = Tools {
        bundler: dir.path().join("bundler"),
        checker: dir.path().join("checker"),
    };
    fs::write(&tools.bundler, "b").unwrap();
    fs::write(&tools.checker, "c").unwrap();
    let mut req = BuildRequest {
        app_dir: &paths[0],
        entry_file: "app.ts",
        contract_dts: "a",
        expected_sources: &[],
        dep_root: None,
        grants: Default::default(),
        mode: BuildMode::Development {
            skip_typecheck: false,
        },
    };
    let cache = Cache::new(dir.path().join("cache"), 1 << 20);
    let inputs = |r: &BuildRequest, env: &PublicEnv, actor| {
        key(
            &tools,
            r,
            &snapshot::copy(r).unwrap(),
            env,
            actor,
            None,
            None,
            &cache,
        )
        .unwrap()
    };
    let empty = PublicEnv::default();
    let fingerprint = |r: &BuildRequest| inputs(r, &empty, Publication::Shared);
    let original = fingerprint(&req);
    assert_ne!(inputs(&req, &empty, Publication::Actor(&[])), original);
    assert_ne!(inputs(&req, &empty, Publication::Stateless), original);
    let kept = |auth: Option<&str>, header: Option<&str>| {
        let reserved = exact_js_admit::secrets::Reservations {
            auth: auth.map(Into::into),
            headers: header.into_iter().map(Into::into).collect(),
        };
        let staged = snapshot::copy(&req).unwrap();
        key(
            &tools,
            &req,
            &staged,
            &empty,
            Publication::Shared,
            Some(&reserved),
            None,
            &cache,
        )
        .unwrap()
    };
    let keys = [
        original,
        kept(None, None),
        kept(Some("a"), None),
        kept(None, Some("a")),
    ];
    assert_eq!(std::collections::BTreeSet::from(keys).len(), keys.len());
    let setting = |value: &str| {
        PublicEnv::for_app(
            std::collections::BTreeMap::from([("URL".into(), Some(value.into()))]),
            [],
        )
    };
    assert_ne!(
        inputs(&req, &setting("one"), Publication::Shared),
        inputs(&req, &setting("two"), Publication::Shared)
    );
    let reads = PublicEnv::for_app(Default::default(), ["URL".into()]);
    assert_ne!(inputs(&req, &reads, Publication::Shared), original);
    req.app_dir = &paths[1];
    assert_eq!(fingerprint(&req), original);
    let change = |p: &Path, s: &str| {
        fs::write(p, s).unwrap();
        fs::File::options()
            .write(true)
            .open(p)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH)
            .unwrap();
    };
    let data = paths[1].join("data.ts");
    change(&data, "export const name='two'");
    assert_ne!(fingerprint(&req), original);
    change(&data, "export const name='one'");
    assert_eq!(fingerprint(&req), original);
    req.contract_dts = "b";
    assert_ne!(fingerprint(&req), original);
    req.contract_dts = "a";
    req.mode = BuildMode::Development {
        skip_typecheck: true,
    };
    assert_ne!(fingerprint(&req), original);
    req.mode = BuildMode::Development {
        skip_typecheck: false,
    };
    change(&tools.checker, "d");
    assert_ne!(fingerprint(&req), original);
    change(&tools.checker, "c");
    change(&dir.path().join("lib.dom.d.ts"), "declarations");
    assert_ne!(fingerprint(&req), original);
}

/// Both builds of one `app.ts` share the machine's cache of development products.
#[test]
fn a_build_that_keeps_secrets_never_answers_for_another() {
    if let Err(why) = Tools::resolve() {
        eprintln!("SKIP secret_cache: native TS tools absent ({why})");
        return;
    }
    let app = tempfile::tempdir().unwrap();
    std::fs::write(
        app.path().join("app.ts"),
        r#"import { read } from "exact:secrets";
export const grants = "secret.keep totp.entries";
export async function load(): Promise<number> {
  return ((await read("totp.entries")) ?? "").length;
}"#,
    )
    .unwrap();
    let declarations = "export interface TypeScriptSources { load(): Promise<number> }";
    let (sources, env) = (["load".to_owned()], PublicEnv::default());
    let keep = |auth: Option<&str>, headers: &[&str]| {
        let headers = headers.iter().map(|name| (*name).to_owned()).collect();
        let auth = auth.map(str::to_owned);
        let kept = calls::Reservations { auth, headers };
        calls::compile_hostless(app.path(), declarations, &sources, &env, Some(&kept), &[])
    };
    keep(None, &[]).unwrap();
    let portable = calls::compile(app.path(), declarations, &sources, false, &env);
    let opened = calls::compile_hostless(app.path(), declarations, &sources, &env, None, &[]);
    for refused in [portable, opened] {
        let why = refused.unwrap_err();
        assert!(why.contains("cannot load `exact:secrets`"), "{why}");
    }
    let auth = keep(Some("totp.entries"), &[]).unwrap_err();
    assert!(auth.contains("secret-name-auth"), "{auth}");
    let header = keep(None, &["totp.entries"]).unwrap_err();
    assert!(header.contains("secret-name-header"), "{header}");
    keep(Some("signin"), &["session"]).unwrap();
}

/// The bundler keeps the import of a secret that only an omitted export reads.
#[test]
fn a_build_without_the_exports_that_keep_secrets_needs_no_store() {
    if let Err(why) = Tools::resolve() {
        eprintln!("SKIP omitted_secrets: native TS tools absent ({why})");
        return;
    }
    let app = tempfile::tempdir().unwrap();
    let phone = r#"import { read } from "exact:secrets";
export const grants = "secret.keep totp.entries";
export async function phone(): Promise<number> {
  return ((await read("totp.entries")) ?? "").length;
}
"#;
    let declarations = "export interface TypeScriptSources { shared(): Promise<number> }";
    let env = PublicEnv::default().with_omitted_exports(&["phone".to_owned()]);
    for (body, refused) in [("1", false), ("(await read('totp.entries'))!.length", true)] {
        let shared =
            format!("export async function shared(): Promise<number> {{ return {body}; }}");
        std::fs::write(app.path().join("app.ts"), format!("{phone}{shared}")).unwrap();
        let built = calls::compile(
            app.path(),
            declarations,
            &["shared".to_owned()],
            false,
            &env,
        );
        match built {
            Ok(_) => assert!(!refused, "{body}"),
            Err(why) => assert!(
                refused && why.contains("cannot load `exact:secrets`"),
                "{why}"
            ),
        }
    }
}

#[test]
fn a_dropped_import_of_secrets_keeps_every_later_position() {
    let stage = tempfile::tempdir().unwrap();
    let path = stage.path().join(BUNDLE_FILENAME);
    let rest = "function shared() {\n  return 1;\n}\nexport {\n  shared\n};\n";
    let import = "import {\n  read,\n  write\n} from \"exact:secrets\";\n";
    fs::write(&path, format!("{import}{rest}")).unwrap();
    let mut out: Output = serde_json::from_value(serde_json::json!({
        "imports": [{"path": secrets::IMPORT}], "exports": ["shared"], "inputs": {}
    }))
    .unwrap();
    out.drop_unread_secrets(stage.path()).unwrap();
    assert!(out.imports.is_empty());
    let text = fs::read_to_string(&path).unwrap();
    let (blank, kept) = text.split_at(import.len());
    assert_eq!(kept, rest);
    assert_eq!((blank.trim(), blank.lines().count()), ("", 4));
}

/// A module that keeps a secret has no computed keys, and its host still refuses ESM beside it.
#[test]
fn a_confined_actor_comes_as_bytecode_alone() {
    if let Err(why) = Tools::resolve() {
        eprintln!("SKIP confined_actor: native TS tools absent ({why})");
        return;
    }
    let app = tempfile::tempdir().unwrap();
    let kept = r#"import { read } from "exact:secrets";
export const grants = "secret.keep notes.token";
export async function load(): Promise<number> {
  return ((await read("notes.token")) ?? "").length;
}"#;
    let plain = "export function load(): number { return 1 }";
    for (script, answer, confined) in [(kept, "Promise<number>", true), (plain, "number", false)] {
        std::fs::write(app.path().join("app.ts"), script).unwrap();
        let types = format!("export interface TypeScriptSources {{ load(): {answer} }}");
        let request = BuildRequest {
            app_dir: app.path(),
            entry_file: "app.ts",
            contract_dts: &types,
            expected_sources: &["load".into()],
            dep_root: None,
            grants: Default::default(),
            mode: BuildMode::Release,
        };
        let reserved = Default::default();
        let env = PublicEnv::default();
        let sources = ["load".into()];
        let (esm, _, bytes) = actor_product(&request, &env, &sources, Some(&reserved)).unwrap();
        assert_eq!(bytes.starts_with(b"XAC1"), confined, "{script}");
        assert_eq!(esm.is_none(), confined, "{script}");
    }
}
