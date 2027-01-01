//! Retain list regions as DOM ranges without wrapping their rows.
use crate::active::{placement, reads_resource, view_inputs};
use crate::control_emission::{choose, optional, pick};
use crate::events::Template;
use crate::{expr::Scope, plan::Plan};
use exact_plan::{Opcode, RegionKind};
use std::collections::BTreeSet;
use std::rc::Rc;

type Checked<T> = Result<T, String>;

#[derive(Clone, Default)]
pub(crate) struct Adoption {
    pub structural: bool,
    pub window: bool,
    pub restore_window: bool,
    pub defaults: BTreeSet<u32>,
    pub current: BTreeSet<u32>,
    pub pending: BTreeSet<u32>,
    pub initialize: bool,
    pub locals: bool,
}

/// Keep the local writes of early actions so a refused paint can undo them.
pub(crate) fn undo_early(runtime: &mut String) -> Result<(), String> {
    runtime.patch(
        "/*mode.body*/",
        "if(replaying)undoLocal=saved.early=[];try{/*mode.body*/}finally{undoLocal=null;}",
    )?;
    runtime.after(
        "function putBack(saved){",
        "if(saved.early)for(const undo of saved.early)undo();",
    )
}

/// Only inputs to site selection, key order or local state need a cold projection.
pub(crate) fn select<'a>(plan: &'a Plan, persisted: bool, baked: bool) -> &'a Adoption {
    plan.facts.adoption.get_or_init(|| {
        let mut a = Adoption::default();
        // Account settings first load when a login confirms their owner.
        let persisted = persisted && !crate::admission::auth::declared(plan);
        let platforms = crate::resource::sources::platforms(plan);
        if !platforms && !persisted {
            return a;
        }
        let mut init = Vec::new();
        for (id, slot) in plan.slots.iter().enumerate() {
            if plan.delayed_slot(id) {
                init.push(slot.init);
                a.locals |= slot.owner.is_some();
            }
        }
        let sampled =
            |id: u32| crate::resource::sources::platform(plan, &plan.resources[id as usize]);
        // A local can read a client fact through a prop, or through the
        // item or index of a loop whose subject reads that fact.
        for (local, inputs) in [(false, placement(plan).collect()), (true, init)] {
            view_inputs(plan, inputs, true, |op, id| {
                match op {
                    Opcode::LoadSlot if persisted && plan.slots[id as usize].persist => {
                        a.defaults.insert(id);
                    }
                    Opcode::LoadItem | Opcode::LoadBound | Opcode::LoadIndex
                        if local && a.structural => {}
                    op if reads_resource(op) && sampled(id) => {
                        if op == Opcode::CurrentResource {
                            a.current.insert(id);
                        } else if op == Opcode::PendingResource {
                            a.pending.insert(id);
                        }
                    }
                    _ => return,
                }
                if local {
                    a.initialize = true;
                } else {
                    a.structural = true;
                }
            });
        }
        // Root initializers read earlier slots. Recompute only those that
        // would otherwise retain a value restored from storage.
        if !a.defaults.is_empty() {
            for &id in crate::resource::slots(plan) {
                let slot = &plan.slots[id as usize];
                if slot.owner.is_none()
                    && !plan.delayed_slot(id as usize)
                    && !crate::derive::dependencies(plan, slot.init).is_disjoint(&a.defaults)
                {
                    a.defaults.insert(id);
                }
            }
        }
        a.locals &= a.initialize;
        a.window = baked && a.structural;
        a.restore_window = a.window && platforms;
        a
    })
}

impl Adoption {
    /// Whether the served rows were drawn from other inputs than a live turn has.
    pub(crate) fn projects(&self, plan: &Plan) -> bool {
        let slots = crate::resource::slots(plan);
        self.defaults.iter().any(|id| slots.contains(id))
            || !self.projection(plan, String::new()).is_empty()
    }

    pub(crate) fn projection(&self, plan: &Plan, mut init: String) -> String {
        use std::fmt::Write;
        for (i, row) in plan.resources.iter().enumerate() {
            let Some((_, current)) = plan.facts.viewport_bake.get(&row.name.0) else {
                continue;
            };
            if *current && self.current.contains(&(i as u32)) {
                write!(init, "resources[{i}].platform.sequence=1;").unwrap();
            }
            if !*current && self.pending.contains(&(i as u32)) {
                write!(init, "resources[{i}].pending=true;").unwrap();
            }
        }
        init
    }

