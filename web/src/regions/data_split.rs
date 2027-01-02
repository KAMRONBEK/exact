//! The data split (LLP 1191 D2.3): the documents of a routed app that sends data, or reads data
//! its route addresses (`data_eligible`), share content-addressed modules in place of each
//! carrying its whole activation inline.
//!
//! A document keeps an import map and a small inline boot where its activation was. The boot
//! fetches the shared runtime and route modules at once. Before the controls, a listener
//! holds presses and submissions with the values at each event. Activation adopts the
//! fields (LLP 1177.022 I2). Media events join the queue after the first press or submit.
//! The route manifest starts the runtime, or the boot in a client shell where the browser
//! selects the opening route.
//! The runtime runs the document's, and delivers the held presses in order, once, to the
//! controls still present. A navigation fetches any missing views of its route, including
//! shared views (`data_arms`). Every module is authenticated by the import map's integrity
//! before it runs (I8). A failed fetch refuses the presses held for it (I1). The boot fetches
//! again by itself, and at once when the person uses the page or the browser is back online.
use super::{below::Below, chunk, cold, data_arms::GROUP, Files};
use crate::control::{ColdControls, Inert};
use crate::control_emission::{choose, optional, pick};
use crate::projection::props::artwork::{pressed, Pressed};
use crate::route_loading::{holding, PANES};
use crate::{census::Census, plan::Plan, resource, view_texts};
use exact_kernel_style::PropId;
use exact_plan::RoutesRow;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::Arc;

#[derive(Clone, Copy, Default)]
struct Mouse {
    event: bool,
    offsets: bool,
    source: bool,
}

/// The end of an inline activation; its opening is `crate::expr::SCRIPT_START`.
const SCRIPT_END: &str = "})();</script>";

