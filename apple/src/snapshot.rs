//! Opaque ownership and calls to the scene's consumer; no host reimplements its rules.
use super::*;
#[cfg(exact_core_no_std)]
use alloc::collections::BTreeSet;
use core::cell::{Cell, OnceCell, UnsafeCell};
use exact_scene::{Authored, Entry, Font, Node, Role, Side, Snapshot, Table, Text};
#[cfg(not(exact_core_no_std))]
use std::collections::BTreeSet;
#[cfg(all(exact_host_appkit, not(exact_core_no_std)))]
pub mod ahead;

/// # Safety
/// The snapshot is live and unchanged for this call.
#[cfg(exact_choice_keys)]
#[no_mangle]
pub unsafe extern "C" fn exact_apple_choice_controlled(raw: *const c_void, root: u32) -> bool {
    exact_scene::choices::controlled(&(*raw.cast::<Held>()).scene, root)
}

/// # Safety
/// The revision is live and unchanged for this call.
#[cfg(exact_choice_keys)]
#[no_mangle]
pub unsafe extern "C" fn exact_apple_choice_references_changed(raw: *const c_void) -> bool {
    let revision = &*raw.cast::<exact_scene::Revision>();
    !revision.combo_references.is_empty()
        || revision
            .removals
            .iter()
            .any(|r| r.table == Table::ComboReference as u32)
}

/// An item id, -1 to leave the key alone, or -2 to press the focused item.
///
/// # Safety
/// The snapshot stays live and unchanged. Both slices are readable for this call.
#[cfg(exact_choice_keys)]
#[no_mangle]
pub unsafe extern "C" fn exact_apple_choice_key(
    raw: *const c_void,
    root: u32,
    ids: *const u32,
    count: usize,
    focused: u32,
    bytes: *const u8,
    len: usize,
    typing: bool,
) -> i64 {
    use exact_scene::choices::{choice_key, Choice};
    let Ok(key) = read(bytes, len) else { return -1 };
    let scene = &(*raw.cast::<Held>()).scene;
    let stops = core::slice::from_raw_parts(ids, count);
    match choice_key(scene, root, stops, focused, key, typing) {
        Choice::Focus(id) => i64::from(id),
        Choice::Ignore => -1,
        Choice::Press => -2,
    }
}

#[derive(Default)]
pub struct Held {
    pub(crate) scene: Snapshot,
    grid: exact_scene::PixelGrid,
    // Between walks the empty traversal stack can hold one verified place shift.
    stack: UnsafeCell<Vec<u32>>,
    order: UnsafeCell<Vec<u32>>,
    order_ready: Cell<bool>,
    inert: OnceCell<Box<[Cell<Option<(u32, bool)>>; 8]>>,
    all: UnsafeCell<Vec<u32>>,
    all_ready: Cell<bool>,
    modal_nodes: BTreeSet<u32>,
    entries: Vec<Entry>,
    /// The tables with a row for any node, once asked for since the last change.
    filled: Cell<Option<u64>>,
    name: String,
    error: Box<str>,
    #[cfg(all(exact_host_appkit, not(exact_core_no_std)))]
    ahead: ahead::Next,
}
/// # Safety
/// A nonnull consumer must remain live and unchanged during the borrow.
#[cfg(exact_native)]
pub unsafe fn modal_panels<'a>(raw: *const c_void) -> &'a [(u32, u32)] {
    raw.cast::<Held>()
        .as_ref()
        .map_or(&[], |h| h.scene.modal_panels())
}

/// # Safety
/// The consumer is live and exclusive. The presenter owns this dialog.
#[cfg(all(exact_native, exact_popovers))]
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_set_modal_panel(
    raw: *mut c_void,
    node: u32,
    modal: bool,
) -> bool {
    let h = &mut *raw.cast::<Held>();
    let changed = h.scene.set_modal_panel(node, modal);
    if changed {
        h.clear_inert();
        h.order_ready.set(false);
    }
    changed
}

/// # Safety
/// The consumer is live.
#[cfg(all(exact_native, exact_popovers))]
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_modal_dialog(raw: *const c_void, node: u32) -> bool {
    (*raw.cast::<Held>()).scene.modal_dialog(node)
}

/// # Safety
/// The consumer is live.
#[cfg(all(exact_native, exact_popovers))]
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_dialog_can_open(
    raw: *const c_void,
    node: u32,
    modal: bool,
) -> bool {
    (*raw.cast::<Held>()).scene.dialog_can_open(node, modal)
}

#[repr(C)]
pub struct ExactPixelRect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

/// # Safety
/// The consumer is live and exclusive, and just accepted this revision. The
/// input contains len nodes, count is writable, and the output is borrowed
/// until the next grid update or release of the consumer.
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_grid_update(
    raw: *mut c_void,
    revision: *const c_void,
    scale: f64,
    dirty: *const u32,
    len: usize,
    count: *mut usize,
) -> *const u32 {
    let h = &mut *raw.cast::<Held>();
    let r = &*revision.cast::<Revision>();
    let ids = if len == 0 {
        &[]
    } else {
        core::slice::from_raw_parts(dirty, len)
    };
    let removed = r
        .removals
        .iter()
        .filter(|row| row.table == Table::Node as u32)
        .map(|row| row.key as u32);
    let updated = h
        .grid
        .update(&h.scene, r.header.whole != 0, scale, ids, removed);
    *count = updated.len();
    updated.as_ptr()
}