    /// Build the descriptors for the published tree in a separate transaction.
    /// Only the first live turn may retain component state and cached rows.
    pub(crate) fn wire(
        &self,
        plan: &Plan,
        (head, js): (&mut String, &mut String),
        init: &str,
        defer: bool,
        capture: Option<&crate::routes::InstanceSlots>,
    ) -> Checked<()> {
        if defer {
            js.push_str("let adopted=false;function adoptOnce(rows){if(!adopted){adopt(r,rows);adopted=true;}}");
            js.after("function commitView(){", "adoptOnce(prepared);")?;
        }
        // Only a committed early write supersedes its published argument.
        js.push_if(
            capture.is_some(),
            "let publishedLocals,replaying,undoLocal;",
        );
        if capture.is_some_and(|slots| slots.ordinary) {
            head.patch("routeLocal(slot,key)", "routeLocal(slot,key,false)")?;
            head.before(
                "if(!routeLocals.has(identity))routeLocals.set(identity,",
                concat!(
                    "if(undoLocal&&publishedLocals.has(identity)){const old=publishedLocals.get(identity);",
                    "if(init===undefined)return old;",
                    "if(init===false){undoLocal.push(()=>publishedLocals.set(identity,old));publishedLocals.delete(identity);}}"
                ),
            )?;
        }
        js.push_str("function publishedView(");
        js.push_if(self.window, "bind");
        js.push_str("){const saved=snapshot();");
        js.push_str(init);
        js.push_str("const rows=view();");
        // A window evaluates its visible children during adoption. Resolve
        // them before restoring live slots, just as for eager children.
        js.push_if(self.window, "bind?.(r,rows);");
        js.push_if(
            capture.is_some(),
            "if(publishedLocals===undefined){publishedLocals=routeLocals;",
        );
        if capture.is_some_and(|slots| slots.keeps()) {
            // Visit ids are numbers. Ordinary local keys are strings.
            js.push_str("for(const id in keptRows)publishedLocals.set(+id,keptRows[id].slice());");
            head.before(
                "if(!writing){",
                concat!(
                    "if(undoLocal&&publishedLocals.has(id)){const old=publishedLocals.get(id);",
                    "if(position in old){const prior=old[position];",
                    "if(writing){undoLocal.push(()=>old[position]=prior);delete old[position];}",
                    "else if(init===undefined)return prior;}}"
                ),
            )?;
        }
        js.push_if(capture.is_some(), "}");
        js.push_str("putBack(saved);");
        js.push_if(enabled(plan), "viewportRegions.clear();");
        js.push_if(plan.facts.cache_journal.get(),"bindingCache.clear();regionCache.clear();if(typeof deriveCache!=='undefined')deriveCache.clear();");
        js.push_if(defer, "adoptOnce(rows);");
        js.push_str("return rows;}");
        Ok(())
    }
}

pub(crate) fn ranges(plan: &Plan) -> bool {
    crate::resource::sources::platforms(plan) || crate::resource::range_rows::indexed_lists(plan)
}

pub(crate) fn enabled(plan: &Plan) -> bool {
    // A single list can switch to a text range when the view becomes flat.
    if plan.regions.len() == 1 {
        return retained(plan, 0);
    }
    *plan
        .facts
        .viewport_lists
        .get_or_init(|| ranges(plan) && (0..plan.regions.len()).any(|id| retained_region(plan, id)))
}
fn retained_region(plan: &Plan, id: usize) -> bool {
    plan.regions[id].kind == RegionKind::Each
        && !crate::list_window::contains_region(plan, id)
        && !crate::resource::range_rows::viewport_text(plan, id)
}
/// The two loops put their rows under the same DOM parent. A loop at the top of a call's children
/// counts when the component shows them in a row.
pub(crate) fn nested_each(plan: &Plan, id: usize) -> bool {
    let mut region = &plan.regions[id];
    while let (None, Some(arm)) = (region.parent, region.arm) {
        region = plan.region(plan.arm(arm).region);
        let filled = || {
            plan.fill_call(arm)
                .is_some_and(|call| plan.keyed_fills().contains(&call.def))
        };
        if region.kind == RegionKind::Each || filled() {
            return plan.regions[id].kind == RegionKind::Each;
        }
    }
    false
}
pub(crate) fn retained(plan: &Plan, id: usize) -> bool {
    ranges(plan) && retained_region(plan, id)
}
// These rows retain the element and its dispatch function. The patch
// can update the current action without reinstalling that function.
pub(crate) fn retain_events(plan: &Plan) -> bool {
    plan.facts.visit_resource_inputs.get() || !plan.facts.compared_rows.borrow().is_empty()
}

pub(crate) const TOP: &str = "row.group?row.top:row.attrs['data-route-top']===true";

#[derive(Clone)]
pub(crate) struct Inputs {
    pub list: Rc<str>,
    pub rows: Rc<str>,
}

pub(crate) fn inputs(plan: &Plan, id: usize, scope: &Scope) -> Checked<Option<Inputs>> {
    if !retained(plan, id) {
        return Ok(None);
    }
    let r = &plan.regions[id];
    let mut codes = vec![r.subject, r.key];
    let mut navigation = false;
    for arm in r.arms.iter() {
        let (child, pane) = crate::bindings::codes(plan, None, Some(arm));
        codes.extend(child);
        navigation |= pane;
    }
    // A tab stack can change the pane even when the captured visit stays equal.
    let mut deps = crate::bindings::subtree_inputs(plan, codes, scope, navigation)?;
    if navigation {
        deps.extend(crate::bindings::split_revision(plan));
        deps.extend(crate::bindings::presented(plan));
    }
    // A row inside the list still names the shared version. Match it against
    // the original inputs even when the list can check this instance's value.
    let mut rows = None;
    if let Some(arm) = r.arm.filter(|&arm| {
        scope.instances
            && scope.visit.is_none()
            && !plan.facts.development
            && plan.repeated(r.arm)
            && !plan.local_slots(arm).is_empty()
    }) {
        if scope.uses_route_frames(plan) {
            rows = Some(crate::shapes::inputs(plan, scope, deps.clone()).into());
        }
        crate::binding_elide::compare_own_state(plan, arm, scope, &mut deps);
    }
    let list: Rc<str> = crate::shapes::inputs(plan, scope, deps).into();
    Ok(Some(Inputs {
        rows: rows.unwrap_or_else(|| list.clone()),
        list,
    }))
}

