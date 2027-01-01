//! How a page's script takes over the published document and runs its first turn.
use super::*;
use std::fmt::Write;

/// Where the closing stage finds what this one wrote.
pub(super) struct Boot {
    pub opening: String,
    pub asks: usize,
    pub adopt: usize,
}

/// The events that end a pause, besides those that the app's actions hear. An element's `focus`
/// comes before its `focusin`. Firefox also sends `focus` to the document and the window as a page
/// loads, which ends no pause. The address and the saved states can change from outside the page.
const ENDS: [&str; 18] = [
    "pointerdown",
    "mousedown",
    "touchstart",
    "keydown",
    "beforeinput",
    "input",
    "change",
    "submit",
    "click",
    "focus",
    "focusin",
    "visibilitychange",
    "popstate",
    "hashchange",
    "storage",
    "resize",
    "pageshow",
    "pagehide",
];

/// Install these first, including before the control and router listeners. At the window itself,
/// capture alone need not put a listener first. Only a pause gives `bootStart` a body.
pub(crate) fn listen_before_start(plan: &Plan, page: &mut Page) {
    if !page.boot.paused {
        return;
    }
    let mut ends = ENDS.map(|event| format!("'{event}'")).to_vec();
    for event in crate::events::heard(plan) {
        if !ENDS.contains(&event) {
            ends.push(format!("'{event}'"));
        }
    }
    let routed = page.boot.session_len != 0;
    let listeners = format!(
        concat!(
            "let bootStart{travel};const bootEars=new AbortController(),bootEvent=e=>bootStart?.(e);",
            "{{const options={{capture:true,signal:bootEars.signal}};",
            "for(const type of [{ends}])addEventListener(type,bootEvent,options);{moves}}}",
        ),
        travel = pick(routed, ",bootTravel"),
        ends = crate::resource::comma(ends),
        // A script's `pushState` sends nothing to the window.
        moves = pick(routed, "globalThis.navigation?.addEventListener('navigate',bootEvent,options);"),
    );
    page.shift_activation_view(listeners.len());
    std::sync::Arc::make_mut(&mut page.activation)
        .insert_str(crate::expr::SCRIPT_START.len(), &listeners);
}

/// A normal pageshow belongs to loading the document. Only a return from the history cache
/// ends a pause. Let the first event reach the live page with the value the browser gave it.
/// The early recorder may already have logged that edit alongside an image or another choice.
fn paused(
    (guards, routed): (bool, bool),
    hovers: bool,
    controls: &crate::control::Hooks,
    cold: crate::control::ColdControls,
    draw: &str,
) -> String {
    let forget = crate::control::large_presses::forget(cold);
    let text = controls.activates_early();
    let clear = pick(text, "delete r._ed;");
    let (open, close) = if forget.is_empty() && !text {
        ("", String::new())
    } else {
        ("try{", format!("}}finally{{{clear}{forget}}}"))
    };
    format!(
        concat!(
            "if(coldMatch&&!document.hidden&&!document.querySelector('style[data-exact-viewport-pending]'){allowed}",
            "&&!r._log?.length&&!r._picks?.size&&!r.querySelector(':focus'){still}{clean}){{",
            "r._viewportReveal?.();{late}let rows;const ",
            "later=run=>globalThis.scheduler?.postTask?scheduler.postTask(run,{{priority:'background'}}):setTimeout(run);",
            "bootStart=e=>{{const n=e?.target,t=e?.type;",
            "if(t==='focus'&&!n.localName||t==='pageshow'&&!e.persisted)return;",
            "bootStart=null;bootEars.abort();if(t==='pagehide'&&!e.persisted)return;",
            "const value=n?.value,checked=n?.checked,edit=t==='input'||t==='change';",
            "{remove}{mark}{travel}{open}activate(rows??({draw}));{close}",
            "if((edit||t==='click')&&n.checked!==checked)n.checked=checked;",
            "if(edit&&n.value!==value)n.value=value;}};",
            "later(()=>{{if(!bootStart)return;rows={draw};later(bootEvent);}});",
            "}}else{{bootEars.abort();activate({draw});}}",
        ),
        allowed = pick(guards, "&&!r._refused"),
        late = pick(!forget.is_empty(), "r._late=1;"),
        // Even without a recorder, adoption can find a draft left by a field that lost focus.
        clean = pick(text, "&&![...r.querySelectorAll('input:not([type=checkbox],[type=range]),textarea')].some(n=>n.value!==n.defaultValue)"),
        open = open,
        close = close,
        remove = pick(cold.edits(), "if(edit){const i=r._log?.findLastIndex(([x])=>x===n);if(i>=0)r._log.splice(i,1);}"),
        mark = pick(text, "if(edit)r._ed=e;"),
        travel = pick(routed, "bootTravel=t==='popstate';"),
        still = pick(hovers, "&&!matchMedia('(any-hover:hover)').matches"),
        draw = draw,
    )
}

