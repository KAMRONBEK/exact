//! LLP 1209.001 D3. Use the same frozen installation as the SDK replay matrix.
//! SDK_MATRIX points to the directory containing package.json and node_modules.
use crate::admit::decode_line_origins;
use crate::{build_with_output, BuildError, BuildMode, BuildRequest, Tools};
use exact_js_admit::Bundle;
use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::fmt::Write;
use std::{env, fs, path::Path};

#[derive(serde::Deserialize)]
struct Entry {
    name: String,
    source: String,
    leaves: Option<String>,
    types: Option<String>,
    input: String,
    answer: serde_json::Value,
    first: String,
}

const CONTROLS: &[(&str, &str)] = &[
    (
        "fuse.js",
        r#"import Fuse from "fuse.js";
export function run(n: string) { return new Fuse(["alpha", "beta"]).search(n).length; }"#,
    ),
    (
        "date-fns/addDays",
        r#"import { addDays } from "date-fns";
export function run(n: number) { return addDays(n, 1).getTime(); }"#,
    ),
    (
        "date-fns/format",
        r#"import { format } from "date-fns";
export function run(n: number) { return format(n, "yyyy-MM-dd"); }"#,
    ),
];

#[test]
#[ignore = "needs the frozen SDK matrix packages and native TypeScript tools"]
fn release_refusals() {
    let tools = Tools::resolve().unwrap();
    let deps = env::var_os("SDK_MATRIX").expect("set SDK_MATRIX to the installed SDK matrix");
    let mut ledger = String::from(
        "workload\tcause\tfallback on denial\tcount\tsource\tmapped line@bundle line:byte (Node uses source line:column)\n",
    );
    let entries: Vec<Entry> = bun(
        Path::new(env!("CARGO_MANIFEST_DIR")),
        r#"import matrix from "../ibex/sdk-matrix/matrix.toml";
           console.log(JSON.stringify(matrix.release));"#,
        "",
    );
    let deps = Path::new(&deps);
    for entry in &entries {
        let rows = release(&tools, deps, &entry.name, &entry.source, Some(entry));
        if entry.name == "viem" {
            let utils = entry.source.replace("from \"viem\"", "from \"viem/utils\"");
            assert_eq!(release(&tools, deps, "viem/utils", &utils, None), rows);
        }
        ledger.push_str(&rows);
    }
    for &(name, source) in CONTROLS {
        ledger.push_str(&release(&tools, deps, name, source, None));
    }
    let expected = include_str!("../../ibex/sdk-matrix/refusals.tsv");
    assert!(
        ledger == expected,
        "Review changed sites and guards\n{ledger}"
    );
}