pub(crate) fn region(
    plan: &Plan,
    id: usize,
    scope: &Scope,
    value: String,
    census: &mut crate::census::Census,
    inputs: Option<Inputs>,
) -> Checked<String> {
    let Some(Inputs { list: inputs, .. }) = inputs else {
        return Ok(value);
    };
    let rows = value
        .strip_prefix("...")
        .ok_or("viewport list needs its declared spread")?;
    let inert = if plan.facts.development {
        "($work.patchRows++,row.inert===true)"
    } else {
        "row.inert===true"
    };
    let top = optional(crate::routes::split::active(plan, census), || {
        format!(",top:children.some(row=>{TOP})")
    });
    let (children, metadata) = if plan.facts.compared_rows.borrow().contains_key(&id) {
        (
            format!("compared={rows},children=compared.children"),
            ",compared",
        )
    } else if plan.facts.display_rows.borrow().contains(&id) {
        (format!("children={rows}"), ",display:true")
    } else {
        (format!("children={rows}"), "")
    };
    let compute = format!("const {children};return {{group:true,key:'viewport-list:{id}'+k,inert:children.every(row=>{inert}){top}{metadata},children}};");
    if scope.flat {
        // The enclosing row or list already checked these inputs. A miss
        // there also needs a new group with the current key and frame.
        let parent = if plan.regions[id].parent.is_some() {
            &scope.enclosing_kept
        } else {
            &scope.enclosing_list
        };
        let shared = metadata.is_empty() && parent.as_ref() == Some(&inputs);
        // The enclosing range can patch a single row by its qualified key.
        // Keep its cache when the outer list can miss without it changing.
        if plan.regions[id].parent.is_none()
            && metadata.is_empty()
            && scope.enclosing_list.is_some()
            && scope.qualified_keys
            && crate::list_hint::literal_list_count(plan, plan.regions[id].subject) == Some(1)
            && crate::list_window::single_row(plan, &plan.regions[id])
                .is_some_and(|(arm, _, _)| plan.regions_at(None, Some(arm)).next().is_none())
        {
            if shared {
                return Ok(value);
            }
            let name = census
                .view_functions
                .compute(plan, scope, &format!("return {rows}"));
            return Ok(format!("...viewportList({id},k,{inputs},{name})"));
        }
        let name = census.view_functions.compute(plan, scope, &compute);
        if shared {
            if scope.uses_route_frames(plan) && !scope.root_text {
                return Ok(format!("{name}(items,k)"));
            }
            let frame = crate::shapes::inputs(plan, scope, Vec::new());
            return Ok(format!("{name}(0,k,{frame})"));
        }
        Ok(format!("viewportList({id},k,{inputs},{name})"))
    } else {
        Ok(format!("viewportList({id},k,{inputs},()=>{{{compute}}})"))
    }
}
// A patch updates the slot map in place. After a refused write the map can
// differ from the page, so `viewportRollback` discards it. Only a parent
// with old children can give a new range rows to adopt.
// A matching sequence of keys keeps its slot map. Both paths update
// text, controls, events and attributes through the same writer.
// An inline callback that closes over the old rows would keep them
// alive in the scope shared with the installed event handlers.
const DOM_HOOKS: &[(&str,&str)]=&[
    ("parent._rows=rows;", concat!(
        "const before=parent._rows,ordered=viewportOrdered(parent,before,rows);",
        "parent._rows=rows;let position=0;viewportOpen++;"
    )),
    ("let cursor=parent.firstElementChild", "let cursor=ordered?null:viewportCursor(parent,parent.firstChild)"),
    ("for(const row of rows){", concat!(
        "for(const row of rows){if(ordered&&before[position++]===row)continue;",
        "if(row.group){let unit=old.get(row.key);",
        "if(!unit){unit=viewportRange(parent,row,claim,cursor);",
        "cursor=unit.start;",
        "old.set(row.key,unit);}",
        "patch(unit,row.children);if(ordered)continue;",
        "if(unit.start!==cursor)viewportNodes(unit,node=>parent.insertBefore(node,cursor));cursor=viewportCursor(parent,unit.end.nextSibling);continue;}"
    )),
    ("const fresh=!node;old.delete(row.key);", "const fresh=!node;"),
    ("node.dataset.k=row.key;}", "node.dataset.k=row.key;old.set(row.key,node);}"),
];
// Compared rows can supply the exact subset that changed.
const CHANGES_HOOKS: &[(&str, &str)] = &[
    (
        "function patch(parent,rows",
        "function patch(parent,rows,changes",
    ),
    (
        "ordered=viewportOrdered(",
        "ordered=changes||viewportOrdered(",
    ),
    (
        "for(const row of rows){if(ordered&&before",
        "for(const row of changes||rows){if(ordered&&!changes&&before",
    ),
];

