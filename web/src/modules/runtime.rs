//! The script that a page runs its modules with: the module host, its calls and its streams.

use super::*;

pub(crate) fn runtime(plan: &Plan, census: &crate::census::Census) -> String {
    if !plan.facts.modules.enabled() {
        return String::new();
    }
    let m = &plan.facts.modules;
    // A popup must open in the press handler, even before the module host downloads.
    let mut init = optional(m.browser, || {
        let source =
            include_str!("../../../modules/packages/in-app-browser/web/in-app-browser.mjs")
                .strip_prefix("export ")
                .unwrap();
        let adapter = crate::sanitize::escape_inline_script(&crate::events::compact_script(source));
        format!("const $browser=({adapter})({{root:r}});")
    });
    let host = !m.loaders.is_empty();
    let mut sample = String::from("v=>moduleSample(entry,v)");
    if plan.timers.iter().any(|t| t.change && t.interval_ms == 0) {
        let ordered = stream_tests(plan, |row| exact_core_plan::lossless_stream(plan, row));
        if !ordered.is_empty() {
            let limit = exact_plan_analysis::TIMER_FIRE_LIMIT;
            let ordered = ordered.join("||");
            // A provider can yield its whole burst before the browser runs a zero-delay timeout.
            let drain = include_str!("../lossless-changes.js");
            sample = format!(
                "v=>{{moduleSample(entry,v);if({ordered}){{const limit={limit};{drain}}}}}"
            );
        }
    }
    let mounted = format!("$modReady.then(h=>h.call(ext,op,args,signal,command,{sample}))");
    let direct = "$browser[op](args[0],signal)";
    let (call, stop) = match (m.browser, host) {
        (true, true) => (
            format!("(ext==='{BROWSER}'?{direct}:{mounted})"),
            "{$browser.destroy();$modHost?.destroy();}",
        ),
        (true, false) => (direct.into(), "$browser.destroy();"),
        _ => (mounted, "$modHost?.destroy();"),
    };
    let call = crate::test_hooks::operation_call(plan, "ext", "args", call, "entry");
    let gone = pick(command_answers(plan), "e?.cause==='targetGone'?e.cause:");
    if host {
        init.push_str(&module_host(plan, census));
    }
    let shared = shared_streams(plan);
    let share = optional(!shared.is_empty(), || {
        let fails = crate::media::reads_level(plan);
        let source = select_template(include_str!("../shared-streams.js"), "fails", fails);
        let source = select_template(&source, "slide", plan.facts.route_options.slide);
        init.push_str(&crate::events::compact_script(&source));
        let open = "$modReady.then(h=>h.call(ext,op,args,signal,command,take))".into();
        // A test can answer the call while any of its readers waits.
        let entry = "{capability,live:()=>!signal.aborted}";
        let open = crate::test_hooks::operation_call(plan, "ext", "args", open, entry);
        format!(
            "if({})return moduleShare(entry,(signal,take)=>{open});",
            shared.join("||")
        )
    });
    let [key, sent] = if plan.has_send_keys() {
        ["key,", ",key"]
    } else {
        [""; 2]
    };
    format!(
        "{init}const moduleCode=(e,code=e?.code)=>{gone}typeof code==='string'&&/^[!-~]{{1,64}}$/.test(code)?code:'refused';\
        function moduleRefuse(entry,e){{let code='refused',message='module failure';try{{code=moduleCode(e);message=String(e?.message??e);}}catch{{}}complete(entry.capability,{{kind:'Refused',code,message}});}}\
        function moduleSend({key}idx,ext,op,args,command){{send(idx,[ext,op,command],args{sent});}}\
        function moduleStart(entry){{const {{module:[ext,op,command],args}}=entry.request,{{capability}}=entry;const signal=(entry.controller??=new AbortController()).signal;{share}\
        {call}.then(v=>{{if(!signal.aborted)complete(capability,{{status:200,body:JSON.stringify(v??null)}});}}).catch(e=>{{if(!signal.aborted)moduleRefuse(entry,e);}});}}\
        addEventListener('pagehide',e=>{{if(!e.persisted){stop}}});"
    )
}

/// A test for each stream that several resources read, so that they share the calls they have in
/// common.
fn shared_streams(plan: &Plan) -> Vec<String> {
    stream_tests(plan, |row| {
        let source = plan.sources[row.source.0 as usize].name;
        let readers = plan.resources.iter().filter(|r| r.source == source);
        exact_core_plan::shares_stream(plan, row) && readers.count() > 1
    })
}

fn stream_tests(plan: &Plan, read: impl Fn(&exact_plan::ModulesRow) -> bool) -> Vec<String> {
    let test = |row: &exact_plan::ModulesRow| {
        let (ext, op) = (plan.str(row.extension), plan.str(row.declared));
        format!("ext==={}&&op==={}", quote(ext), quote(op))
    };
    plan.modules
        .iter()
        .filter(|row| read(row))
        .map(test)
        .collect()
}