/// # Safety
/// The consumer is live. A negative parent denotes the display origin.
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_pixel_rect(
    raw: *const c_void,
    parent: i64,
    r: ExactPixelRect,
) -> ExactPixelRect {
    let grid = &(*raw.cast::<Held>()).grid;
    let [x, y, width, height] =
        grid.frame(u32::try_from(parent).ok(), [r.x, r.y, r.width, r.height]);
    ExactPixelRect {
        x,
        y,
        width,
        height,
    }
}

fn trim_vec<T>(v: &mut Vec<T>, high: usize, keep: usize) {
    let live = v.len().max(keep);
    if v.capacity() > high && live.saturating_mul(4) <= v.capacity() {
        v.shrink_to(live);
    }
}

impl Held {
    #[cfg(test)]
    pub(super) fn assert_compact(&mut self) {
        assert!(self.name.capacity() <= 256);
        assert!(self.entries.capacity() <= 64);
        for buf in [
            self.order.get_mut(),
            self.all.get_mut(),
            self.stack.get_mut(),
        ] {
            assert!(buf.capacity() <= 128);
        }
    }

    #[cfg(test)]
    pub(super) fn has_inert_cache(&self) -> bool {
        self.inert.get().is_some()
    }

    #[cfg(all(test, exact_native))]
    pub(super) fn cached_inert(&self, node: u32) -> Option<bool> {
        let slots = self.inert.get()?;
        let (id, value) = slots[node as usize % slots.len()].get()?;
        (id == node).then_some(value)
    }

    fn clear_inert(&mut self) {
        if let Some(slots) = self.inert.get_mut() {
            **slots = Default::default();
        }
    }

    // The cache is direct-mapped over eight slots. Native bar coverage can
    // require a walk to the root, so check up to eight ancestors against it.
    // Otherwise check two before walking iteratively to the nearest inert flag.
    fn inert_ancestor(&self, node: u32, depth: usize) -> bool {
        let slots = self.inert.get_or_init(Box::default);
        let slot = &slots[node as usize % slots.len()];
        if let Some((id, value)) = slot.get() {
            if id == node {
                return value;
            }
        }
        let value = if depth == 0 || (depth + 1 < slots.len() && self.scene.has_covered()) {
            self.scene
                .inert_with_parent(node, |id| self.inert_ancestor(id, depth + 1))
        } else {
            self.scene.inert(node)
        };
        slot.set(Some((node, value)));
        value
    }

    fn sync_applied(&mut self, r: &Revision, (same_tree, same_order): (bool, bool)) {
        self.name = String::new();
        let whole = r.header.whole != 0;
        if whole {
            self.modal_nodes.clear();
        }
        // A generation replacement can remove and reintroduce the same node.
        let mut entries_changed = whole || !r.entries.is_empty();
        for rem in &r.removals {
            entries_changed |= rem.table == Table::Entry as u32;
            if rem.table == Table::Node as u32 || rem.table == Table::Authored as u32 {
                self.modal_nodes.remove(&(rem.key as u32));
            }
        }
        if entries_changed {
            self.entries.clear();
            self.entries
                .extend(self.scene.entries().iter().map(|(e, _)| *e));
            trim_vec(&mut self.entries, 64, 16);
        }
        for row in Authored::rows(r) {
            if row.role == Role::Alertdialog as u32 {
                self.modal_nodes.insert(row.node);
            } else {
                self.modal_nodes.remove(&row.node);
            }
        }
        if same_order {
            return;
        }
        self.order_ready.set(false);
        if same_tree {
            return;
        }
        self.all_ready.set(false);
        if whole || !r.removals.is_empty() {
            // A scroll can replace as many nodes as it removes. Size the
            // invalidated traversal buffers against the applied tree.
            let live = self.scene.node_count();
            for buf in [
                self.order.get_mut(),
                self.all.get_mut(),
                self.stack.get_mut(),
            ] {
                buf.clear();
                trim_vec(buf, 128, live.max(32));
            }
        }
    }
    fn ensure_order(&self) -> &[u32] {
        if cfg!(exact_text_root) {
            return self.scene.roots();
        }
        // Safety: Held is single-threaded and only mutated through exclusive FFI calls.
        let order = unsafe { &mut *self.order.get() };
        if !self.order_ready.get() {
            *order = self.scene.reading_order();
            self.order_ready.set(true);
        }
        order
    }
    fn ensure_all(&self) -> &[u32] {
        if cfg!(exact_text_root) {
            return self.scene.roots();
        }
        if !self.all_ready.get() {
            self.collect_all(|| {});
        }
        unsafe { &*self.all.get() }
    }

    fn collect_all(&self, mut visit: impl FnMut()) {
        // A valid scene can have an arbitrarily deep chain. Reuse the stack
        // across reads and keep only siblings that still need visiting.
        let stack = unsafe { &mut *self.stack.get() };
        let all = unsafe { &mut *self.all.get() };
        all.clear();
        stack.clear();
        stack.extend(self.scene.roots().iter().rev());
        while let Some(id) = stack.pop() {
            visit();
            all.push(id);
            if let Some(item) = self.scene.item(id) {
                stack.extend(item.children.iter().rev());
            }
        }
        trim_vec(all, 128, 32);
        trim_vec(stack, 128, all.len().max(32));
        self.all_ready.set(true);
    }
}
/// # Safety
/// Release the returned consumer once.
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_create() -> *mut c_void {
    Box::into_raw(Box::<Held>::default()).cast()
}

