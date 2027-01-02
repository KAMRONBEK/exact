use crate::control_emission::{choose, disabled_guard, optional, pick};
use crate::events::Template;
use crate::routes::back_or_select;
use crate::{expr::Scope, mode::dom_parent, plan::Place, plan::Plan, projection::props::has_prop};
use exact_plan::bytecode::Instruction;
use exact_plan::{ArmsId, Code, NodesId, Opcode, RegionKind, RegionsId, Stdlib};

fn projection(plan: &Plan, code: Code, op: Opcode, arg: u64) -> Option<Instruction> {
    let [base, project] = crate::plan::pair(plan, code)?;
    (project.op == op && project.args[0] == arg).then_some(base)
}

/// Whether a loop's key is the first field of its item: for a visit, its number.
pub(crate) fn item_key(plan: &Plan, code: Code) -> bool {
    projection(plan, code, Opcode::Field, 0)
        .is_some_and(|load| load.op == Opcode::LoadItem && load.args[0] == 0)
}

pub(super) fn router_projection(plan: &Plan, code: Code, op: Opcode, arg: u64) -> bool {
    let router = plan.router.map(|id| u64::from(id.0));
    let source = projection(plan, code, op, arg).and_then(|load| {
        if load.op != Opcode::LoadDerive {
            return Some(load);
        }
        let d = &plan.derives[load.args[0] as usize];
        crate::plan::direct_source(plan, d.body, d.owner)
    });
    source.is_some_and(|load| load.op == Opcode::LoadSlot && Some(load.args[0]) == router)
}

pub(crate) fn router_tabs(plan: &Plan, id: RegionsId) -> bool {
    item_key(plan, plan.region(id).key) && tab_rows(plan, id)
}

fn tab_rows(plan: &Plan, id: RegionsId) -> bool {
    let row = plan.region(id);
    row.kind == RegionKind::Each && router_projection(plan, row.subject, Opcode::Field, 1)
}

/// Whether a loop draws visits, under any key: `Some(true)` for the stacks of the tabs.
pub(crate) fn visits(plan: &Plan, id: RegionsId) -> Option<bool> {
    Some(visit_frame(plan, id, tab_rows)?.is_some())
}

// An entry row comes from the router's stack or the stack of one of its tabs.
pub(crate) fn entries(plan: &Plan, id: RegionsId, tabs_only: bool) -> Option<()> {
    let tabs = entry_tabs(plan, id)?;
    (!tabs_only || tabs.is_some()).then_some(())
}

pub(super) fn entry_tabs(plan: &Plan, id: RegionsId) -> Option<Option<RegionsId>> {
    Some(entry_frame(plan, id)?.map(|(tabs, _)| tabs))
}

type TabFrame = (RegionsId, u64);

// A direct stack has no tab. A tab stack keeps its subject's depth, with what lies between.
pub(super) fn entry_frame(plan: &Plan, id: RegionsId) -> Option<Option<TabFrame>> {
    item_key(plan, plan.region(id).key).then_some(())?;
    visit_frame(plan, id, router_tabs)
}

fn visit_frame(
    plan: &Plan,
    id: RegionsId,
    tabs: fn(&Plan, RegionsId) -> bool,
) -> Option<Option<TabFrame>> {
    let stack = plan.region(id);
    (stack.kind == RegionKind::Each).then_some(())?;
    if router_projection(plan, stack.subject, Opcode::Call, Stdlib::Stack as u64) {
        return Some(None);
    }
    let tab = tab_source(plan, stack.subject, stack.arm)?;
    tabs(plan, tab.0).then_some(Some(tab))
}

pub(super) fn tab_source(plan: &Plan, subject: Code, arm: Option<ArmsId>) -> Option<TabFrame> {
    let tab = projection(plan, subject, Opcode::Field, 1).filter(|i| i.op == Opcode::LoadItem)?;
    let (_, tabs_id) = plan.lexical_arm(arm, tab.args[0] as usize)?;
    Some((tabs_id, tab.args[0]))
}

pub(crate) fn private_paths(plan: &Plan) -> bool {
    crate::visit_writes::first_sensitive_field(plan).is_some()
}

/// The router's repetition region ids when another row key can enter a path (LLP 1172.007.000 D5).
pub(crate) fn path_rules(plan: &Plan) -> Option<String> {
    let mut router = Vec::new();
    let mut rows = crate::list_window::enabled(plan);
    for (index, row) in plan.regions.iter().enumerate() {
        if row.kind != RegionKind::Each {
            continue;
        }
        let id = RegionsId(index as u32);
        if router_tabs(plan, id)
            || entry_tabs(plan, id).is_some()
            || plan.presenting_stack(id).is_some()
        {
            router.push(index.to_string());
        } else {
            rows = true;
        }
    }
    rows.then(|| router.join("|"))
}

// Every enclosing region contributes a pair. Row text shaped like a pair can
// stop a path but cannot hide a real pair.
pub(crate) fn private_pattern(plan: &Plan) -> Option<String> {
    path_rules(plan).map(|router| format!(r"/^w:|(?:\[|^[\w-]*r)(?!(?:{router})[,:])\d+[,:]/"))
}

pub(crate) fn enabled(plan: &Plan) -> bool {
    *plan.facts.scroll_retention.get_or_init(|| {
        plan.facts.cold_region.is_none()
            && crate::routes::joined(plan)
            && (plan.facts.split_navigation || !crate::regions::eligible(plan))
            && crate::routes::multiple_roots(plan)
            && !plan.scroll_sites().automatic.is_empty()
            && (0..plan.regions.len()).any(|i| entries(plan, RegionsId(i as u32), true).is_some())
    })
}

pub(crate) fn frame(plan: &Plan, code: Code, scope: &Scope) -> Option<u64> {
    enabled(plan).then_some(())?;
    let depth = entry_depth(plan, code)?;
    entries(plan, scope.frame_region(depth)?, true)?;
    Some(scope.frame_offset(plan, depth) as u64)
}

pub(crate) fn entry_depth(plan: &Plan, code: Code) -> Option<u64> {
    let (depth, field) = crate::derive::row_field_text(plan, code)?;
    (field == 0).then_some(depth)
}