/// Keep the resources that a turn refreshes until it sends their requests. The gates empty
/// `forced`, and a gate that opens again asks as a refresh does.
pub(crate) fn note_refreshes(plan: &Plan, runtime: String) -> String {
    if !plan.facts.modules.enabled() || shared_streams(plan).is_empty() {
        return runtime;
    }
    let gates = crate::resource::sources::gate_call(&runtime);
    runtime.replace(gates, &format!("moduleRefreshed=new Set(forced);{gates}"))
}

/// Where a page finds a published file. Every page of a `standalone` app with routes has the root.
pub(crate) fn address(plan: &Plan, file: &str, standalone: bool) -> String {
    let routed = standalone && !plan.routes.is_empty();
    format!("{}{file}", if routed { "/" } else { "./" })
}

/// The address of the module that loads the others, in an app that has one.
pub(crate) fn host_address(plan: &Plan) -> Option<String> {
    let modules = &plan.facts.modules;
    let used = modules.enabled() && !modules.host.is_empty();
    used.then(|| address(plan, &modules.host, true))
}

fn module_host(plan: &Plan, census: &crate::census::Census) -> String {
    let m = &plan.facts.modules;
    let standalone = census.embed.is_none() && census.fragment.is_none();
    let import = |file: &str| quote(&address(plan, file, standalone));
    let bound = crate::resource::comma(m.loaders.iter().map(|(ext, path)| {
        if let Some(batches) = m.split.get(ext) {
            let batches = batches.iter().map(|files| {
                let files = files
                    .iter()
                    .map(|(path, integrity)| format!("[{},'{integrity}']", import(path)));
                format!("[{}]", crate::resource::comma(files))
            });
            let batches = crate::resource::comma(batches);
            format!("{}:()=>m.pinnedAll([{batches}])", quote(ext))
        } else if ext == "app" && census.shell_entry.is_some() {
            r#""app":()=>import($appEntry)"#.into()
        } else if let Some(asset) = path.strip_prefix("exact-pkg/local/") {
            use base64::Engine;
            let hex = asset.rsplit('/').next().unwrap().trim_end_matches(".mjs");
            let bytes = (0..hex.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
                .collect::<Vec<_>>();
            let sri = base64::engine::general_purpose::STANDARD.encode(bytes);
            format!("{}:()=>pinned({},'sha256-{sri}')", quote(ext), import(path))
        } else {
            format!("{}:()=>import({})", quote(ext), import(path))
        }
    }));
    let mut configs = m.configs.clone();
    for name in crate::assets::map_images(plan) {
        let (extension, _) = &m.views["exact-map"];
        let urls = &mut configs.entry(extension.clone()).or_default()["images"];
        urls[&name] = crate::assets::url_for(plan, &name).as_ref().into();
    }
    if copies_pictures(plan) && !plan.facts.asset_urls.is_empty() {
        let root = crate::embed_build::root(plan);
        let urls = plan.facts.asset_urls.iter();
        let urls: Value = urls
            .filter(|(name, _)| crate::assets::picture(name).is_some())
            .map(|(name, url)| (name.clone(), format!("{root}{url}")))
            .collect();
        configs.entry("clipboard".into()).or_default()["images"] = urls;
    }
    let configs = crate::sanitize::escape_inline_script(
        &serde_json::to_string(&configs).unwrap_or_else(|_| "{}".into()),
    );
    let views = crate::sanitize::escape_inline_script(
        &serde_json::to_string(&m.views).unwrap_or_else(|_| "{}".into()),
    );
    let grants = quote(&m.grants);
    let host_url = import(&m.host);
    let picker = optional(m.file_input || m.file_drop || m.file_paste, || {
        let folder = m.file_input && exact_core_plan::folder_input(plan);
        let warn = m.file_input && plan.facts.development && exact_core_plan::computed_accept(plan);
        let mut picker = include_str!("../file-picker.js").to_owned();
        for (name, on) in [
            ("warn", warn),
            ("folder", folder),
            ("kinds", folder || warn),
            ("input", m.file_input),
            ("shown", shows_picked(plan)),
            ("shown-embed", shows_picked(plan) && census.embed.is_some()),
        ] {
            picker = select_template(&picker, name, on);
        }
        let client = plan.facts.app_module.client.is_some();
        let picker = select_template(&picker, "client", client);
        let picker = select_template(&picker, "drag", m.file_drop && marks_drop(plan));
        let picker = select_template(&picker, "paste", m.file_paste);
        crate::events::compact_script(&select_template(&picker, "login", m.account_sources))
    });
    let login = pick(m.account_sources, ",login:accountSource");
    let page_sources = pick(
        m.loaders.contains_key("vision") && plan.facts.app_module.client.is_some() && m.app_sources,
        ",pageSources:$pageSources",
    );
    // `saveFile` belongs to the instance that answers `pickFiles` and `shareFiles`.
    let client = plan.facts.app_module.client.is_some() && crate::commands::saves_file(plan);
    let command = if client {
        "function moduleCommand([ext,op,args]){ANSWER(ext==='app'?$pageSources().then(app=>app[op](...args)):$modReady.then(h=>h?.command(ext,op,args))).catch(e=>e?.quiet||console.error('exact: '+op+' did nothing.',e));}"
    } else if m.account_sources {
        "function moduleCommand([ext,op,args]){const gen=accountGen;if(accountHold)return;\
        ANSWER$modReady.then(h=>gen===accountGen&&h?.command(ext,op,args)).catch(e=>e?.quiet||console.error('exact: '+op+' did nothing.',e));}"
    } else {
        "function moduleCommand([ext,op,args]){ANSWER$modReady.then(h=>h?.command(ext,op,args)).catch(e=>e?.quiet||console.error('exact: '+op+' did nothing.',e));}"
    };
    // The next copy waits until this one has ended.
    let answer = pick(crate::commands::orders_copies(plan), "return ");
    let command = command.replace("ANSWER", answer);
    // Only hand the host a view we asked it to mount. It walks the view’s children itself.
    let view_helpers = pick(m.has_views(), "function $modDispatch(node,name,payload){const h=node._modEvents?.[name];if(h){const args=h.moduleArgs?$modHost.decode(payload,h.moduleArgs,name):null;if(h.moduleArgs&&!args)return;h({args,target:node,key:payload,data:payload,value:payload,payload,type:name==='hover'?(payload?'pointerenter':'pointerleave'):name,/*cancel{*/preventDefault(){},/*}else{*//*}cancel*/stopPropagation(){}});}}\
        function $modMountView(node,spec){if(!spec)return;const [tag,props]=spec;node._modSpec=spec;const emit=(n,p)=>$modDispatch(node,n,p);if($modHost){$modHost.mountView(node,tag,props,emit);}else{$modReady.then(h=>{if(!hidden&&node.isConnected&&node._modSpec)h.mountView(node,node._modSpec[0],node._modSpec[1],emit);},()=>{});}}\
        function $modUnmountView(node){if(node._modSpec){delete node._modSpec;$modHost?.unmountView(node);}if(node.children)for(const c of node.children)$modUnmountView(c);}");
    let cancel = crate::commands::reaches_command(plan, "preventDefault");
    let view_helpers = select_template(view_helpers, "cancel", cancel);
    // `playbackLevel` goes on after a failure, which comes as an error in place of a value.
    let sample = select_template(
        "const /*fails{*/fault=v instanceof Error,value=fault?row.value:/*}else{*/value=/*}fails*/row.decode(v);\
        if(turn(()=>{row.value=value;row.pending=false;row.failed=/*fails{*/fault/*}else{*/false/*}fails*/;row.failure=/*fails{*/fault?[moduleCode(v),v.message,'']:/*}else{*//*}fails*/null;})!=='Accepted')throw Error('module sample refused');/*fails{*/LOG/*}else{*//*}fails*/}",
        "fails",
        crate::media::reads_level(plan),
    );
    // This failure does not pass the log of `wire_unhandled_failure_log`.
    let log = optional(plan.facts.development, || {
        let read = crate::resource::comma(&crate::resource::sources::failures(plan).head);
        format!("if(fault&&![{read}].includes(row.family??entry.resource))console.error('exact: unhandled resource failure ['+moduleCode(v)+'] '+v.message);")
    });
    let sample = sample.replace("LOG", &log);
    let events = match plan.module_events.is_empty() {
        true => "{}",
        false => "moduleEvents",
    };
    let settle = crate::routes::slide::settle(plan);
    // The page can retire during the import, before it can cancel a local preload.
    let retired = pick(
        m.loaders.keys().any(|id| id.starts_with("local/")),
        "if(hidden)$modHost.destroy();else ",
    );
    // Start the import after the session script returns. Otherwise V8 can reparse
    // that script to find the source positions of the callers on the stack.
    format!(
        "let $modHost=null;const $modReady=Promise.resolve().then(()=>import({host_url})).then(m=>{{const pinned=m.pinned;$modHost=m.modules({{}},{{{bound}}},{views},{events},{{configs:{configs},grants:{grants}{login}{page_sources}}});{retired}$modHost(r);return $modHost;}});\
        {command}\
        function moduleRequest(ext,op,args){{return {{module:[ext,op],args}};}}\
        function moduleSample(entry,v){{{settle}const row=resources[entry.resource];if(hidden||entry.status!=='Pending'||row?.active!==entry)throw Error('module-cancelled');\
        {sample}{view_helpers}{picker}"
    )
}