/// Link-time invariant paired with `uikit_presentation`: exported only when
/// this archive admits `Kind::Canvas`, so linking `SceneCanvas` or `WorldView`
/// against a non-canvas Rust archive fails at link time instead of refusing
/// `Canvas` on the first frame.
#[cfg(any(exact_apple_canvas, exact_apple_world))]
#[no_mangle]
pub extern "C" fn exact_snapshot_admits_canvas() -> bool {
    true
}
/// # Safety
/// Consumer and revision are live and exclusive for this call. Refusal changes nothing.
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_apply(raw: *mut c_void, revision: *const c_void) -> bool {
    let h = &mut *raw.cast::<Held>();
    let r = &*revision.cast::<Revision>();
    if let Err(e) = uikit_presentation(r) {
        h.error = e.into();
        return false;
    }
    let ahead = h.take_ahead(r);
    match ahead.map_or_else(|| h.scene.apply_tracking_orders(r), Ok) {
        Ok(orders) => {
            // A fixed text leaf has no siblings, modals or navigation entries.
            if cfg!(exact_text_root) {
                return true;
            }
            h.clear_inert();
            h.filled.set(None);
            h.sync_applied(r, orders);
            true
        }
        Err(e) => {
            h.error = format!("{e}; request a whole snapshot with Engine::refuse").into();
            false
        }
    }
}
/// # Safety
/// Consumer is live. The header is borrowed until its next apply.
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_header(raw: *const c_void) -> *const Header {
    &(*raw.cast::<Held>()).scene.header
}
/// # Safety
/// Consumer is live. Null means absent. The record is borrowed until next apply.
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_node(raw: *const c_void, node: u32) -> *const Node {
    (*raw.cast::<Held>())
        .scene
        .item(node)
        .map_or(ptr::null(), |i| &i.node)
}
/// # Safety
/// Consumer is live. -1 means no parent, outside every u32 node id.
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_parent(raw: *const c_void, node: u32) -> i64 {
    let parent = (*raw.cast::<Held>()).scene.parent(node);
    parent.map_or(-1, i64::from)
}
/// # Safety
/// Consumer is live. The font row is borrowed until next apply; null means platform body.
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_font(raw: *const c_void, node: u32) -> *const Font {
    (*raw.cast::<Held>())
        .scene
        .row::<Font>(node)
        .map_or(ptr::null(), |(r, _)| r)
}
/// # Safety
/// Consumer and len are live; bytes are borrowed until next apply.
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_text(
    raw: *const c_void,
    node: u32,
    len: *mut usize,
) -> *const u8 {
    let text = (*raw.cast::<Held>())
        .scene
        .row::<Text>(node)
        .map_or("", |(_, s)| s.as_str());
    *len = text.len();
    text.as_ptr()
}
/// # Safety
/// Consumer is exclusive and len is writable; bytes are borrowed until next name/apply.
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_name(
    raw: *mut c_void,
    node: u32,
    len: *mut usize,
) -> *const u8 {
    if cfg!(exact_text_root) {
        return exact_snapshot_text(raw, node, len);
    }
    let h = &mut *raw.cast::<Held>();
    let name = h.scene.name_with(node, &mut h.name).unwrap_or_default();
    *len = name.len();
    name.as_ptr()
}
/// # Safety
/// Consumer is live. Returns the generated role discriminant.
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_role(raw: *const c_void, node: u32) -> u32 {
    (*raw.cast::<Held>()).scene.role(node).unwrap_or(Role::None) as u32
}
/// # Safety
/// Consumer is live.
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_inert(raw: *const c_void, node: u32) -> bool {
    let h = &*raw.cast::<Held>();
    h.scene
        .inert_with_parent(node, |parent| h.inert_ancestor(parent, 0))
}

/// # Safety
/// Consumer is live. Whether a later entry or a platform cover hides `node`.
/// Unlike `exact_snapshot_inert`, this ignores authored `inert`.
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_navigation_covered(raw: *const c_void, node: u32) -> bool {
    (*raw.cast::<Held>()).scene.navigation_covered(node)
}

/// # Safety
/// Consumer is live. Reports coverage only. Input still requires an accepted target.
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_native_chrome_control_exposed(
    raw: *const c_void,
    node: u32,
) -> bool {
    (*raw.cast::<Held>())
        .scene
        .native_chrome_control_exposed(node)
}

/// # Safety
/// Consumer is live. Whether `node` at `generation` is currently an eligible interactive
/// target under `Snapshot::accepts_target` (skipping a projected native bar's own cover while
/// enforcing authored `inert`, open modals, disabled flags, and other covers).
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_accepts_target(
    raw: *const c_void,
    node: u32,
    generation: u32,
) -> bool {
    let scene = &(*raw.cast::<Held>()).scene;
    scene.accepts_target(&exact_scene::Target::new(
        scene.header.revision,
        node,
        generation,
    ))
}
/// # Safety
/// Consumer and count are live; elements are borrowed until next apply.
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_order(raw: *const c_void, count: *mut usize) -> *const u32 {
    let order = (*raw.cast::<Held>()).ensure_order();
    *count = order.len();
    order.as_ptr()
}
/// # Safety
/// Consumer is live. Whether any node carries a modal role.
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_has_modal(raw: *const c_void) -> bool {
    !(*raw.cast::<Held>()).modal_nodes.is_empty()
}
/// # Safety
/// Consumer, width, and height are live. Computes the scroll container's content extent.
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_scroll_extent(
    raw: *const c_void,
    scroll: u32,
    width: *mut f32,
    height: *mut f32,
) {
    exact_snapshot_scroll_extent_inset(raw, scroll, 0., width, height);
}