/// The shared runtime's loader: everything after the route manifest and the shared library.
/// `regionModule` fetches a route's module once, sharing a pending fetch and forgetting a
/// failed one so a later need fetches again. The loader opens the document's routes, and the
/// routes of the visit history restores, then runs the first, handing it the library. The
/// import map, already applied, and the launch script, which the activation reads through its
/// root, leave the document first, so the activation adopts the cold markup, and the text
/// typed into it, as the root's only content. Edits and presses keep their order: the first held
/// press gets back the values its fields held when it was pressed, a later one only the edits made
/// since the press before it, and after the last a field edited since gets what it holds now, each
/// change delivered as the input it was. Any other field keeps what the presses left in it.
/// The browser toggles a checkbox before dispatching its click and rolls it back when the boot
/// cancels the click. Undo the toggle in the saved fields too, so only replay delivers the change.
/// The media events from before the first held press come first.
///
/// A browser forgets a press after a few seconds, and then refuses a popup, the clipboard or
/// full screen. `late` names the controls whose action can need one, and their held press runs
/// only while the browser still remembers one.
fn runtime(
    library: Option<&str>,
    press: &str,
    arrow: &str,
    mouse: Mouse,
    drawings: Pressed,
    checkbox: bool,
    controls: crate::control::ModuleControls,
    media: bool,
    groups: &BTreeMap<&str, Vec<&str>>,
    cooperative: bool,
    deferred: bool,
    shell: bool,
    guards: Option<bool>,
    every_tab: bool,
    contexts: &BTreeMap<String, &str>,
    late: &[String; 3],
    inert: Inert,
    development: bool,
    // The texts of each view by file, for a page whose boot loads texts.
    texts: Option<&str>,
) -> String {
    let submit = controls.submit;
    let guarded = guards.is_some();
    // With guards the session names the views (`GUARDED_START`).
    let restore = optional(!groups.is_empty(), || {
        let names = serde_json::to_string(groups).unwrap();
        let add = pick(!guarded, "for(const r of routes)if(Object.hasOwn(regionGroups,r))for(const g of regionGroups[r])if(!routes.includes(g))routes.push(g);");
        format!("const regionGroups={names};{add}")
    });
    let context = optional(!contexts.is_empty() && !guarded, || {
        let names = serde_json::to_string(contexts).unwrap();
        format!("if(!rs)add([[,{names}[new URLSearchParams(location.search).get('_context')?.split(/[?#]/)[0]]]]);")
    });
    // A shell hands the loader its manifest. Bind the resulting importer to this session.
    let (begin, export, argument) = if shell {
        (
            "let regionOpening=null;export default function(regionScript,routes,door,regionPaths){",
            "",
            ",Object.assign(regionLibrary.bind(null,regionModule),{start:regionLibrary.start})",
        )
    } else {
        (
            "",
            "let regionOpening=null;export default function(regionScript,routes,door){",
            library.map_or("", |_| ",regionLibrary"),
        )
    };
    let remove = "if(map?.type==='importmap')map.remove();r.exactLaunchScript?.remove();regionScript.remove();";
    let (module, start, chosen) = match guards {
        Some(true) => ("[{default:start}]", "start", "start"),
        _ => ("", "regionLibrary.start", ""),
    };
    let open = if guarded {
        format!("{start}(r{argument})")
    } else {
        format!("m.default(r{argument})")
    };
    let saved = optional(!guarded, || {
        let shown = pick(!every_tab, "if(t?.[0]===rs.tab)");
        format!(
            concat!(
                "function add(stack){{if(Array.isArray(stack))for(const e of stack)",
                "if(Object.hasOwn(regionPaths,e?.[1])&&!routes.includes(e[1]))routes.push(e[1])}}",
                "add(rs?.stack);if(Array.isArray(rs?.tabs))for(const t of rs.tabs){shown}add(t?.[1]);",
            ),
            shown = shown
        )
    });
    let wait = pick(cooperative, "async");
    let views = if guarded {
        let grouped = pick(
            !groups.is_empty(),
            ".flatMap(n=>[n,...Object.hasOwn(regionGroups,n)?regionGroups[n]:[]])",
        );
        let views = GUARDED_START
            .replace("/*module*/", module)
            .replace("/*start*/", start)
            .replace("/*argument*/", argument)
            .replace("/*groups*/", grouped)
            .replace("/*chosen*/", pick(!chosen.is_empty(), ";return start"));
        format!("{views}{wait}({chosen})")
    } else {
        format!("{wait}([m])")
    };
    // Keep the capture listener installed between tasks. Read the last draft
    // after the last yield, before activation can publish a new field value.
    let prepare = format!("const [match,resume]={open}??[];if(background&&match)await pause();");
    // A large route can attach its listeners in a later task. Keep the door open until
    // then and take the final snapshot in the same task as the first turn.
    let (before, after, finish) = if deferred {
        let pause = pick(cooperative, YIELD_BOOT);
        let start = format!(";{pause}{remove}const deliver=activate=>{{const ");
        let immediate = if cooperative {
            format!("{{{prepare}deliver(resume);}}")
        } else {
            format!("deliver(()=>{open});")
        };
        let end = format!("}};if(door.defer){{r._boot.start=deliver;{open};}}else {immediate}");
        let resume = "r._boot=null;if(activate?.()===false)return;";
        (start, resume.to_owned(), end)
    } else if cooperative {
        let start = format!(";{YIELD_BOOT}{remove}{prepare}const ");
        (
            start,
            "if(resume?.()===false)return;".to_owned(),
            String::new(),
        )
    } else {
        (",".to_owned(), format!("{remove}{open};"), String::new())
    };
    let write = crate::control::restore_held();
    let unclicked = pick(
        checkbox,
        "if(n.type==='checkbox')for(const v of values)if(v[0]===n)v[2]=!v[2];",
    );
    // A later edit can replace the source of an earlier image. Let activation see only the
    // edits up to the first held entry. Its field snapshot carries the matching log position
    // even when a failed fetch has dropped the first press.
    let rewind = optional(media, || {
        let unclicked = optional(checkbox, || {
            format!("for(const[n,values]of held){unclicked}")
        });
        format!(
            "{unclicked}const first=held[0]?.[1];if(first){{put(first);if(first.end>=0)r._log.length=first.end;}}"
        )
    });
    // `n` stands in the control whose action it runs. A submit button also runs its form's. Some
    // controls take a press through a listener and have no `onclick`, so `others` names them.
    let (late, waits) = if late.iter().all(String::is_empty) {
        (String::new(), "")
    } else {
        let [press, submit, others] = late;
        let why = "exact: a press from before the page was ready did nothing. Its command needs a more recent press.";
        (
            format!("late=n=>{{const at=(e,sites)=>e&&sites&&RegExp(`^[nf]?(${{sites}})(?!\\d)`).test(e._k??e.dataset.k??e.dataset.x);for(let e=n;e&&e!==r;e=e.parentElement){{const form=e.localName==='form'?e:e.type==='submit'&&e.form,late=e!==form&&at(e,'{press}')||at(form,'{submit}');if(late||e.onclick||form||at(e,'{others}'))return late&&!navigator.userActivation?.isActive&&!console.warn('{why}');}}}},"),
            "&&!late(n)",
        )
    };
    // A media event's action can disable or remove a field that the person changed after it.
    // The change still reaches the field's action.
    let (opens, change) = if media {
        let tell = "if(live)n.dispatchEvent(new Event(type,{bubbles:true}));else n['_'+type]?.({type,target:n,stopPropagation(){}});";
        let open = format!("n.isConnected&&!{}", inert.closes(true));
        (
            format!("open=n=>{open},change=(n,value,checked)=>{{{write}const live=open(n);for(const type of['input','change']){tell}}},"),
            "change(n,value,checked);".to_owned(),
        )
    } else {
        let fire =
            "for(const type of['input','change'])n.dispatchEvent(new Event(type,{bubbles:true}));";
        (String::new(), format!("{write}{fire}"))
    };
    format!(
        concat!(
            "{library}const regionLoaded=globalThis.__exactLoaded=new Map(),regionLoads=Object.create(null);{held_texts}",
            "{begin}function regionModule(name){{return regionLoads[name]??={import}",
            ".then({module}=>{{regionLoaded.set(name,m);return m}},e=>{{delete regionLoads[name];throw Object.assign(e,{{path:{path}regionPaths[name]}})}})}}",
            "{export}{take_texts}{views_door}",
            "{history}",
            "{saved}{context}",
            "{restore}return regionOpening??=Promise.all(routes.map(regionModule)).then({views}=>{{",
            "const r={root},held=door.held,map=regionScript.previousElementSibling{before}",
            "now=door.values(),{late}{opens}put=(values,was)=>{{for(const[i,[n,value,checked]]of values.entries())",
            "if({present}(n.value!==value||n.checked!==checked)&&!(was?.[i]?.[1]===value&&was[i][2]===checked)){{",
            "{change}}}}};",
            "r.removeEventListener('click',door,true);{unsubmit}door.held=null;{press}",
            "{complete}{rewind}{after}{redrawn}{early}",
            "let last{initial};for(const[n,values{event}]of held){{{unclicked}put(values,last);last=values;{send}{closed}if(n.isConnected&&r.contains(n)&&!{blocked}{waits}){submit}{arrow}n.{click};}}",
            "if(last)put(now,last);{finish}}},error=>{{regionOpening=null;throw error;}});}}"
        ),
        // A view is there once its texts are. The failure names the file that did not arrive.
        held_texts = pick(texts.is_some(), "let regionTexts;"),
        import = choose(
            texts.is_some(),
            "Promise.all([import(regionPaths[name]),regionTexts.load(name)])",
            "import(regionPaths[name])",
        ),
        module = choose(texts.is_some(), "([m])", "m"),
        path = pick(texts.is_some(), "e.path??"),
        take_texts = texts.map_or_else(String::new, |ids| {
            format!("regionTexts=regionScript.parentElement.exactTexts;Object.assign(regionTexts.ids,{ids});")
        }),
        finish = finish,
        late = late,
        waits = waits,
        opens = opens,
        // The form owns the event, but its field can become disabled before replay.
        blocked = inert.closest(
            choose(submit, "(n.localName==='form'?n.querySelector('[data-submit]')??n:n)", "n"),
            ":disabled:not(fieldset),[inert]",
        ),
        present = pick(!media, "n.isConnected&&"),
        change = change,
        early = pick(
            media,
            "const early=r._media;r._media=null;for(const[,send]of early??[])send();"
        ),
        event = pick(mouse.event || media || !arrow.is_empty(), ",e"),
        press = press,
        arrow = arrow,
        unsubmit = pick(submit, "r.removeEventListener('submit',door,true);"),
        submit = pick(submit, "if(n.localName==='form')n.dispatchEvent(new Event('submit',{bubbles:true,cancelable:true}));else "),
        // The activation can draw an icon again, under the same parent. The new icon has the
        // printed one's key with a prefix.
        // Find it before a media event or a press can change the image again.
        redrawn = pick(
            drawings.redrawn,
            "for(const h of held)if(!h[0].isConnected)h[0]=[...h[3].children].find(c=>c.dataset.k==='svg:'+h[0].dataset.k)??h[0];"
        ),
        send = pick(media, "if(e?.call)e();else "),
        // The first snapshot was restored before activation. Keep any writes its actions made.
        initial = pick(media, "=first"),
        // A press can precede the markup for some fields. Their later edits
        // belong only to snapshots taken after those fields arrived.
        complete = optional(controls.input || controls.textarea || controls.select, || {
            let select = pick(controls.select,
                "n.options?([...n.options].find(o=>o.defaultSelected)??n.options[0])?.value??'':");
            let check = pick(checkbox, "n.type==='checkbox'?n.value:");
            format!("for(const[,values]of held)while(values.length<now.length){{const[n]=now[values.length];values.push([n,{select}{check}n.defaultValue,n.defaultChecked])}}")
        }),
        rewind = rewind,
        unclicked = pick(!media, unclicked),
        closed = pick(
            checkbox && media,
            "if(n.type==='checkbox'&&!open(n))change(n,n.value,!n.checked);else "
        ),
        click = if drawings.any && !mouse.event {
            "click?.()"
        } else {
            crate::active::events::replay_click(mouse.event, mouse.offsets, mouse.source)
        },
        library = library.unwrap_or_default(),
        begin = begin,
        context = context,
        export = export,
        // `exact dev` gives the views that have not loaded their new addresses.
        views_door = pick(
            development,
            "regionScript.parentElement.exactViews={paths:regionPaths,loads:regionLoads,take(paths){Object.assign(regionPaths,paths);this.renewed?.();}};"
        ),
        restore = restore,
        before = before,
        after = after,
        history = pick(
            !guarded || cooperative,
            "const rs=(globalThis.navigation?navigation.currentEntry?.getState():history.state)?.router;",
        ),
        saved = saved,
        views = views,
        root = choose(guarded, "door.root", "regionScript.parentElement"),
    )
}

