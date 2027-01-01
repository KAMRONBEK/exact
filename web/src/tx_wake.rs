//! Cold-dormant single-session wake-up for content and form routes on `tx_split`
//! publications.
//!
//! Routes whose cold view has no state-reactive collections, tab keys or root key capture
//! ship zero eager activation JS: the full cold activation session is extracted to an
//! SRI-verified ES module `regions/<boot-hash>.js` with Merkle-chained child chunk hashes,
//! leaving only a single-entry `<script type="importmap">` in `<head>` and a ~1.1 KB inline
//! Wake-Up Door that loads and adopts the live single session on first interaction or SPA
//! navigation while preserving typed drafts and replaying the triggering gesture in order.
//! A failed load refuses the presses held for it, keeps the drafts and is tried again
//! (`data_split::RETRY`).
use crate::{
    control::Inert,
    control_emission::{choose, optional, pick},
    events::unique_hook,
    plan::Plan,
    region_tx::TxDoc,
    regions,
    routes::external_guard,
};
use std::collections::{BTreeMap, BTreeSet};

const ADOPT_ROW: &str = "fresh=false;node._k=row.key;";

/// Result of deferring a cold `tx_split` document's activation script into an SRI-verified
/// wake-up module `regions/<boot-hash>.js`.
pub(crate) struct DeferredBoot {
    pub html: String,
    pub integrity: BTreeMap<String, String>,
    pub boot_path: String,
}

/// Minimum raw boot-script size (bytes) before extracting an interactive cold route behind
/// a network wake round-trip; handler-free content routes stay dormant at any size.
const MIN_WAKE_BOOT_BYTES: usize = 16_000;

pub(crate) fn inline_loader() -> &'static str {
    static LOADER: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    LOADER.get_or_init(|| {
        let verify: String = include_str!("region-verified.js").lines().map(str::trim).collect();
        format!("{verify}{INTEGRITY}const loadRegion=path=>{{const i=regionIntegrity()?.['/'+path];if(!i)return Promise.reject(Error('Region integrity check failed: '+path));return verifiedRegion(path,i);}};")
    })
}

const INTEGRITY: &str = "const regionIntegrity=()=>{const m=document.querySelector('script[type=\"importmap\"]');return m?JSON.parse(m.textContent).integrity:null;};";

