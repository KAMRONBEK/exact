//! Single-pass settled cold activation (`coldPatch`) and in-place single-loop fresh
//! specialization for `patch()`.
//!
//! Keeps one `document.createElement(row.tag)` site and every existing `control.rs` / `nodes.rs`
//! hook intact while skipping empty-parent `Map` allocations, `Object.entries()` array allocations,
//! and fresh `getAttribute` / `firstChild` / `textContent` reads, and preserving `node.dataset.k`.
use crate::control_emission::{choose, pick, walk_end, CLAIM_ROWS, FOCUSED_CURSOR};
use crate::events::Template;
use crate::plan::Plan;
use crate::resource::range_rows::{PRESS, WRITE_KEY};

/// The condition that finds a repeated row when a page adopts it. Its key is a list, or has a
/// colon after the use of a component compiled once.
pub(crate) fn repeated_key_guard(plan: &Plan) -> &'static str {
    choose(
        plan.component_uses.is_empty(),
        "if(row.key.includes('['))",
        "if(/[[:]/.test(row.key))",
    )
}

/// Adoption writes the frame that owns a visit, in a plan that has one.
pub(crate) fn frame_step(plan: &Plan) -> &'static str {
    let mut nodes = plan.nodes.iter();
    pick(
        !crate::routes::pane_frames(plan)
            && nodes.any(|node| crate::routes::entry_frame(plan, &node)),
        "if(row.attrs?.['data-route-frame']!==undefined)node.setAttribute('data-route-frame',row.attrs['data-route-frame']);",
    )
}

/// The first patch of a page that trusts the markup.
pub(crate) struct First {
    pub kept: bool,
    pub guards: bool,
    /// The condition under which a routed page does not trust the markup.
    reopen: Option<String>,
    /// How a split page finds the router that its markup shows.
    shown: Option<String>,
}

/// Declare the router that the markup of a split page shows: the one that its path opens, without
/// `_context`. A page whose router arrives with the first link has declared it (`cold_nav_core`).
fn shown_router(plan: &Plan, deferred: bool) -> String {
    if deferred {
        return String::new();
    }
    let empty = crate::tx_opt::empty_router(plan);
    format!("const shownRouter=current().router||routeTop()[2].includes('_context=')?(url=>routeMove('open',{empty},'',{{...routeURL(url,true),ctx:null,url:url.split('?')[0],fragment:''}}))(routeTop()[2]):nav;")
}

impl First {
    /// The history entry of a page can record a router with another address or another stack than
    /// the markup shows, and a server can have rendered the markup. Nor does the markup know a reply
    /// that the browser kept, a parameter, a query, a fragment, or a path that was not found. A split
    /// document compares its router instead. `language` is the condition of `texts::redrawn`.
    pub fn new(
        plan: &Plan,
        boot: &mut crate::tx_lazy::Boot,
        [routed, kept, guards, answers]: [bool; 4],
        language: &str,
    ) -> Self {
        let reopens = routed && !plan.facts.tx_split;
        boot.reads_address = reopens && crate::url_inputs::opens(plan);
        let stored = pick(kept, "||keptHasAny()");
        let lost = plan
            .route_index()
            .fallback()
            .map(|i| plan.str(plan.routes[i].name));
        let lost = crate::resource::quote(lost.unwrap_or_default());
        let reopen = reopens.then(|| {
            let arrived = pick(answers, "arrived||");
            format!("{language}{arrived}historyEntry().getState()?.router{stored}||(t=>t[5]||t[4].join('')||t[2].includes('?')||t[1]==={lost})(routeTop())")
        });
        let shown = (routed && plan.facts.tx_split && crate::active::reached(plan).shows_stack())
            .then(|| shown_router(plan, boot.nav.is_some()));
        Self {
            kept,
            guards,
            reopen,
            shown,
        }
    }