/// The opening of a client shell with guards. The guards read the session, so the document knows no
/// view that they allow. The loader calls the start only to ask which views the page will draw
/// (`route_requests::opening_views`), and fetches them. The address or the session can change
/// meanwhile, so it asks a new start until no view is missing. The start that then opens the page
/// runs in the same task as the last answer. A refused address replaces the page, and its script
/// with it, so the loader keeps the root.
const GUARDED_START: &str = concat!(
    "async(/*module*/)=>{const r=door.root=regionScript.parentElement;",
    "for(let names;(names=(/*start*/(r/*argument*/,true)??[])/*groups*/.filter(n=>Object.hasOwn(regionPaths,n)&&!regionLoaded.has(n))).length;)",
    "await Promise.all(names.map(regionModule))/*chosen*/}).then(",
);

const YIELD_BOOT: &str = concat!(
    "const pause=()=>globalThis.scheduler?.postTask?scheduler.postTask(()=>{},{priority:'background'}):",
    "new Promise(done=>{const {port1,port2}=new MessageChannel();",
    "port1.onmessage=()=>{port1.close();port2.close();done()};port2.postMessage(0)});",
    "const background=!rs&&!location.search&&!location.hash&&!document.querySelector('style[data-exact-viewport-pending]');",
    "if(background){await pause();if(!r.isConnected)return;}"
);

/// The runtime module's own bindings, which shared code may not read as globals.
const RUNTIME_NAMES: [&str; 5] = [
    "regionPaths",
    "regionOpening",
    "regionLoaded",
    "regionLoads",
    "regionModule",
];

pub(crate) fn in_tab_panel(plan: &Plan, region_id: exact_plan::RegionsId) -> bool {
    let row = plan.region(region_id);
    crate::mode::dom_parent(plan, row.parent, row.arm)
        .is_some_and(|parent| crate::output::is_tabpanel(plan, parent.0 as usize))
}

/// Only a tab panel may defer visits to unloaded routes (LLP 1243.001 D4).
/// An ordinary list can display all the stacks at once.
pub(crate) fn tab_panel_active_expr(
    plan: &Plan,
    region_id: exact_plan::RegionsId,
    scope: &crate::expr::Scope,
) -> Option<String> {
    let (_, depth) = crate::route_scroll::entry_frame(plan, region_id).flatten()?;
    if !in_tab_panel(plan, region_id) {
        return None;
    }
    let tab = scope.item(plan, depth)?;
    Some(format!(
        "typeof globalThis.__exactLoaded==='undefined'||nav[0]==={tab}[0]||{tab}[1].some(e=>globalThis.__exactLoaded.has(e[1]))"
    ))
}

/// The inline boot, around the runtime's address and the document's routes, each with its
/// module, the document's own first. It fetches them all at once. A press on a link navigates
/// natively; any other press is held for the activation with the values its fields held when
/// it was pressed, and a failed fetch refuses the presses held until then. Artwork can be
/// replaced when a shared component mounts or an earlier press changes an image source.
/// Keep its original control. An HTML element inside a drawing keeps its own press.
/// The boot keeps the media events, which do not happen again. A callback carries its own
/// target. Hold it on the root so replay never looks for a replacement when its original
/// element is gone. A guarded page stays out of sight until this start ends (`GUARDED_HEAD`).
fn boot(
    runtime: &str,
    routes: &[(&str, &str)],
    mouse: Mouse,
    drawings: Pressed,
    cold: ColdControls,
    markup: &[u8],
    guarded: bool,
    texts: Option<(&str, bool)>,
) -> (String, String) {
    let imports: String = routes
        .iter()
        .map(|(_, path)| format!(",import({})", resource::quote(path)))
        .collect();
    let names: Vec<_> = routes.iter().map(|(route, _)| *route).collect();
    let names = serde_json::to_string(&names).unwrap();
    let runtime = resource::quote(runtime);
    let start = pick(guarded, "document.body.exactStart=");
    let (setup, load, versioned) = match texts {
        Some((texts, versioned)) => (
            hold_texts(texts),
            format!(",texts.open({names})"),
            versioned,
        ),
        None => Default::default(),
    };
    let open = format!(
        "{start}Promise.all([import({runtime}){imports}{load}]).then(([m])=>m.default(s,{names},d))"
    );
    capture(&setup, &open, mouse, drawings, cold, markup, versioned)
}

/// The boot asks for the texts beside the modules. The session finds the object on the root.
fn hold_texts(texts: &str) -> String {
    format!("const texts=document.currentScript.parentNode.exactTexts={texts};")
}

/// Tries a boot's failed fetch again through its `go`: after half a second, then after twice as
/// long each time up to 32 seconds. The boot declares `t` and `w`, half of the first wait, and its
/// `go` starts the wait over when an event calls it. The boot also listens for the browser to be
/// back online. No `<` stands here, because an inline script escapes it.
pub(crate) const RETRY: &str = "clearTimeout(t),t=setTimeout(go,w*=w>3e4||2),";

