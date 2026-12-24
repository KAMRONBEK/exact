//! TypeScript bindings in the private build snapshot. A type-only import
//! needs the declarations without linking an adapter or a runtime hook.

use crate::{bundle_error, BuildError};
use exact_module_schema::{FieldDecl, ModuleSchema, TypeRef};
use std::fmt::Write;
use std::fs;
use std::path::Path;

mod bytes;
mod standard;

pub(super) use standard::generated;

const BRIDGE: &str = "node_modules/local/_bridge.ts";
/// The bundle exports it only if a call to a module is left in the code.
pub(super) const PUMP: &str = "__exactLocalPump";
pub(super) const REEXPORT: &str = "\nexport { __exactLocalPump } from 'local/_bridge';\n";

pub(super) fn binding(path: &str) -> bool {
    path != BRIDGE
        && path
            .strip_prefix("node_modules/")
            .and_then(|path| path.strip_suffix(".ts"))
            .is_some_and(generated)
}

pub(super) fn enabled(stage: &Path) -> bool {
    stage.join(BRIDGE).is_file()
}

pub(super) fn stage(app: &Path, stage: &Path, id: &str, runtime: bool) -> Result<(), BuildError> {
    let schema = standard::interface(app, id).map_err(bundle_error)?;
    let file = stage.join(format!("node_modules/{id}.ts"));
    fs::create_dir_all(file.parent().expect("a package import has a scope"))?;
    if runtime {
        let bridge = stage.join(BRIDGE);
        fs::create_dir_all(bridge.parent().expect("the bridge has a folder"))?;
        fs::write(bridge, BRIDGE_TS)?;
    }
    fs::write(file, module(&schema, runtime, true))?;
    Ok(())
}

/// The TypeScript module behind an import. A native call crosses as JSON,
/// where `encode` turns bytes into text.
fn module(schema: &ModuleSchema, runtime: bool, encode: bool) -> String {
    let id = &schema.package_id;
    let mut text = String::new();
    if runtime {
        text.push_str("import {invoke as $invoke} from '../local/_bridge';\n");
    }
    for shape in &schema.shapes {
        writeln!(
            text,
            "export interface {} {{ {} }}",
            shape.name,
            fields(&shape.fields)
        )
        .unwrap();
    }
    for e in &schema.enums {
        let members = e
            .members
            .iter()
            .map(|m| format!("{m:?}"))
            .collect::<Vec<_>>()
            .join(" | ");
        writeln!(text, "export type {} = {members};", e.name).unwrap();
    }
    if runtime {
        let mut codec = bytes::Conversions::new(schema, encode);
        for op in schema.operations.iter().filter(|op| !op.read_only) {
            let (withheld, offered): (Vec<_>, Vec<_>) =
                (op.args.iter().cloned()).partition(|f| standard::contract_only(id, &f.name));
            let args = if op.args.is_empty() {
                String::new()
            } else {
                format!("options: {{ {} }}", fields(&offered))
            };
            let name = &op.name;
            let reply = ty(&op.result);
            let options = match (op.args.is_empty(), encode) {
                (false, false) => "options".to_owned(),
                _ => codec.args(&offered),
            };
            // The wire names every option.
            let options = withheld.iter().fold(options, |options, f| {
                format!("{{...{options},{}:null}}", f.name)
            });
            let call = format!("$invoke('{id}#{name}',{options})");
            let body = codec.reply(&op.result, call);
            writeln!(
                text,
                "function _{name}({args}): Promise<{reply}> {{ return {body}; }}"
            )
            .unwrap();
            writeln!(text, "export {{ _{name} as {name} }};").unwrap();
        }
        codec.emit(schema, &mut text);
    }
    text
}

fn fields(args: &[FieldDecl]) -> String {
    args.iter()
        .map(|f| {
            format!(
                "{}{}: {}",
                f.name,
                if f.optional { "?" } else { "" },
                ty(bytes::present(f))
            )
        })
        .collect::<Vec<_>>()
        .join("; ")
}

fn ty(t: &TypeRef) -> String {
    match t {
        TypeRef::Unit => "void".into(),
        TypeRef::Bool => "boolean".into(),
        TypeRef::Int { .. } | TypeRef::Float { .. } | TypeRef::Handle { .. } => "number".into(),
        TypeRef::Id { .. } | TypeRef::String { .. } => "string".into(),
        TypeRef::Bytes { .. } => "Uint8Array".into(),
        TypeRef::Option { inner } => format!("{} | null", ty(inner)),
        TypeRef::List { item, .. } => format!("Array<{}>", ty(item)),
        TypeRef::Named { name } => name.clone(),
    }
}