    /// For a page that adopts its elements before its first turn, print the condition as `keptBoot`
    /// and answer the adoption. The turn then writes what a kept reply or the router changes.
    pub fn apart(&self, js: &mut String) -> Option<&'static str> {
        let (kept, _) = crate::tx_opt::cold_values(self.guards);
        let Some(shown) = &self.shown else {
            js.push_if(self.kept, &format!("const keptBoot={kept};"));
            return self.kept.then_some(
                "if(keptBoot){coldPatch=true;try{patch(r,view());}finally{coldPatch=false;}",
            );
        };
        js.push_str(shown);
        let kept = pick(self.kept, "||keptHasAny()");
        js.push_str(&format!("const keptBoot=nav!==shownRouter{kept};"));
        Some("if(keptBoot){const live=nav;nav=shownRouter;coldPatch=true;try{patch(r,view());}finally{coldPatch=false;nav=live;}")
    }

    pub fn reopens(&self) -> bool {
        self.reopen.is_some()
    }

    /// Print what precedes the first turn. Its first patch adopts the elements by position. Where
    /// the page does not trust them, a second patch then compares every value of the same rows. Each
    /// patch lists the fields that wait for their early text, and only the last list counts.
    pub fn begin(&self, js: &mut String, moved: &str, controls: &crate::control::Hooks) -> bool {
        let Some(reopen) = &self.reopen else {
            return false;
        };
        let (_, cold) = crate::tx_opt::cold_values(self.guards);
        let open = pick(self.guards, "!r._refused&&(");
        js.extend([
            "reopened=",
            open,
            moved,
            reopen,
            pick(self.guards, ")"),
            ";",
        ]);
        js.push_str("if(reopened){const both=patch;patch=(...at)=>{patch=both;patch(...at);coldPatch=false;");
        let listed = controls.ordinary && controls.activates_early();
        js.push_if(listed, "controlEarly&&=[];");
        js.push_str("patch(...at);reopened=false;};}");
        js.extend(["coldPatch=", cold, ";try{"]);
        true
    }

    /// Positions agree only between an element and a row of one site. A button can lack its site.
    pub fn compare(first: &Option<Self>, mut dom: String, symbols: bool) -> Result<String, String> {
        if !first.as_ref().is_some_and(Self::reopens) {
            return Ok(dom);
        }
        let compare = choose(
            symbols,
            "k=>parseInt(k.slice(k.startsWith('svg:')?5:1)),stays=(n,row)=>n.localName===row.tag&&(!n.dataset.k||site(n.dataset.k)===site(row.key))",
            "k=>parseInt(k.slice(1)),stays=(n,row)=>n.dataset.k?site(n.dataset.k)===site(row.key):n.localName===row.tag",
        );
        dom.patch(
            "let coldPatch=false;",
            &format!("let coldPatch=false,reopened=false;const site={compare};"),
        )?;
        dom.patch(
            "if(k.length===live.length){",
            "if(k.length===live.length&&(!reopened||live.every((row,i)=>stays(k[i],row)))){",
        )?;
        for same in ["if(parent._rows===rows)", "if(node&&node._row===row)"] {
            if dom.contains(same) {
                dom.patch(same, &same.replacen('(', "(!reopened&&", 1))?;
            }
        }
        Ok(dom)
    }
}

