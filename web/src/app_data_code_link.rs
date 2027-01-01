//! Links compiled WebAssembly app modules and direct-function modules (including multi-language
//! apps) into one browser ES module (LLP 1279 D1, D2, D4).

use super::{
    add_carrier_assets, direct_pool_js, direct_runtime_js, hash12, stage_kotlin_browser_assets,
    verify_esm, CompiledCode, Language, CLOSE, HOST, WITH,
};
use crate::app_data::esm::AppModule;
use crate::resource::quote;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

/// Generates `assets/exact-direct.<hash>.mjs` for `exact:app` and `exact:table`, supporting both
/// single-language (`openDirect`) and multi-language (`openDirectPool`) direct Wasm modules.
pub(crate) fn build_direct_module(
    surface: &exact_js_ts_build::direct::DirectSurface,
    owners: &BTreeMap<String, Language>,
    imported_fns: &BTreeSet<String>,
    uses_table: bool,
    wasm_by_lang: &[(Language, &CompiledCode)],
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
    let mut used_langs: Vec<Language> = Vec::new();
    for name in imported_fns {
        let Some(&lang) = owners.get(name) else {
            return Err(format!(
                "app.ts imports direct function `{name}`, which no compiled file offers."
            ));
        };
        if !used_langs.contains(&lang) {
            used_langs.push(lang);
        }
    }
    if used_langs.is_empty() {
        if let Some((lang, _)) = wasm_by_lang.first() {
            used_langs.push(*lang);
        } else {
            return Err("exact:table requires a compiled app file that supports tables.".into());
        }
    }

    let mut wasm_paths = Vec::with_capacity(used_langs.len());
    let mut lang_to_idx: BTreeMap<Language, usize> = BTreeMap::new();
    let mut mod_entries: Vec<(String, Option<(String, String)>)> =
        Vec::with_capacity(used_langs.len());
    for (idx, &lang) in used_langs.iter().enumerate() {
        let compiled_code = wasm_by_lang
            .iter()
            .find_map(|(l, c)| (*l == lang).then_some(*c))
            .ok_or_else(|| format!("missing compiled WebAssembly for {}", lang.file_name()))?;
        let (bytes, kotlin_pair) = match compiled_code {
            CompiledCode::Plain(b) => (b.as_slice(), None),
            CompiledCode::KotlinBrowser {
                wasm,
                import_object,
                js_builtins,
            } => {
                let pair = stage_kotlin_browser_assets(
                    import_object,
                    js_builtins,
                    &mut assets,
                    &mut extra_modules,
                )?;
                (wasm.as_slice(), Some(pair))
            }
        };
        let h = hash12(bytes);
        let file = if used_langs.len() == 1 {
            format!("app.{h}.wasm")
        } else {
            format!("app-{}.{h}.wasm", lang.id())
        };
        let path = format!("assets/{file}");
        assets.insert(path.clone(), bytes.to_vec());
        wasm_paths.push(path);
        mod_entries.push((file, kotlin_pair));
        lang_to_idx.insert(lang, idx);
    }

    let mut per_mod_imports: Vec<Vec<String>> = vec![Vec::new(); used_langs.len()];
    let mut fn_exports = String::new();
    let multi = used_langs.len() > 1;
    for name in imported_fns {
        let func = surface
            .functions
            .iter()
            .find(|f| f.name == *name)
            .ok_or_else(|| {
                format!("app.ts imports direct function `{name}`, which no compiled file offers.")
            })?;
        let idx = lang_to_idx[&owners[name]];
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
    let mut pool_asset: Option<(String, Vec<u8>)> = None;
    let mut kotlin_adapter_imported = false;
    for (i, (_, kt)) in mod_entries.iter().enumerate() {
        if let Some((adapter_file, imports_file)) = kt {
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
    let compile_expr = |i: usize, file: &str, kt: &Option<(String, String)>| -> String {
        if kt.is_some() {
            format!(
                "WebAssembly.compileStreaming(fetch(new URL({},import.meta.url)),KOTLIN_WASM_OPTIONS).then(w=>adaptKotlinWasm(w,$ki{i}))",
                quote(&format!("./{file}"))
            )
        } else {
            format!(
                "WebAssembly.compileStreaming(fetch(new URL({},import.meta.url)))",
                quote(&format!("./{file}"))
            )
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
        writeln!(
            js,
            "export function bind(c){{return Object.assign($b(c),{{{}}});}}",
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