fn release(tools: &Tools, deps: &Path, name: &str, source: &str, entry: Option<&Entry>) -> String {
    let app = tempfile::tempdir().unwrap();
    fs::write(app.path().join("app.ts"), source).unwrap();
    if let Some(Entry {
        leaves: Some(js),
        types: Some(types),
        ..
    }) = entry
    {
        fs::write(app.path().join("leaves.js"), js).unwrap();
        fs::write(app.path().join("leaves.d.ts"), types).unwrap();
    }
    let req = BuildRequest {
        app_dir: app.path(),
        entry_file: "app.ts",
        contract_dts: "export type TypeScriptSources = {run: typeof import('./app').run};",
        expected_sources: &["run".into()],
        dep_root: Some(deps),
        grants: Default::default(),
        mode: BuildMode::Release,
    };
    let rows = OnceCell::new();
    let err = build_with_output(tools, &req, &|cmd| {
        if !cmd.get_args().any(|a| a == "--bundle") {
            return cmd.output();
        }
        if let Some(case) = entry {
            reference(cmd.get_current_dir().unwrap(), case);
        }
        // Only change the diagnostic limit. Read the temporary output before
        // the release builder reports its first refusal and drops the stage.
        let result = cmd.arg("--log-limit=0").output()?;
        if result.status.success() {
            let stage = cmd.get_current_dir().unwrap();
            let raw = fs::read_to_string(stage.join(crate::BUNDLE_FILENAME))?;
            let map = fs::read_to_string(stage.join("app.bundle.mjs.map"))?;
            let meta = crate::checked_metafile(stage, tools.bundles_with_bun()).unwrap();
            let inputs = meta.inputs.keys().map(String::as_str).collect::<Vec<_>>();
            let digest = crate::sha256_hex(raw.as_bytes());
            if let (Some(_), Some(dir)) = (entry, env::var_os("SDK_RELEASE_BUNDLES")) {
                fs::write(Path::new(&dir).join(format!("{digest}.mjs")), &raw)?;
            }
            let sites = census(name, &raw, &map, &inputs, Bundle::new(&raw));
            let confined = census(
                name,
                &raw,
                &map,
                &inputs,
                Bundle::confined_stateless(&raw).unwrap(),
            );
            assert!(confined.is_empty(), "{name}: {confined}");
            rows.set(format!("# {name} sha256 {digest}\n{sites}"))
                .unwrap();
        }
        Ok(result)
    })
    .unwrap_err();
    if let Some(case) = entry {
        assert!(err.message.contains(&case.first), "{name}: {err}");
    }
    if matches!(name, "zod" | "viem" | "viem/utils") {
        let (esm, _, bytes) =
            crate::stateless_product_with_direct(&req, &Default::default(), None, None)
                .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(esm.is_none() && bytes.starts_with(b"XSC1"));
        if let Some(dir) = env::var_os("SDK_RELEASE_BUNDLES") {
            fs::write(
                Path::new(&dir).join(format!("{}.ibc", name.replace('/', "-"))),
                bytes,
            )
            .unwrap();
        }
    }
    if matches!(name, "viem" | "viem/utils") {
        assert_eq!(err.code, "contract-ts-bundle", "{err}");
        let rows = node_errors(&err.message);
        print!("{}", rows.replace("viem\t", &format!("{name}\t")));
        rows
    } else {
        assert_eq!(err.code, "contract-ts-admission", "{name}: {err}");
        rows.into_inner().unwrap()
    }
}

// Run the same staged entry independently of native admission. Never
// supply the reference transport to the release builder or the carrier.
fn reference(stage: &Path, case: &Entry) {
    let code = r#"
        globalThis.fetch = async (url, {body}) => {
            const {id, method} = JSON.parse(body);
            if (method !== 'eth_chainId' || url !== process.env.INPUT) throw Error(method);
            return Response.json({jsonrpc:'2.0', id, result:'0x1'});
        };
        const {run} = await import('./app.ts');
        console.log(JSON.stringify(await run(process.env.INPUT)));
    "#;
    let answer: serde_json::Value = bun(stage, code, &case.input);
    assert_eq!(answer, case.answer, "{}", case.name);
}

