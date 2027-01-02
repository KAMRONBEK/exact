//! Links compiled WebAssembly app modules and direct-function modules (including multi-language
//! apps) into one browser ES module (LLP 1279 D1, D2, D4).

use super::{
    add_carrier_assets, add_mjs_asset, direct_pool_js, direct_runtime_js, hash12, needs_ahead,
    verify_esm, CompiledCode, Language, AHEAD_JS, CLOSE, HOST, REQUIRED_EXPORTS, WITH,
};
use crate::app_data::esm::AppModule;
use crate::resource::quote;
use oxc_allocator::Allocator;
use oxc_parser::Parser as OxcParser;
use oxc_span::SourceType;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use wasmparser::{Parser as WasmParser, Payload, Validator};

const KOTLIN_ADAPTER_JS: &[u8] = include_bytes!("../../app-library/kotlin/web/adapter.mjs");
const SWIFT_ADAPTER_JS: &[u8] = include_bytes!("../../app-library/swift/web/adapter.mjs");
const KOTLIN_HOST_STUB_JS: &[u8] =
    b"export function wake(){}\nexport function read(){return 1;}\nexport function grow(){return 0;}\n";

/// Validates a Swift 6.4.4 `wasm32-unknown-wasip1` reactor WebAssembly module. Allows only
/// `exact.{wake, read}` and standard `wasi_snapshot_preview1` function imports.
pub(crate) fn check_swift_wasm(module: &[u8]) -> Result<(), String> {
    Validator::new()
        .validate_all(module)
        .map_err(|e| format!("app.swift built an invalid WebAssembly module: {e}"))?;
    let mut memories = 0usize;
    let mut exports = BTreeMap::new();
    for payload in WasmParser::new(0).parse_all(module) {
        match payload.map_err(|e| e.to_string())? {
            Payload::ImportSection(section) => {
                for import in section {
                    let import = import.map_err(|e| e.to_string())?;
                    let allowed = match import.module {
                        "exact" => {
                            matches!(import.name, "wake" | "read")
                                && matches!(import.ty, wasmparser::TypeRef::Func(_))
                        }
                        "wasi_snapshot_preview1" => {
                            matches!(import.ty, wasmparser::TypeRef::Func(_))
                        }
                        _ => false,
                    };
                    if !allowed {
                        return Err(format!(
                            "app.swift imports `{}.{}`, which Exact does not allow on the web; remove the host import or package dependency that requires it.",
                            import.module, import.name
                        ));
                    }
                }
            }
            Payload::MemorySection(section) => {
                for memory in section {
                    let memory = memory.map_err(|e| e.to_string())?;
                    memories += 1;
                    if memory.shared || memory.memory64 {
                        return Err(
                            "app.swift must use one private 32-bit WebAssembly memory.".into()
                        );
                    }
                }
            }
            Payload::ExportSection(section) => {
                for export in section {
                    let export = export.map_err(|e| e.to_string())?;
                    exports.insert(export.name.to_owned(), export.kind);
                }
            }
            _ => {}
        }
    }
    if memories != 1 {
        return Err(format!(
            "app.swift produced {memories} WebAssembly memories and requires one."
        ));
    }
    for &(name, kind) in REQUIRED_EXPORTS {
        if exports.get(name) != Some(&kind) {
            return Err(format!(
                "app.swift WebAssembly module does not export `{name}`; check exactExport in app.swift."
            ));
        }
    }
    Ok(())
}

fn verify_kotlin_js(source: &str, allowed_imports: &[&str], label: &str) -> Result<(), String> {
    let alloc = Allocator::default();
    let parsed = OxcParser::new(&alloc, source, SourceType::mjs()).parse();
    if let Some(error) = parsed.diagnostics.first() {
        return Err(format!("app.kt generated invalid {label}: {error}"));
    }
    for specifier in parsed.module_record.requested_modules.keys() {
        let spec = specifier.as_str();
        if !allowed_imports.contains(&spec) {
            return Err(format!(
                "app.kt imports `{spec}`, which Exact does not allow on the web; remove the `@WasmImport` declaration."
            ));
        }
    }
    Ok(())
}