pub(crate) fn dom(
    plan: &Plan,
    mut source: String,
    retire: &str,
    after_patch: &str,
) -> Checked<String> {
    if !enabled(plan) {
        return Ok(source);
    }
    let hook = crate::active::events::replace_once;
    crate::control_emission::replace_claim(&mut source, |_| {
        "const old=parent._slots=viewportOld(parent),claim=old.size&&old;".into()
    })?;
    source.patch_all(DOM_HOOKS)?;
    let last = "else parent.insertBefore(node,cursor);";
    let end = crate::control_emission::walk_end(&source, last, after_patch)? + after_patch.len();
    source.insert_str(end, "viewportOpen--;");
    let place = "if(node===cursor||";
    if source.matches(place).count() != 2 {
        return Err("ordered viewport rows need both placement hooks".into());
    }
    source = source.replace(place, &format!("if(ordered)continue;{place}"));
    let focused = source.contains("parent.firstChild),focus;");
    let anchor = "cursor=node.nextElementSibling";
    if source.matches(anchor).count() != 2 {
        return Err("viewport list needs both DOM cursor advances".into());
    }
    source = source.replace(anchor, "cursor=viewportCursor(parent,node.nextSibling)");
    // Only a range directly inside a repeated row can change places with another.
    let nested =
        (0..plan.regions.len()).any(|id| nested_each(plan, id) && retained_region(plan, id));
    let moved = focused && nested;
    let mut runtime = if plan.facts.flat_view.get() {
        hook(RUNTIME, "inputs.length===old.inputs.length&&inputs.every((value,i)=>cacheEqual(value,old.inputs[i]))", "shapeSameInputs(inputs,old.inputs)")?
    } else {
        RUNTIME.to_owned()
    };
    runtime.patch(
        "/*viewport.anchor*/",
        pick(
            focused,
            "if(node.contains(document.activeElement))cursor=node;",
        ),
    )?;
    if nested {
        // On a tie, defer the range at the cursor so a rotation moves it once.
        runtime.patch(
            "start._viewportEdge=end._viewportEdge=true;",
            "start._viewportEdge=end;end._viewportEdge=true;",
        )?;
        runtime.extend(SHORTER.lines().map(str::trim_start));
        runtime.patch(
            "/*viewport.compare*/",
            pick(plan.facts.development, "$work.domScans+=2;"),
        )?;
        let pin = pick(focused, "viewportHolds(cursor,focus)&&(pinned=cursor)||");
        let place = format!(
            "cursor?._viewportEdge!==unit.start.previousSibling||{pin}viewportShorter(unit,cursor)"
        );
        if focused {
            // Once a range holds focus, none of its siblings can. Rechecking
            // its position for each move would walk the same siblings again.
            source.patch(
                "parent.firstChild),focus;",
                "parent.firstChild),focus,pinned;",
            )?;
            source.after("unit.start!==cursor", &format!(
                "&&(cursor===pinned||!viewportHolds(unit.start,focus??=document.activeElement)&&({place}))"
            ))?;
        } else {
            source.after("unit.start!==cursor", &format!("&&({place})"))?;
        }
    }
    runtime.push_if(moved, "function viewportHolds(start,node){return node&&start.compareDocumentPosition(node)&4&&start._viewportEdge.compareDocumentPosition(node)&2;}\n");
    if !plan.facts.compared_rows.borrow().is_empty() {
        use crate::resource::range_rows::{ATTRIBUTE_KEYS, PRESS, WRITE_KEY};
        source.patch_all(CHANGES_HOOKS)?;
        source.patch_all(&[
            (
                ATTRIBUTE_KEYS.0,
                crate::resource::range_rows::OWN_ATTRIBUTES,
            ),
            WRITE_KEY,
            (
                "if(node.getAttribute(name)!==String(value))node.setAttribute(name,value);",
                "if((fresh&&!row.control)||node.getAttribute(name)!==String(value))node.setAttribute(name,value);",
            ),
            (
                "patch(unit,row.children);",
                "viewportGroup(unit,row);",
            ),
        ])?;
        // A different event door can carry control, lifecycle or component work.
        let mut compared = compared_rows(plan.facts.filtered_rows.get())?;
        if source.contains(&format!("if(!node._door){{{PRESS}}}")) {
            source.patch(
                "function patch(parent,rows,changes){",
                "function patch(parent,rows,changes,batch){",
            )?;
            source.patch("let node=old.get(row.key);",
                concat!(
                    "let node=old.get(row.key);",
                    "if(batch)position++;",
                    "if(!node&&batch?.tree){",
                    "const copy=batch.tree.cloneNode(true);",
                    "if(viewportFill(copy,row,batch.row,rows[position],batch)){",
                    "if(batch.refresh){batch.tree=copy.cloneNode(true);batch.row=row;batch.refresh=false;}",
                    "old.set(row.key,copy);parent.insertBefore(copy,cursor);continue;}}"
                ),
            )?;
            source.before(
                "node._row=row;",
                "if(fresh&&batch&&!batch.tree){batch.tree=node.cloneNode(true);batch.row=row;}",
            )?;
            let fresh = if plan.facts.display_rows.borrow().is_empty() {
                ""
            } else {
                "row.display&&!unit._rows&&row.children.length>1||"
            };
            compared.patch("patch(unit,row.children);",
                &format!(
                    "const batch={fresh}row.compared&&unit._rows&&row.children.length>unit._rows.length+1?{{}}:null;\
                     if(row.compared&&viewportEdges(unit,row.children,batch))return;\
                     patch(unit,row.children,null,batch);"
                ),
            )?;
            runtime.extend(EDGES.lines().map(str::trim_start));
            let mut fill = hook(FILL, "/*press*/", PRESS)?;
            if crate::autofocus::mounts_later(plan, true) {
                // Only the ordinary writer translates autofocus into a pending mount.
                fill.before(
                    "for(const name in prior){",
                    "if(attrs.autofocus!==prior.autofocus)return false;",
                )?;
            }
            if plan.view_bindings().any(|b| {
                b.kind == exact_plan::BindingKind::Prop
                    && exact_kernel_style::PropId::from_wire(b.id)
                        .is_some_and(|id| id.widget_aria().is_some())
                    && !crate::projection::nodes::widget_literal(plan, b.expr)
            }) {
                fill.before(
                    "node.setAttribute(name,attrs[name]);",
                    "if(attrs[name]===null)node.removeAttribute(name);else ",
                )?;
            }
            runtime.extend(fill.lines().map(str::trim_start));
        }
        runtime.extend(compared.lines().map(str::trim_start));
    }
    let remove = if retire.is_empty() {
        "node=>node.remove()"
    } else {
        runtime.push_str(&format!(
            "function viewportRetire(node){{if(node.nodeType===1){{{retire}}}}}"
        ));
        "node=>{viewportRetire(node);node.remove();}"
    };
    runtime.patch("/*viewport.remove*/", remove)?;
    for (from, to) in [
        ("/*viewport.foreign*/", "$work.domScans++,"),
        ("/*viewport.scan*/", "$work.domScans++;"),
        ("/*viewport.range*/", "$work.domScans++;"),
        ("/*viewport.transfer*/", "$work.domScans++;"),
        ("/*viewport.flatten*/", "$work.patchRows+=rows.length;"),
    ] {
        runtime.patch(from, if plan.facts.development { to } else { "" })?;
    }
    source.push_str(&runtime);
    if crate::list_window::containment(plan) {
        source.push_str(&hook(
            STYLE_RUNTIME,
            "/*viewport.style*/",
            pick(plan.facts.development, "$work.patchRows+=rows.length;"),
        )?);
    }
    Ok(source)
}
pub(crate) fn journal(plan: &Plan, runtime: &mut String) -> Checked<()> {
    runtime.after("const saved=snapshot();", "viewportBegin();")?;
    // A drawing turn closes the journal in its finally block.
    if !plan.facts.drawings.enabled() {
        runtime.patch(
            "}return verdict;",
            "}finally{viewportEnd();}return verdict;",
        )?;
    }
    Ok(())
}