/// One attempt runs at a time. Activation removes the boot's script before it changes the page,
/// so an error after that is the app's and is not tried again.
fn capture(
    setup: &str,
    open: &str,
    mouse: Mouse,
    drawings: Pressed,
    cold: ColdControls,
    markup: &[u8],
    versioned: bool,
) -> (String, String) {
    let media = cold.media;
    let logged = cold.media_log && cold.edits();
    // A request answer can add fields to the published markup before the boot runs.
    let mut tags = cold.module_controls;
    for tag in markup.split(|&b| b == b'<').skip(1) {
        tags.include(
            tag.split(|&b| b == b' ' || b == b'>')
                .next()
                .unwrap_or_default(),
        );
    }
    let fields = resource::comma(
        [
            (tags.input, "input:not([type=file])"),
            (tags.select, "select"),
            (tags.textarea, "textarea"),
        ]
        .into_iter()
        .filter_map(|(present, selector)| present.then_some(selector)),
    );
    let values = if fields.is_empty() {
        "[]".to_owned()
    } else {
        format!("[...r.querySelectorAll('{fields}')].map(n=>[n,n.value,n.checked])")
    };
    // The listener can run while the parser is still reading the controls.
    // Imports wait for the answer block and the import map at the end.
    let capture = tags.click || tags.submit;
    let recorder = optional(capture, || {
        format!(
            concat!(
                "<script>{{const s=document.currentScript,r=s.parentNode,d=r._door=e=>{{",
                "if({closed})return;",
                "e.preventDefault();e.stopPropagation();{icon}{point}d.held.push([{pressed},d.values(){event}]);d.go?.()}};",
                "d.values=()=>{snapshot}{values}{end};",
                "{take}{defer}d.held=[];{click}{submit}s.remove()}}</script>"
            ),
            click = pick(tags.click, "r.addEventListener('click',d,1);"),
            submit = pick(tags.submit, "r.addEventListener('submit',d,1);"),
            // Activation removes a control that is not the app's, and a press held on it. Leave the press
            // to the browser, which may send a form. Each control of the app has a key.
            // The browser presses a label's control too, and that press comes here again.
            closed = cold.inert.closest(
                "e.target",
                choose(tags.submit,
                    ":is(button,input,label,form):not([data-k]),a[href],[inert],:disabled:not(fieldset)",
                    ":is(button,input,label):not([data-k]),a[href],[inert],:disabled:not(fieldset)",
                ),
            ),
            snapshot = pick(logged, "Object.assign("),
            end = pick(logged, ",{end:r._log.length})"),
            // The activation finds its delivery on `r._boot`, which holds the media events too.
            defer = pick(cold.deferred, choose(media, "d.defer=true;", "d.defer=r._boot={};")),
            take = pick(media, "r._boot=send=>d.held?.[0]&&d.held.push([r,d.values(),send]);"),
            icon = pick(
                drawings.fallback,
                "const t=e.target,a=t.click?t.matches('img')&&t:t.closest('svg[data-k]'),n=a&&a.closest('button,[role]:not([role=img])')||a||t;"
            ),
            point = crate::active::events::hold_point(mouse.offsets),
            pressed = if drawings.fallback { "n" } else { "e.target" },
            event = match (drawings.redrawn, mouse.event) {
                (true, _) => ",e,n.parentNode",
                (_, true) => ",e",
                _ => "",
            },
            values = values,
        )
    });
    let door = choose(capture, "r._door", "{held:[],values:()=>[]}");
    let boot = format!(
        concat!(
            "<script>{{{setup}let s=document.currentScript,r=s.parentNode,d={door},w,o,t,",
            "go={wake}e=>{{if(e)w=250;o||={open}.catch(e=>{{{refuse}console.error(e);",
            "{gone}if(s.isConnected)o=0,{retry}['online','keydown','pointerdown','input'].map(n=>addEventListener(n,go,{{once:1}}))}})}};",
            "{clear}{defer}go(1)}}</script>"
        ),
        setup = setup,
        door = door,
        open = open,
        wake = pick(capture, "d.go="),
        clear = pick(capture, "delete r._door;"),
        defer = pick(!capture && cold.deferred, "d.defer=r._boot={};"),
        refuse = pick(capture, choose(media, "d.held&&=d.held.filter(x=>x[2]?.call);", "d.held=[];")),
        gone = pick(versioned, "if(e.gone){document.querySelector('style[data-exact-texts]')?.remove();r.removeEventListener('click',d,1);r.removeEventListener('submit',d,1);return}"),
        retry = RETRY,
    );
    (recorder, boot)
}

const LAUNCH_CODEC: &str = "document.currentScript.parentElement.exactLaunchScript.exactLaunch";

/// Move the session's URL reader to the boot unless an early request of the document already
/// supplies it (`LAUNCH_CODEC`).
pub(crate) fn shell_codec(plan: &Plan, launch: bool, activation: &mut String) -> String {
    let encoder = pick(crate::routes::prelude_encodes(plan), ",urlEncode");
    let decoder = pick(crate::route_window::decodes(plan), ",urlDecode");
    let names = format!("routeRows,paramNames,routePathname,routeURL{encoder}{decoder}");
    if !launch {
        activation.push_str(&format!("const {{{names}}}=r.codec;"));
    }
    let prelude = crate::routes::url_prelude(plan);
    format!("document.currentScript.parentElement.codec=(()=>{{{prelude}return{{{names}}}}})()")
}

fn shell_boot(
    plan: &Plan,
    census: &Census,
    runtime: &str,
    manifest: &str,
    codec: &str,
    mouse: Mouse,
    drawings: Pressed,
    cold: ColdControls,
    markup: &[u8],
    hides: bool,
    below: &Below,
    start: Option<&str>,
    texts: Option<&str>,
) -> (String, String) {
    let continuation = super::continuation_declaration(runtime);
    let manifest = crate::sanitize::escape_inline_script(manifest);
    let mut setup = format!("{continuation}const regionPaths={manifest};const codec={codec};");
    // Only stack views can draw an ancestor on a direct visit.
    let parents = if !super::draws_stack(plan) {
        String::new()
    } else {
        let root = crate::routes::first_root(plan).unwrap();
        // A literal can own a captured parent's URL. The formatter checks ownership.
        let check = pick(
            plan.facts.route_options.reserve_literals && crate::routes::has_pattern_shell(plan),
            "if(p.parts.some(k=>k.startsWith(':')))try{codec.routePathname(p,d.params)}catch{continue}",
        );
        // A peer stands in place of its tab's first screen.
        let (first, next) = match crate::routes::has_peers(plan) {
            true => ("d.row.peer?null:", "p.peer?null:"),
            false => ("", ""),
        };
        format!("const rows=codec.routeRows;for(let p=d.row.notfound?rows[{root}]:{first}rows[d.row.parent];p;p={next}rows[p.parent]){{{check}names.push(p.name)}}")
    };
    let roots: String = below
        .drawn_roots()
        .map(|name| {
            format!(
                "names.includes({0})||names.push({0});",
                resource::quote(name)
            )
        })
        .collect();
    let start = start.map(resource::quote).unwrap_or_default();
    // Only the session can tell whether a guard allows the page.
    let refusable: Vec<_> = plan
        .routes
        .iter()
        .map(|row| plan.str(row.name))
        .filter(|name| super::eligibility::refusable(plan, name))
        .collect();
    let asks = optional(!refusable.is_empty(), || {
        let names = serde_json::to_string(&refusable).unwrap();
        format!("if({names}.includes(d.row.name))return[{start}];")
    });
    let first = optional(!start.is_empty(), || format!("{start},"));
    setup.push_str(&format!(
        "const opening=()=>{{const d=codec.routeURL(location.pathname+location.search,true),names=[{first}d.row.name];{asks}{parents}{roots}return names}};"
    ));
    let start = pick(hides, "document.body.exactStart=");
    let mut inspect = "";
    let load = if let Some(texts) = texts {
        setup.push_str(&hold_texts(texts));
        ",texts.open(names)".to_owned()
    } else if crate::texts::separate(plan, census) {
        inspect = crate::texts::COLD_PREVIEW;
        let read =
            crate::texts::fetch_opening(plan, census).expect("the session admitted its picker");
        format!(",{read}")
    } else {
        String::new()
    };
    let open = format!(
        concat!(
            "Promise.resolve().then(()=>{{{inspect}let names;try{{names=opening()}}",
            "catch(e){{r.removeEventListener('click',d,1);{unsubmit}r.textContent=JSON.stringify(e);return}}",
            "return Promise.all([import(regionContinuation),...names.map(n=>import(regionPaths[n])){load}])",
            ".then(([m])=>m.default(s,names,d,regionPaths))}})"
        ),
        unsubmit = pick(cold.module_controls.submit, "r.removeEventListener('submit',d,1);"),
        inspect = inspect,
        load = load,
    );
    capture(
        &setup,
        &format!("{start}{open}"),
        mouse,
        drawings,
        cold,
        markup,
        texts.is_some() && crate::texts::requested(plan),
    )
}