pub(crate) fn stage_swift_wasm_assets(
    assets: &mut BTreeMap<String, Vec<u8>>,
    extra_modules: &mut Vec<String>,
) -> String {
    add_mjs_asset(
        assets,
        extra_modules,
        "exact-swift",
        SWIFT_ADAPTER_JS.to_vec(),
    )
}

pub(crate) fn stage_kotlin_browser_assets(
    import_object: &[u8],
    js_builtins: &[u8],
    assets: &mut BTreeMap<String, Vec<u8>>,
    extra_modules: &mut Vec<String>,
) -> Result<(String, String), String> {
    let adapter_file = add_mjs_asset(
        assets,
        extra_modules,
        "exact-kotlin",
        KOTLIN_ADAPTER_JS.to_vec(),
    );
    let host_file = add_mjs_asset(
        assets,
        extra_modules,
        "exact-host",
        KOTLIN_HOST_STUB_JS.to_vec(),
    );
    let builtins_str = std::str::from_utf8(js_builtins)
        .map_err(|_| "Kotlin/Wasm js-builtins is not UTF-8".to_owned())?;
    verify_kotlin_js(builtins_str, &[], "js-builtins")?;
    let builtins_file = add_mjs_asset(assets, extra_modules, "app-builtins", js_builtins.to_vec());

    let raw_imports = std::str::from_utf8(import_object)
        .map_err(|_| "Kotlin/Wasm import object is not UTF-8".to_owned())?;
    let host_spec = format!("./{host_file}");
    let builtins_spec = format!("./{builtins_file}");
    let rewritten_imports = raw_imports
        .replace("from './exact-host.mjs'", &format!("from '{host_spec}'"))
        .replace(
            "from './exact_app_code.js-builtins.mjs'",
            &format!("from '{builtins_spec}'"),
        );
    verify_kotlin_js(
        &rewritten_imports,
        &[host_spec.as_str(), builtins_spec.as_str()],
        "import object",
    )?;
    let imports_file = add_mjs_asset(
        assets,
        extra_modules,
        "app-imports",
        rewritten_imports.into_bytes(),
    );
    Ok((adapter_file, imports_file))
}