pub(super) fn activate(
    plan: &Plan,
    (page, census): (&mut Page, &Census),
    (head, js): (&mut String, &mut String),
    controls: &crate::control::Hooks,
    build: Build,
    (instance_slots, adoption_inputs): (
        &crate::routes::InstanceSlots,
        &crate::viewport_list::Adoption,
    ),
    first: Option<&First>,
    (published, boot_validation): (String, &str),
    locals: bool,
    tools: &str,
) -> Checked<Boot> {
    let Build {
        development,
        routed,
        startup,
        launch,
        platform,
        data_module,
        cold_patch,
        cooperative,
        guards,
        focus,
        persisted,
        component_keys,
        restore_controls,
        fast_adopt,
        ..
    } = build;
    // A guard may read a derive, so the caches and the scopes above must exist.
    let foreign = plan.facts.embed_non_doc.get();
    let waits = crate::resource::sources::guards_wait(plan);
    let part = crate::routes::codec::keeps_part(plan);
    let opening = guards.then(|| crate::routes::requests::guard_opening(foreign, waits, part));
    let mut opening = opening.unwrap_or_default();
    let answers = crate::request_answers::enabled(plan, census);
    let asks = js.len();
    let views = guards && data_module && plan.facts.route_options.client_shell;
    if answers {
        let reader = crate::request_answers::reader(
            plan,
            js,
            views,
            page.cold.picks.is_some_and(|p| p.request),
        );
        let read = crate::request_answers::READ;
        opening = format!("{read}{opening}{}", pick(guards, read));
        if views {
            js.push_str(&reader);
        } else {
            opening.insert_str(0, &reader);
        }
    }
    if views {
        js.push_str(&crate::routes::requests::opening_views(
            plan, startup, answers,
        ));
    }
    js.push_if(!startup, &opening);
    if plan.facts.tx_split {
        page.boot.writer.relative_to(js.len());
        js.push_str(crate::region_tx::TX_BOOT_MARK);
    }
    let adopt = js.len();
    let projection = adoption_inputs.projection(plan, published);
    let isolated = !cold_patch
        && (!projection.is_empty() || adoption_inputs.initialize || adoption_inputs.restore_window);
    let defer = isolated
        && platform
        && !adoption_inputs.structural
        && !startup
        && !cooperative
        && !routed
        && !controls.activates_early();
    let (before, after) = if data_module && routed {
        crate::routes::requests::EARLY_TRAVERSAL
    } else {
        ("", "")
    };
    let mut after = after.to_owned();
    let mut adoption = crate::routes::requests::adopt(plan, answers);
    if isolated {
        let capture = locals.then_some(instance_slots);
        adoption_inputs.wire(plan, (head, js), &projection, defer, capture)?;
        if adoption_inputs.window {
            adoption.patch("adopt(r,view());", "publishedView(adopt);")?;
        } else {
            adoption.patch("view()", "publishedView()")?;
        }
    } else if !cold_patch
        && !controls.ordinary
        && (page.cold.reader || page.cold.choice_reader || page.cold.actions())
        && pending_placement(plan)
    {
        // Until the gates run, pending() is false even for a read the document shows
        // as pending. Adopt the first turn's rows before patching can overwrite an edit.
        let cold = pick(
            development,
            "if(globalThis.exactSessionCold)adopt(r,view());else ",
        );
        js.push_str("const commit=commitView;");
        adoption.patch(
            "adopt(r,view());",
            &format!("{cold}commitView=()=>{{commitView=commit;adopt(r,prepared);commit();}};"),
        )?;
        // A refused turn returns before commitView. Disarm it before replay or navigation.
        after.insert_str(0, "commitView=commit;");
    }
    if guards {
        adoption = crate::routes::requests::unless_refused(&adoption, development);
    }
    let traversal = (before, after.as_str());
    if startup {
        page.boot.startup = Some(crate::routes::requests::startup_activation(
            js,
            &adoption,
            launch,
            development,
            crate::route_scroll::places(plan),
            restore_controls,
            page.cold.actions(),
            crate::control::large_presses::forget(page.cold),
            data_module,
            &opening,
            first,
            locals,
            controls,
            traversal,
            tools,
        ));
    } else {
        if !boot_validation.is_empty() {
            let stop = pick(cooperative && !data_module, "bootEars.abort();");
            let _ = write!(js, "try{{{boot_validation}}}catch(error){{{stop}verdict='CommitRefused';turn.error=error;return;}}");
        }
        // Calls share definition keys in the markup until adoption stamps instance keys. So do rows.
        // Without adoption the first turn makes a row again and moves the elements after it, and
        // what a person did there is lost: text, choices, focus. Adoption goes by position, so the
        // first view must be the published one. Restored state changes that view, and a resource
        // counts as pending in the document but not in the first view.
        page.adopts = page.stamp_keys
            && !cold_patch
            && plan.router.is_none()
            && plan.resources.is_empty()
            && !persisted
            && census.fragment.is_none()
            && census.embed.is_none();
        if !cold_patch
            && !component_keys
            && !page.adopts
            && !isolated
            && page.cold.actions()
            && !page.cold.queued
            && !page.deferred_href
            && !crate::projection::nodes::controlled(plan)
            && !focus
            && !platform
            && !crate::world::active_surface_runtime(plan)
            && !routed
        {
            js.push_str("if(r._log?.length");
            js.push_if(development, "||globalThis.exactSessionCold");
            js.push(')');
        }
        if let Some(first) = first {
            js.push_str(traversal.0);
            crate::tx_opt::emit_cold_boot(js, controls, page.cold.actions(), first, traversal.1);
        } else {
            if fast_adopt {
                js.push_str("const coldMatch=!location.search&&!location.hash");
                js.push_if(routed, "&&!(globalThis.navigation?navigation.currentEntry?.getState():history.state)?.router");
                js.push_if(
                    persisted,
                    "&&PERSIST_SLOTS.every(row=>row.saved===persistSnapshot(row.initial))",
                );
                js.push(';');
            }
            if cooperative {
                js.push_str("function activate(rows){const queued=turn.boot;turn.boot=null;if(hidden||!r.isConnected)return false;");
                js.push_if(guards, "if(!r._refused)");
                js.push_str("adopt(r,rows);");
            } else if defer {
                // With no queued press, the first live view can stamp the
                // published rows without running the initializers twice.
                js.push_if(
                    development,
                    "if(globalThis.exactSessionCold)publishedView();",
                );
                js.push_if(development && page.cold.actions(), "else ");
                js.push_if(page.cold.actions(), "if(r._log?.length)publishedView();");
            } else {
                js.push_str(&adoption);
            }
            js.push_if(
                fast_adopt && plan.facts.mounted_refs && focus,
                "mountedReferences([]);",
            );
            js.push_if(plan.facts.worlds.enabled(), "worldStart();");
            js.push_str(traversal.0);
            controls.boot_turn(
                js,
                development,
                platform,
                page.cold.actions(),
                locals,
                traversal.1,
            );
            js.push_if(locals, "publishedLocals=null;");
            if cooperative {
                // The route loader owns the pauses of a shared module and keeps capturing presses
                // until it calls the continuation with the prepared descriptors.
                let view = if isolated { "publishedView" } else { "view" };
                js.push_str("for(const body of queued)turn(body);");
                js.push_str(tools);
                js.push_str("}turn.boot=[];");
                let refused = pick(guards, "r._refused?null:");
                let draw = format!("{refused}{view}()");
                if data_module {
                    write!(js, "const resume=activate.bind(null,{draw});").unwrap();
                    js.push_str(
                        "if(document.currentScript)resume();else return [coldMatch,resume];",
                    );
                } else {
                    // Live pages record their popovers after this script is built.
                    let hovers = crate::events::hover(plan)
                        || crate::tooltip::has_interest(plan)
                        || plan
                            .view_nodes()
                            .any(|(site, _)| crate::projection::styles::manual_tooltip(plan, site));
                    if routed {
                        // At popstate the address and history entry already belong to the destination.
                        // Leave them to the traversal that runs just after the opening turn.
                        head.before("stamp((changed", "if(published||!bootTravel)")?;
                    }
                    if guards {
                        // BroadcastChannel messages do not reach the window.
                        head.after("c.onmessage=e=>{", "bootEvent(e);")?;
                    }
                    js.push_str(&paused(
                        (guards, routed),
                        hovers,
                        controls,
                        page.cold,
                        &draw,
                    ));
                    page.boot.paused = true;
                }
            }
        }
        js.push_if(!cooperative, tools);
        js.push_str("})();</script>");
    }
    Ok(Boot {
        opening,
        asks,
        adopt,
    })
}