/// Wire single-pass settled cold activation (`coldPatch`), lazy `_door` allocation,
/// dead-before-place keyed reconciliation, and in-place single-loop fresh specialization
/// into `patch()`.
pub(crate) fn wire_cold_patch(
    mut out: String,
    has_head: bool,
    route_keys: Option<(&str, &str)>,
    (artwork, offsets): (bool, bool),
    fixed_buttons: Option<bool>,
    mount: &str,
    placement: &str,
    remove: &str,
    after_patch: &str,
) -> Result<String, String> {
    let head_filter = if has_head {
        "const live=[];for(const row of rows)if(row.attrs?.['data-head']!==undefined)(coldHeads??=[]).push([live.length,row]);else live.push(row);"
    } else {
        "const live=rows;"
    };
    // Use `createElement('template')` for head markers so `nodes.rs`'s single-site
    // `document.createElement(row.tag)` SVG rewrite targets exclusively the main row creator.
    let head_append = pick(has_head, "if(coldHeads){const anchors=coldHeads.map(([i])=>coldKids[i]||null);for(let i=0;i<coldHeads.length;i++){const row=coldHeads[i][1],node=document.createElement('template');node._k=row.key;node.dataset.k=row.key;for(const name in row.attrs)node.setAttribute(name,row.attrs[name]);node._row=row;parent.insertBefore(node,anchors[i]);}}");
    // As in `CLAIM_ROWS`. Most parents hold one row, which needs no set.
    let remove_body = remove
        .strip_prefix('{')
        .and_then(|body| body.strip_suffix('}'))
        .unwrap_or(remove);
    let dead_before_place = format!(
        "if(old.size){{if(rows.length===1){{const rk=rows[0].key;for(const [k,node]of old)if(k!==rk){{old.delete(k);{remove_body}}}}}else{{const keep=new Set();for(const row of rows)keep.add(row.key);for(const [k,node]of old)if(!keep.has(k)){{old.delete(k);{remove_body}}}}}}}cursor=parent.firstElementChild;"
    );
    // The cold preamble replaces the cursor declaration. Keep the focused
    // element local to this patch so placement can still skip its subtree.
    if out.contains(FOCUSED_CURSOR) {
        out.patch(
            FOCUSED_CURSOR,
            "let cursor=parent.firstElementChild;let focus;",
        )?;
    }

    // 1. Add `coldPatch` flag, fast positional cold-adoption preamble, and empty-parent check
    // (skipping `new Map()` and `new Set()` whenever `!coldKids && !parent.firstElementChild`).
    // A single label needs no live children collection. Restrict this to
    // buttons because named form controls can mask firstElementChild.
    let routed_buttons = fixed_buttons.is_some() && route_keys.is_some() && !has_head;
    let (children, key) = if routed_buttons {
        // Keep a distinct callable per element without a closure environment.
        // Controls and retirement have their own checks at this site.
        if out.contains(PRESS) {
            out.patch(PRESS, "node._door=pressDoor.bind(node);")?;
            out.insert_str(0, "function pressDoor(e){return r.contains(this)&&this._press?this._press(e):'Dropped'}");
        }
        (
            "parent.localName==='button'&&parent.childElementCount===1?[parent.firstElementChild]:parent.children",
            WRITE_KEY.1,
        )
    } else {
        ("parent.children", WRITE_KEY.0)
    };
    let claim = format!("{CLAIM_ROWS}{remove}let cursor=parent.firstElementChild;");
    let plain_preamble = format!("function patch(parent,rows){{{claim}");
    let graph_preamble = format!(
        "function patch(parent,rows){{if(parent._rows===rows)return;parent._rows=rows;{claim}"
    );
    let is_graph = out.contains(&graph_preamble);
    let keyed = "node=old.get(row.key);fresh=!node;old.delete(row.key);";
    let (direct, lookup, ordered) = if is_graph && routed_buttons && fixed_buttons == Some(true) {
        // Snapshot all matches before changing a button. A handler can
        // move the next sibling, and a mismatch needs ordinary retirement.
        out.insert_str(
            0,
            "function buttonOrder(node,rows){const press=rows[0].press;if(!press)return;\
             const nodes=[];for(const row of rows){\
             if(!node||node._k!==row.key||row.press!==press)return;\
             nodes.push(node);node=node.nextElementSibling;}if(!node)return nodes;}",
        );
        (
            "&&!(rows.length===1&&!(cursor=parent.firstElementChild).nextElementSibling&&cursor._k===rows[0].key\
             ||rows.length>1&&(ordered=buttonOrder(cursor=parent.firstElementChild,rows)))",
            "node=old?old.get(row.key):ordered?ordered[coldIdx++]:cursor;fresh=!node;old?.delete(row.key);if(!old)node._k=row.key;",
            ",ordered",
        )
    } else {
        ("", keyed, "")
    };
    if is_graph {
        let preamble_to = format!(
            "let coldPatch=false;function patch(parent,rows){{if(parent._rows===rows)return;parent._rows=rows;let coldKids=null,coldHeads=null,coldIdx=0;if(coldPatch){{const k=parent===r?Array.from(parent.children).filter(n=>n.localName!=='script'):{children};{head_filter}if(k.length===live.length){{coldKids=k;rows=live;}}}}let old,cursor{ordered},empty=false;if(!coldKids){{empty=!parent.firstElementChild;if(!empty{direct}){{old=new Map();for(const n of parent.children){{const k=n._k??n.dataset.k;old.set(old.has(k)?Symbol():k,n);}}{dead_before_place}}}}}"
        );
        out.patch(&graph_preamble, &preamble_to)?;
    } else {
        let preamble_to = format!(
            "let coldPatch=false;function patch(parent,rows){{let coldKids=null,coldHeads=null,coldIdx=0;if(coldPatch){{const k=parent===r?Array.from(parent.children).filter(n=>n.localName!=='script'):{children};{head_filter}if(k.length===live.length){{coldKids=k;rows=live;}}}}let old,cursor,empty=false;if(!coldKids){{empty=!parent.firstElementChild;if(!empty){{old=new Map(Array.from(parent.children,n=>[n._k??n.dataset.k,n]));{dead_before_place}}}}}"
        );
        out.patch(&plain_preamble, &preamble_to)?;
    }

    // 2. Single row loop: positional cold path vs empty-parent / keyed live path, keeping ONE
    // `document.createElement(row.tag)` site and writing both `node._k` and `node.dataset.k`.
    let identity_check = is_graph
        .then(|| format!("if(node&&node._row===row){{{placement}continue;}}"))
        .unwrap_or_default();
    let loop_head_from = format!(
        "for(const row of rows){{let node=old.get(row.key);const fresh=!node;old.delete(row.key);{identity_check}if(!node){{node=document.createElement(row.tag);node.dataset.k=row.key;}}if(!node._door){{"
    );
    // A retained scroller can have no input handlers. Mount it on adoption or
    // creation and record its enclosing frame before skipping passive rows.
    let bound = pick(offsets, "&&!row.offsets");
    let frame = choose(mount.is_empty(), "", "&&row.scrollFrame===undefined");
    // Cold markup carries the static key. Focus and scroll paths also need
    // the repetition keys and the frame that owns the visit.
    let route_keys =
        route_keys.map_or_else(String::new, |(guard, frame)| format!("{guard}{key}{frame}"));
    // The SVG owns its published paths. They have no child rows to adopt.
    let descend = pick(artwork, "&&!row.attrs?.['data-symbol']");
    // A highlight needs its DOM range even when the published text is already correct.
    let paint = pick(
        out.contains("syncDecorations(node,row)"),
        "&&!row.decorations",
    );
    let loop_head_to = format!(
        "for(const row of rows){{let node,fresh;if(coldKids){{node=coldKids[coldIdx++];fresh=false;node._k=row.key;{route_keys}{mount}if(row.keep){{node._row=row;continue;}}if(row.text===undefined{descend})patch(node,row.children);if(!row.press&&!row.events&&!row.event&&!row.control{frame}{paint}{bound}){{node._row=row;continue;}}}}else{{if(empty){{node=null;fresh=true;}}else{{{lookup}if(row.keep&&node){{{placement}continue;}}{identity_check}}}if(!node){{node=document.createElement(row.tag);node._k=row.key;{key}{mount}}}}}if((row.press||row.events||row.event||row.control)&&!node._door){{"
    );
    out.patch(&format!("{loop_head_from}{mount}"), &loop_head_to)?;

    // 3. Guard attr/text/children diffing with `if(!coldKids){...}`, replace `Object.entries`
    // with zero-alloc `for..in`, skip `getAttribute` on fresh nodes, and skip `firstChild` /
    // `textContent` reads on fresh text nodes.
    let attrs_anchor = "for(const [name,value]of Object.entries(row.attrs)){";
    let children_end = "else patch(node,row.children);";
    let attrs_pos = out
        .find(attrs_anchor)
        .ok_or("coldPatch: missing attrs loop")?;
    let children_pos = out[attrs_pos..]
        .find(children_end)
        .map(|off| attrs_pos + off + children_end.len())
        .ok_or("coldPatch: missing children patch")?;
    out.insert(children_pos, '}');
    out.insert_str(attrs_pos, "if(!coldKids){");
    out.patch(
        attrs_anchor,
        "for(const name in row.attrs){const value=row.attrs[name];",
    )?;
    out.patch(
        "if(node.getAttribute(name)!==String(value))node.setAttribute(name,value);",
        "if(fresh||node.getAttribute(name)!==String(value))node.setAttribute(name,value);",
    )?;
    // Specialize fresh text node write when `bindings::dom` installed `node._text` fast path.
    let text_graph = "if(row.text!==undefined){const value=String(row.text);node._text??=node.firstChild;if(node._text){if(node._text.data!==value)node._text.data=value;}else if(node.textContent!==value){node.textContent=value;node._text=node.firstChild;}}";
    if out.contains(text_graph) {
        out.patch(
            text_graph,
            "if(row.text!==undefined){const value=String(row.text);if(fresh)node.textContent=value;else{node._text??=node.firstChild;if(node._text){if(node._text.data!==value)node._text.data=value;}else if(node.textContent!==value){node.textContent=value;node._text=node.firstChild;}}}",
        )?;
    }

    // 4. Pass `coldPatch` as the `adopting` flag to admitted `controlRow(node,row,fresh)`.
    out = out.replace(
        "if(row.control)controlRow(node,row,fresh);",
        "if(row.control)controlRow(node,row,fresh,coldPatch);",
    );

    // 5. On `empty`, append directly (`parent.appendChild(node)`) instead of `insertBefore` /
    // cursor tracking.
    let walk_end = walk_end(&out, placement, after_patch)?;
    let place_pos = out.rfind(placement).unwrap_or_default();
    let after_place = &out[place_pos + placement.len()..walk_end - 1];
    let replacement = format!(
        "if(!coldKids){{if(empty)parent.appendChild(node);else{{{placement}}}{after_place}}}}}if(coldKids){{{head_append}}}else{{{after_patch}}}}}"
    );
    out.replace_range(place_pos..walk_end + after_patch.len() + 1, &replacement);

    Ok(out)
}

#[cfg(test)]
#[path = "tx_patch_tests.rs"]
mod tests;
