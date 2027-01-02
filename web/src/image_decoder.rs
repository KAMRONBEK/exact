//! Pictures that the browser cannot read and `web/image-decoder` of a local module can
//! (LLP 1172.008.003).

use crate::{plan::Plan, projection::Page, scroll_start::BoxScript};
use exact_kernel_style::{NodeType, PropId};

/// The decoders run in workers, so they stand outside `exact-pkg/local/`, whose scripts run in the
/// page.
pub(crate) const FILES: &str = "exact-pkg/image-decoder/";
pub(crate) const WORKER: &str = include_str!("image-decoder-worker.js");

const SCRIPT: BoxScript = BoxScript {
    attribute: "<img ",
    source: include_str!("image-decoder.js"),
    holds: |plan, site, node| {
        node.node_type == NodeType::Image as u8
            && crate::plan::first_prop(plan, node, PropId::ImageSource)
                .is_some_and(|b| crate::projection::props::artwork::address(plan, site, b.expr))
    },
    added: "",
    ended: "sources.disconnect();boxes.disconnect();root.removeEventListener('error',failed,true);root.removeEventListener('load',loaded,true);for(const decoder of decoders)decoder.free();/*sources{*/for(const src of answers.keys())URL.revokeObjectURL(src);/*}else{*//*}sources*/",
};

pub(crate) fn has_images(plan: &Plan) -> bool {
    plan.has_pictures() || SCRIPT.selected(plan)
}

pub(crate) fn selected(plan: &Plan) -> bool {
    !plan.facts.modules.image_decoders.is_empty() && has_images(plan)
}

fn with_addresses(plan: &Plan, script: String, embed: bool, standalone: bool) -> String {
    let files = plan.facts.modules.image_decoders.iter();
    let files =
        files.map(|file| crate::resource::quote(&crate::modules::address(plan, file, standalone)));
    // An embedded module finds the files beside itself, also on a page of another origin.
    let script = crate::control_emission::select_template(&script, "embed", embed);
    let script = crate::control_emission::select_template(&script, "sources", plan.has_pictures());
    script.replace(
        "/*decoders*/[]",
        &format!("[{}]", crate::resource::comma(files)),
    )
}

pub(crate) fn embedded(plan: &Plan) -> String {
    with_addresses(plan, SCRIPT.embedded(plan), true, false)
        .replace("/*signal*/stop.signal", "__sig(stop.signal)")
}

/// Puts the script before everything else in the page's element, so that no `error` of an image comes
/// before it.
pub(crate) fn publish(plan: &Plan, page: &mut Page, census: &crate::census::Census) {
    let live = !page.activation.is_empty();
    if census.embed.is_some() || !selected(plan) {
        return;
    }
    let probe = live && plan.has_pictures();
    if !probe && !SCRIPT.wanted(plan, page, census) {
        return;
    }
    let root = crate::embed_build::script_root(census.fragment.as_deref());
    let script = SCRIPT.script(plan, &root, live, "");
    let script = with_addresses(plan, script, false, census.fragment.is_none());
    page.open_with(&script);
}

/// A worker can instantiate a direct-only library even when the page itself
/// imports no app code. Only the module is shared between pictures.
pub(crate) fn compiled(
    app: &std::path::Path,
    plan: &Plan,
    assets: &mut std::collections::BTreeMap<String, Vec<u8>>,
    resolve: &mut crate::ResolveInput,
) -> Result<Vec<String>, String> {
    use crate::app_data::code::{self, CompiledCode};
    use exact_library_build::direct;
    let mut workers = vec![];
    if !has_images(plan) {
        return Ok(workers);
    }
    for (lang, file) in direct::image_decoders(app, code::Host::Web)? {
        let folder = file.parent().unwrap();
        let library = code::compile_code_file(
            app,
            folder,
            lang,
            Some(plan),
            !plan.facts.development,
            None,
            resolve,
        )?;
        let mut extra = vec![];
        let (wasm, adapter, options, wrap) = match library {
            CompiledCode::Plain(bytes) => (bytes, String::new(), "", ""),
            CompiledCode::SwiftWasi(bytes) => {
                let adapter = code::stage_swift_wasm_assets(assets, &mut extra);
                (
                    bytes,
                    format!("import {{adaptSwiftWasm}} from './{adapter}';"),
                    "",
                    ".then(adaptSwiftWasm)",
                )
            }
            CompiledCode::KotlinBrowser {
                wasm,
                import_object,
                js_builtins,
            } => {
                let (adapter, imports) = code::stage_kotlin_browser_assets(
                    &import_object,
                    &js_builtins,
                    assets,
                    &mut extra,
                )?;
                (wasm,format!("import {{adaptKotlinWasm,KOTLIN_WASM_OPTIONS}} from './{adapter}';\nimport {{importObject}} from './{imports}';"),",KOTLIN_WASM_OPTIONS",".then(m=>adaptKotlinWasm(m,importObject))")
            }
        };
        let file = format!("app.{}.wasm", code::hash12(&wasm));
        assets.insert(format!("assets/{file}"), wasm);
        let services = code::decoder_services(assets);
        let direct =
            include_str!("image-decoder-direct.js").replace("IMAGE_DIGEST", direct::IMAGE_DIGEST);
        let js=format!("import {{inspectWasmModule}} from './{services}';\n{adapter}\nconst load=()=>WebAssembly.compileStreaming(fetch(new URL('./{file}',import.meta.url)){options}){wrap};\n{direct}\n{WORKER}");
        let name = code::add_mjs_asset(assets, &mut extra, "image-worker", js.into_bytes());
        workers.push(format!("assets/{name}"));
    }
    Ok(workers)
}