// This module lives in the call's realm. The carrier pumps only when the
// exported promise is pending and parks that realm between completions.
const BRIDGE_TS: &str = r#"
declare function __exact_turn_host(op:string, text:string): string;
const pending = new Map<string, [(v:any)=>void, (error:Error)=>void]>();
export function invoke(op:string, args:unknown):Promise<any> {
    return new Promise((resolve,reject) => {
        const id=__exact_turn_host(op,JSON.stringify(args));
        pending.set(id,[resolve,reject]);
    });
}
export function __exactLocalPump():boolean {
    const result=__exact_turn_host("poll","");
    if (!result) return false;
    const split=result.indexOf(":");
    const id=result.slice(0,split);
    const pair=pending.get(id)!;
    pending.delete(id);
    const payload=result.slice(split+2);
    const kind=result.charAt(split+1);
    if(kind=="+") pair[0](JSON.parse(payload));
    else if(kind=="!") {
        const space=payload.indexOf(" ");
        const error:Error & {code?:string}=new Error(payload.slice(space+1));
        error.code=payload.slice(0,space);
        pair[1](error);
    } else pair[1](new Error(payload));
    return true;
}
"#;

/// Bind a graph of admitted browser modules to a particular app root.
/// The generated module factory closes over its host when the root loads the
/// app. Multiple roots may import the same hashed asset concurrently.
pub fn bundle_local_esm(
    tools: &crate::Tools,
    req: &crate::BuildRequest<'_>,
    modules: &[&str],
    maps: Option<&mut Vec<crate::SourceMap>>,
) -> Result<String, BuildError> {
    let mut snapshot = crate::snapshot::copy(req)?;
    let stage = crate::web::check_snapshot(tools, req, &mut snapshot, None)?;
    // Only bundle the modules the browser compiler has admitted and linked.
    let linked = tempfile::tempdir_in(&stage)?;
    for (i, js) in modules.iter().enumerate() {
        let path = linked.path().join(format!("m{i}.mjs"));
        if let Some(inputs) = &maps {
            let map = inputs
                .get(i)
                .ok_or_else(|| bundle_error("missing browser input map"))?;
            crate::maps::stage(&path, js, map)?;
        } else {
            fs::write(path, js)?;
        }
    }
    fs::write(
        stage.join(BRIDGE),
        r##"
export function invoke(op:string,args:unknown) {
    const i=op.indexOf("#"), id=op.slice(0,i);
    // The page names a standard package without its scope.
    const reply=__exactNativeCall(id.replace("@exact/",""),op.slice(i+1),args);
    if(!id.startsWith("@exact/")) return reply;
    // A standard adapter can report a refusal as an error record.
    return reply.then((value:any) => {
        if(typeof value?.error==="string") throw Object.assign(new Error(value.error),{code:value.error});
        return value;
    });
}
"##,
    )?;
    // The page decodes a call to an app-owned module. A standard package's
    // adapter runs in this realm and takes the bytes themselves.
    for (id, _) in standard::DECLARATIONS {
        let file = stage.join(format!("node_modules/{id}.ts"));
        if file.is_file() {
            let schema = standard::interface(req.app_dir, id).map_err(bundle_error)?;
            fs::write(file, module(&schema, true, false))?;
        }
    }
    let mut command = std::process::Command::new(tools.bundler());
    if maps.is_some() {
        command.args([
            "--sourcemap=external",
            "--sources-content=false",
            "--outfile=app.mjs",
        ]);
    }
    let out = command
        .current_dir(linked.path())
        .args([
            "./m0.mjs",
            "--bundle",
            "--global-name=__exactApp",
            "--format=iife",
            "--minify",
            "--platform=browser",
            "--target=es2020",
            "--tsconfig-raw={}",
        ])
        .env_remove("NODE_PATH")
        .output()
        .map_err(|error| crate::cannot_start(tools.bundler(), error))?;
    if !out.status.success() {
        return Err(bundle_error(String::from_utf8_lossy(&out.stderr).trim()));
    }
    let bundle = if let Some(inputs) = maps {
        crate::maps::compose(&linked.path().join("app.mjs.map"), inputs, false)?;
        fs::read_to_string(linked.path().join("app.mjs"))?
    } else {
        String::from_utf8(out.stdout).map_err(|e| bundle_error(e.to_string()))?
    };
    Ok(format!(
        "export function bind(__exactNativeCall){{\n{bundle}\nreturn __exactApp;\n}}\n"
    ))
}