fn bun<T: serde::de::DeserializeOwned>(dir: &Path, code: &str, input: &str) -> T {
    let out = std::process::Command::new("bun")
        .args(["--eval", code])
        .env("INPUT", input)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn node_errors(message: &str) -> String {
    let mut rows = Vec::new();
    for error in message.split("[ERROR]").skip(1) {
        assert!(error.contains("is built into node."), "{error}");
        let module = error.split('"').nth(1).unwrap();
        let location = error
            .lines()
            .map(str::trim)
            .find_map(|line| line.strip_prefix("node_modules/"))
            .unwrap()
            .trim_end_matches(':');
        let (file, site) = location.split_once(':').unwrap();
        rows.push(format!("viem\tNode {module}\tno\t1\t{file}\t{site}\n"));
    }
    assert!(
        message.ends_with(&format!("{} errors", rows.len())),
        "{message}"
    );
    rows.sort();
    rows.concat()
}

fn census(name: &str, raw: &str, map: &str, inputs: &[&str], bundle: Bundle<'_>) -> String {
    let lines: Vec<_> = raw.split_inclusive('\n').collect();
    let (origins, locs) = decode_line_origins(map, &lines, inputs).unwrap();
    let mut groups = BTreeMap::new();
    let mut offset = 0;
    let mut base = 0;
    for group in origins.chunk_by(|a, b| a == b) {
        let start = offset;
        offset += lines[base..base + group.len()]
            .iter()
            .map(|line| line.len())
            .sum::<usize>();
        let first = base;
        base += group.len();
        let Err(report) = bundle.admit_segment(start..offset, group[0], Default::default()) else {
            continue;
        };
        for f in report.findings {
            let line = first + f.line;
            let prefix = &raw[start..start + f.byte_start];
            let col = prefix.rsplit('\n').next().unwrap().len() + 1;
            let (file, src) = match &locs[line - 1] {
                Some(loc) => (loc.file.to_str().unwrap(), loc.line.to_string()),
                None => ("generated", "-".into()),
            };
            let key = (f.symbol, file);
            groups
                .entry(key)
                .or_insert_with(Vec::new)
                .push(format!("{src}@{line}:{col}"));
        }
    }
    let mut rows = String::new();
    for ((symbol, file), sites) in groups {
        let path = file.strip_prefix("node_modules/").unwrap_or(file);
        let guard = fallback(&symbol, path);
        writeln!(
            rows,
            "{name}\t{symbol}\t{guard}\t{}\t{path}\t{}",
            sites.len(),
            sites.join(" ")
        )
        .unwrap();
    }
    rows
}

// Reviewed against the emitted bundles pinned by digest. A presence or type
// check alone cannot recover from a denied operation.
fn fallback(symbol: &str, path: &str) -> &'static str {
    match (symbol, path) {
        ("Function", "zod/v4/core/util.js") => "yes, allowsEval catches the probe",
        ("Function", "zod/v4/core/doc.js") => "yes, allowsEval gates fast parsing",
        ("Function", "zod/v4/core/compile.js") => "default compile falls back, strict rethrows",
        (".constructor", "date-fns/constructFrom.js") => "no, instanceof Date only",
        ("[<dynamic>]", "date-fns/constructFrom.js") => "no, symbol presence only",
        ("[<dynamic>]", "viem/_esm/utils/encoding/toBytes.js") => "no, range check only",
        ("[<dynamic>]", "generated") => "no, __export reads all[name]",
        ("[<dynamic>]" | ".constructor" | "globalThis", _) => "no",
        ("globalThis.__zod_globalConfig" | "globalThis.__zod_globalRegistry", _) => "no",
        _ => panic!("review the guard for {symbol} in {path}"),
    }
}

#[test]
fn seeded_census_keeps_later_segments_and_repeated_sites() {
    let raw = "all[name];\nfunction f(x, k) { return x[k] + x[k] + x.constructor + window; }\n";
    let map = r#"{"version":3,"sources":["node_modules/dep.js"],"mappings":";AAAA"}"#;
    let rows = census("seed", raw, map, &["node_modules/dep.js"], Bundle::new(raw));
    assert_eq!(
        rows,
        "seed\t.constructor\tno\t1\tdep.js\t1@2:42\n\
         seed\t[<dynamic>]\tno, __export reads all[name]\t1\tgenerated\t-@1:4\n\
         seed\t[<dynamic>]\tno\t2\tdep.js\t1@2:28 1@2:35\n"
    );
    let raw = "function pick(k) { return a[k] }\npick(1);\n";
    let map = r#"{"version":3,"sources":["node_modules/dep.js"],"mappings":"AAAA;"}"#;
    assert!(census("seed", raw, map, &["node_modules/dep.js"], Bundle::new(raw)).is_empty());
}

/// Compile `app` with the packages of SDK_MATRIX and write the module to `out`.
fn convex_product(app: &Path, dts: &str, sources: &[&str], out: &str) {
    let bytes = convex_build(app, dts, sources).unwrap_or_else(|e| panic!("{out}: {e}"));
    fs::write(env::var_os(out).unwrap(), bytes).unwrap();
}