/// # Safety
/// Consumer and outputs are live. The port starts `inset` points inside the scene box.
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_scroll_extent_inset(
    raw: *const c_void,
    scroll: u32,
    inset: f32,
    width: *mut f32,
    height: *mut f32,
) {
    let (w, h) = (*raw.cast::<Held>()).asked_extent(scroll, inset);
    *width = w;
    *height = h;
}

#[cfg(not(all(exact_host_appkit, not(exact_core_no_std))))]
impl Held {
    fn take_ahead(&mut self, _: &Revision) -> Option<(bool, bool)> {
        None
    }

    fn asked_extent(&self, scroll: u32, inset: f32) -> (f32, f32) {
        extent(&self.scene, scroll, inset)
    }
}

/// What a scroller holds, inside its borders of `inset` points.
fn extent(scene: &Snapshot, scroll: u32, inset: f32) -> (f32, f32) {
    fn walk(scene: &Snapshot, ids: &[u32], ox: f32, oy: f32) -> (f32, f32, f32, f32) {
        let mut min_x = 0.0f32;
        let mut min_y = 0.0f32;
        let mut max_x = 0.0f32;
        let mut max_y = 0.0f32;
        for &id in ids {
            let Some(item) = scene.item(id) else { continue };
            // A share template and its descendants belong to a detached view.
            // Only inert boxes can be templates. Bit 8 reserves the scale bits for swipe actions.
            #[cfg(exact_native)]
            if item.node.flags & exact_scene::flag::AUTHOREDINERT != 0
                && scene.row::<exact_scene::Site>(id).is_some_and(|(site, _)| {
                    site.grouped_edges & 256 == 0 && site.grouped_edges & (3 << 14) != 0
                })
            {
                continue;
            }
            // UIKit mounts a commanded dialog in its own controller or storage, outside this scroll view.
            #[cfg(exact_native)]
            if scene
                .row::<exact_scene::Dialog>(id)
                .is_some_and(|(dialog, _)| dialog.commanded != 0)
            {
                continue;
            }
            let x = ox + item.node.x;
            let y = oy + item.node.y;
            let w = item.node.width;
            let h = item.node.height;
            if x.is_finite() && w.is_finite() {
                min_x = min_x.min(x);
                max_x = max_x.max(x + w);
            }
            if y.is_finite() && h.is_finite() {
                min_y = min_y.min(y);
                max_y = max_y.max(y + h);
            }
            if !item.children.is_empty()
                && item.node.flags & exact_scene::flag::SCROLLS == 0
                && scene.row::<exact_scene::ClipRect>(id).is_none()
            {
                let (ix0, iy0, ix1, iy1) = walk(scene, &item.children, x, y);
                min_x = min_x.min(ix0);
                min_y = min_y.min(iy0);
                max_x = max_x.max(ix1);
                max_y = max_y.max(iy1);
            }
        }
        (min_x, min_y, max_x, max_y)
    }
    scene.item(scroll).map_or((0.0, 0.0), |item| {
        let (w, h) = scene
            .row::<exact_scene::ScrollExtent>(scroll)
            .map_or((0., 0.), |(e, _)| (e.width, e.height));
        // Published extents include both borders. For inferred axes, move
        // the origin before taking the union so a child can cross that edge.
        let inner = |span: f32| (span - 2. * inset).max(0.);
        if w > 0. && h > 0. {
            return (inner(w), inner(h));
        }
        let (x0, y0, x1, y1) = walk(scene, &item.children, -inset, -inset);
        (
            if w > 0. { inner(w) } else { x1 - x0 },
            if h > 0. { inner(h) } else { y1 - y0 },
        )
    })
}
/// # Safety
/// Consumer and count are live; elements are borrowed until next apply.
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_entries(
    raw: *const c_void,
    count: *mut usize,
) -> *const Entry {
    let h = &*raw.cast::<Held>();
    *count = h.entries.len();
    h.entries.as_ptr()
}
/// # Safety
/// Consumer and len are live; bytes are borrowed until next apply.
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_error(raw: *const c_void, len: *mut usize) -> *const u8 {
    let h = &*raw.cast::<Held>();
    *len = h.error.len();
    h.error.as_ptr()
}
/// # Safety
/// Consumer is null or unfreed from create.
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_free(raw: *mut c_void) {
    if !raw.is_null() {
        drop(Box::from_raw(raw.cast::<Held>()));
    }
}
/// # Safety
/// Consumer and revision are live. Development mutation: accept a mismatched base.
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_seed_base(
    raw: *mut c_void,
    revision: *const c_void,
) -> bool {
    let mut r = (*revision.cast::<Revision>()).clone();
    r.header.base = (*raw.cast::<Held>()).scene.header.revision;
    exact_snapshot_apply(raw, (&r as *const Revision).cast())
}
/// # Safety
/// Revision is live; release the returned independent revision once.
#[no_mangle]
pub unsafe extern "C" fn exact_revision_wrong_base(raw: *const c_void) -> *mut c_void {
    let mut r = (*raw.cast::<Revision>()).clone();
    r.header.base += 1;
    Box::into_raw(Box::new(r)).cast()
}