pub(crate) fn preserve(
    plan: &Plan,
    source: String,
    hooks: &crate::control_emission::RowHooks,
) -> Checked<String> {
    if !enabled(plan) {
        return Ok(source);
    }
    let platforms = crate::resource::sources::platforms(plan);
    // As in `CLAIM_ROWS`, elements without a row leave before the first row is placed.
    let anchor = "let cursor=ordered?null:viewportCursor(parent,parent.firstChild)";
    let wanted = concat!(
        "const wanted=new Set();",
        "for(const item of rows){",
        "wanted.add(item.key);",
        "if(item.group&&!old.has(item.key))",
        "for(const {key} of rowLeaves(item.children))wanted.add(key);",
        "}"
    );
    let count = pick(
        plan.facts.development && platforms,
        "$work.patchRows+=rows.length;$work.domScans+=old.size;",
    );
    // A range of options leaves its select at once, as one option does (`RowHooks::remove`).
    let select = optional(hooks.select, || {
        format!(
            "if((parent.physical||parent).localName==='select'){}else ",
            hooks.remove_now()
        )
    });
    let leave = if hooks.holds_leaving {
        format!("{select}viewportLeave(parent,node);")
    } else {
        "node.remove();".into()
    };
    let retire = pick(!hooks.holds_leaving, hooks.retire.as_str());
    crate::active::events::replace_once(
        &source,
        anchor,
        &format!(
            "if(!ordered&&old.size){{{count}{wanted}for(const [key,node]of old)if(!wanted.has(key)){{{retire}{leave}old.delete(key);}}}}{anchor}"
        ),
    )
}

// A passive subtree can reuse its descriptor on the first platform turn.
// Walk the baked elements once, leaving ranges, controls and metadata to
// the keyed patcher. An unmatched descendant invalidates its ancestors.
pub(crate) const COLD: &str = r#"
function adopt(parent,rows){
  let cursor=parent.firstElementChild;
  function visit(rows){
    let same=true;
    for(const row of rows){
      if(row.group){visit(row.children);same=false;continue;}
      if(row.attrs?.['data-head']!==undefined){same=false;continue;}
      while(cursor&&(!cursor.dataset.k||cursor.localName!==row.tag)){
        if(cursor.dataset.k)same=false;
        cursor=cursor.nextElementSibling;
      }
      const node=cursor;
      if(!node)return false;
      cursor=node.nextElementSibling;
      const key=node.dataset.k;
      if(key!==row.key)node.dataset.k=row.key;
      /*control.adopt-site*/
      const matches=row.children?adopt(node,row.children):node.textContent===String(row.text);
      if(!matches||row.tag!=='div'||row.press||row.action||row.events||row.event||row.control||row.focus||
          row.scrollFrame!==undefined||row.inert!==undefined||!coldMatch||
          key!==row.key&&!row.key.startsWith(key+'[')){same=false;continue;}
      let equal=true;
      for(const name in row.attrs)if(Object.hasOwn(row.attrs,name)&&node.getAttribute(name)!==String(row.attrs[name])){equal=false;break;}
      if(equal)node._row=row;
      else same=false;
    }
    return same;
  }
  return visit(rows)&&!cursor;
}
"#;