/// Generates `assets/exact-direct.<hash>.mjs` for `exact:app` and `exact:table`, supporting both
/// single-language (`openDirect`) and multi-language (`openDirectPool`) direct Wasm modules.
pub(crate) fn build_direct_module(
    surface: &exact_js_ts_build::direct::DirectSurface,
    owners: &BTreeMap<String, usize>,
    imported_fns: &BTreeSet<String>,
    uses_table: bool,
    libraries: &[(usize, Language, &CompiledCode)],
) -> Result<(String, BTreeMap<String, Vec<u8>>, Vec<String>), String> {
    let mut assets = BTreeMap::new();
    let mut extra_modules = Vec::new();
    let carrier_file = add_carrier_assets(&mut assets, &mut extra_modules);

    let runtime_js = direct_runtime_js(&carrier_file);
    let runtime_hash = hash12(runtime_js.as_bytes());
    let runtime_file = format!("exact-direct-rt.{runtime_hash}.mjs");
    let runtime_path = format!("assets/{runtime_file}");

    // Select only the Wasm modules needed by imported direct functions (or the first direct module
    // if only `table` is imported).
    let mut used_libraries: Vec<usize> = Vec::new();
    for name in imported_fns {
        let Some(&owner) = owners.get(name) else {
            return Err(format!(
                "app.ts imports direct function `{name}`, which no compiled file offers."
            ));
        };
        if !used_libraries.contains(&owner) {
            used_libraries.push(owner);
        }
    }
    if used_libraries.is_empty() {
        if let Some((owner, _, _)) = libraries.first() {
            used_libraries.push(*owner);
        } else {
            return Err("exact:table requires a compiled app file that supports tables.".into());
        }
    }

    enum WasmAdapter {
        Plain,
        Ahead,
        Swift(String),
        Kotlin(String, String),
    }

    let mut wasm_paths = Vec::with_capacity(used_libraries.len());
    let mut library_to_idx: BTreeMap<usize, usize> = BTreeMap::new();
    let mut mod_entries: Vec<(String, WasmAdapter)> = Vec::with_capacity(used_libraries.len());
    for (idx, &owner) in used_libraries.iter().enumerate() {
        let &(_, lang, compiled_code) = libraries
            .iter()
            .find(|(index, _, _)| *index == owner)
            .ok_or_else(|| format!("missing compiled WebAssembly for library {owner}"))?;
        let (bytes, adapter) = match compiled_code {
            CompiledCode::Plain(b) if needs_ahead(b) => (b.as_slice(), WasmAdapter::Ahead),
            CompiledCode::Plain(b) => (b.as_slice(), WasmAdapter::Plain),
            CompiledCode::SwiftWasi(b) => {
                let adapter_file = stage_swift_wasm_assets(&mut assets, &mut extra_modules);
                (b.as_slice(), WasmAdapter::Swift(adapter_file))
            }
            CompiledCode::KotlinBrowser {
                wasm,
                import_object,
                js_builtins,
            } => {
                let (adapter_file, imports_file) = stage_kotlin_browser_assets(
                    import_object,
                    js_builtins,
                    &mut assets,
                    &mut extra_modules,
                )?;
                (
                    wasm.as_slice(),
                    WasmAdapter::Kotlin(adapter_file, imports_file),
                )
            }
        };
        let h = hash12(bytes);
        let file = if used_libraries.len() == 1 {
            format!("app.{h}.wasm")
        } else {
            format!("app-{}.{h}.wasm", lang.id())
        };
        let path = format!("assets/{file}");
        assets.insert(path.clone(), bytes.to_vec());
        wasm_paths.push(path);
        mod_entries.push((file, adapter));
        library_to_idx.insert(owner, idx);
    }

    let mut per_mod_imports: Vec<Vec<String>> = vec![Vec::new(); used_libraries.len()];
    let mut fn_exports = String::new();
    let multi = used_libraries.len() > 1;
    for name in imported_fns {
        let func = surface
            .functions
            .iter()
            .find(|f| f.name == *name)
            .ok_or_else(|| {
                format!("app.ts imports direct function `{name}`, which no compiled file offers.")
            })?;
        let idx = library_to_idx[&owners[name]];
        per_mod_imports[idx].push(format!("[{},{}]", quote(&func.name), quote(&func.digest())));
        let params: Vec<String> = func
            .params
            .iter()
            .map(|p| match p {
                exact_js_api::direct::DirectParam::Table(schema) => {
                    let layout = schema.row_layout();
                    format!(
                        "['T',{},{}]",
                        layout.schema_id as u32,
                        (layout.schema_id >> 32) as u32
                    )
                }
                exact_js_api::direct::DirectParam::Number => "['N']".into(),
                exact_js_api::direct::DirectParam::Bool => "['B']".into(),
                exact_js_api::direct::DirectParam::String => "['S']".into(),
            })
            .collect();
        let ret = match &func.ret {
            exact_js_api::direct::DirectReturn::Number => "'N'".into(),
            exact_js_api::direct::DirectReturn::Bool => "'B'".into(),
            exact_js_api::direct::DirectReturn::Record { fields, .. } => {
                let c = func.ret.c_layout();
                let list: Vec<String> = fields
                    .iter()
                    .zip(&c.field_offsets)
                    .map(|(f, off)| {
                        let k = match f.kind {
                            exact_js_api::direct::ReturnScalar::Number => "'N'",
                            exact_js_api::direct::ReturnScalar::Bool => "'B'",
                        };
                        format!("[{},{k},{off}]", quote(&f.name))
                    })
                    .collect();
                format!("{{size:{},fields:[{}]}}", c.size, list.join(","))
            }
            exact_js_api::direct::DirectReturn::Table(schema) => {
                let layout = schema.row_layout();
                let cols = table_cols_js(schema, &layout);
                format!(
                    "{{kind:'T',sLo:{},sHi:{},stride:{},hasNull:{},cols:[{cols}]}}",
                    layout.schema_id as u32,
                    (layout.schema_id >> 32) as u32,
                    layout.stride,
                    u8::from(layout.has_null_mask),
                )
            }
            exact_js_api::direct::DirectReturn::Unit => "'U'".into(),
            exact_js_api::direct::DirectReturn::String => "'S'".into(),
        };
        if multi {
            writeln!(
                fn_exports,
                "export const {name}=$d.bind({idx},{},[{}],{ret});",
                quote(name),
                params.join(","),
            )
            .unwrap();
        } else {
            writeln!(
                fn_exports,
                "export const {name}=$d.bind({},[{}],{ret});",
                quote(name),
                params.join(","),
            )
            .unwrap();
        }
    }

    let mut js = String::new();
    if (mod_entries.iter()).any(|(_, adapter)| matches!(adapter, WasmAdapter::Ahead)) {
        js.push_str(AHEAD_JS);
    }
    let mut pool_asset: Option<(String, Vec<u8>)> = None;
    let mut kotlin_adapter_imported = false;
    let mut swift_adapter_imported = false;
    for (i, (_, adapter)) in mod_entries.iter().enumerate() {
        match adapter {
            WasmAdapter::Plain | WasmAdapter::Ahead => {}
            WasmAdapter::Swift(adapter_file) => {
                if !swift_adapter_imported {
                    writeln!(
                        js,
                        "import {{adaptSwiftWasm}} from {};",
                        quote(&format!("./{adapter_file}"))
                    )
                    .unwrap();
                    swift_adapter_imported = true;
                }
            }
            WasmAdapter::Kotlin(adapter_file, imports_file) => {
                if !kotlin_adapter_imported {
                    writeln!(
                        js,
                        "import {{adaptKotlinWasm,KOTLIN_WASM_OPTIONS}} from {};",
                        quote(&format!("./{adapter_file}"))
                    )
                    .unwrap();
                    kotlin_adapter_imported = true;
                }
                writeln!(
                    js,
                    "import {{importObject as $ki{i}}} from {};",
                    quote(&format!("./{imports_file}"))
                )
                .unwrap();
            }
        }
    }
    let compile_expr = |i: usize, file: &str, adapter: &WasmAdapter| -> String {
        match adapter {
            WasmAdapter::Plain => format!(
                "WebAssembly.compileStreaming(fetch(new URL({},import.meta.url)))",
                quote(&format!("./{file}"))
            ),
            WasmAdapter::Ahead => format!(
                "WebAssembly.compileStreaming(fetch(new URL({},import.meta.url))).then($ahead)",
                quote(&format!("./{file}"))
            ),
            WasmAdapter::Swift(_) => format!(
                "WebAssembly.compileStreaming(fetch(new URL({},import.meta.url))).then(adaptSwiftWasm)",
                quote(&format!("./{file}"))
            ),
            WasmAdapter::Kotlin(_, _) => format!(
                "WebAssembly.compileStreaming(fetch(new URL({},import.meta.url)),KOTLIN_WASM_OPTIONS).then(w=>adaptKotlinWasm(w,$ki{i}))",
                quote(&format!("./{file}"))
            ),
        }
    };
    if multi {
        let pool_js = direct_pool_js(&runtime_file);
        let pool_hash = hash12(pool_js.as_bytes());
        let pool_file = format!("exact-direct-pool.{pool_hash}.mjs");
        writeln!(
            js,
            "import {{openDirectPool}} from {};",
            quote(&format!("./{pool_file}"))
        )
        .unwrap();
        pool_asset = Some((format!("assets/{pool_file}"), pool_js.into_bytes()));
        let fetches: Vec<String> = mod_entries
            .iter()
            .enumerate()
            .map(|(i, (f, kt))| compile_expr(i, f, kt))
            .collect();
        writeln!(js, "const $ms=await Promise.all([{}]);", fetches.join(",")).unwrap();
        let entries: Vec<String> = per_mod_imports
            .iter()
            .enumerate()
            .map(|(i, imps)| format!("[$ms[{i}],[{}]]", imps.join(",")))
            .collect();
        writeln!(js, "const $d=openDirectPool([{}]);", entries.join(",")).unwrap();
    } else {
        writeln!(
            js,
            "import {{openDirect}} from {};",
            quote(&format!("./{runtime_file}"))
        )
        .unwrap();
        let (ref f0, ref kt0) = mod_entries[0];
        writeln!(
            js,
            "const $m=await {},$d=openDirect($m,[{}]);",
            compile_expr(0, f0, kt0),
            per_mod_imports[0].join(","),
        )
        .unwrap();
    }
    if uses_table {
        let mut entries = Vec::with_capacity(surface.tables.len());
        for schema in &surface.tables {
            let layout = schema.row_layout();
            let cols = table_cols_js(schema, &layout);
            entries.push(format!(
                "[{}]:r=>$d.makeTable({},{},{},{},[{cols}],r)",
                quote(&schema.name),
                layout.schema_id as u32,
                (layout.schema_id >> 32) as u32,
                layout.stride,
                u8::from(layout.has_null_mask),
            ));
        }
        writeln!(
            js,
            "export const table=Object.freeze({{{}}});",
            entries.join(",")
        )
        .unwrap();
    }
    js.push_str(&fn_exports);
    verify_esm(&js)?;

    let direct_hash = hash12(js.as_bytes());
    let direct_file = format!("exact-direct.{direct_hash}.mjs");
    let direct_path = format!("assets/{direct_file}");

    assets.insert(direct_path, js.into_bytes());
    assets.insert(runtime_path, runtime_js.into_bytes());
    if let Some((pool_path, pool_bytes)) = pool_asset {
        assets.insert(pool_path, pool_bytes);
    }
    Ok((direct_file, assets, wasm_paths))
}