fn convex_build(app: &Path, dts: &str, sources: &[&str]) -> Result<Vec<u8>, BuildError> {
    let deps = env::var_os("SDK_MATRIX").unwrap();
    let req = BuildRequest {
        app_dir: app,
        entry_file: "app.ts",
        contract_dts: dts,
        expected_sources: &sources.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
        dep_root: Some(Path::new(&deps)),
        grants: Default::default(),
        mode: BuildMode::Development {
            skip_typecheck: false,
        },
    };
    let url = Some("https://a.example.test".to_owned());
    let settings = [("CONVEX_URL".to_owned(), url)].into();
    let public = crate::PublicEnv::for_app(settings, []);
    let kept = Some(&Default::default());
    let actor = crate::native::Publication::Actor(&[]);
    crate::native::product(&req, &public, actor, None, kept, None).map(|(_, _, bytes)| bytes)
}

#[test]
#[ignore = "needs convex from SDK_MATRIX and writes the admitted module to CONVEX_ACTOR"]
fn convex_actor_bytecode() {
    let app = tempfile::tempdir().unwrap();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../ibex/sdk-matrix/convex-actor.ts");
    fs::copy(source, app.path().join("app.ts")).unwrap();
    let dts = "export interface TypeScriptSources { watch(): string; send(): Promise<string>; act(): Promise<string> }";
    convex_product(app.path(), dts, &["watch", "send", "act"], "CONVEX_ACTOR");
}

/// Compile the Convex apps of the TypeScript guide with a typed API in place of the generated one.
/// The types are those of `@convex-dev/auth` 2.1.
#[test]
#[ignore = "needs convex from SDK_MATRIX and writes the admitted modules to CONVEX_LIVE, CONVEX_PAGES, CONVEX_FILES, CONVEX_ACCOUNT and CONVEX_HTTP"]
fn convex_guide_bytecode() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let guide = &fs::read_to_string(root.join("docs/site/pages/typescript.md")).unwrap();
    let block = |heading: &str, name: &str| {
        let (_, text) = guide.split_once(&format!("\n### {heading}\n")).unwrap();
        let (text, _) = text.split_once("\n### ").unwrap();
        let (_, code) = text.split_once(&format!("```ts {name}\n")).unwrap();
        code.split_once("```\n").unwrap().0.to_owned()
    };
    let origin = "happy-animal-123.convex.cloud";
    let entry = |heading: &str| {
        let source = block(heading, "app.ts");
        assert!(source.contains(origin));
        source.replace(origin, "a.example.test")
    };
    let app = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| fs::write(app.path().join(name), text).unwrap();
    fs::create_dir_all(app.path().join("convex/_generated")).unwrap();
    write(
        "convex/_generated/api.ts",
        r#"import { anyApi, type FunctionReference as F, type PaginationOptions, type PaginationResult } from "convex/server"
import type { GenericId } from "convex/values"
type Message = { _id: GenericId<"messages">; _creationTime: number; channel: string; body: string }
type Tokens = { accessToken: string; refreshToken: string; refreshTokenExpiresAt: number; userId: string }
type SignIn =
  | { status: "complete"; tokens: Tokens }
  | { status: "error"; userError: { error: "USER_NOT_FOUND" | "INVALID_CREDENTIALS" } | { error: "RATE_LIMITED"; retryAfterMs: number } }
type Refresh = { kind: "rotated"; tokens: Tokens } | { kind: "noSession" }
export const api = anyApi as unknown as {
  auth: {
    signInWithUsernamePassword: F<"mutation", "public", { username: string; password: string }, SignIn>
    refreshSession: F<"mutation", "public", { refreshToken: string }, Refresh>
    signOut: F<"mutation", "public", { refreshToken: string }, null>
  }
  messages: {
    list: F<"query", "public", { channel: string }, string[]>
    page: F<"query", "public", { channel: string; paginationOpts: PaginationOptions }, PaginationResult<Message>>
    send: F<"mutation", "public", { channel: string }, null>
  }
  files: {
    generateUploadUrl: F<"mutation", "public", {}, string>
    save: F<"mutation", "public", { storageId: GenericId<"_storage"> }, null>
  }
}
"#,
    );
    let connection = "type Connection = { open: boolean; code: number; reason: string }