/// `route` and the routes it is declared under, up to its tab or a peer, and the first root under a
/// not-found route. A page beside the tabs opens above the first root too (`opened_stack`).
pub(crate) fn chain<'p>(plan: &'p Plan, route: usize) -> Vec<&'p str> {
    // A tab or a peer starts a stack, also when it is declared under a page.
    let starts = |row: &RoutesRow| row.tab || crate::routes::peer_tab(row).is_some();
    let parent = |row: &RoutesRow| row.parent.filter(|_| !starts(row)).map(|p| p.0 as usize);
    let row = &plan.routes[route];
    let mut chain = vec![plan.str(row.name)];
    let mut below = match row.notfound {
        true => crate::routes::first_root(plan),
        false => parent(row),
    };
    while let Some(at) = below {
        let row = &plan.routes[at];
        chain.push(plan.str(row.name));
        below = parent(row);
    }
    chain
}

/// Whether a routed app's documents share modules: the data rule admits it, and they serve
/// more than one authored route, so that a split has something to share. The compiler says
/// whether it wrote the `notfound` route, having merged every file the app loads.
pub(crate) fn admitted(
    plan: &Plan,
    documents: &[(String, String)],
    map: &contract::SourceMap,
) -> bool {
    if plan.facts.route_options.client_shell {
        return shell_blockers(plan).is_empty();
    }
    let written = map.wrote_notfound();
    #[cfg(test)]
    let written = written && !plan.facts.publication_work.count_written_notfound;
    shares(plan, documents, written) && super::data_eligible(plan)
}

/// Every rule of the plan's own that keeps a client shell's views in its one script.
pub(crate) fn shell_blockers(plan: &Plan) -> Vec<&'static str> {
    let stands = !crate::routes::activated(plan, false) || crate::routes::standalone(plan);
    let mut rules = holding([
        (
            plan.routes.iter().filter(|r| !r.notfound).nth(1).is_none(),
            "The app has one route",
        ),
        (stands, "No action or link moves between the routes"),
        (crate::routes::split::selected(plan), PANES),
    ]);
    rules.extend(super::data_blockers(plan));
    rules.extend(crate::drawing::Drawings::data_blockers(plan));
    rules
}

/// Whether documents serve more than one authored route, or at least two concrete
/// documents of a `pages="@static"` route (`LLP 1243.001` D4). Concrete entries of a
/// non-`pages=` route remain unsplit, and a compiler-written `notfound` route when
/// `written` (LLP 1116.009 D2) is not counted as an authored route.
fn shares(plan: &Plan, documents: &[(String, String)], written: bool) -> bool {
    #[cfg(test)]
    if plan.facts.publication_work.count_data_documents {
        return documents.len() > 1;
    }
    let fallback = plan.route_index().fallback();
    let mut routes = documents.iter().filter_map(|(url, _)| {
        let route = plan.route_pattern(url).or(fallback)?;
        (!written || !plan.routes[route].notfound).then_some(route)
    });
    let Some(first) = routes.next() else {
        return false;
    };
    routes.any(|r| r != first || crate::static_pages::is_static_pages_route(plan, &plan.routes[r]))
}

/// Whether a published route module holds a view.
pub(crate) fn holds_view(module: &[u8]) -> bool {
    let export = super::data_arms::ARM_EXPORT.as_bytes();
    module.windows(export.len()).any(|at| at == export)
}

/// The place of each document's script in the document, and the scripts that stand outside it.
pub(crate) type Scripts<'a> = (
    &'a BTreeMap<String, Range<usize>>,
    &'a crate::route_documents::Modules,
);

fn activation_body<'a>(
    html: &'a [u8],
    range: Range<usize>,
    outside: Option<&'a Arc<String>>,
    file: &str,
) -> Result<&'a str, String> {
    let inside = || std::str::from_utf8(html.get(range)?).ok();
    (outside.map(|script| script.as_str()))
        .or_else(inside)
        .and_then(|activation| activation.strip_prefix(crate::expr::SCRIPT_START))
        .and_then(|rest| rest.strip_suffix(SCRIPT_END))
        .ok_or_else(|| format!("Expected one emitted script for the activation in {file}"))
}

fn route_module(body: &str, _census: &Census) -> String {
    #[cfg(test)]
    crate::census::record_visit(&_census.publication_work.route_modules);
    #[cfg(test)]
    if _census.publication_work.evaluate_in_data_module {
        return format!("export default function(r){{{body}eval('0');}}");
    }
    format!("export default function(r){{{body}}}")
}

pub(crate) const APP_IMPORT: &str = "regions/app";

// The listener stays in each module and the capture and stamp functions can
// move to the library. Match comments so a field's label can quote a hook.
// The documents tell which parts for early media events they need (`crate::media::parts`).
fn select_parts<'a>(
    source: &'a str,
    moved: bool,
    media: &[(&str, bool)],
    app: Option<&str>,
) -> Result<std::borrow::Cow<'a, str>, String> {
    let rest = [
        ("split-blur", moved),
        ("split-reads", false),
        ("split-start", false),
    ];
    let parts = || media.iter().copied().chain(rest);
    let app = app.filter(|path| source.contains(path));
    if app.is_none() && !parts().any(|(name, _)| source.contains(&format!("/*{name}{{*/"))) {
        return Ok(source.into());
    }
    let allocator = oxc_allocator::Allocator::default();
    let parsed = oxc_parser::Parser::new(&allocator, source, oxc_span::SourceType::mjs())
        .with_options(oxc_parser::ParseOptions {
            allow_return_outside_function: true,
            ..Default::default()
        })
        .parse();
    if let Some(error) = parsed.diagnostics.first() {
        return Err(format!("A route session does not parse: {error:?}"));
    }
    let mut cuts = Vec::new();
    for comment in &parsed.program.comments {
        let start = comment.span.start as usize;
        let body = comment.span.end as usize;
        let mark = &source[start..body];
        if let Some((name, keep)) = parts().find(|(name, _)| mark == format!("/*{name}{{*/")) {
            let close = format!("/*}}{name}*/");
            let end = source[body..]
                .find(&close)
                .ok_or_else(|| format!("Missing end of {name}"))?;
            let end = body + end..body + end + close.len();
            if keep {
                cuts.extend([start..body, end]);
            } else {
                cuts.push(start..end.end);
            }
        }
    }
    // Only the document names the version. Replace the specifier of a real import,
    // leaving quoted examples and inline activations without an import map alone.
    let mut points = Vec::new();
    if let Some(path) = app {
        let address = resource::quote(&format!("/{path}"));
        for import in &parsed.module_record.dynamic_imports {
            let span = import.module_request;
            if span.source_text(source) == address {
                points.push((span.start as usize, resource::quote(APP_IMPORT)));
                cuts.push(span.start as usize..span.end as usize);
            }
        }
    }
    Ok(super::data_library::splice(source, 0..source.len(), &points, &cuts).into())
}