// Zoom can round either offset. Retry only for a difference of at least one CSS pixel.
// Task placement leaves the frame epoch and retry state alone. Both passes keep
// the covered pane chosen at commit. Undo failed tasks instantly even on smooth scrollers.
// CSS can see a resize before the media query does. Bound offsets prevent a spurious
// scrollend at zero. Only the live capture distinguishes a private row from an omitted
// dialog or popover at the origin (LLP 1172.007.000 D5).
// Hoist what routeMove needs before publication, when nav stands in for published.
// Under an overlay the last uncovered visit in routePagesSeen owns the page's position.
// Keep what the host scrolls under a modal for retries and reloads, and undo Back's late jump
// to the opening position before a wheel step builds on it, also in a cancelled frame.
// backFrame lets a pane yield before the first placement without starting retries.
pub(crate) const SCROLL_RUNTIME: &str = r#"
/*scroll-peers{*/let movedPanes/*pending-panes{*/,backFrame/*}else{*//*}pending-panes*/;/*}else{*//*}scroll-peers*/let routeScrollEpoch=0,routeScrollWaiting=null;/*split-top{*/let routeScrollPreserved,scrollOutside/*split-placement{*/,routeScrollKeep/*}else{*//*}split-placement*/;/*}else{*//*}split-top*/const routeScrollObserver=new MutationObserver(retryScroll);
const scrollWait=()=>routeScrollWaiting&&routeScrollWaiting===historyEntry().key;
function retryScroll(){if(scrollWait())routeScrollRestore(true);}
/*modal-place{*/var routePresenter;
/*}else{*//*}modal-place*//*document-scroll{*/var routePagesLeft,routePagesSeen,routePageVisit;
function routePages(){return [...r.querySelectorAll('$page')].filter(n=>n.getClientRects().length);}
function routePageSeen(stack){
  const [page]=routePages();
  if(page&&!page.closest('[inert]'))(routePagesSeen??=new Set()).add(stack.at(-1)[0]);
}
function routePageLeave(){
  const {stack}=published??nav;
  if(stack[0]){
    routePageSeen(stack);
    routePageVisit=(stack.findLast(([id])=>routePagesSeen?.has(id))??stack.at(-2)??stack.at(-1))[0];
  }
  /*embed-presenter{*/const pages=routePages();
  routePagesLeft=new WeakSet(pages);
  if(pages[0]?.closest('[data-route-presenter]'))routePagesLeft.position=[scrollX,scrollY];
  /*}else{*/routePagesLeft=new WeakSet(routePages());/*}embed-presenter*/
}
/*}else{*//*}document-scroll*//*split-top{*/function routeScrollFinishList(pane){
  if(!scrollWait())return;
  if(scrollOutside)routeScrollPreserved=pane;
  else /*scroll-task{*/scrollCancel/*}else{*/routeScrollCancel/*}scroll-task*/();
}
function routeScrollResize(publish){
  const earlier=routeScrollObserver.takeRecords();
  try{publish();}finally{
    routeScrollObserver.takeRecords();
    if(earlier.length)retryScroll();
  }
}/*}else{*//*}split-top*/
function routeScrollers(/*capture-inert{*/skip,capture/*}else{*//*split-top{*/skip/*}else{*//*}split-top*//*}capture-inert*/){
  if(r.inert||r.hidden)return[];
  /*split-top{*/const pane=n=>CSS.escape(n.dataset.k),blocked='[hidden],/*capture-inert{*/'+(capture?'':'/*}else{*//*}capture-inert*/[inert]:not([data-route-top=false]),/*capture-inert{*/')+'/*}else{*//*}capture-inert*/[data-route-top=false]'+
    /*split-decl{*/(routeSplitPanes.length?routeSplitPanes:routeSplitShown&&routeSplitPane?[routeSplitPane]:[]).map(n=>':not([data-k='+pane(n)+'])').join('')/*}else{*/(routeSplitShown?':not([data-k='+pane(routeSplitPane)+'])':'')/*}split-decl*/+
    (skip?.isConnected?', [data-k='+pane(skip)+']':'');
  /*}else{*//*capture-inert{*/const blocked=capture?'/*captured*/':'[hidden],[inert]';
  /*}else{*//*}capture-inert*//*}split-top*/
  /*single-scroller{*/const n=r.querySelector(/*query*/);return n?[n]:[];/*}else{*/
  /*svg-scroll{*/const nodes=/*}else{*/return /*}svg-scroll*/r.querySelectorAll(/*query*/);
  /*svg-scroll{*/return Array.from(nodes).filter(node=>{for(;node!==r;node=node.parentElement)if(node instanceof SVGElement&&node.inert/*split-top{*/&&node.dataset.routeTop!=='false'/*}else{*//*}split-top*/)return false;return true;});/*}else{*//*}svg-scroll*/
  /*}single-scroller*/
}
function routeScrollRestore(restore/*scroll-task{*/,task/*}else{*//*}scroll-task*//*split-placement{*/,skip=routeScrollKeep/*}else{*//*}split-placement*/){/*startup{*/if(startupScroll!==undefined&&(!current().scroll||startupScroll))return;/*}else{*//*}startup*//*split-placement{*/routeScrollKeep=0;/*}else{*//*}split-placement*//*retained-scroll{*/const selection=routeScrollSelection;/*scroll-task{*//*}else{*/routeScrollSelection=undefined;/*}scroll-task*//*}else{*//*}retained-scroll*//*scroll-task{*/if(!task){/*}else{*//*}scroll-task*//*retained-scroll{*/routeScrollSelection=undefined;/*}else{*//*}retained-scroll*/routeScrollObserver.disconnect();if(!restore)routeScrollWaiting=null;/*native-pop{*/entry=historyEntry();/*}else{*//*}native-pop*//*scroll-task{*/}/*}else{*//*}scroll-task*//*embed-presenter{*/let/*}else{*/const/*}embed-presenter*/ epoch=/*scroll-task{*/task||/*}else{*//*}scroll-task*/++routeScrollEpoch,/*native-pop{*//*}else{*/key=/*scroll-task{*/task||/*}else{*//*}scroll-task*/historyEntry().key,/*}native-pop*/saved=restore&&/*private-rows{*/entryPaths/*}else{*/current/*}private-rows*/().scroll,live=published;/*continuation{*/if(restore==='same'&&!saved){routeScrollWaiting=null;return;}/*}else{*//*}continuation*//*split-top{*//*split-placement{*/skip||=/*}else{*/const skip=/*}split-placement*/restore?(routeScrollWaiting===historyEntry().key?routeScrollPreserved:routeSplitRetained):routeSplitPane?.dataset.routeTop==='false'?routeSplitPane:undefined;/*}else{*//*}split-top*/
/*modal-place{*/const uncovered=!restore&&live?.stack.at(-2)?.[0]===routeTop()[0]&&routePresenter;
/*}else{*//*}modal-place*//*embed-presenter{*/let correct;
if(saved&&routePagesLeft?.position&&routeTop()[0]===routePageVisit&&routePagesLeft.has(routePages()[0])){
  const page=routePagesLeft,position=page.position,[x,y]=saved.window;
  if(position[0]!==x||position[1]!==y){
    const owner=historyEntry().key;
    correct=event=>{
      const jumped=scrollX===x&&scrollY===y;
      if(event&&!jumped)return;
      window.removeEventListener('scroll',correct);
      correct=null;
      if(jumped&&page===routePagesLeft&&r.isConnected&&owner===historyEntry().key)
        window.scrollTo({left:position[0],top:position[1],behavior:'instant'});
    };
    addEventListener('scroll',correct);
    saved={...saved,window:position};
    /*private-rows{*/savePaths/*}else{*/writeRecord/*}private-rows*/({scroll:saved});
  }
  routePagesLeft.placing=epoch;
}
/*}else{*//*}embed-presenter*//*scroll-peers{*/if(!restore||!scrollWait())movedPanes=undefined;
/*}else{*//*}scroll-peers*//*scroll-task{*/let undo;
function placeNow(apply){
 try{apply();}catch(error){
  if(undo)for(const [p,left,top]of undo.reverse())Element.prototype.scrollTo.call(p,{left,top,behavior:'instant'});
  throw error;
 }
}
/*}else{*//*}scroll-task*//*private-offsets{*/const filtered=saved&&!captures.get(historyEntry().key)?.scroll;
/*}else{*//*}private-offsets*//*kept{*/const kept=r._kept=/*scroll-task{*/task||/*}else{*//*}scroll-task*/saved?null:Object.assign(new Map(),{visit:routeTop()[0],nodes:()=>[/*place-window{*/document.scrollingElement??r,/*}else{*//*}place-window*/...routeScrollers()]});
/*}else{*//*}kept*//*holds-end{*/let recorded=saved;/*}else{*//*}holds-end*/function place(node,/*public-offsets{*/left=saved?0:node._offsets?.scrollLeft??0,top=saved?0:node._offsets?.scrollTop??0/*}else{*/left,top/*}public-offsets*/){/*modal-place{*/if(uncovered/*window-node{*/&&node!==window/*}else{*//*}window-node*/&&(/*modal-columns{*/routeSplitPanes.some(p=>p.contains(node))||/*}else{*//*}modal-columns*/uncovered.contains(node)))return;
 /*}else{*//*}modal-place*//*scroll-peers{*/if(movedPanes?.has(node))return;/*}else{*//*}scroll-peers*//*holds-end{*/if(node._endVisit?.(recorded))return;/*}else{*//*}holds-end*/
 /*private-offsets{*/if(left===undefined){
   let offsets=node._offsets;
   if(saved&&offsets&&(!filtered||publicPath(routePath(node))))offsets=null;
   left=offsets?.scrollLeft??0;
   top=offsets?.scrollTop??0;
 }
 /*}else{*//*}private-offsets*/const p=node/*place-window{*/!==window?node:document.scrollingElement/*}else{*//*}place-window*/,move=(a,b,n)=>a!==b&&(Math.abs(b)<=n||live&&Math.sign(b)*n!==a);
 /*kept{*/const [x,y]=kept?.visit===routeTop()[0]&&kept.get(p)||[];
 [left,top]=[left||(x?p.scrollLeft:0),top||(y?p.scrollTop:0)];
 /*}else{*//*}kept*//*scroll-task{*/if(task){const x=p.scrollLeft,y=p.scrollTop;if(x!==left||y!==top)(undo??=[]).push([p,x,y]);}/*}else{*//*}scroll-task*/
 if(/*scroll-task{*/task||/*}else{*/!restore/*window-node{*/&&node!==window/*}else{*//*}window-node*/||/*}scroll-task*/move(p.scrollLeft,left,p.scrollWidth-p.clientWidth)||move(p.scrollTop,top,p.scrollHeight-p.clientHeight))node.scrollTo({left,top,behavior:'instant'});
}
/*scroll-task{*/(task?placeNow:requestAnimationFrame)/*}else{*/requestAnimationFrame/*}scroll-task*/(()=>{/*kept{*/if(r._kept===kept)r._kept=null;
/*}else{*//*}kept*//*embed-presenter{*/correct?.();
/*}else{*//*}embed-presenter*/if(/*scroll-task{*/!task&&(/*}else{*//*}scroll-task*/epoch!==routeScrollEpoch||/*native-pop{*/entry.key/*}else{*/key/*}native-pop*/!==historyEntry().key||!r.isConnected/*scroll-task{*/)/*}else{*//*}scroll-task*/)return;let waiting/*scroll-task{*//*}else{*/=false/*}scroll-task*//*split-top{*/,outside=false;
const listPath=saved?.nodes?.length&&routeSplitShown?routePath(routeSplitPane):null;
const waitAt=path=>{waiting=true;outside||=!listPath?.length||!listPath.every((key,i)=>key===path[i]);};
/*}else{*/;/*}split-top*//*direct-scroll{*/let [owner]=routeScrollers();/*}else{*/const reset=new Set(/*retained-scroll{*/selection&&!restore?routeScrollReset(selection/*split-top{*/,skip/*}else{*//*}split-top*/):/*}else{*//*}retained-scroll*/routeScrollers(/*split-top{*/skip/*}else{*//*}split-top*/));/*}direct-scroll*//*scroll-index{*/const index=saved&&new Map();/*}else{*//*}scroll-index*//*control.window-before*/for(/*control.scroll-binding*/ [path,x,y/*frame-record{*/,frame/*}else{*//*}frame-record*/]of saved?.nodes||[]){const node=routeNode(path/*frame-record{*/,saved.visit,frame/*}else{*//*}frame-record*//*split-top{*/,skip||true/*}else{*//*}split-top*//*scroll-index{*/,index/*}else{*//*}scroll-index*/);/*split-top{*/if(node===false)continue;/*}else{*//*}split-top*//*scroll-peers{*/if(movedPanes?.has(node))continue;/*}else{*//*}scroll-peers*/if(routeShown(node)){/*direct-scroll{*/if(owner===node)owner=null;/*}else{*/reset.delete(node);/*split-decl{*/if(routeSplitLive(node))continue;/*}else{*//*}split-decl*//*}direct-scroll*//*control.restore-row*/place(node,x,y);if(Math.abs(node.scrollLeft-x)>=1||Math.abs(node.scrollTop-y)>=1)/*split-top{*/waitAt(path)/*}else{*/waiting=true/*}split-top*/;}else /*overlay-scroll{*/if(x||y||!node?.closest('dialog:not([open]),[popover]:not(:popover-open)'))/*}else{*//*}overlay-scroll*//*split-top{*/waitAt(path)/*}else{*/waiting=true/*}split-top*/;}/*holds-end{*/recorded=0;/*}else{*//*}holds-end*//*direct-scroll{*/if(owner)place(owner/*}else{*/for(const node of reset)/*split-decl{*/if(!routeSplitLive(node))/*}else{*//*}split-decl*/place(node/*}direct-scroll*//*bound-offsets{*//*}else{*/,0,0/*}bound-offsets*/);/*place-window{*//*control.window-after*//*document-scroll{*//*page-header{*/dispatchEvent(new Event('exact-page'));/*}else{*//*}page-header*/const page=saved||restore?null:routePages()[0],still=routePagesLeft?.has(page)&&page.closest('[inert]')&&nav.stack.some(([id])=>id===routePageVisit);
if(saved||!restore&&!still/*modal-place{*/&&!(uncovered&&uncovered.contains(page))/*}else{*//*}modal-place*/)place(window,page?._offsets?.scrollLeft??left,page?._offsets?.scrollTop??top);routePageSeen(nav.stack);/*}else{*/if(saved||!restore)place(window,left,top);/*}document-scroll*//*}else{*//*}place-window*//*stacked{*/if(restorePresenters(place))waiting=/*split-top{*/outside=/*}else{*//*}split-top*/true;/*}else{*//*}stacked*//*scroll-task{*/if(task)return;/*}else{*//*}scroll-task*//*stack-hash{*//*}else{*//*embed{*//*}else{*//*no-parts{*//*}else{*/if(!saved&&location.hash/*continuation{*//*}else{*/&&(live||fresh)/*}continuation*/){
  let part=location.hash.slice(1);
  try{part=decodeURIComponent(part);}catch{}
  const node=document.getElementById(part);
  if(r.contains(node)&&routeVisible(node))node.scrollIntoView({behavior:'instant'});
}/*}no-parts*//*}embed*//*}stack-hash*//*document-scroll{*/routePagesLeft=null;
/*}else{*//*}document-scroll*//*place-window{*/if(saved&&/*scroll-peers{*//*pending-panes{*//*document-scroll{*/!movedPanes?.has(window)&&/*}else{*//*}document-scroll*//*}else{*/!movedPanes&&/*}pending-panes*//*}else{*//*}scroll-peers*/(Math.abs(scrollX-left)>=1||Math.abs(scrollY-top)>=1))/*split-top{*/waiting=outside=true/*}else{*/waiting=true/*}split-top*/;/*}else{*//*}place-window*//*split-top{*/scrollOutside=outside;routeScrollPreserved=waiting?skip:undefined;/*}else{*//*}split-top*//*pending-panes{*/backFrame=0;/*}else{*//*}pending-panes*/routeScrollWaiting=waiting?/*native-pop{*/entry.key/*}else{*/key/*}native-pop*/:null;if(waiting){routeScrollObserver.observe(r,{subtree:true,childList:true,attributes:true,characterData:true});routeScrollObserver.observe(document.head,{childList:true});}});}
function /*scroll-task{*/scrollCancel/*}else{*/routeScrollCancel/*}scroll-task*/(/*scroll-peers{*/event/*}else{*//*}scroll-peers*/){
 /*scroll-peers{*/if(event&&(/*pending-panes{*/pending||backFrame===routeScrollEpoch||/*}else{*//*}pending-panes*/scrollWait())){
   const pane=event.target.closest?.(/*split-top{*/scrollers/*}else{*//*retained-scroll{*/scrollers/*}else{*/routeScrollQuery/*}retained-scroll*//*}split-top*//*own-boxes*/);
   if(pane){
     /*pending-panes{*/if(pending&&!pending.panes?.has(routeTop()))pending.panes=new WeakSet([routeTop()]);
     /*}else{*//*}pending-panes*/const panes=/*pending-panes{*/pending?.panes??/*}else{*//*}pending-panes*/(movedPanes??=new WeakSet());
     if(panes.has(pane))return;
     /*pending-panes{*//*document-scroll{*/if(pane.closest('$page'))panes.add(window);
     /*}else{*//*}document-scroll*//*}else{*//*}pending-panes*/for(let n=pane;n;n=n.parentElement)panes.add(n);
     /*pending-panes{*/if(!pending){
       if(scrollWait())routeScrollRestore(true);
       return;
     }/*}else{*//*window-node{*/panes.add(window);/*}else{*//*}window-node*/
     return routeScrollRestore(true);/*}pending-panes*/
   }
 }
/*}else{*//*}scroll-peers*/routeScrollWaiting=null;/*split-top{*/routeScrollPreserved=undefined;scrollOutside=false;/*}else{*//*}split-top*/routeScrollEpoch++;routeScrollObserver.disconnect();}
for(const type of ['wheel','touchmove','pointerdown','keydown'])
  addEventListener(type,/*scroll-task{*/scrollCancel/*}else{*/routeScrollCancel/*}scroll-task*/,{capture:true,passive:true});
r.addEventListener('load',retryScroll,true);
"#;

pub(crate) fn admit(plan: &Plan, census: &mut crate::census::Census) {
    use crate::projection::props::direct;
    use exact_kernel_style::PropId::ScrollRestoration;
    for site in (0..plan.nodes.len()).filter(|&site| has_prop(plan, site, ScrollRestoration)) {
        if !matches!(
            direct(plan, site, ScrollRestoration),
            Some("auto" | "manual")
        ) {
            census.refuse(format!("node:{site}"), "scroll-restoration is \"auto\" (Back and Forward put the box where it was) or \"manual\" (the app places it)");
        }
    }
}

/// Whether the view has a box that scrolls.
pub(crate) fn scrolls(plan: &Plan) -> bool {
    plan.view_nodes()
        .any(|(site, node)| is_scroller(plan, site, &node))
}

/// Browser restoration alone can run before a fade reveals the page. A stack of sheets
/// can also keep the page in the window across several history entries. A covered visit takes
/// its new address as the person arrives, which ends the restoration in Firefox.
pub(crate) fn places(plan: &Plan) -> bool {
    plan.facts.route_options.page_fade
        || crate::routes::operations(plan).cover
        || !plan.scroll_sites().automatic.is_empty()
        || crate::routes::split::stacked_sheets(plan) && crate::output::page_in_flow(plan)
}

/// The scroll boxes that a session saves and places.
pub(crate) fn scroll_kinds(plan: &Plan) -> Vec<usize> {
    plan.scroll_sites().automatic.clone()
}

pub(crate) fn is_scroller(plan: &Plan, site: usize, node: &exact_plan::NodesRow) -> bool {
    use crate::{mode::style, routes::split::literal_value};
    use exact_kernel_style::{NodeType, Overflow, PropId, StyleId};
    if NodeType::from_wire(node.node_type).is_some_and(NodeType::scrolls_by_default) {
        return true;
    }
    let axis = |id| match style(plan, node, id) {
        None => Some(Overflow::Visible),
        Some(b) => literal_value(plan, b.expr).and_then(Overflow::from_name),
    };
    let (Some(x), Some(y)) = (axis(StyleId::OverflowX), axis(StyleId::OverflowY)) else {
        return true;
    };
    let scrolls = |value, offset| match value {
        Overflow::Clip | Overflow::Visible => false,
        Overflow::Hidden => has_prop(plan, site, offset),
        _ => true,
    };
    scrolls(x.computed(y), PropId::ScrollLeft) || scrolls(y.computed(x), PropId::ScrollTop)
}

/// The browser goes to the part that a first link names, or the session once it placed its boxes.
pub(crate) fn link_scroll(plan: &Plan, url: &str) -> String {
    let part = format!("{url}.hash?undefined:");
    pick(!places(plan), part) + "'manual'"
}

/// A scalar script can leave before the first patch writes the row keys.
/// Follow mounted parents across component and slot boundaries.
pub(crate) fn mounted_path_keys(
    plan: &Plan,
    runner: &exact_core_engine::DevStyleSnapshot,
    scrollers: &[usize],
) -> std::collections::BTreeSet<exact_core_engine::SsrViewId> {
    let mut keys = std::collections::BTreeSet::new();
    for view in crate::routes::split::visible_views(plan, runner) {
        let Some(site) = runner.view_site(view) else {
            continue;
        };
        if scrollers.binary_search(&(site.0 as usize)).is_err() {
            continue;
        }
        let path = std::iter::successors(Some(view), |&id| runner.view_node(id)?.parent);
        for id in path {
            if runner.view_occurrences(id).next().is_none() || !keys.insert(id) {
                break;
            }
        }
    }
    keys
}

/// Keep the rest of each scroll path in case a static block skips its descendants.
pub(crate) fn path_sites(plan: &Plan) -> std::collections::BTreeSet<u32> {
    use crate::mode::{ancestry, parent};
    let quiet = |id: NodesId| plan.node(id).handlers.is_empty();
    let unkeyed = |id: &NodesId| parent(plan, &plan.node(*id)).is_some_and(quiet);
    let sites = &plan.scroll_sites().automatic;
    let boxes = sites.iter().map(|&i| NodesId(i as u32));
    let single = boxes.filter(|id| !plan.repeated(plan.node(*id).arm));
    let paths = single.flat_map(|id| ancestry(plan, Some(id)).take_while(unkeyed));
    paths.map(|id| id.0).collect()
}

pub(crate) const SCROLL_NODE: &str = "[routePath(n),n.scrollLeft,n.scrollTop,/*frame-record{*/routeOwner(n)/*}else{*/null/*}frame-record*/]";

pub(crate) fn capture_nodes(
    plan: &Plan,
    kinds: &[usize],
    query: Option<&str>,
    node: &str,
    direct: bool,
) -> (String, bool, bool) {
    let around = plan.places_of(kinds).0.into_iter();
    let around = around.flat_map(|(at, _)| crate::mode::ancestry(plan, at));
    let boxes = kinds.iter().copied().chain(around.map(|id| id.0 as usize));
    let (mut inert, mut overlay) = (false, false);
    for site in boxes {
        inert |= has_prop(plan, site, exact_kernel_style::PropId::Inert);
        overlay |= crate::routes::dialog_or_popover(plan, site);
    }
    let boxes = choose(inert, "routeScrollers(null,true)", "routeScrollers()");
    let live = query.is_none() && plan.facts.split_navigation && !plan.route_splits.is_empty();
    let captured = live.then(|| format!("routeSplitCapture({boxes})"));
    let query = query.or(captured.as_deref()).unwrap_or(boxes);
    let visible = "n.checkVisibility({visibilityProperty:true})";
    let outside = "n.scrollLeft||n.scrollTop||!n.closest('dialog,[popover]')";
    let filtered = |test: &str| format!("Array.from({query}).filter(n=>{test}).map(n=>{node})");
    let nodes = match (inert, overlay) {
        (true, true) => filtered(&format!("{visible}&&({outside})")),
        (true, false) => filtered(visible),
        (false, true) => filtered(outside),
        _ if direct => format!("{query}.map(n=>{node})"),
        _ => format!("Array.from({query},n=>{node})"),
    };
    (nodes, inert, overlay)
}

fn shared_paths(plan: &Plan, (places, shown): (&[Place], usize)) -> bool {
    let ordinary = |id| !router_tabs(plan, id) && entry_tabs(plan, id).is_none();
    if places.iter().any(|&(_, arm)| plan.in_keyed_fill(arm)) {
        return true;
    }
    if shown == 1 {
        let mut regions = places.iter().flat_map(|&(_, arm)| plan.repeat_regions(arm));
        return regions.any(ordinary);
    }
    // With several paths, also check repeated siblings under any shared parent.
    let path = |&(at, _): &Place| crate::mode::ancestry(plan, at).map(Some).chain([None]);
    let parents: std::collections::HashSet<_> = places.iter().flat_map(path).collect();
    !parents.is_empty()
        && plan.regions.iter().enumerate().any(|(i, row)| {
            row.kind == RegionKind::Each
                && ordinary(RegionsId(i as u32))
                && parents.contains(&dom_parent(plan, row.parent, row.arm))
        })
}

const MIN_SCROLL_GROUP: usize = 5;

// With a common prefix first, a browser rejects a branch without trying each scroll box in it.
fn scroll_keys(keys: &[(String, String)], depth: usize) -> String {
    let mut selectors = Vec::new();
    for group in keys.chunk_by(|a, b| a.0.get(..depth) == b.0.get(..depth)) {
        match group[0].0.get(..depth) {
            Some(prefix) if group.len() >= MIN_SCROLL_GROUP => {
                let inner = scroll_keys(group, depth + 1);
                selectors.push(format!("[data-k^={prefix}]:is({inner})"));
            }
            _ => selectors.extend(group.iter().map(|(_, selector)| selector.clone())),
        }
    }
    selectors.join(",")
}

/// The selector of a covered page, if a page that stays in the document while another covers it can
/// hold a dialog.
pub(crate) fn covered_dialogs(plan: &Plan) -> Option<&'static str> {
    let framed = |id| crate::routes::entry_frame(plan, &plan.node(NodesId(id as u32)));
    crate::focus::pages(plan)
        .filter(|_| crate::control::holds_dialog(plan, false, framed))
        .map(|pages| pages.covered)
}