fn table_cols_js(
    schema: &exact_js_api::direct::TableSchema,
    layout: &exact_slab::RowLayout,
) -> String {
    schema
        .columns
        .iter()
        .zip(&layout.cols)
        .map(|(col, laid)| {
            format!(
                "[{},{},{},{}]",
                quote(&col.name),
                laid.kind as u8,
                u8::from(laid.nullable),
                laid.offset
            )
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// Combines an optional `app.ts` `AppModule` with one or more compiled-language `AppModule`s into
/// one ES module, forwarding `$close` and `$with` to every compiled library.
pub(crate) fn combine_all_modules(
    ts: Option<(AppModule, Vec<String>)>,
    compiled: Vec<(AppModule, Vec<String>)>,
    account: bool,
    test_hooks: bool,
) -> Result<AppModule, String> {
    if ts.is_none() && compiled.len() == 1 {
        return Ok(compiled.into_iter().next().unwrap().0);
    }

    let typescript = ts.is_some();
    let ts_local_imports = ts.as_ref().is_some_and(|(m, _)| m.local_imports);
    let ts_client = ts.as_ref().and_then(|(m, _)| m.client.clone());
    let has_client = ts_client.is_some();
    let mut js = String::new();
    let mut exports = BTreeSet::new();
    let mut extra_modules = Vec::new();
    let mut wasm_paths = Vec::new();
    let mut fetch_origins = Vec::new();
    let mut assets = BTreeMap::new();

    let mut compiled_rels = Vec::with_capacity(compiled.len());
    for (m, srcs) in &compiled {
        let rel = m
            .asset_path
            .strip_prefix("assets/")
            .ok_or("unexpected compiled app asset path")?
            .to_owned();
        compiled_rels.push((rel, srcs.as_slice()));
    }

    if ts_local_imports {
        let (ts_mod, _) = ts.as_ref().unwrap();
        let ts_rel = ts_mod
            .asset_path
            .strip_prefix("assets/")
            .ok_or("unexpected app.ts asset path")?;
        writeln!(
            js,
            "import {{bind as $b}} from {};",
            quote(&format!("./{ts_rel}"))
        )
        .unwrap();
        let mut bindings = Vec::new();
        let mut close_calls = Vec::new();
        let mut host_calls = Vec::new();
        let mut with_wrap = String::from("f()");
        for (mi, (rel, srcs)) in compiled_rels.iter().enumerate() {
            let mut imports = Vec::new();
            for (si, name) in srcs.iter().enumerate() {
                let local = format!("$r{mi}_{si}");
                imports.push(format!("{} as {local}", quote(name)));
                bindings.push(format!("[{}]:{local}", quote(name)));
            }
            imports.push(format!("{} as $c{mi}", quote(CLOSE)));
            imports.push(format!("{} as $w{mi}", quote(WITH)));
            imports.push(format!("{} as $h{mi}", quote(HOST)));
            writeln!(
                js,
                "import {{{}}} from {};",
                imports.join(","),
                quote(&format!("./{rel}"))
            )
            .unwrap();
            close_calls.push(format!("$c{mi}()"));
            host_calls.push(format!("$h{mi}(h)"));
            with_wrap = format!("$w{mi}(s,()=>({with_wrap}),ns)");
        }
        writeln!(
            js,
            "function $allClose(){{{};}}\nfunction $allHost(h){{{};}}\nfunction $allWith(s,f,ns){{return {with_wrap};}}",
            close_calls.join(";"),
            host_calls.join(";")
        )
        .unwrap();
        bindings.push(format!("[{}]:$allWith", quote(WITH)));
        bindings.push(format!("[{}]:$allHost", quote(HOST)));
        let invoke = if test_hooks {
            "op.startsWith('@stream ')&&globalThis.__exactSourceCall?\
             globalThis.__exactSourceCall(name,args,()=>$allWith(signal,()=>run(args),false),{imported:true}):\
             $allWith(signal,()=>run(args),false)"
        } else {
            "$allWith(signal,()=>run(args),false)"
        };
        // Each app.ts invocation owns its signal, including across await.
        // A compiled stream keeps the same lease until the iterator closes.
        writeln!(
            js,
            "const $compiled={{{}}};\n\
             export function bind(c,signal){{return Object.assign($b((pkg,op,args)=>{{\
               const name=(pkg.includes('/')?pkg:'@exact/'+pkg)+'.'+op.replace(/^@stream /,'');\
               const run=$compiled[name];\
               return run?{invoke}:c(pkg,op,args);\
             }}),$compiled);}}",
            bindings.join(",")
        )
        .unwrap();
        writeln!(
            js,
            "export {{$allClose as {},$allHost as {}}};",
            quote(CLOSE),
            quote(HOST)
        )
        .unwrap();
    } else if account || has_client {
        if let Some((ts_mod, _)) = &ts {
            let ts_rel = ts_mod
                .asset_path
                .strip_prefix("assets/")
                .ok_or("unexpected app.ts asset path")?;
            writeln!(js, "import * as $t from {};", quote(&format!("./{ts_rel}"))).unwrap();
        }
        for (mi, (rel, _)) in compiled_rels.iter().enumerate() {
            writeln!(
                js,
                "import * as $r{mi} from {};",
                quote(&format!("./{rel}"))
            )
            .unwrap();
        }
        let mut init = String::new();
        let mut objects = Vec::new();
        if ts.is_some() {
            objects.push("await $t.create(c)".to_owned());
        }
        let mut close_calls = Vec::new();
        let mut host_calls = Vec::new();
        let mut top_close_calls = Vec::new();
        let mut with_wrap = String::from("f()");
        for mi in 0..compiled_rels.len() {
            writeln!(init, "const $o{mi}=$r{mi}.create();").unwrap();
            objects.push(format!("$o{mi}"));
            close_calls.push(format!("$o{mi}[{}]?.()", quote(CLOSE)));
            host_calls.push(format!("$o{mi}[{}]?.(h)", quote(HOST)));
            top_close_calls.push(format!("$r{mi}[{}]?.()", quote(CLOSE)));
            with_wrap = format!("$o{mi}[{}](s,()=>({with_wrap}),ns)", quote(WITH));
        }
        writeln!(
            js,
            "function $allClose(){{{};}}\n\
             export async function create(c){{{init}return Object.assign({},{{\
                [{}]:()=>{{{};}},\
                [{}]:(h)=>{{{};}},\
                [{}]:(s,f,ns)=>{with_wrap}\
            }});}}\n\
            export {{$allClose as {}}};",
            top_close_calls.join(";"),
            objects.join(","),
            quote(CLOSE),
            close_calls.join(";"),
            quote(HOST),
            host_calls.join(";"),
            quote(WITH),
            quote(CLOSE),
        )
        .unwrap();
    } else {
        if let Some((ts_mod, ts_sources)) = &ts {
            if !ts_sources.is_empty() {
                let ts_rel = ts_mod
                    .asset_path
                    .strip_prefix("assets/")
                    .ok_or("unexpected app.ts asset path")?;
                let list = ts_sources
                    .iter()
                    .map(|s| quote(s))
                    .collect::<Vec<_>>()
                    .join(",");
                writeln!(
                    js,
                    "export {{{list}}} from {};",
                    quote(&format!("./{ts_rel}"))
                )
                .unwrap();
            }
        }
        if compiled_rels.len() == 1 {
            let (rel, srcs) = &compiled_rels[0];
            let mut list: Vec<String> = srcs.iter().map(|s| quote(s)).collect();
            list.push(quote(CLOSE));
            list.push(quote(WITH));
            list.push(quote(HOST));
            writeln!(
                js,
                "export {{{}}} from {};",
                list.join(","),
                quote(&format!("./{rel}"))
            )
            .unwrap();
        } else {
            let mut close_calls = Vec::new();
            let mut host_calls = Vec::new();
            let mut with_wrap = String::from("f()");
            for (mi, (rel, srcs)) in compiled_rels.iter().enumerate() {
                if !srcs.is_empty() {
                    let list = srcs.iter().map(|s| quote(s)).collect::<Vec<_>>().join(",");
                    writeln!(js, "export {{{list}}} from {};", quote(&format!("./{rel}"))).unwrap();
                }
                writeln!(
                    js,
                    "import {{{} as $c{mi},{} as $w{mi},{} as $h{mi}}} from {};",
                    quote(CLOSE),
                    quote(WITH),
                    quote(HOST),
                    quote(&format!("./{rel}"))
                )
                .unwrap();
                close_calls.push(format!("$c{mi}()"));
                host_calls.push(format!("$h{mi}(h)"));
                with_wrap = format!("$w{mi}(s,()=>({with_wrap}),ns)");
            }
            writeln!(
                js,
                "function $allClose(){{{};}}\nfunction $allHost(h){{{};}}\nfunction $allWith(s,f,ns){{return {with_wrap};}}\n\
                 export {{$allClose as {},$allHost as {},$allWith as {}}};",
                close_calls.join(";"),
                host_calls.join(";"),
                quote(CLOSE),
                quote(HOST),
                quote(WITH)
            )
            .unwrap();
        }
    }
    verify_esm(&js)?;

    let hash = hash12(js.as_bytes());
    let asset_path = format!("assets/app.{hash}.mjs");

    let mut iterator_sources = BTreeSet::new();
    let mut merge = |m: AppModule| {
        // Only the dispatcher belongs to the startup graph. Each call loads its own imports.
        let dispatcher = m.typescript && crate::app_data::esm::stateless_calls(&m.assets);
        iterator_sources.extend(m.iterator_sources);
        exports.extend(m.exports);
        for w in m.wasm_paths {
            if !wasm_paths.contains(&w) {
                wasm_paths.push(w);
            }
        }
        for o in m.fetch_origins {
            if !fetch_origins.contains(&o) {
                fetch_origins.push(o);
            }
        }
        for (path, bytes) in m.assets {
            if (!dispatcher || path == m.asset_path)
                && path.ends_with(".mjs")
                && !extra_modules.contains(&path)
            {
                extra_modules.push(path.clone());
            }
            assets.insert(path, bytes);
        }
    };
    if let Some((ts_mod, _)) = ts {
        merge(ts_mod);
    }
    for (m, _) in compiled {
        merge(m);
    }
    assets.insert(asset_path.clone(), js.into_bytes());

    Ok(AppModule {
        asset_path,
        exports,
        assets,
        typescript,
        local_imports: ts_local_imports,
        iterator_sources,
        client: ts_client,
        wasm_paths,
        extra_modules,
        fetch_origins,
        ..AppModule::default()
    })
}