/// Splits every document whose activation was emitted in module form. A route whose
/// documents emitted different activations keeps them inline, bound to their own script.
pub(crate) fn split(
    plan: &Plan,
    documents: &[(String, String)],
    (activations, outside): Scripts<'_>,
    files: &mut Files,
    census: &mut Census,
    import_map: &mut crate::chunk_api::ImportMap,
) -> Result<crate::native_route::SplitOutcome, String> {
    let mut outcome = crate::native_route::SplitOutcome::default();
    let fallback = plan.route_index().fallback();
    let mut routes: BTreeMap<&str, (Option<Arc<String>>, bool)> = BTreeMap::new();
    let mut placed = Vec::new();
    let shell = census.shell_codec.is_some();
    // The documents of a shell share a start, unless only one of them sends a request at once.
    let names: Vec<_> = (0..documents.len())
        .map(|i| format!("{START}{i}"))
        .collect();
    let mut starts = BTreeMap::new();
    let mut read = BTreeMap::new();
    for (url, file) in documents {
        let Some(range) = activations.get(file) else {
            continue;
        };
        let index = plan
            .route_pattern(url)
            .or(fallback)
            .ok_or_else(|| format!("{file} serves no route"))?;
        let route = plan.str(plan.routes[index].name);
        let script = outside.get(file);
        let address = script.map(Arc::as_ptr);
        let (module, key) = if let Some((module, key)) = address.and_then(|id| read.get(&id)) {
            (Arc::clone(module), if shell { *key } else { route })
        } else {
            let html = files.get(file).ok_or("Missing data split document")?;
            let body = activation_body(html, range.clone(), script, file)?;
            let module = Arc::new(route_module(body, census));
            let key = if shell {
                let same = routes
                    .iter()
                    .find(|(_, row)| row.0.as_ref() == Some(&module));
                same.map_or(names[routes.len()].as_str(), |(key, _)| *key)
            } else {
                route
            };
            if let Some(id) = address {
                read.insert(id, (module.clone(), key));
            }
            (module, key)
        };
        if shell {
            starts.insert(file.as_str(), key);
        }
        let (shared, agrees) = routes.entry(key).or_insert((None, true));
        *agrees &= shared.as_ref().is_none_or(|first| *first == module);
        shared.get_or_insert(module);
        placed.push((file.clone(), index, range.clone()));
    }
    drop(read);
    let modules: BTreeMap<_, _> = routes
        .into_iter()
        .filter_map(|(route, (module, agrees))| Some((route, module.filter(|_| agrees)?)))
        .collect();
    let mut views = BTreeMap::new();
    let mut kept = census.kept_split.take();
    let mut shared = if shell || modules.len() > 1 {
        super::data_library::share(&modules, &RUNTIME_NAMES, true, kept.as_mut())?
    } else {
        None
    };
    let mut split = None;
    if let Some((library, rest)) = &shared {
        split = super::data_arms::split(library, rest, &mut views, plan, census, kept.as_mut())?;
        // The entries of a table stand apart only for views to take them.
        if views.is_empty() && !shell && library.contains(super::derive_tables::APART) {
            shared = super::data_library::share(&modules, &RUNTIME_NAMES, false, None)?;
            if let Some((library, _)) = &shared {
                super::data_arms::parses(library)?;
            }
        }
    }
    census.kept_split = kept;
    let (library, mut modules) = match shared {
        Some((library, mut modules)) => {
            let mut library = split.unwrap_or(library);
            if !views.is_empty() {
                share_start(&mut library, &mut modules)?;
            }
            #[cfg(test)]
            if census.publication_work.duplicate_data_runtime {
                modules.values_mut().for_each(|m| m.push_str(&library));
            }
            (Some(library), modules)
        }
        None => (
            None,
            modules
                .into_iter()
                .map(|(name, module)| (name, Arc::unwrap_or_clone(module)))
                .collect(),
        ),
    };
    let moved = !views.is_empty();
    let guarded = shell && !plan.route_guards.is_empty();
    let mut apart = false;
    if shell {
        if !moved {
            return Ok(outcome);
        }
        apart = modules.len() > 1;
        if guarded {
            // A start that `share_start` left in the module of a view cannot run before the guards
            // answer.
            let shared = library
                .as_ref()
                .is_some_and(|l| l.starts_with(SHARED_START));
            if !apart && !shared {
                return Ok(outcome);
            }
        }
        // One start is a part of every view's module. Different ones have modules of their own.
        let start = match apart {
            true => String::new(),
            false => std::mem::take(&mut modules).into_values().next().unwrap(),
        };
        let views = plan
            .routes
            .iter()
            .map(|r| (plan.str(r.name), start.clone()));
        modules.extend(views);
    }
    let mut media = false;
    let mut controls = crate::control::ModuleControls::default();
    let mut sources = false;
    let mut deferred = false;
    for (file, index, _) in &placed {
        if modules.contains_key(plan.str(plan.routes[*index].name)) {
            if let Some(cold) = census.cold_documents.get(file) {
                media |= cold.media;
                let page = cold.module_controls;
                if page.click || page.submit {
                    controls.submit |= page.submit;
                    controls.input |= page.input;
                    controls.select |= page.select;
                    controls.textarea |= page.textarea;
                }
                deferred |= cold.deferred;
                sources |= cold.early.sources;
            }
        }
    }
    // A turn that waits for a view holds reads only if some document can send one early.
    let mut texts = library.iter().chain(modules.values());
    let reads = moved && texts.any(|text| text.contains(crate::routes::requests::EARLY_READ));
    let mut early = crate::media::parts(media, false, sources).to_vec();
    early.extend([("split-reads", reads), ("split-start", true)]);
    early.extend(view_texts::parts(true));
    let standalone = &plan.facts.app_module;
    let providers = &plan.facts.modules;
    let app = if providers.bundled_app_ts {
        Some(providers.loaders["app"].as_str())
    } else {
        standalone
            .typescript
            .then_some(standalone.asset_path.as_str())
    };
    let mut library = library
        .as_deref()
        .map(|text| select_parts(text, moved, &early, app))
        .transpose()?;
    if let Some(library) = library.as_mut().filter(|_| guarded && !apart) {
        *library = ask_first(library)?.into();
    }
    let mut texts = (view_texts::form(plan, census.data_regions) == view_texts::Form::Boot)
        .then(|| view_texts::Texts::new(plan));
    let mut keys = BTreeMap::new();
    if let (Some(texts), Some(library)) = (&texts, &library) {
        keys.insert(view_texts::START, texts.keys(library)?);
    }
    let mut region_files = Files::new();
    let mut templates = BTreeMap::new();
    for (route, module) in &mut modules {
        if let Some(view) = views.get(*route) {
            module.push_str(view);
        }
        let mut module = select_parts(module, moved, &early, app)?.into_owned();
        if guarded && route.starts_with(START) {
            module = ask_first(&module)?;
        }
        if let Some(texts) = &texts {
            // The start of a document is there before any view.
            let name = pick(!route.starts_with(START), *route);
            let read: &mut BTreeSet<_> = keys.entry(name).or_default();
            read.extend(texts.keys(&module)?);
        }
        templates.insert(*route, chunk(&mut region_files, module));
    }
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for (name, view) in &views {
        let name = name.as_str();
        if let Some(group) = name.strip_prefix(GROUP) {
            let module = select_parts(view, true, &early, app)?.into_owned();
            if let Some(texts) = &texts {
                keys.insert(name, texts.keys(&module)?);
            }
            templates.insert(name, chunk(&mut region_files, module));
            for member in group.split('+') {
                groups.entry(member).or_default().push(name);
            }
        }
    }
    if let Some(texts) = &mut texts {
        let start = keys.remove(view_texts::START).unwrap_or_default();
        texts.add(view_texts::START, &start);
        for (name, keys) in &keys {
            texts.add(name, &(keys - &start));
        }
    }
    // No page runs this file, so it joins the others after their digests are taken.
    let mut sites = Files::new();
    if census.development {
        let table = serde_json::to_string(&std::mem::take(&mut census.sites)).unwrap();
        templates.insert(SITES, chunk(&mut sites, table));
    }
    let manifest = serde_json::to_string(&templates).unwrap();
    let drawings = pressed(plan);
    let mouse = Mouse {
        event: drawings.in_control || plan.takes_mouse_record(),
        offsets: plan.uses_mouse_offsets(),
        source: crate::active::events::reads_click_source(plan),
    };
    let checkbox = plan.view_nodes().any(|(site, _)| {
        let kind = crate::projection::props::literal(plan, site, PropId::Type);
        matches!(kind.as_deref(), Some("checkbox" | "switch"))
    });
    let late = shell.then(|| crate::control::large_presses::late_presses(plan));
    let cooperative = census.cooperative_boot;
    let below = Below::new(plan, census);
    let mut contexts = below.contexts();
    contexts.retain(|_, name| views.contains_key(*name));
    let press = crate::press_keys::held(plan, false).unwrap_or_default();
    // The one document of a shell names the files of every view, any other document its own.
    let ids = (texts.as_ref()).map(|texts| match shell {
        true => "{}".to_owned(),
        false => serde_json::to_string(&texts.ids).unwrap(),
    });
    let mut source = runtime(
        library.as_deref(),
        &press,
        plan.facts.tab_keys.replay_arrow(),
        mouse,
        drawings,
        checkbox,
        controls,
        media,
        &groups,
        cooperative,
        deferred,
        shell,
        guarded.then_some(apart),
        shell && super::every_tab(plan),
        &contexts,
        &late.unwrap_or_default(),
        Inert::for_plan(plan),
        census.development,
        ids.as_deref(),
    );
    if !shell {
        source.insert_str(0, &format!("const regionPaths={manifest};"));
    }
    let runtime = chunk(&mut region_files, source);
    let integrity = cold::integrity(region_files.keys().map(String::as_str));
    #[cfg(test)]
    let integrity = {
        let mut integrity = integrity;
        if census.publication_work.omit_data_integrity {
            integrity.remove(&format!("/{}", templates.values().next().unwrap()));
        }
        integrity
    };
    let map = cold::Map::new(integrity, app.map(|path| (APP_IMPORT, path)));
    let mut entries = serde_json::Map::new();
    for (file, index, range) in placed {
        let html = files.get_mut(&file).ok_or("Missing data split document")?;
        let route = plan.str(plan.routes[index].name);
        let cold = census
            .cold_documents
            .get(&file)
            .copied()
            .unwrap_or_default();
        let Some(template) = templates.get(route) else {
            // Give the inline activation the same root as the module.
            let mut parts = crate::media::parts(cold.media, true, cold.early.sources).to_vec();
            parts.extend(view_texts::parts(false));
            let body = activation_body(html, range.clone(), outside.get(&file), &file)?;
            let (start, open) = if texts.is_some() {
                ("<script>(async()=>{", crate::texts::open(plan, census)?)
            } else {
                (
                    crate::expr::SCRIPT_START,
                    "document.currentScript.remove();".into(),
                )
            };
            let inline = format!(
                "{start}const r=document.currentScript.parentElement;{open}{press}{}{}",
                select_parts(body, false, &parts, None)?,
                SCRIPT_END
            );
            html.splice(range, inline.bytes());
            if cold.media {
                // The rest of the document can quote the hooks that go with the boot.
                let text = std::str::from_utf8(html).map_err(|error| error.to_string())?;
                let (before, rest) = text
                    .split_once(crate::control::RECORDER)
                    .ok_or("Missing recorder of early media events")?;
                let recorder = rest.split("</script>").next().unwrap_or_default();
                let start = before.len() + crate::control::RECORDER.len();
                let range = start..start + recorder.len();
                let recorder = recorder
                    .replace(crate::media::HELD, "")
                    .replace(crate::media::HELD_SUBMIT, "");
                html.splice(range, recorder.bytes());
            }
            continue;
        };
        // Its own module, and the module of each route below it that holds a view of its own.
        let mut routes: Vec<(&str, &str)> = vec![];
        for name in chain(plan, index).into_iter().chain(below.routes(index)) {
            let Some(path) = templates.get(name) else {
                continue;
            };
            let named = routes.iter().any(|(key, _)| *key == name);
            if routes.is_empty() || !named && views.contains_key(name) {
                routes.push((name, path));
            }
            for &group in groups.get(name).into_iter().flatten() {
                if !routes.iter().any(|(key, _)| *key == group) {
                    routes.push((group, &templates[group]));
                }
            }
        }
        let markup = &html[..range.start];
        let mouse = Mouse {
            event: mouse.event || plan.facts.tab_keys.menus(),
            ..mouse
        };
        let guarded = !plan.route_guards.is_empty() && {
            let markup = String::from_utf8_lossy(markup);
            let mut heads = crate::routes::requests::GUARDED_HEADS.iter();
            heads.any(|head| markup.contains(head))
        };
        let (recorder, boot) = if let Some(codec) = &census.shell_codec {
            let codec = if cold.launch { LAUNCH_CODEC } else { codec };
            let start = starts.get(file.as_str()).copied().filter(|_| apart);
            let names = texts.iter().flat_map(|t| t.ids.keys().map(String::as_str));
            let object = (texts.as_ref()).map(|t| t.object(names, None, census));
            let object = object.transpose()?;
            shell_boot(
                plan,
                census,
                &runtime,
                &manifest,
                codec,
                mouse,
                drawings,
                cold,
                markup,
                guarded,
                &below,
                start,
                object.as_deref(),
            )
        } else {
            let names = routes.iter().map(|(name, _)| *name);
            let names = names.chain([view_texts::START]);
            let object = (texts.as_ref()).map(|t| t.object(names, None, census));
            let object = object.transpose()?;
            boot(
                &runtime,
                &routes,
                mouse,
                drawings,
                cold,
                markup,
                guarded,
                object
                    .as_deref()
                    .map(|js| (js, crate::texts::requested(plan))),
            )
        };
        map.attach(import_map, &file, range.start + recorder.len());
        let position = if recorder.is_empty() {
            None
        } else {
            let text = std::str::from_utf8(markup).map_err(|error| error.to_string())?;
            let (_, body) = text
                .split_once("</head><body")
                .ok_or("Missing document body")?;
            let (_, mut content) = body.split_once('>').ok_or("Missing document content")?;
            // The login listener must route an implicit click before we record the submit.
            while let Some(script) = content.strip_prefix("<script") {
                (_, content) = script
                    .split_once("</script>")
                    .ok_or("Unclosed control script")?;
            }
            Some(markup.len() - content.len())
        };
        html.splice(range, map.markup.bytes().chain(boot.bytes()));
        if let Some(start) = position {
            html.splice(start..start, recorder.bytes());
        }
        entries.insert(
            file.clone(),
            serde_json::json!({"template": format!("/{template}"), "press": false, "route": route}),
        );
        outcome.scripted.push(file);
    }
    if outcome.scripted.is_empty() {
        return Ok(outcome);
    }
    let mut manifest = super::manifest(plan, &templates, entries);
    manifest["continuation"] = format!("/{runtime}").into();
    manifest["press"] = serde_json::Value::Null;
    manifest["shared_url"] = serde_json::Value::Null;
    manifest["data"] = true.into();
    if shell {
        manifest["client_shell"] = true.into();
    }
    census.regions = Some(manifest);
    files.append(&mut region_files);
    files.append(&mut sites);
    if let Some(mut texts) = texts {
        texts.publish(files);
    }
    Ok(outcome)
}