fn pending_placement(plan: &Plan) -> bool {
    if plan.resources.is_empty() {
        return false;
    }
    let mut pending = false;
    let inputs = plan
        .regions
        .iter()
        .filter(|r| crate::regions::included(plan, r.parent, r.arm))
        .filter(|r| !waiting_label(plan, r))
        .flat_map(|r| [r.subject, r.key])
        .collect();
    crate::active::view_inputs(plan, inputs, true, |op, id| {
        pending |=
            op == Opcode::PendingResource && !sources::platform(plan, &plan.resources[id as usize]);
    });
    pending
}

// A waiting label occupies the same place as the row it replaces. It has no
// early input of its own and leaves every sibling at its published position.
fn waiting_label(plan: &Plan, region: &exact_plan::RegionsRow) -> bool {
    use exact_kernel_style::NodeType;
    if region.kind != exact_plan::RegionKind::When {
        return false;
    }
    let mut arms = region.arms.iter();
    let (Some(yes), Some(no)) = (arms.next(), arms.next()) else {
        return false;
    };
    let single = |arm| match plan.sole_children(None, Some(arm)) {
        Some(([site], [])) => Some(plan.node(exact_plan::NodesId(*site as u32))),
        _ => None,
    };
    let (Some(first), Some(second)) = (single(yes), single(no)) else {
        return false;
    };
    let text = |node: &exact_plan::NodesRow| {
        node.node_type == NodeType::Text as u8 && node.handlers.is_empty()
    };
    text(&first)
        && (text(&second)
            || crate::plan::direct(plan, region.subject)
                .is_some_and(|op| op.op == Opcode::PendingResource)
                && second.node_type == NodeType::Control as u8)
}