pub(crate) fn adopt_rows(plan: &Plan, development: bool, filter_root: bool) -> &'static str {
    let restored = plan
        .facts
        .adoption
        .get()
        .is_some_and(|a| !a.defaults.is_empty());
    if (filter_root || restored) && !enabled(plan) {
        if development {
            "const children=parent===r?Array.from(parent.children).filter(n=>n.dataset.k!==undefined):parent.children;if(children.length!==rows.length){hostAdoptionAgrees=false;return;}rows.forEach((row,i)=>{const node=children[i];"
        } else {
            "const children=parent===r?Array.from(parent.children).filter(n=>n.dataset.k!==undefined):parent.children;if(children.length!==rows.length)return;rows.forEach((row,i)=>{const node=children[i];"
        }
    } else if enabled(plan) && development {
        "rows=rowLeaves(rows);if(parent.children.length!==rows.length)hostAdoptionAgrees=false;let cursor=parent.firstElementChild;rows.forEach(row=>{while(cursor&&(!cursor.dataset.k||cursor.localName!==row.tag))cursor=cursor.nextElementSibling;const node=cursor;if(!node){hostAdoptionAgrees=false;return;}cursor=node.nextElementSibling;"
    } else if enabled(plan) {
        "rows=rowLeaves(rows);let cursor=parent.firstElementChild;rows.forEach(row=>{while(cursor&&(!cursor.dataset.k||cursor.localName!==row.tag))cursor=cursor.nextElementSibling;const node=cursor;if(!node)return;cursor=node.nextElementSibling;"
    } else if development {
        "let children=parent.children;if(parent===r&&globalThis.exactSessionCold&&children.length!==rows.length)children=Array.from(children).filter(node=>!['script','style','template'].includes(node.localName));if(children.length!==rows.length){hostAdoptionAgrees=false;return;}rows.forEach((row,i)=>{const node=children[i];"
    } else if plan.facts.tx_split {
        "let children=parent.children;if(parent===r&&children.length!==rows.length)children=Array.from(children).filter(n=>n.localName!=='script');if(children.length!==rows.length)return;rows.forEach((row,i)=>{const node=children[i];"
    } else {
        "if(parent.children.length!==rows.length)return;rows.forEach((row,i)=>{const node=parent.children[i];"
    }
}

/// A document is built for its path. Its query, its fragment and the visits below it are known only
/// in the browser, and can choose another arm of an `if`. An element is then adopted only by a row
/// of the view line that wrote it, and the first patch draws the other rows. A sleeping page's
/// buttons carry no key and are adopted by position (`tx_lazy`).
pub(crate) fn adopt_own_site(
    mut adoption: String,
    development: bool,
    symbols: bool,
) -> Checked<String> {
    const TAG: &str = "cursor.localName!==row.tag";
    const TAKE: &str = "node.dataset.k=row.key;";
    if adoption.contains(TAG) {
        adoption.after(TAG, "||adoptSite(cursor.dataset.k)!==adoptSite(row.key)")?;
    } else {
        let tag = pick(symbols, "node.localName!==row.tag||");
        let differs = pick(development, "hostAdoptionAgrees=false;");
        let check =
            format!("if({tag}node.dataset.k&&adoptSite(node.dataset.k)!==adoptSite(row.key)){{{differs}return;}}");
        adoption.patch(TAKE, &format!("{check}{TAKE}"))?;
    }
    // A key is its line's number, and then the keys of the rows, visits and components around it. The
    // document and the script can write that rest differently: `n19[["u",0]]` and `n19:u0`.
    // A live symbol prefixes its key to distinguish it from an HTML image.
    adoption.push_str(choose(
        symbols,
        r"function adoptSite(key){return /^(?:svg:)?(\w?\d*-?\d*)/.exec(key)[1];}",
        r"function adoptSite(key){return /^\w?\d*-?\d*/.exec(key)[0];}",
    ));
    Ok(adoption)
}

// For a change at the ends, give the ordinary patcher just the departing
// and arriving rows. Descriptor identity proves the overlap needs no writes.
// A returning key must still go through full placement to keep its node.
const EDGES: &str = r#"
function viewportEdges(unit,rows,batch){
  const before=unit._rows,slots=unit._slots;
  if(!before?.length||!rows.length||before===rows)return false;
  let skip=0,lead=0;
  if(before[0]===rows[0]){
    if(before.length===rows.length)return false;
  }else{
    skip=before.indexOf(rows[0]);
    if(skip<0){
      skip=0;
      lead=rows.indexOf(before[0]);
      if(lead<0)return false;
    }
  }
  const count=Math.min(before.length-skip,rows.length-lead);
  if(skip&&skip+count<before.length||lead&&lead+count<rows.length)return false;
  for(let i=0;i<count;i++)if(before[i+skip]!==rows[i+lead])return false;
  const added=lead?rows.slice(0,lead):rows.slice(count);
  if(added.some(row=>slots.has(row.key)))return false;
  const removed=skip?before.slice(0,skip):before.slice(count);
  const changed=new Map();
  for(const row of removed)changed.set(row.key,slots.get(row.key));
  const end=lead?slots.get(before[0].key):unit.end;
  const edge={_slots:changed,firstChild:null,insertBefore(node){unit.insertBefore(node,end);}};
  patch(edge,added,null,batch);
  for(const row of removed)slots.delete(row.key);
  for(const [key,node]of changed)slots.set(key,node);
  unit._rows=rows;
  return true;
}
"#;