type Account = { signedIn: boolean; refused: string }";

    write("app.ts", &entry("Use Convex"));
    let dts = format!(
        "{connection}
export interface TypeScriptSources {{
  connection(): Connection; messages(channel: string): string[]; send(channel: string): Promise<string>
}}
export interface __ActorReads {{ connection: true; messages: true }}"
    );
    convex_product(
        app.path(),
        &dts,
        &["connection", "messages", "send"],
        "CONVEX_LIVE",
    );

    write("app.ts", &entry("Load a Convex list page by page"));
    let dts = "type Messages = { results: Array<{ id: string; body: string }>; status: string }
export interface TypeScriptSources { messages(channel: string): Messages; older(channel: string): boolean }
export interface __ActorReads { messages: true }";
    convex_product(app.path(), dts, &["messages", "older"], "CONVEX_PAGES");

    write("app.ts", &entry("Send a file to Convex"));
    let dts = "export interface TypeScriptSources {
  attach(path: string, type: string): Promise<string>; sent(): number
}";
    convex_product(app.path(), dts, &["attach", "sent"], "CONVEX_FILES");

    let dts = format!(
        "{connection}
export interface TypeScriptSources {{
  account(): Account; connection(): Connection; messages(channel: string): string[]
  resume(): Promise<boolean>; signIn(name: string, password: string): Promise<boolean>; signOut(): Promise<boolean>
}}
export interface __ActorReads {{ account: true; connection: true; messages: true }}"
    );
    let sources = [
        "account",
        "connection",
        "messages",
        "resume",
        "signIn",
        "signOut",
    ];
    let kept = entry("Keep the Convex sign-in on Linux, iOS and macOS");
    write("app.ts", &kept);
    convex_product(app.path(), &dts, &sources, "CONVEX_ACCOUNT");

    write(
        "cookie-auth.ts",
        &block("Keep the Convex sign-in in a cookie", "cookie-auth.ts"),
    );
    let page = entry("Sign in to Convex");
    let import = "import { keptInStorage } from \"@exact/convex/storage\"\n";
    let stores = [
        import.to_owned()
            + &page.replace(
                "convexAuth(api.auth))",
                "convexAuth(api.auth), keptInStorage(\"messages\"))",
            ),
        block("Keep the Convex sign-in in a cookie", "app.ts"),
    ];
    for store in stores {
        write("app.ts", &store);
        let refusal = convex_build(app.path(), &dts, &sources).unwrap_err();
        assert_eq!(refusal.message, exact_js_admit::CONVEX_KEPT_IN_PAGE);
    }

    write(
        "better-auth.ts",
        &block("Sign in to Convex with another service", "better-auth.ts"),
    );
    let http = kept
        .replace("convexAuth(api.auth)", "betterAuth")
        .replace(", convexAuth }", " }")
        .replace("import { api } from \"./convex/_generated/api\"", "import { api } from \"./convex/_generated/api\"\nimport { betterAuth } from \"./better-auth\"")
        .replace("secret.keep", "net.fetch https://happy-animal-123.convex.site\nsecret.keep");
    let send = "export async function send(channel: string) {
  await client.mutation(api.messages.send, { channel })
  return \"ok\"
}";
    write("app.ts", &format!("{http}\n{send}\n"));
    let dts = dts.replace(
        "  account()",
        "  send(channel: string): Promise<string>; account()",
    );
    let sources = [&sources[..], &["send"]].concat();
    convex_product(app.path(), &dts, &sources, "CONVEX_HTTP");
}