/// Different views give otherwise identical modules different hashes. Publish their
/// common startup once, leaving the call in place so only the opening route runs it.
fn share_start(library: &mut String, modules: &mut BTreeMap<&str, String>) -> Result<(), String> {
    let Some(start) = modules.values().next() else {
        return Ok(());
    };
    if !modules.values().all(|module| module == start) {
        return Ok(());
    }
    let activation = super::data_library::read(start)?;
    if activation
        .globals
        .iter()
        .any(|(name, _)| RUNTIME_NAMES.contains(&name.as_str()))
    {
        return Ok(());
    }
    let function = start
        .strip_prefix("export default ")
        .ok_or("Missing route activation")?;
    library.insert_str(0, &format!("regionLibrary.start={function};"));
    for module in modules.values_mut() {
        *module = concat!(
            "export default function(r,regionLibrary){",
            "return regionLibrary.start.call(this,r,regionLibrary)}"
        )
        .into();
    }
    Ok(())
}

/// The name of the development page's table of source positions among the views.
pub(crate) const SITES: &str = "$sites";
/// The names under which a client shell publishes the starts of its documents if they differ.
const START: &str = "$start:";
const SHARED_START: &str = "regionLibrary.start=function";

/// The declarations of a start that act on the page: they import the module host, open the channels
/// between windows, start the worker that signs in, open the sends that outlast the page, and watch
/// the clock.
const ACTING: [&str; 6] = [
    "const keptMutationAdapters",
    "const $modReady=",
    "let routeWinBc=",
    "const accountChannel=",
    "const clientWorker",
    "const wallStop=",
];