// A repeated style can start a new run within the batch. Copy the new
// template before insertion. A unique style needs no new template.
const FILL: &str = r#"
function viewportFill(node,row,base,next,batch){
  if(row.tag!==base.tag||row.control||row.events||row.event||row.group)return false;
  node.setAttribute('data-k',row.key);
  const attrs=row.attrs,prior=base.attrs;
  for(const name in prior){
    if(!Object.hasOwn(attrs,name)&&Object.hasOwn(prior,name))node.removeAttribute(name);
  }
  for(const name in attrs){
    if(!Object.hasOwn(attrs,name))continue;
    if(Object.hasOwn(prior,name)&&attrs[name]===prior[name])continue;
    node.setAttribute(name,attrs[name]);
    if(name==='style'&&next?.attrs?.style===attrs.style)batch.refresh=true;
  }
  if(row.text!==undefined){
    if(base.text===undefined)return false;
    node._text=node.firstChild;
    if(row.text!==base.text){
      if(node._text)node._text.data=String(row.text);
      else{
        node.textContent=String(row.text);
        node._text=node.firstChild;
      }
    }
  }else{
    if(base.text!==undefined||row.children.length!==base.children.length)return false;
    let child=node.firstElementChild;
    for(let i=0;i<row.children.length;i++){
      if(!child||!viewportFill(child,row.children[i],base.children[i],next?.children?.[i],batch))return false;
      child=child.nextElementSibling;
    }
    node._rows=row.children;
  }
  node._row=row;
  node._press=row.press;
  if(row.inert!==undefined)node.inert=!!row.inert||attrs.inert==='';
  if(row.press){
    /*press*/
    node.onclick=node._door;
  }
  return true;
}
"#;