// A covered page clips even a descendant that sets visibility back to visible.
pub(crate) const CAPTURE_BLOCKED: &str = r#"[hidden],[data-route-pane=""][inert]"#;

const BLOCKED: &str = "[hidden],[inert]";

pub(crate) fn within_page(selector: &str, blocked: &str) -> String {
    format!(":is({selector}):not({blocked},:scope :is({blocked}) *)")
}

pub(crate) fn scroll_selector(plan: &Plan, kinds: &[usize], literal: bool) -> String {
    let mut keys = Vec::new();
    let mut marked = false;
    for &id in kinds {
        if plan.marked_scroller(id) {
            if !marked {
                keys.push((String::new(), "[data-exact-scroll][data-k]".into()));
                marked = true;
            }
        } else {
            let selector = if id == 0 || id * 10 >= plan.nodes.len() {
                format!("[data-k^=n{id}]")
            } else {
                // A slot's content belongs to the component that wrote it.
                let arms = plan.lexical_arms(plan.nodes.get(id).unwrap().arm);
                let shared = |arm| plan.component_defs.iter().any(|def| def.arm == arm);
                let slot = optional(arms.iter().any(|(arm, _)| shared(*arm)), || {
                    format!(r#",[data-k^="n{id}:"]"#)
                });
                format!(r#"[data-k=n{id}],[data-k^="n{id}["]{slot}"#)
            };
            keys.push((format!("n{id}"), selector));
        }
        if has_prop(plan, id, exact_kernel_style::PropId::Markup) {
            keys.push((format!("m{id}"), format!("[data-k^=m{id}-]")));
        }
    }
    if keys.len() >= MIN_SCROLL_GROUP {
        keys.sort_unstable();
    }
    let selector = if keys.is_empty() {
        ":not(*)".to_owned()
    } else {
        scroll_keys(&keys, 2)
    };
    if literal {
        within_page(&selector, BLOCKED)
    } else {
        selector
    }
}

pub(crate) fn scroll_session(
    plan: &Plan,
    task: bool,
    carry: bool,
    native: bool,
    ports @ (keep_rows, document_window): (bool, bool),
) -> Result<String, String> {
    use crate::projection::nodes::{disposition, Disposition::Element, SVG};
    use crate::routes::select_template;
    const FOCUS: &str = "{focus,focusVisit:routeTop()[0],focusFrame:/*frame-record{*//*inline-owner{*//*frame-of*//*}else{*/routeOwner(node)/*}inline-owner*//*}else{*/null/*}frame-record*/}";
    // A fragment has no split runtime, also when its routes declare a split.
    let split = plan.facts.split_navigation;
    let columns = split && !plan.route_splits.is_empty();
    let kinds = plan.scroll_sites().automatic.as_slice();
    let retained = enabled(plan);
    const SAVE: &str = "/*private-rows{*/savePaths/*}else{*/writeRecord/*}private-rows*/";
    let svg = plan.nodes.iter().enumerate().any(|(site, node)| {
        crate::routes::split::pane(plan, site)
            && exact_kernel_style::NodeType::from_wire(node.node_type)
                .is_some_and(|kind| matches!(disposition(kind), Element(_, SVG)))
    });
    let single = matches!(kinds, [id] if !split && !retained && !svg
        && crate::control::unconditional(plan, &plan.node(NodesId(*id as u32)))
        && !has_prop(plan, *id, exact_kernel_style::PropId::Markup));
    // A second pass corrects the placement made in the traversal task.
    // Resetting the saved owner first would publish a second scroll event.
    let direct = single && task && !keep_rows && !document_window;
    let window = crate::page_scroll::places_window(plan);
    let record = keep_rows
        .then(|| crate::list_window::route_capture(SCROLL_NODE, document_window && !window));
    let node = record.as_deref().unwrap_or(SCROLL_NODE);
    let (nodes, inert, overlay) = capture_nodes(plan, kinds, None, node, direct);
    let position = pick(window, "window:[scrollX,scrollY],");
    let scroll = format!("(fields??={{}}).scroll={{visit:routeTop()[0],{position}nodes:{nodes}}};");
    let key = pick(keep_rows, "const key=historyEntry().key;");
    let ready = choose(keep_rows, "routeScrollWaiting!==key", "!scrollWait()");
    let waiting = pick(columns, "else routeSplitCapture(routeScrollers());");
    let places = places(plan);
    let (runtime, capture, restore, commit) = if !places {
        const RESET: &str = "if(published&&moved&&traversing!==true/*native-pop{*/&&!target/*}else{*//*}native-pop*/)scrollTo({left:0,top:0,behavior:'instant'});";
        let capture = format!("{SAVE}({FOCUS});}}");
        (String::new(), capture, "", pick(window, RESET))
    } else {
        let literal = !split && !retained;
        let name = choose(literal, "routeScrollQuery", "scrollers");
        let fixed = literal && !inert;
        let selector = scroll_selector(plan, kinds, fixed);
        let query = if fixed {
            name.to_owned()
        } else {
            let blocked = choose(split || inert, "'+blocked+'", BLOCKED);
            format!("'{}'", within_page(&format!("'+{name}+'"), blocked))
        };
        let runtime = SCROLL_RUNTIME
            .replace("/*query*/", &query)
            .replace("/*captured*/", CAPTURE_BLOCKED);
        let runtime = format!("const {name}='{selector}';{runtime}");
        let runtime = crate::list_window::route_restore(&runtime, ports, window, split)?;
        let capture = format!("let fields=focus.length?{FOCUS}:null;{key}if(/*scroll-peers{{*/movedPanes||/*}}else{{*//*}}scroll-peers*/{ready}){scroll}{waiting}if(fields){SAVE}(fields);"
        );
        let restore = "routeScrollRestore(/*cover{*/routeStart!==routeTop()[0]&&(/*}else{*//*}cover*//*continuation{*/sameVisit?'same':/*}else{*//*}continuation*/true/*cover{*/)/*}else{*//*}cover*/);/*cover{*/routeStart=null;/*}else{*//*}cover*/";
        let commit = if task {
            // A first link installs the continuation before later panes can mount.
            "if(moved/*native-pop{*/&&!target/*}else{*//*}native-pop*/&&traversing!==true){/*split-placement{*/routeScrollKeep=now.length<old.length/*tabs{*/&&!tabChanged/*}else{*//*}tabs*/&&old[0][0]===now[0][0]&&old[0][2]===now[0][2]&&/*split-decl{*/routeSplitShown/*}else{*/matchMedia(routeSplitMedia.media).matches/*}split-decl*/&&routeSplitRetained;/*}else{*//*}split-placement*/if(published&&r.isConnected/*split-placement{*/&&!routeScrollKeep/*}else{*//*split-top{*/&&!(routeSplitRetained&&now.length<old.length/*tabs{*/&&!tabChanged/*}else{*//*}tabs*/)/*}else{*//*}split-top*//*}split-placement*/){routeScrollRestore(false,true);}/*continuation{*//*}else{*/if(place)/*}continuation*/routeScrollRestore(!published&&!foreign);}"
        } else {
            "if(moved&&!traversing/*native-pop{*/&&!target/*}else{*//*}native-pop*//*continuation{*//*}else{*/&&place/*}continuation*/)routeScrollRestore(!published&&!foreign);"
        };
        (runtime, capture, restore, commit)
    };
    let carry = split && task && carry;
    let offsets = !kinds.is_empty()
        && (crate::projection::props::offsets(plan) || crate::scroll_start::SCRIPT.selected(plan));
    let runtime = select_template(&runtime, "bound-offsets", offsets);
    use exact_kernel_style::PropId::{Hatch, Id, Markup};
    let has = |id| crate::plan::has_prop(plan.bindings.iter(), id);
    let names_parts = has(Id) || has(Markup) || has(Hatch);
    let runtime = select_template(&runtime, "no-parts", !names_parts);
    let runtime = select_template(&runtime, "capture-inert", inert);
    let runtime = select_template(&runtime, "overlay-scroll", overlay);
    let private = private_paths(plan);
    let pattern = private.then(|| private_pattern(plan)).flatten();
    // The choice of history writer sits inside the embedded page's placement.
    let runtime = select_template(&runtime, "private-rows", pattern.is_some());
    let presenter = crate::page_scroll::presenter_selector(plan);
    let modal = presenter.is_some();
    let runtime = select_template(&runtime, "window-node", window);
    let runtime = select_template(&runtime, "modal-columns", columns);
    let runtime = select_template(&runtime, "modal-place", modal);
    let runtime = crate::page_scroll::session(plan, &runtime);
    let holds = crate::list_window::holds_end(plan);
    let runtime = select_template(&runtime, "holds-end", holds);
    let mut runtime = select_template(&runtime, "scroll-task", task);
    runtime.push_if(retained, include_str!("route-retained-scroll.js"));
    let runtime = select_template(&runtime, "marked", plan.facts.route_options.mark_scrollers);
    let paths = pattern.map(|pattern| {
        let source = include_str!("route-recorded-paths.js");
        format!("const pathFields=['focus','focusVisit','focusFrame','scroll'],privateKey={pattern};{source}")
    });
    let runtime = select_template(&runtime, "private-offsets", offsets && paths.is_some());
    let runtime = select_template(&runtime, "public-offsets", offsets && paths.is_none());
    let shell_travel = plan.facts.route_options.client_shell
        && plan.route_guards.is_empty()
        && crate::routes::has_navigate_handler(plan);
    let commit = select_template(commit, "tabs", crate::routes::expanded(plan));
    let slide = plan.facts.route_options.slide;
    let shared = crate::routes::slide::shared(plan);
    let slide_script = crate::page_motion::script(plan);
    let slide_script = select_template(&slide_script, "shared", shared);
    let session = crate::routes::session_template()?;
    let mut session = select_template(&session, "modal-place", modal);
    if let Some(selector) = presenter {
        session = session.replace("$presenter", &selector);
    }
    let dialogs = covered_dialogs(plan).map(|covered| {
        crate::events::compact_script(include_str!("route-dialogs.js")).replace("$covered", covered)
    });
    let leaves = dialogs.is_some();
    let source = [
        paths.as_deref().unwrap_or_default(),
        &crate::page_scroll::session(plan, &session),
        r#"function routeCapture(/*startup{*/event/*}else{*//*capture-event{*/event/*}else{*//*}capture-event*//*}startup*/){/*startup{*/if(adoption&&event){if(!event.destination.sameDocument&&event.downloadRequest===null)adoption=event.signal;return;}/*}else{*//*}startup*/if(!published||traversing||publishing/*split-blur{*/||turn.waits?.arrival/*}else{*//*}split-blur*/||/*native-pop{*/pending&&event||!pending&&/*}else{*//*}native-pop*/routeAddress()!==routeTop()[2])return;
"#,
        pick(slide, "if(slideUpdate?.arrival)return;"),
        // An overlay above the visit can be gone when the person comes back.
        "const node=/*shell-travel{*/routeOpener(document.activeElement,event)/*}else{*/document.activeElement/*}shell-travel*/,focus=/*page-overlay{*/inPanel()?[]:/*}else{*//*}page-overlay*/routePath(node);",
        // The browser omits symbol keys when it copies a visit into history.
        "/*native-pop{*/if(pending)return pending.opener=focus.length&&{focus};/*}else{*//*}native-pop*/",
        pick(!places || native, "if(focus.length){"),
        pick(native, "routeTop()[opener]=navigation.traverseTo?null:{focus};"),
        pick(places && native, "}"),
        &capture,
        r#"}
/*page-overlay{*/const inPanel=()=>r.querySelector(':is(dialog,[role$=dialog]/*page-popover{*/,:popover-open /*popover-widgets{*/:is(button,a,[data-exact-press])/*}else{*/button/*}popover-widgets*/:focus/*}else{*//*}page-popover*/):focus-within:not([/*frame*/],[/*frame*/] *)');
/*}else{*//*}page-overlay*//*headings{*//*frame-walk{*/function routeHeading(s){return [...r.querySelectorAll(s+/*headings*/)].find(routeVisible);}/*}else{*//*}frame-walk*//*}else{*//*}headings*/
function routeRefocus(record){/*native-pop{*/record=routeTop()[opener]||record||{};/*}else{*//*}native-pop*//*page-overlay{*/if(inPanel())return;/*}else{*//*}page-overlay*//*focus-claim{*/const held=r._claim&&r.getRootNode().activeElement;r._claim=false;if(!held||held===r||!r.contains(held)||!routeVisible(held)){/*}else{*//*}focus-claim*/let node=routeNode(record.focus/*frame-record{*/,record.focusVisit,record.focusFrame/*}else{*//*}frame-record*/);/*headings{*/if(!routeVisible(node)){node=/*frame-walk{*/routeHeading('[/*frame*/]')||routeHeading('')/*}else{*/Array.from(r.querySelectorAll(/*headings*/)).find(routeVisible)/*}frame-walk*/;if(node)node.tabIndex=-1;}node?./*}else{*/if(routeVisible(node))node./*}headings*/focus({preventScroll:true});/*focus-claim{*/}/*}else{*//*}focus-claim*/}
/*inline-focus{*//*}else{*/function routeRestore(/*continuation{*//*route-scroll{*/sameVisit,/*}else{*//*}route-scroll*//*}else{*//*}continuation*//*native-pop{*/request/*}else{*//*}native-pop*/){/*native-pop{*/if(!request)/*}else{*//*}native-pop*/routeRefocus(/*private-rows{*/entryPaths/*}else{*/current/*}private-rows*/());"#,
        pick(direct, "if(r.isConnected&&/*private-rows{*/entryPaths/*}else{*/current/*}private-rows*/().scroll?.visit===routeTop()[0])routeScrollRestore(true,true);"),
        restore,
        if retained { "routeScrollConfirm(false,routeTop());" } else { "" },
        "}/*}inline-focus*/\n",
        &runtime,
        &select_template(include_str!("route-focus.js"), "scroll-task", task),
        &dialogs.unwrap_or_default(),
        &crate::page_scroll::session(plan, include_str!("route-commit.js")),
        choose(plan.facts.leaving.get().any, "  dropGone();", "  "),
        if retained { "/*native-pop{*/if(!target)/*}else{*//*}native-pop*/routeScrollConfirm(tabChanged,top);" } else { "" },
        // A replacement can reuse the entry key while a restore still waits.
        pick(places, choose(task, "if(changed&&!moved)scrollCancel();", "if(changed&&!moved)routeScrollCancel();")),
        // The slide gets its type after its own commit. A later move interrupts it.
        pick(slide, "if(changed&&slideAnimation?.types.size)slideCancel();"),
        &commit,
        pick(modal, "routePresenter=null;"),
        pick(leaves, "if(moved)routeDialogs();"),
        &select_template(include_str!("route-receipt.js"), "slide", slide),
        &optional(shared, || {
            crate::events::compact_script(include_str!("route-shared.js"))
        }),
        &disabled_guard(&slide_script, slide && !plan.disabled_fieldsets().is_empty()),
    ]
    .concat();
    // Other alternatives enclose these, and an enclosed one is chosen first.
    let covers = crate::routes::operations(plan).cover;
    let source = select_template(&source, "cover", covers);
    let simple = !private && !shell_travel && plan.route_guards.is_empty() && back_or_select(plan);
    let source = select_template(&source, "focus-only", simple && !places);
    let source = select_template(&source, "recent-push", simple && (!places || single));
    let source = select_template(&source, "private-rows", paths.is_some());
    let source = select_template(&source, "cover-place", covers);
    let embed = places && plan.facts.embed_non_doc.get();
    let source = select_template(&source, "embed-leave", embed);
    let claims = crate::commands::selected(plan).claims_focus;
    let source = select_template(&source, "focus-claim", claims);
    let moves = shell_travel && crate::routes::moves_links(plan);
    let source = select_template(&source, "link-moves", moves);
    let source = select_template(&source, "shell-travel", shell_travel);
    // `navigate(url)` of an embedded app is a link of the page around it.
    let opened = shell_travel || plan.facts.route_options.embedded;
    let source = select_template(&source, "opened", opened);
    let source = select_template(&source, "route-scroll", places);
    let repeats = plan.regions.iter().any(|row| row.kind == RegionKind::Each);
    let source = select_template(&source, "capture-event", shell_travel || native);
    let source = select_template(&source, "wide-lookup", single && repeats);
    let source = select_template(&source, "mount-anchor", plan.facts.route_options.embedded);
    let source = select_template(&source, "page-parts", repeats && names_parts);
    let source = select_template(&source, "stack-hash", plan.facts.route_options.stack_hash);
    let source = select_template(&source, "split-decl", columns);
    let source = select_template(&source, "split-scroll-reader", split && places);
    let source = select_template(&source, "split-placement", carry);
    let source = select_template(&source, "split-top", split);
    let source = select_template(&source, "svg-scroll", svg);
    let source = select_template(&source, "single-scroller", single);
    let source = select_template(&source, "retained-scroll", retained);
    let source = select_template(&source, "direct-scroll", direct);
    let (places, shown) = plan.places_of(kinds);
    let shared = shared_paths(plan, (&places, shown));
    let indexed = retained && (split || shown > 1) || shared;
    // A gesture on a box that the app places leaves the others to their restore.
    let own = &plan.scroll_sites().manual;
    let more = optional(!own.is_empty(), || {
        format!("+',{}'", scroll_selector(plan, own, !split && !retained))
    });
    let source = source.replace("/*own-boxes*/", &more);
    let peers = shown > 1 || shared || !own.is_empty();
    // The set holds the visible visit and its moved elements. A second Back can change the visit.
    let pending = native && peers && !direct && !kinds.is_empty();
    let source = select_template(&source, "pending-panes", pending);
    let source = select_template(&source, "scroll-peers", peers);
    let source = select_template(&source, "place-window", window);
    let source = select_template(&source, "kept", crate::commands::scrolls_placed(plan));
    Ok(select_template(&source, "scroll-index", indexed))
}

pub(crate) fn client(plan: &Plan) -> bool {
    plan.routes.iter().any(|r| r.tab)
        || (plan.resources.is_empty() && back_or_select(plan))
        || !plan.route_guards.is_empty()
        || !plan.redirects.is_empty()
        // A stream lives as long as its document, so it asks for no route session.
        || !plan.facts.replies.has_streams()
            && plan.resources.iter().any(|r| {
                plan.type_(r.ty).kind == exact_plan::TypeKind::Record || !r.each.is_empty()
            })
}

pub(crate) fn scalar_session(plan: &Plan) -> bool {
    plan.router.is_some()
        && !crate::routes::retained(plan)
        && plan.mutations.is_empty()
        && !crate::admission::clock::enabled(plan)
        && ((!plan.handlers.is_empty() && !crate::resource::slots(plan).is_empty())
            || (!plan.resources.is_empty() && !plan.facts.replies.sites.is_empty()))
}

#[cfg(test)]
#[path = "route_scroll_tests.rs"]
mod tests;