/// Moves what the start in `source` runs before its question (`route_requests::OPENING`) to after
/// it, so that a start that is only asked attaches no listener, claims no request and changes no
/// page. The declarations that the question can read stay, and so do the loops and the `try` that
/// fill them. `turn.listen` still runs before the moved listeners: an arrival must end the old wait
/// for a view before the router's listener begins a new one, and Chromium calls the listeners of
/// `navigation` in the order they were added, capturing or not.
fn ask_first(source: &str) -> Result<String, String> {
    use oxc_ast::ast::{ExportDefaultDeclarationKind as Default, Expression, Statement};
    use oxc_span::GetSpan;
    let allocator = oxc_allocator::Allocator::default();
    let parsed = oxc_parser::Parser::new(&allocator, source, oxc_span::SourceType::mjs()).parse();
    let body = parsed
        .program
        .body
        .iter()
        .find_map(|statement| match statement {
            Statement::ExportDefaultDeclaration(d) => match &d.declaration {
                Default::FunctionDeclaration(f) => f.body.as_ref(),
                _ => None,
            },
            Statement::ExpressionStatement(e) => match &e.expression {
                Expression::AssignmentExpression(a) => match &a.right {
                    Expression::FunctionExpression(f) => f.body.as_ref(),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        });
    let (mut cuts, mut late) = (Vec::new(), String::new());
    let mut asked = false;
    for statement in &body.ok_or("A guarded shell has no start")?.statements {
        let span = statement.span();
        let range = span.start as usize..span.end as usize;
        let text = &source[range.clone()];
        if text.starts_with(crate::routes::requests::OPENING) {
            asked = true;
            continue;
        }
        // The statement after the question is `turn.listen()`.
        if asked {
            let points = [(range.end, late)];
            return Ok(super::data_library::splice(
                source,
                0..source.len(),
                &points,
                &cuts,
            ));
        }
        let stays = if statement.is_declaration() {
            !ACTING.iter().any(|name| text.starts_with(name))
        } else {
            (statement.is_iteration_statement() || matches!(statement, Statement::TryStatement(_)))
                && !text.contains("addEventListener(")
        };
        if !stays {
            late.push_str(text);
            late.push_str(pick(!text.ends_with(';'), ";"));
            cuts.push(range);
        }
    }
    Err("The start of a guarded shell asks for no view".into())
}

#[cfg(test)]
#[path = "data_split_tests.rs"]
mod tests;