/// Attempt to convert an already-patched cold `tx_split` document into a Cold-Dormant
/// Single-Session Wake-Up document. Returns `None` when the route stays eager inline
/// (e.g., interactive list/tab pages like `/order`, or documents needing boot-time effects).
pub(crate) fn maybe_defer_boot(
    plan: &Plan,
    boot: &crate::tx_lazy::Boot,
    doc: &TxDoc,
    patched: &str,
    integrity: &BTreeMap<String, String>,
    files: &mut BTreeMap<String, Vec<u8>>,
) -> Result<Option<DeferredBoot>, String> {
    if !eligible(plan, boot, doc) {
        return Ok(None);
    }
    let Some((script_start, body_start, body_end, script_end)) =
        crate::tx_lazy::find_main_iife_span(patched)
    else {
        return Ok(None);
    };
    let raw_body = &patched[body_start..body_end];
    if doc.has_cold_handlers && raw_body.len() < MIN_WAKE_BOOT_BYTES {
        return Ok(None);
    }
    let Some(mut boot_body) = boot.body(raw_body, false, plan) else {
        return Ok(None);
    };
    let loader = inline_loader();
    let end = boot.split.and_then(|n| boot_body.len().checked_sub(n));
    let before = end.and_then(|end| boot_body.get(..end)?.strip_suffix(loader));
    let start = before.ok_or("Missing inline region loader")?.len();
    let hashes_json = serde_json::to_string(integrity).unwrap();
    let load_region_merkle = format!(
        "{INTEGRITY}const regionHashes={hashes_json};\
const loadRegion=path=>{{const i=regionIntegrity()?.['/'+path]||regionHashes['/'+path];\
if(!i)return Promise.reject(Error('Region integrity check failed: '+path));\
return verifiedRegion(path,i);}};"
    );
    boot_body.replace_range(start..start + loader.len(), &load_region_merkle);
    // Replay first runs after this module loads. Keep it out of the inline script.
    boot_body
        .push_str("return {runLink:regionRunLink,onEntryChange:regionEntryChange,replay(vs,q,ev){");
    boot_body.push_str(&replay(plan, true, "routeEscape"));
    boot_body.push_str("}};");
    // This page's markup lacks most static keys. The router finds focus and scroll boxes by them.
    // Only the guard at the adoption site belongs to the patcher. App text can contain it too,
    // and a page with the text of that site stays awake.
    let at = unique_hook(&boot_body, ADOPT_ROW)?.end;
    let guard = crate::tx_patch::repeated_key_guard(plan);
    if boot_body[at..].starts_with(guard) {
        boot_body.replace_range(at..at + guard.len(), "");
    } else {
        boot_body.insert_str(at, crate::resource::range_rows::WRITE_KEY.0);
    }
    // The nodes inside a static block have no key at all. The full view of another page writes
    // its rows for them, so each has to be found, and removed, as itself.
    let old = "n._k??n.dataset.k";
    let end = boot_body[..at].rfind(old).ok_or("Missing old row keys")? + old.len();
    boot_body.insert_str(end, "??n");
    let modal = opens_modal(plan, &patched[..script_start]);
    if modal {
        // Escape can start the page from a form another script inserted. Match the
        // published children by position so Cancel keeps its handler and static label.
        let adopt = "if(k.length===live.length){coldKids=k;rows=live;}";
        let at = boot_body[..end]
            .rfind(adopt)
            .ok_or("Missing cold children")?;
        boot_body.replace_range(
            at..at + adopt.len(),
            "const kids=k.length>live.length?Array.from(k).filter(n=>!n.matches('form[method],form:has([formmethod])')):k;\
             if(kids.length===live.length){coldKids=kids;rows=live;}",
        );
    }
    let boot_src = format!("export default function(r,verifiedRegion,initUrl){{{boot_body}}}");
    let boot_path = regions::chunk(files, boot_src);
    let boot_integrity = BTreeMap::from([(format!("/{boot_path}"), regions::sri_of(&boot_path))]);
    let door = plan.facts.wake_door.get_or_init(|| build_wake_door(plan));
    let door = match modal {
        true => &door.replacen(SUBMIT, &format!("{SUBMIT}{}", hold_escape("go();")), 1),
        false => door,
    };
    let mut out = String::with_capacity(patched.len() - (script_end - script_start) + door.len());
    let prefix = &patched[..script_start];
    let (before, after) = prefix
        .split_once(crate::control::RECORDER)
        .filter(|(_, body)| {
            body.trim_start_matches("const q=")
                .starts_with("r._log=[];")
        })
        .and_then(|(a, b)| Some((a, b.split_once("</script>")?.1)))
        .unwrap_or((prefix, ""));
    let kept = crate::route_scroll::path_sites(plan);
    push_stripped_cold_data_k(before, &kept, &mut out);
    push_stripped_cold_data_k(after, &kept, &mut out);
    out.push_str(door);
    out.push_str(&patched[script_end..]);
    Ok(Some(DeferredBoot {
        html: out,
        integrity: boot_integrity,
        boot_path,
    }))
}

fn eligible(plan: &Plan, boot: &crate::tx_lazy::Boot, doc: &TxDoc) -> bool {
    boot.nav.is_some()
        && boot.cold
        && !doc.moves_focus
        && !doc.has_reactive_each
        && plan.timers.is_empty()
        && plan.resources.is_empty()
        && crate::tx_lazy::can_wait_for_input(plan)
        && !crate::events::root_capture(plan)
        && !plan.strings.iter().any(|text| text.contains(ADOPT_ROW))
}

/// Append `html` with ` data-k="n<digits>"` stripped inside opening HTML tags.
/// When the session wakes, `coldPatch` adopts children by index and stamps `node.dataset.k = row.key`.
/// A static block has one row, so nothing inside it is stamped. The `kept` nodes keep their keys.
fn push_stripped_cold_data_k(html: &str, kept: &BTreeSet<u32>, out: &mut String) {
    let (bytes, mut i, mut copied, mut in_tag, mut quote) = (html.as_bytes(), 0, 0, false, None);
    while i < bytes.len() {
        let b = bytes[i];
        if !in_tag {
            in_tag = b == b'<';
        } else if let Some(q) = quote {
            quote = (b != q).then_some(q);
        } else if b == b'"' || b == b'\'' {
            quote = Some(b);
        } else if b == b'>' {
            in_tag = false;
        } else if b == b' ' && html[i..].starts_with(" data-k=\"n") {
            let (site, _) = html[i + 10..].split_once('"').unwrap_or_default();
            if site.parse().is_ok_and(|id| !kept.contains(&id)) {
                out.push_str(&html[copied..i]);
                i += site.len() + 11;
                copied = i;
                continue;
            }
        }
        i += 1;
    }
    out.push_str(&html[copied..]);
}

