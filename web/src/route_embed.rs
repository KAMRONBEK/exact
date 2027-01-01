//! Embedded Web history modes (`"document"`, `"memory"`, `"hash"`), ShadowRoot &
//! light-DOM `@scope` isolation, and `AbortController` teardown (`LLP 1212.000` D5,
//! `LLP 1212.002` D4).
//!
//! Zero bytes emitted for default standalone `"document"` publications (`P9`).

use crate::control_emission::{choose, pick};

/// Browser history adapter selected for a mounted Exact3 Web root (`LLP 1212.000` D5).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HistoryMode {
    /// Default standalone document: uses `window.navigation` / `window.history`.
    #[default]
    Document,
    /// Isolated in-memory stack (multi-instance / ShadowRoot / micro-frontend):
    /// never touches `window.history`, `location`, `globalThis.navigation`, or host `window.scrollTo`.
    Memory,
    /// Hash-backed history (`location.hash`): isolates path routing from host page paths.
    Hash,
}

/// First-class `--embed` Web build options (`LLP 1212.002` D4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmbedBuild {
    /// History adapter used by `mount(host, opts)`. Defaults to `HistoryMode::Memory`.
    pub history: HistoryMode,
    /// Optional custom element tag name (`--element <tag-name>`) registered around `mount()`.
    pub custom_element: Option<String>,
}

impl Default for EmbedBuild {
    fn default() -> Self {
        Self {
            history: HistoryMode::Memory,
            custom_element: None,
        }
    }
}