/// # Safety
/// The held consumer is live. Release the returned whole revision once.
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_whole(raw: *const c_void) -> *mut c_void {
    let h = &*raw.cast::<Held>();
    let mut p = exact_scene::Producer::new(h.scene.header.session, h.scene.header.generation)
        .expect("held identity");
    let mut whole = p
        .next(h.scene.tables())
        .expect("held tables")
        .expect("whole");
    whole.header.revision = h.scene.header.revision;
    Box::into_raw(Box::new(whole)).cast()
}
/// # Safety
/// Development fixture bytes are readable for len. Null means invalid fixture JSON.
#[cfg(not(exact_core_no_std))]
#[no_mangle]
pub unsafe extern "C" fn exact_revision_fixture(bytes: *const u8, len: usize) -> *mut c_void {
    serde_json::from_slice::<Revision>(slice::from_raw_parts(bytes, len))
        .map_or(ptr::null_mut(), |r| Box::into_raw(Box::new(r)).cast())
}

/// # Safety
/// Consumer and count are live; preorder is borrowed until the next apply, including covered nodes.
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_all(raw: *const c_void, count: *mut usize) -> *const u32 {
    let all = (*raw.cast::<Held>()).ensure_all();
    *count = all.len();
    all.as_ptr()
}

/// # Safety
/// Consumer is live. A node's place in the applied scene's preorder, read where it is
/// held; -1 for a node the scene does not show.
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_place(raw: *const c_void, node: u32) -> i64 {
    let held = &*raw.cast::<Held>();
    let Some(slot) = held.scene.item_slot(node) else {
        return -1;
    };
    // A whole scene usually arrives in preorder. A move can change it without moving the slot.
    let all = held.ensure_all();
    if all.get(slot) == Some(&node) {
        return slot as i64;
    }
    // An insertion can shift a whole run by the same amount. Verify the hint even
    // within a revision, since the next query may name a different run.
    // The walk is complete and no reader borrows its scratch space. Slots fit in u32.
    let scratch = &mut *held.stack.get();
    if let Some(&shift) = scratch.first() {
        let shifted = (slot as u32).wrapping_add(shift) as usize;
        if all.get(shifted) == Some(&node) {
            return shifted as i64;
        }
    }
    all.iter().position(|&id| id == node).map_or(-1, |at| {
        scratch.clear();
        scratch.push((at as u32).wrapping_sub(slot as u32));
        at as i64
    })
}

/// # Safety
/// Consumer and count are live; child ids are borrowed until the next apply.
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_children(
    raw: *const c_void,
    node: u32,
    count: *mut usize,
) -> *const u32 {
    let children = (*raw.cast::<Held>())
        .scene
        .item(node)
        .map_or(&[][..], |i| i.children.as_slice());
    *count = children.len();
    children.as_ptr()
}

/// # Safety
/// Consumer is live; the generated side record is borrowed until apply. Null means absent.
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_row(
    raw: *const c_void,
    table: u32,
    key: u64,
) -> *const c_void {
    struct Row<'a> {
        scene: &'a Snapshot,
        table: u32,
        node: u32,
        found: *const c_void,
    }
    impl exact_scene::Visit for Row<'_> {
        fn side<R: exact_scene::Side>(&mut self) {
            if self.found.is_null() && R::BY_NODE && R::TABLE as u32 == self.table {
                self.found = self
                    .scene
                    .row::<R>(self.node)
                    .map_or(ptr::null(), |(r, _)| (r as *const R).cast());
            }
        }
    }
    let mut row = Row {
        scene: &(*raw.cast::<Held>()).scene,
        table,
        node: key as u32,
        found: ptr::null(),
    };
    exact_scene::each_side(&mut row);
    row.found
}

/// The scene header's bits of the tables among `within` for which `found` finds a row.
fn tables(scene: &Snapshot, within: u64, found: Found) -> u64 {
    struct Tables<'a>(&'a Snapshot, u64, Found, u64);
    impl exact_scene::Visit for Tables<'_> {
        fn side<R: exact_scene::Side>(&mut self) {
            // `RowTemplate` is an SDUI/catalogue metadata row with no visual effect on rasterization.
            #[cfg(all(not(target_os = "ios"), not(exact_no_scene_colours)))]
            if R::TABLE == Table::RowTemplate {
                return;
            }
            let bit = exact_scene::Header::table_bit(R::TABLE as u32);
            if R::BY_NODE
                && self.1 & bit != 0
                && match self.2 {
                    Found::Any => !self.0.rows::<R>().is_empty(),
                    Found::Of(node) => self.0.row::<R>(node).is_some(),
                }
            {
                self.3 |= bit;
            }
        }
    }
    let mut tables = Tables(scene, within, found, 0);
    exact_scene::each_side(&mut tables);
    tables.3
}

#[derive(Clone, Copy)]
enum Found {
    Any,
    Of(u32),
}

/// # Safety
/// Consumer is live. The tables among `within` that have a row of the node, as the scene header's bits
/// (LLP 1250.002 D3). One bit is of every extended table, so a consumer limited to low-numbered tables
/// refuses a node carrying one.
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_node_table_mask(
    raw: *const c_void,
    node: u32,
    within: u64,
) -> u64 {
    let held = &*raw.cast::<Held>();
    let filled = held.filled.get().unwrap_or_else(|| {
        let filled = tables(&held.scene, !0, Found::Any);
        held.filled.set(Some(filled));
        filled
    });
    match within & filled {
        0 => 0,
        within => tables(&held.scene, within, Found::Of(node)),
    }
}