/// Notes each event a field receives while the page sleeps.
pub(crate) const NOTE_EDIT: &str = "(dirty.get(t)??dirty.set(t,new Map()).get(t)).set(e.type,e);";

/// Reads the fields before the session replaces their values.
pub(crate) const HELD_EDITS: &str = "const vs=[...dirty].map(([n,k])=>{const p=n.type==='checkbox'||n.type==='radio'?'checked':'value';return[n,k,p,n[p]];});dirty.clear();";

/// The parts of a page in which a press does nothing.
pub(crate) const CLOSED: &str = "[inert],:disabled:not(fieldset)";

/// The same for a press before the page wakes, which leaves a link to the browser.
pub(crate) const CLOSED_OR_LINK: &str = "a,[inert],:disabled:not(fieldset)";

// Activation removes a form that is not the app's, and even a pointerdown can start it before the
// browser sends the form. So `own` finds the events of such a form, and no listener acts on them.
// The publisher writes no `method` or `formmethod`. An Enter in a field can press a button that sets
// the method. A label presses its control, whose form can stand elsewhere. A field with the name
// `form` hides the property of its form, so look for the form around the target too.
pub(crate) const LISTEN: &str = "own=(e,c=s=>e.target.closest?.(s),t=e.submitter||c('button,input,textarea,select,label'),n=t?.control||t,f='[method],form:has([formmethod])')=>\
n?.formMethod||n?.form?.matches?.(f)||c(f),on=(t,k,f)=>t.addEventListener(k,e=>own(e)||f(e),sig)";

/// Restore edits before the actions that read them. An event still on its way to a field
/// needs no replay. A cancelled click needs the browser to run the button's command too.
const REPLAY: &str = "for(const[n,k,p,v]of vs){if(!r.contains(n))continue;if(n[p]!==v)n[p]=v;if(n.model!==v)for(const[t,e]of k)e.eventPhase||ev(n,t);}\
for(const[k,t,e]of q.splice(0)){if(!r.contains(t)||/*closed*/)continue;\
/*deliver*/}";