// A lookup by array identity cannot outlive the source. Keep one
// complete description index, without its predecessor or changes.
const FILTERED: &str = r#"
function viewportEach(id,selectors,values,key,render,site,source){
  const current=viewportRegions.get('viewport-list:'+id+'|'+site[0])?.value.compared;
  const full=current?.hidden?.get(source);
  const prior=full&&source===values?full:current;
  const next=viewportRows(prior,selectors,values,key,render,site,full);
  if(source&&source!==values){
    if(full)next.hidden=current.hidden;
    else if(current?.values===source){
      const {selectors,keys,positions,children}=current;
      next.hidden=new WeakMap([[source,{values:source,selectors,keys,positions,children}]]);
    }
  }
  return next;
}
function viewportRows(prior,selectors,values,key,render,site,full){
  const visible=prior;
"#;
const ORDINARY: &str = r#"
function viewportEach(id,selectors,values,key,render,site){
  const prior=viewportRegions.get('viewport-list:'+id+'|'+site[0])?.value.compared;
"#;
fn compared_rows(filtered: bool) -> Checked<String> {
    let (head, lookup) = if filtered {
        (
            FILTERED,
            concat!(
                "let prior=visible,index=viewportIndex(prior,part,ordinal);",
                "if(index===undefined&&full){prior=full;index=viewportIndex(full,part,ordinal);}"
            ),
        )
    } else {
        (ORDINARY, "const index=viewportIndex(prior,part,ordinal);")
    };
    crate::active::events::replace_once(&[head, COMPARED].concat(), "/*viewport.lookup*/", lookup)
}

// The list owns its index, so rollback and retirement cover it too.
// A matching key, duplicate ordinal and item let the row keep its description
// while the results of all comparisons agree. Each row has a single element.
// A single occurrence needs only its index. Allocate an array on the
// second occurrence. Numeric items use the number directly for lookup.
// Other items use their JSON spelling, distinct from every numeric key.
// With the same items, only occurrences of the old and new numeric
// selectors can change. Apply the subset only to its exact predecessor.
const COMPARED: &str = r#"
  if(prior&&prior.values===values){
    const {keys,positions,children:before}=prior;
    const indices=new Set();
    for(let j=0;j<selectors.length;j++){
      if(selectors[j]===prior.selectors[j])continue;
      for(const value of [prior.selectors[j],selectors[j]]){
        const found=positions.get(value);
        if(typeof found==='number')indices.add(found);
        else if(found)for(const i of found)indices.add(i);
      }
    }
    if(!indices.size)return {selectors,values,keys,positions,children:before};
    const children=before.slice(),changes=[];
    for(const i of [...indices].sort((a,b)=>a-b)){
      children[i]=render(values[i],keys[i],site)[0];
      changes.push(children[i]);
    }
    return {selectors,values,keys,positions,children,before,changes};
  }
  const keys=[],positions=new Map();
  const children=values.map((v,i)=>{
    const part=Number.isFinite(v)?v:JSON.stringify(key(v,site));
    const found=positions.get(part);
    let ordinal=0;
    if(found===undefined)positions.set(part,i);
    else if(typeof found==='number'){
      positions.set(part,[found,i]);
      ordinal=1;
    }else ordinal=found.push(i)-1;
    /*viewport.lookup*/
    keys.push(index===undefined?part+':'+ordinal:prior.keys[index]);
    if(index!==undefined&&Object.is(v,prior.values[index])){
      let same=true;
      for(let j=0;j<selectors.length;j++){
        if((v===selectors[j])!==(v===prior.selectors[j])){same=false;break;}
      }
      if(same)return prior.children[index];
    }
    return render(v,keys[i],site)[0];
  });
  return {selectors,values,keys,positions,children};
}
function viewportIndex(list,part,ordinal){
  const found=list?.positions.get(part);
  if(typeof found==='number')return ordinal===0?found:undefined;
  return found?.[ordinal];
}
function viewportGroup(unit,row){
  const compared=row.compared;
  if(compared?.changes&&unit._rows===compared.before&&unit._slots){
    patch(unit,row.children,compared.changes);
    return;
  }
  patch(unit,row.children);
}
"#;
// A slot can itself hold a range. Compare the nodes that would move,
// stopping as soon as either closing mark is reached.
const SHORTER: &str = r#"
function viewportShorter(unit,cursor){
  const end=cursor._viewportEdge;
  let node=unit.start;
  while(cursor!==end){
    if(node===unit.end)return true;
    /*viewport.compare*/
    cursor=cursor.nextSibling;
    node=node.nextSibling;
  }
  return false;
}
"#;
// A refused write can stop a patch between any two steps: a range half moved, a mark without its
// pair, a row described but not placed. `viewportOpen` counts the patches that did not finish.
// `viewportReset` then forgets what every node recorded and takes the marks out, so that the rows
// are matched by key with the elements on the page. The undo can be refused too, so a turn also
// starts with this check. A reset that fails leaves the count for that turn and does not keep the
// undo from restoring the state. A turn inside the patch of another leaves the nodes to a later turn.
// A new range forms at the cursor and takes the rows of its own that stand together there. The patch
// moves in the others. It never moves the row that holds the focus, so a range with that row forms
// around it.
const RUNTIME: &str = r#"
const viewportRegions=new Map(),viewportJournals=[];
let viewportOpen=0;
function viewportReset(i){if(!viewportOpen||viewportJournals[i])return;for(let node,walk=document.createNodeIterator(r,129);node=walk.nextNode();)node._viewportEdge?node.remove():node._row=node._rows=node._slots=null;viewportOpen=0;}
function viewportBegin(){viewportReset(0);viewportJournals.push(new Map());}
function viewportRemember(identity,entry){for(const journal of viewportJournals){if(!journal.has(identity))journal.set(identity,entry);}}
function viewportRollback(){try{viewportReset(1)}catch{}for(const [identity,entry]of viewportJournals.at(-1)??[])entry?viewportRegions.set(identity,entry):viewportRegions.delete(identity);}
function viewportEnd(){viewportJournals.pop();}
function viewportForget(identity){viewportRemember(identity,viewportRegions.get(identity));viewportRegions.delete(identity);}
function viewportList(id,key,inputs,compute){const identity='viewport-list:'+id+'|'+key,old=viewportRegions.get(identity);if(old&&bindingCache.get(identity)!==old&&inputs.length===old.inputs.length&&inputs.every((value,i)=>cacheEqual(value,old.inputs[i])))bindingCache.set(identity,old);const value=kept('viewport-list:'+id,key,inputs,compute),entry=bindingCache.get(identity);if(entry!==old){viewportRemember(identity,old);viewportRegions.set(identity,entry);}return value;}

function rowLeaves(rows,out=[]){/*viewport.flatten*/rows.forEach(r=>r.group?rowLeaves(r.children,out):out.push(r));return out;}
function viewportCursor(parent,node,step='nextSibling'){while(node&&node!==parent.end&&!node._viewportEdge&&!node.dataset?.k)/*viewport.foreign*/node=node[step];return node===parent.end?null:node;}
function viewportOrdered(parent,before,rows){return parent._slots?.size===rows.length&&before?.length===rows.length&&rows.every((row,i)=>row.key===before[i].key);}
function viewportOld(parent){if(parent._slots)return parent._slots;const old=new Map();for(const node of parent.children){/*viewport.scan*/const key=node.dataset.k;if(key)old.set(old.has(key)?Symbol():key,node);}return old;}
function viewportNodes(unit,visit){for(let node=unit.start,next;node;node=next){next=node!==unit.end&&node.nextSibling;/*viewport.range*/visit(node);}}
function viewportRange(parent,row,old,cursor){const start=new Comment,end=new Comment,physical=parent.physical||parent;start._viewportEdge=end._viewportEdge=true;const slots=new Map();if(old)for(const {key} of rowLeaves(row.children)){/*viewport.transfer*/const node=old.get(key);if(node){slots.set(key,node);old.delete(key);/*viewport.anchor*/}}const reach=step=>{let last;for(let node=cursor;slots.has(node?.dataset?.k);node=viewportCursor(parent,node[step],step))last=node;return last;},last=reach('nextSibling');parent.insertBefore(start,reach('previousSibling')||cursor);parent.insertBefore(end,last?last.nextSibling:cursor);return {start,end,physical,_slots:slots,get firstChild(){return start.nextSibling;},insertBefore(node,before){physical.insertBefore(node,before||end);},remove(){viewportNodes(this,/*viewport.remove*/);}};}
"#;
const STYLE_RUNTIME: &str = r#"
const viewportStyles=new WeakMap();
function viewportStyleRows(rows,style){/*viewport.style*/return rows.map(row=>{if(!row.group)return {...row,attrs:{...row.attrs,style:(row.attrs.style||'')+style}};const old=viewportStyles.get(row);if(old?.style===style)return old.value;const value={...row,children:viewportStyleRows(row.children,style)};viewportStyles.set(row,{style,value});return value;});}
"#;
#[cfg(test)]
#[path = "viewport_list_tests.rs"]
mod tests;