/// # Safety
/// Consumer and count are live. The string is borrowed until the next apply.
#[cfg(any(
    exact_native,
    exact_shortcuts,
    exact_advisory,
    exact_canvas_images,
    exact_tier2_text,
    exact_vectors
))]
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_side_text(
    raw: *const c_void,
    table: u32,
    node: u64,
    count: *mut usize,
) -> *const u8 {
    fn read<'a, R: Side + 'a>(scene: &'a Snapshot, node: u64) -> Option<&'a str> {
        scene.row::<R>(node as u32).map(|(_, text)| text.as_str())
    }
    let scene = &(*raw.cast::<Held>()).scene;
    let text = match Table::of(table) {
        #[cfg(exact_vectors)]
        Some(Table::VectorPaint) => read::<exact_scene::VectorPaint>(scene, node),
        #[cfg(exact_canvas_images)]
        Some(Table::ImageSource) => read::<exact_scene::ImageSource>(scene, node),
        #[cfg(exact_tier2_text)]
        Some(Table::GlyphLines) => read::<exact_scene::GlyphLines>(scene, node),
        #[cfg(exact_shortcuts)]
        Some(Table::Shortcut) => read::<exact_scene::Shortcut>(scene, node),
        #[cfg(all(exact_advisory, not(exact_native)))]
        Some(Table::AdvisoryTitle) => read::<exact_scene::AdvisoryTitle>(scene, node),
        #[cfg(exact_native)]
        Some(table) => match table {
            #[cfg(exact_field_decorations)]
            Table::FieldDecorations => read::<exact_scene::FieldDecorations>(scene, node),
            #[cfg(exact_apple_markdown)]
            Table::MarkdownRuns => read::<exact_scene::MarkdownRuns>(scene, node),
            Table::DragOffer => read::<exact_scene::DragOffer>(scene, node),
            Table::DropTarget => read::<exact_scene::DropTarget>(scene, node),
            Table::Entry => scene
                .rows::<exact_scene::Entry>()
                .get(&node)
                .map(|(_, s)| s.as_str()),
            Table::Href => read::<exact_scene::Href>(scene, node),
            Table::ParagraphLinks => read::<exact_scene::ParagraphLinks>(scene, node),
            Table::AccessActions => read::<exact_scene::AccessActions>(scene, node),
            Table::AccessDetails => read::<exact_scene::AccessDetails>(scene, node),
            Table::Gesture => read::<exact_scene::Gesture>(scene, node),
            Table::Reorder => read::<exact_scene::Reorder>(scene, node),
            Table::Chrome => read::<exact_scene::Chrome>(scene, node),
            Table::ChromeItem => read::<exact_scene::ChromeItem>(scene, node),
            #[cfg(exact_mac_type_select)]
            Table::KeyboardHints => read::<exact_scene::KeyboardHints>(scene, node),
            Table::PointerTarget => read::<exact_scene::PointerTarget>(scene, node),
            Table::AdvisoryTitle => read::<exact_scene::AdvisoryTitle>(scene, node),
            Table::MenuCommand => read::<exact_scene::MenuCommand>(scene, node),
            Table::Dialog => read::<exact_scene::Dialog>(scene, node),
            Table::FieldHints => read::<exact_scene::FieldHints>(scene, node),
            Table::WebViewSource => read::<exact_scene::WebViewSource>(scene, node),
            Table::VideoMedia => read::<exact_scene::VideoMedia>(scene, node),
            Table::NativeViewData => read::<exact_scene::NativeViewData>(scene, node),
            #[cfg(exact_hatches)]
            Table::Hatch => read::<exact_scene::Hatch>(scene, node),
            Table::TabBarItem => read::<exact_scene::TabBarItem>(scene, node),
            Table::BoxShadow => read::<exact_scene::BoxShadow>(scene, node),
            Table::Transform if exact_scene::Transform::HAS_TEXT => {
                read::<exact_scene::Transform>(scene, node)
            }
            Table::KeyframeAnim => read::<exact_scene::KeyframeAnim>(scene, node),
            Table::Shortcut => read::<exact_scene::Shortcut>(scene, node),
            _ => None,
        },
        _ => None,
    }
    .unwrap_or("");
    *count = text.len();
    text.as_ptr()
}

/// Visits every `Table::Reorder` row in the held snapshot, supplying mounted row geometry
/// for slots. On an empty list, `row_y` is the published first insertion position.
///
/// # Safety
/// Consumer is live; `ctx` is passed through untouched to `emit`.
#[cfg(exact_native)]
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_visit_reorders(
    raw: *const c_void,
    ctx: *mut c_void,
    emit: Option<ExactReorderRowEmit>,
) {
    if raw.is_null() {
        return;
    }
    let Some(emit) = emit else {
        return;
    };
    let scene = &(*raw.cast::<Held>()).scene;
    for (row, text) in scene.rows::<exact_scene::Reorder>().values() {
        let (row_y, row_height) = if row.role == 1 {
            // Include the section and card offsets in the scroll document.
            let Some(item) = scene.item(row.row_node) else {
                continue;
            };
            let flags = if LIST_STRIP {
                scene
                    .row::<exact_scene::Reorder>(row.parent_list)
                    .map_or(0, |(list, _)| list.flags)
            } else {
                0
            };
            if flags & 8 != 0 {
                let mut start = item.node.x;
                if flags & 16 != 0 {
                    let width = scene
                        .row::<exact_scene::ScrollExtent>(row.parent_list)
                        .map_or(0., |(e, _)| e.width);
                    let port = scene
                        .item(row.parent_list)
                        .map_or(0., |list| list.node.width);
                    start = width.max(port) - start - item.node.width;
                }
                (start, item.node.width)
            } else {
                let (mut y, mut node) = (item.node.y, row.row_node);
                if SECTION_REORDER && row.flags != 0 {
                    while let Some(parent) = scene.parent(node).filter(|p| *p != row.parent_list) {
                        y += scene.item(parent).expect("mounted ancestor").node.y;
                        node = parent;
                    }
                }
                (y, item.node.height)
            }
        } else {
            (row.first_y, 0.0)
        };
        let out = ExactReorderRow {
            node: row.node,
            role: row.role,
            parent_list: row.parent_list,
            row_node: row.row_node,
            flags: row.flags,
            index: row.index,
            id_len: row.id_len,
            row_y,
            row_height,
        };
        emit(ctx, &out, text.as_ptr(), text.len());
    }
}

/// # Safety
/// The consumer and context stay live throughout delivery. The callback borrows
/// each title for the call. A null pointer clears the visit's previous title.
#[cfg(exact_scene_admission)]
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_visit_titles(
    raw: *const c_void,
    ctx: *mut c_void,
    emit: unsafe extern "C" fn(*mut c_void, u64, *const u8, usize),
) {
    let held = &*raw.cast::<Held>();
    held.scene.visit_titles(
        || held.ensure_all(),
        |visit, title| {
            emit(
                ctx,
                visit,
                title.map_or(ptr::null(), str::as_ptr),
                title.map_or(0, str::len),
            )
        },
    );
}

/// # Safety
/// Consumer and count are live. The title is borrowed until apply. Null means absent.
#[cfg(exact_scene_admission)]
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_title(raw: *const c_void, count: *mut usize) -> *const u8 {
    let h = &*raw.cast::<Held>();
    let title = h.scene.document_title(|| h.ensure_all());
    *count = title.map_or(0, str::len);
    title.map_or(ptr::null(), str::as_ptr)
}

/// # Safety
/// Consumer and count are live. The title is borrowed until apply. Null means absent.
#[cfg(all(exact_host_appkit, exact_scene_admission, exact_mac_presenter_title))]
#[no_mangle]
pub unsafe extern "C" fn exact_mac_presenter_title(
    raw: *const c_void,
    page: u32,
    count: *mut usize,
) -> *const u8 {
    let h = &*raw.cast::<Held>();
    let title = h.scene.presenter_title(page, || h.ensure_all());
    *count = title.map_or(0, str::len);
    title.map_or(ptr::null(), str::as_ptr)
}

#[cfg(not(exact_text_root))]
#[test]
fn reading_orders_survive_moves_but_follow_inert_nodes_and_roots() {
    use exact_scene::{flag, Acknowledgement, Item, Producer, Tables};

    let mut producer = Producer::new(1, 1).unwrap();
    let mut held = Held::default();
    let mut check = |roots: [u32; 2], x: f32, inert, (tree, order)| {
        let mut tables = Tables {
            roots: roots.to_vec(),
            ..Tables::default()
        };
        for node in roots {
            tables.items.push(Item {
                node: Node {
                    node,
                    generation: 1,
                    x,
                    flags: if node == inert {
                        flag::AUTHOREDINERT
                    } else {
                        0
                    },
                    ..Node::default()
                },
                children: vec![],
            });
        }
        let change = producer.next(tables).unwrap().unwrap();
        unsafe {
            assert!(exact_snapshot_apply(
                ptr::from_mut(&mut held).cast(),
                ptr::from_ref(&change).cast()
            ));
        }
        assert_eq!(held.order_ready.get(), order);
        assert_eq!(held.all_ready.get(), tree);
        assert_eq!(held.ensure_order(), held.scene.reading_order());
        assert_eq!(held.ensure_all(), roots);
        producer
            .acknowledge(&Acknowledgement::new(1, change.header.revision, 1))
            .unwrap();
    };
    check([1, 2], 0., 1, (false, false));
    check([1, 2], 4., 1, (true, true));
    check([1, 2], 4., 2, (true, false));
    check([2, 1], 4., 2, (false, false));
}

#[cfg(all(test, exact_scene_admission))]
#[test]
fn only_tied_active_titles_need_reading_order() {
    use exact_scene::{Acknowledgement, DocumentTitle, Item, Producer, Tables};

    let mut producer = Producer::new(1, 1).unwrap();
    let mut held = Held::default();
    let mut check = |children: [u32; 2], titles: &[u32], inert: u32, expected: &str, tie: bool| {
        let mut tables = Tables {
            roots: vec![1],
            ..Tables::default()
        };
        for node in [1, children[0], children[1]] {
            let flags = if node == inert {
                exact_scene::flag::AUTHOREDINERT
            } else {
                0
            };
            tables.items.push(Item {
                node: Node {
                    node,
                    generation: 1,
                    flags,
                    ..Node::default()
                },
                children: if node == 1 { children.to_vec() } else { vec![] },
            });
        }
        for &id in titles {
            tables
                .sides
                .titles
                .insert(u64::from(id), (DocumentTitle::new(id), id.to_string()));
        }
        let revision = producer.next(tables).unwrap().unwrap();
        // Start cold so an earlier tie cannot hide a needless walk.
        held.all_ready.set(false);
        let mut count = 0;
        unsafe {
            let raw = ptr::from_mut(&mut held).cast();
            assert!(exact_snapshot_apply(raw, ptr::from_ref(&revision).cast()));
            let title = exact_snapshot_title(raw, &mut count);
            if expected.is_empty() {
                assert!(title.is_null());
                assert_eq!(count, 0);
            } else {
                assert!(!title.is_null());
                assert_eq!(
                    core::slice::from_raw_parts(title, count),
                    expected.as_bytes()
                );
            }
        }
        assert_eq!(held.all_ready.get(), tie, "titles {titles:?}");
        assert!(!held.order_ready.get());
        producer
            .acknowledge(&Acknowledgement::new(1, revision.header.revision, 1))
            .unwrap();
    };
    check([3, 2], &[], 0, "", false);
    check([3, 2], &[1], 0, "1", false);
    check([3, 2], &[1, 3], 0, "3", false);
    check([3, 2], &[1, 2, 3], 0, "2", true);
    check([2, 3], &[1, 2, 3], 0, "3", true);
    check([2, 3], &[1, 2, 3], 3, "2", false);
}

/// # Safety
/// Consumer and revision are live and exclusive. Work points to two zeroed counters.
#[cfg(exact_scene_admission)]
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_apply_measured(
    raw: *mut c_void,
    revision: *const c_void,
    work: *mut usize,
) -> bool {
    if !exact_snapshot_apply(raw, revision) {
        return false;
    }
    let h = &mut *raw.cast::<Held>();
    *h.order.get_mut() = h.scene.reading_order_visiting(|| *work += 1);
    h.order_ready.set(true);
    h.collect_all(|| *work.add(1) += 1);
    true
}

fn uikit_presentation(r: &Revision) -> Result<(), String> {
    #[cfg(exact_host_appkit)]
    let host = exact_scene::Host::Appkit;
    #[cfg(not(exact_host_appkit))]
    let host = exact_scene::Host::Uikit;
    #[cfg(any(exact_apple_canvas, exact_apple_world))]
    return r.presentable_with_canvas(host);
    #[cfg(not(any(exact_apple_canvas, exact_apple_world)))]
    r.presentable(host)
}

#[cfg(exact_apple_canvas)]
impl Held {
    pub(crate) fn apply_drawing(&mut self, revision: &Revision) -> bool {
        self.filled.set(None);
        match self.scene.advance_drawing(revision) {
            Ok(()) => true,
            Err(error) => {
                self.error =
                    format!("{error}; request a whole snapshot with Engine::refuse").into();
                false
            }
        }
    }
}

/// # Safety
/// The snapshot stays live and unchanged through each synchronous visit.
/// The visitor borrows the name only for the duration of the call.
#[cfg(exact_shared_labels)]
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_visit_shared_labels(
    raw: *const c_void,
    context: *mut c_void,
    visit: extern "C" fn(*mut c_void, u32, *const u8, usize),
) {
    for (row, name) in (*raw.cast::<Held>())
        .scene
        .rows::<exact_scene::SharedLabel>()
        .values()
    {
        visit(context, row.node, name.as_ptr(), name.len());
    }
}

/// # Safety
/// The snapshot and count are live. The name is borrowed until the next apply.
#[cfg(exact_backdrop_colour)]
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_backdrop_colour(
    raw: *const c_void,
    node: u32,
    count: *mut usize,
) -> *const u8 {
    let scene = &(*raw.cast::<Held>()).scene;
    let Some((_, name)) = scene.row::<exact_scene::BackdropColour>(node) else {
        *count = 0;
        return ptr::null();
    };
    *count = name.len();
    name.as_ptr()
}

/// # Safety
/// The snapshot and count are live. The name is borrowed until the next apply.
#[cfg(exact_platform_paint)]
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_platform_paint(
    raw: *const c_void,
    node: u32,
    ink: bool,
    count: *mut usize,
) -> *const u8 {
    let scene = &(*raw.cast::<Held>()).scene;
    let name = if ink {
        scene.row::<exact_scene::PlatformInk>(node).map(|(_, s)| s)
    } else {
        scene
            .row::<exact_scene::PlatformBackground>(node)
            .map(|(_, s)| s)
    };
    *count = name.map_or(0, String::len);
    name.map_or(ptr::null(), |s| s.as_ptr())
}

/// # Safety
/// The snapshot must stay live while the caller borrows the names.
#[cfg(exact_platform_paint)]
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_detail_platform_paint(
    raw: *const c_void,
    node: u32,
    lines: bool,
    count: *mut usize,
) -> *const u8 {
    let scene = &(*raw.cast::<Held>()).scene;
    let names = if lines {
        scene
            .row::<exact_scene::PlatformLines>(node)
            .map(|(_, s)| s)
    } else {
        scene
            .row::<exact_scene::PlatformStops>(node)
            .map(|(_, s)| s)
    };
    *count = names.map_or(0, String::len);
    names.map_or(ptr::null(), |s| s.as_ptr())
}

/// # Safety
/// The revision and context must remain live for the visit.
#[cfg(exact_platform_paint)]
#[no_mangle]
pub unsafe extern "C" fn exact_revision_platform_paint(
    raw: *const c_void,
    context: *mut c_void,
    visit: extern "C" fn(*mut c_void, u32),
) {
    let revision = &*raw.cast::<Revision>();
    for row in &revision.platform_lines {
        visit(context, row.node);
    }
    for row in &revision.platform_stops {
        visit(context, row.node);
    }
    for row in &revision.platform_inks {
        visit(context, row.node);
    }
    for row in &revision.platform_backgrounds {
        visit(context, row.node);
    }
}