/// Emits the closure-local history adapter and `AbortController` teardown for non-`Document`
/// embedded mounts (`LLP 1212.000` D5, `LLP 1212.002` D4).
///
/// - `HistoryMode::Memory` stores canonical `origin + path` URLs so `routeTarget()` Back
///   traversal matches cleanly without ever touching host `window.history` or `location`.
/// - `HistoryMode::Hash` reads the entries of its own visits from the Navigation API, where the
///   browser has it, so that Back can find one. The browser withholds the address of an entry whose
///   document says `no-referrer`. It enforces a single active hash mount per window via
///   `Symbol.for('exact.hash')`, preserves inner `#fragment` and never calls host `history.replaceState`.
///   Several pending `hashchange` events can see the same final address. Ignore that address
///   until the browser moves to a different one.
pub fn embed_adapter(mode: HistoryMode, initial_url: &str) -> String {
    let initial = serde_json::to_string(initial_url).unwrap_or_else(|_| "\"/\"".into());
    match mode {
        HistoryMode::Document => String::new(),
        HistoryMode::Memory => format!(
            "const routeEmbedAc=new AbortController(),routeEmbedRoot=()=>r.getRootNode();\
const routeMemOrigin=(typeof location==='object'&&location.origin&&location.origin!=='null')?location.origin:'https://exact.invalid';\
const routeMemNorm=u=>{{const s=String(u||'/');return s.startsWith('/')?s:'/'+s;}};\
const routeMemEntries=[{{key:'m0',index:0,url:routeMemOrigin+routeMemNorm(typeof routeEmbedInitUrl==='string'?routeEmbedInitUrl:{initial}),state:null,getState(){{return this.state;}}}}];\
let routeMemIdx=0;\
const routeMemListeners=new Map();\
const routeNavApi={{get currentEntry(){{return routeMemEntries[routeMemIdx];}},entries(){{return routeMemEntries.slice();}},\
updateCurrentEntry(o){{routeMemEntries[routeMemIdx].state=o?.state??null;}},\
addEventListener(t,f){{if(!routeMemListeners.has(t))routeMemListeners.set(t,new Set());routeMemListeners.get(t).add(f);}},\
removeEventListener(t,f){{routeMemListeners.get(t)?.delete(f);}},\
traverseTo(k){{const i=routeMemEntries.findIndex(e=>e.key===k);if(i<0)return;const from=routeMemEntries[routeMemIdx];routeMemIdx=i;for(const f of routeMemListeners.get('currententrychange')||[])f({{navigationType:'traverse',from}});return{{committed:Promise.resolve(routeMemEntries[i]),finished:Promise.resolve(routeMemEntries[i])}};}}}};\
const routeEmbedAddress=()=>{{try{{const u=new URL(routeMemEntries[routeMemIdx].url);return u.pathname+u.search;}}catch{{return '/';}}}};\
function routeEmbedStamp(url,push){{const f=typeof routeTop==='function'?routeTop()?.[5]:'';const full=routeMemOrigin+routeMemNorm(url)+(f?'#'+f:'');if(push){{routeMemEntries.splice(routeMemIdx+1);const k='m'+routeMemEntries.length;routeMemEntries.push({{key:k,index:routeMemEntries.length,url:full,state:null,getState(){{return this.state;}}}});routeMemIdx=routeMemEntries.length-1;}}else{{routeMemEntries[routeMemIdx].url=full;}}}}\
r.exactDestroy=()=>{{routeEmbedAc.abort();routeMemListeners.clear();}};"
        ),
        HistoryMode::Hash => format!(
            "const routeEmbedAc=new AbortController(),routeEmbedRoot=()=>r.getRootNode();\
const routeHashLockSym=Symbol.for('exact.hash');\
if(globalThis[routeHashLockSym])throw new Error('Only one active Exact hash-history mount is allowed per window; call destroy() on the existing mount first.');\
globalThis[routeHashLockSym]=routeEmbedAc;\
routeEmbedAc.signal.addEventListener('abort',()=>{{if(globalThis[routeHashLockSym]===routeEmbedAc)delete globalThis[routeHashLockSym];}},{{once:true}});\
const routeHashInit=typeof routeEmbedInitUrl==='string'?routeEmbedInitUrl:{initial};\
let routeLastStampedHash=null;const routeHashNav=globalThis.navigation,routeHashStates=new Map();\
const routeHashFull=(hash=location.hash)=>{{const h=hash.slice(1);return h.startsWith('/')?h:routeHashInit;}};\
const routeHashEntry=e=>({{key:e.key,index:e.index,url:location.origin+routeHashFull(e.url?new URL(e.url).hash:''),getState:()=>routeHashStates.get(e.key)??null}});\
const routeHashRead=()=>routeHashFull().split('#',1)[0];\
const routeNavApi={{get currentEntry(){{return routeHashEntry(routeHashNav?.currentEntry??{{key:'h0',index:0,url:location.href}});}},\
entries(){{return this.traverseTo?routeHashNav.entries().map(routeHashEntry):[this.currentEntry];}},\
updateCurrentEntry(o){{routeHashStates.set(this.currentEntry.key,o?.state??null);}},\
addEventListener(t,f){{if(t==='currententrychange')globalThis.addEventListener('hashchange',()=>{{if(location.hash===routeLastStampedHash)return;routeLastStampedHash=null;f({{navigationType:'traverse'}});}},{{signal:routeEmbedAc.signal}});}},\
removeEventListener(){{}},traverseTo:routeHashNav?.traverseTo?.bind(routeHashNav)}};\
const routeEmbedAddress=routeHashRead;\
function routeEmbedStamp(url,push){{const f=typeof routeTop==='function'?routeTop()?.[5]:'';const full=url+(f?'#'+f:'');const target='#'+full;if(location.hash!==target){{routeLastStampedHash=target;if(push)location.hash=target;else try{{location.replace(location.pathname+location.search+target);}}catch{{location.hash=target;}}}}}}\
r.exactDestroy=()=>{{routeEmbedAc.abort();}};"
        ),
    }
}

/// Whether an address names a page below the one that shows, as the session's stack holds it.
const RETURN: &str = "function routeBelow(d){let row=routeRows.find(x=>x.name===nav[1]);\
do row=/*peers{*/row.peer?null:/*}else{*//*}peers*/row.notfound?routeRows.find(x=>x.name===nav[3]):routeRows[row.parent];while(row&&row!==d.row);\
return row&&!d.url.includes('?')&&paramNames.every((n,i)=>!d.params[n]||d.params[n]===nav[4][i]);}";