/// Whether the page that `markup` shows is a modal, so Escape has something to do on it.
pub(crate) fn opens_modal(plan: &Plan, markup: &str) -> bool {
    crate::routes::split::has_route_modal(plan) && markup.contains(r#" data-route-modal="""#)
}

const SUBMIT: &str = "on(r,'submit',e=>hold(e,1,e.target));";

// Escape can dismiss the page even from a link or another form. Let the focused control
// cancel it first. An inline session can still hear this same event at the window.
pub(crate) fn on_escape(action: &str) -> String {
    format!("document.addEventListener('keydown',e=>{{if(e.key==='Escape'&&!e.defaultPrevented&&!r.querySelector('dialog:modal,:popover-open')&&r.querySelector('[data-route-modal]:not([inert])')){{{action}}}}},{{signal:ac.signal}});")
}

pub(crate) fn hold_escape(start: &str) -> String {
    on_escape(&format!(
        "e.preventDefault();if(!q.some(([k])=>k===2)){{q.push([2,r,e]);{start}}}"
    ))
}

// Inline startup can let a click finish. Only a script that arrives later holds clicks.
// `escape` calls the session's `routeEscape`.
pub(crate) fn replay(plan: &Plan, held_clicks: bool, escape: &str) -> String {
    use crate::projection::props::artwork::pressed;
    let delivery = if held_clicks {
        let dispatch = plan.takes_mouse_record() || pressed(plan).target;
        let source = crate::active::events::reads_click_source(plan);
        let click =
            crate::active::events::replay_click(dispatch, plan.uses_mouse_offsets(), source);
        let arrow = plan.facts.tab_keys.replay_arrow();
        let escape = optional(crate::routes::split::has_route_modal(plan), || {
            format!("if(k>1){escape}();else ")
        });
        format!("{escape}if(k)ev(t,'submit');else {arrow}t.{click};")
    } else {
        "ev(t,'submit');".into()
    };
    let closed = Inert::for_plan(plan).closest("t", CLOSED);
    REPLAY
        .replace("/*closed*/", &closed)
        .replace("/*deliver*/", &delivery)
}

// Waking aborts every listener here, so none needs to test whether the page is awake.
fn build_wake_door(plan: &Plan) -> String {
    let script = "(()=>{const s=document.currentScript,r=s.parentElement,/*address*/s.remove();\
async function verifiedRegion(p,i){if(!('integrity'in Request.prototype))throw Error('SRI');\
const q=await fetch('/'+p,{integrity:i,mode:'same-origin'});\
if(!q.ok)throw Error(p);\
const u=URL.createObjectURL(new Blob([await q.arrayBuffer()],{type:'text/javascript'}));\
try{return await import(u);}finally{URL.revokeObjectURL(u)}}\
let mp,api,aw=0,t,w=250;const dirty=new Map(),q=[],ac=new AbortController(),sig={capture:1,signal:ac.signal},\
/*listen*/,\
inp='input,textarea,select',btn='button,[role=\"button\"],[role=\"tab\"]/*widgets*/',\
hold=(e,k,t)=>{e.preventDefault();e.stopPropagation();q.push([k,t,e]);go()},\
ev=(n,t)=>n.dispatchEvent(new Event(t,{bubbles:1,cancelable:1})),\
go=e=>{w=e?250:w;wake().catch(()=>{if(!aw){q.length=0;/*retry*/addEventListener('online',go,{once:1})}})},\
load=()=>mp||=(async()=>{const m=document.querySelector('script[type=\"importmap\"]'),\
e=m&&Object.entries(JSON.parse(m.textContent).integrity||{})[0];\
if(!e)throw Error('SRI');return(await verifiedRegion(e[0].slice(1),e[1])).default;})().catch(e=>{mp=0;throw e}),\
pre=(e,s)=>{if(e.target?.closest?.(s))load().catch(()=>{})},\
wake=()=>load().then(fn=>{if(api)return api;aw=1;ac.abort();\
/*held*/\
api=fn(r,verifiedRegion,iu);\
api.replay(vs,q,ev);\
return api;}),nv=self.navigation;\
on(r,'pointerdown',e=>{/*out*/pre(e,'a,'+btn+','+inp)});\
on(r,'focusin',e=>pre(e,inp));\
const mk=e=>{const t=e.target;if(t?.matches?.(inp)){/*note*/go()}};\
on(r,'input',mk);on(r,'change',mk);\
on(r,'click',e=>{const t=e.target?.closest?.(btn);if(!t||/*closed*/)return;/*point*/hold(e,0,t)});\
on(r,'submit',e=>hold(e,1,e.target));\
const tr=e=>{if(e.navigationType==='traverse')wake().then(b=>b.onEntryChange(e),()=>location.reload());};\
if(nv){\
on(nv,'navigate',e=>{if(!r.isConnected||!e.canIntercept||e.hashChange||e.formData||e.sourceElement?.formMethod==='post'||e.downloadRequest!==null||!/^push|replace$/.test(e.navigationType))return;\
const a=e.sourceElement?.closest('a'),u=new URL(e.destination.url);\
if(u.origin!==location.origin||a?.matches('/*native-link*/'))return;/*external*/\
/*leave*/e.intercept({focusReset:'manual',scroll:/*scroll*/,async handler(){try{const b=await wake();e.signal.throwIfAborted();await b.runLink(e,u,a);}catch{if(!e.signal.aborted)location.reload();}}});});\
on(nv,'currententrychange',tr);\
}else on(self,'popstate',()=>tr({navigationType:'traverse'}));\
/*moved*/&&go();\
})();";
    let script = script
        .replace("/*address*/", &crate::tx_opt::door_address(plan, true))
        .replace(
            "/*moved*/",
            // The markup cannot show a query or another stack.
            choose(
                crate::active::reached(plan).shows_stack(),
                r"(/\?/.test(iu)||(nv?nv.currentEntry?.getState():history.state)?.router)",
                r"/\?/.test(iu)",
            ),
        )
        .replace("/*held*/", HELD_EDITS)
        .replace("/*listen*/", LISTEN)
        .replace(
            "/*closed*/",
            &Inert::for_plan(plan).closest("t", CLOSED_OR_LINK),
        )
        .replace("/*retry*/", regions::data_split::RETRY)
        .replace(
            "/*point*/",
            &crate::active::events::hold_point(plan.uses_mouse_offsets()),
        )
        .replace(
            "/*widgets*/",
            &(pick(crate::press_keys::selected(plan), ",[data-exact-press]").to_owned()
                + pick(
                    crate::disclosure::selected(plan),
                    crate::disclosure::PRESSED,
                )),
        )
        .replace("/*note*/", NOTE_EDIT)
        .replace("/*native-link*/", crate::routes::NATIVE_LINK)
        .replace("/*out*/", &external_guard(plan, "e.target?.closest?.('a')"))
        .replace("/*external*/", &external_guard(plan, "a"))
        .replace("/*scroll*/", &crate::route_scroll::link_scroll(plan, "u"))
        .replace("/*leave*/", &crate::tx_opt::leave("e"));
    "<script>".to_owned() + &crate::sanitize::escape_inline_script(&script) + "</script>"
}