/// How an embedded app without a route session opens, stamps and follows its own address `d`, and
/// where that address keeps its fragment.
pub(crate) fn own_address(history: HistoryMode, peers: bool) -> [String; 4] {
    let below = crate::routes::select_template(RETURN, "peers", peers);
    let entries = choose(
        history == HistoryMode::Document,
        "globalThis.navigation",
        "routeNavApi",
    );
    let origin = choose(
        history == HistoryMode::Memory,
        "routeMemOrigin",
        "location.origin",
    );
    // The browser reports its own arrival. The stack in memory has already moved.
    let arrives = pick(history != HistoryMode::Memory, "return;");
    let (full, write) = match history {
        HistoryMode::Document => (
            "location.pathname+location.search+location.hash".into(),
            "history[push?'pushState':'replaceState'](push?null:history.state,'',full)",
        ),
        _ => (
            format!("routeEmbedAddress()+{}", crate::routes::requests::OWN_HASH),
            "routeEmbedStamp(d.url,push)",
        ),
    };
    let follow = match history {
        HistoryMode::Document => "addEventListener('popstate',SHOW);",
        HistoryMode::Hash => "routeNavApi.addEventListener('currententrychange',SHOW);",
        HistoryMode::Memory => "",
    };
    // A refused address leaves the page as it is.
    let show = format!("()=>{{try{{routeShow({full});}}catch{{return;}}patch(r,view());}}");
    [
        format!("var visitCount;const routeVisits=new Set();{below}function routeShow(raw,push){{const d=routeURL(raw,true),full=d.url+(d.fragment&&'#'+d.fragment),back=push&&routeBelow(d)&&{entries}?.entries().findLast(e=>e.index<{entries}.currentEntry.index&&routeVisits.has(e.key)&&e.url==={origin}+full);if(back){{for(const p of Object.values({entries}.traverseTo(back.key)??{{}}))p.catch(()=>{{}});{arrives}}}"),
        "d.fragment".into(),
        format!("if({full}!==full){write};routeVisits.add({entries}?.currentEntry.key);}}try{{routeShow({full});"),
        follow.replace("SHOW", &show),
    ]
}

/// Adapts stylesheet root rules for ShadowRoot container-scoped embeds (`LLP 1212.002` D4).
/// Leaves `container: exact-split / inline-size` exclusively on the split outlet wrapper
/// (never on `:host`, so sibling rails never skew container width).
pub fn shadow_css(css: &str) -> String {
    format!(":host{{display:block}}{}", rooted_css(css, ":host"))
}

/// Wraps stylesheet rules in `@scope ([data-exact-app="<hash>"]) to ([data-exact-app])`
/// for concurrent light-DOM (`shadow: false`) mounts (`LLP 1212.002` D4).
pub fn light_scope_css(app_hash: &str, css: &str) -> String {
    // In the sheet of a scope only `:scope` names its root.
    let scoped = rooted_css(css, ":scope").replace("[data-exact-app]", ":scope");
    format!("@scope ([data-exact-app=\"{app_hash}\"]) to ([data-exact-app]){{{scoped}}}")
}

/// An app that follows the system takes the scheme of the page around it. One with a fixed scheme
/// keeps it, and its text cannot inherit the ink of a page that may have the other scheme.
fn rooted_css(css: &str, root: &str) -> String {
    let mut scoped = css
        .replace("html,body", root)
        .replace(":root", root)
        .replace("@media (min-width:", "@container (min-width:");
    for scheme in ["light", "dark"] {
        scoped = scoped.replace(
            &format!("html{{color-scheme:{scheme}}}"),
            &format!("{root}{{color-scheme:{scheme};color:CanvasText}}"),
        );
    }
    scoped
}

#[test]
fn embedded_peer_stops_back_at_the_first_visit() {
    let [open, ..] = own_address(HistoryMode::Memory, true);
    let (below, _) = open.split_once("function routeShow").unwrap();
    let js = format!(
        r#"
const routeRows=[{{name:'feed',parent:null}},{{name:'newest',peer:true,parent:0}},{{name:'detail',parent:1}}];
const paramNames=[], nav=[2,'newest','/feed/new','feed',[]];
{below}
const below=i=>!!routeBelow({{row:routeRows[i],url:'/feed'}});
if(below(0))throw Error('default below peer');
nav[1]='detail';
if(!below(1)||below(0))throw Error('wrong ancestors below detail');
"#
    );
    assert!(std::process::Command::new("node")
        .args(["-e", &js])
        .status()
        .unwrap()
        .success());
}
