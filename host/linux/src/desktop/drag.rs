//! Session-local GTK drag and drop (LLP 1231.000 D21).
mod outside;
mod preview;
mod provider;
mod spring;
use super::*;
use exact_core_engine::{
    drag::{DragSource, DropEffect, DropReceiver, FileDrag, LiftStyle, LocalDrag, SpringLink},
    CoreEngine,
};
use futures_channel::oneshot;
use gtk4::{gdk::DragAction, graphene::Point};
pub(super) use outside::{copy, deliver, Landing};
pub(super) use provider::Store;
use std::sync::{
    atomic::{AtomicU8, Ordering},
    Arc,
};

#[derive(Clone)]
pub(super) struct Site {
    pub(super) source: Option<(DragSource, LiftStyle)>,
    receiver: Option<DropReceiver>,
    spring: Option<SpringLink>,
}
impl Site {
    pub fn read(engine: &CoreEngine, node: u32, kind: Kind) -> Option<Box<Self>> {
        if !matches!(
            kind,
            Kind::Pressable | Kind::Button | Kind::Box | Kind::Scroll
        ) {
            return None;
        }
        let source = engine
            .drag_source(node)
            .and_then(|source| engine.lift_style(node).map(|style| (source, style)));
        let receiver = engine.drop_receiver(node);
        let spring = engine.spring_link(node);
        (source.is_some() || receiver.is_some() || spring.is_some()).then(|| {
            Box::new(Self {
                source,
                receiver,
                spring,
            })
        })
    }
}

pub(super) enum Event {
    Begin {
        id: u64,
        frame: u64,
        target: Target,
        source: DragSource,
        answer: oneshot::Sender<bool>,
    },
    Release {
        id: u64,
        frame: u64,
        target: Target,
        receiver: DropReceiver,
        point: [f64; 4],
        open: Arc<Permission>,
        answer: oneshot::Sender<bool>,
    },
    Preview {
        id: u64,
        frame: u64,
        target: Target,
        path: Vec<(DropReceiver, [f64; 4])>,
    },
    Spring {
        id: Option<u64>,
        frame: u64,
        target: Target,
        link: SpringLink,
        open: Arc<Permission>,
    },
    Revoke,
    Exit(u64),
    /// The flag says that another application took the public form.
    End(u64, bool),
    Close,
    /// Files from another application are over these listeners.
    Files {
        id: u64,
        frame: u64,
        target: Target,
        path: Vec<(DropReceiver, [f64; 4])>,
    },
    FilesLeft(u64),
    Land(Landing, Vec<std::path::PathBuf>),
    /// It reaches the session even when the target is gone, to end the preview.
    Copied(outside::Copied),
}

impl Event {
    pub fn current(&self, receipt: u64, live: impl Fn(Target) -> bool) -> bool {
        match self {
            Self::Begin { frame, target, .. }
            | Self::Spring { frame, target, .. }
            | Self::Preview { frame, target, .. }
            | Self::Files { frame, target, .. }
            | Self::Release { frame, target, .. } => *frame == receipt && live(*target),
            Self::Land(landing, _) => live(landing.target),
            Self::Copied(_)
            | Self::Exit(_)
            | Self::FilesLeft(_)
            | Self::End(..)
            | Self::Close
            | Self::Revoke => true,
        }
    }

    /// Whether the event only shows where a drag is. The page changes only if a listener acts.
    pub fn previews(&self) -> bool {
        matches!(self, Self::Preview { .. } | Self::Files { .. })
    }
}

#[derive(Default)]
pub(super) struct Session {
    held: Option<(u64, LocalDrag)>,
    files: Option<(u64, FileDrag)>,
    opened: Option<u64>,
    revoked: bool,
    lifts: Vec<(u32, LiftStyle)>,
}
impl Session {
    pub fn remember_lifts(&mut self, controls: &[Control]) {
        self.lifts.clear();
        self.lifts.extend(controls.iter().filter_map(|c| {
            let (_, style) = c.transfer.as_ref()?.source.as_ref()?;
            Some((c.target.node, *style))
        }));
    }

    pub fn lifts_changed(&self, engine: &CoreEngine) -> bool {
        !self.active()
            && self
                .lifts
                .iter()
                .any(|&(id, style)| engine.lift_style(id) != Some(style))
    }

    pub fn active(&self) -> bool {
        self.held.is_some()
    }
    // Consume the result of the opening on the first scope change.
    pub fn leaves(&mut self, visit: u64, modal: bool) -> bool {
        let opened = self.opened.take();
        self.active() && !self.revoked && (modal || opened != Some(visit))
    }

    pub fn apply(
        &mut self,
        engine: &mut CoreEngine,
        event: Event,
    ) -> Result<Option<SpringLink>, String> {
        if self.revoked && !matches!(event, Event::Close | Event::End(..)) {
            return Ok(None);
        }
        match event {
            Event::Files { id, path, .. } => self.show_files(engine, id, &path)?,
            Event::FilesLeft(id) => self.leave_files(engine, id)?,
            // The worker does these itself, because it owns the copies.
            Event::Land(..) | Event::Copied(_) => {}
            Event::Begin {
                id, source, answer, ..
            } => {
                if !self.active() {
                    self.held = engine.begin_drag(&source)?.map(|drag| (id, drag));
                    let _ = answer.send(self.active());
                }
            }
            Event::Spring { id, link, open, .. } => {
                if id == self.held.as_ref().map(|(key, _)| *key) {
                    let drag = self.held.as_mut().map(|(_, drag)| drag);
                    if let Some(visit) = engine.open_spring(&link, drag, || open.claim())? {
                        self.opened = id.map(|_| visit);
                        return Ok(Some(link));
                    }
                }
            }
            Event::Revoke => {
                self.revoked = true;
                if let Some((_, drag)) = &mut self.held {
                    engine.preview_drag(drag, &[])?;
                }
            }
            Event::Release {
                id,
                receiver,
                point,
                open,
                answer,
                ..
            } => {
                if let Some((_, drag)) = self.held.as_mut().filter(|(key, _)| *key == id) {
                    let accepted = engine.drop_item_if(drag, &receiver, point, || {
                        !answer.is_canceled() && open.claim()
                    })?;
                    let _ = answer.send(accepted);
                }
            }
            Event::Preview { id, path, .. } => {
                if let Some((_, drag)) = self.held.as_mut().filter(|(key, _)| *key == id) {
                    engine.preview_drag(drag, &path)?;
                }
            }
            Event::Exit(id) => {
                if let Some((_, drag)) = self.held.as_mut().filter(|(key, _)| *key == id) {
                    engine.preview_drag(drag, &[])?;
                }
            }
            Event::End(id, _) if self.held.as_ref().is_none_or(|(key, _)| *key != id) => {}
            Event::Close | Event::End(..) => {
                let taken = matches!(event, Event::End(_, true));
                self.revoked = false;
                self.opened = None;
                if let Some((_, drag)) = self.held.take() {
                    engine.end_drag_outside(drag, taken)?;
                }
            }
        }
        Ok(None)
    }
}

struct Hit {
    target: Target,
    widget: glib::WeakRef<Widget>,
    site: Site,
    palette: crate::paint::Palette,
    enabled: bool,
}
struct Aim {
    target: Target,
    receiver: DropReceiver,
    point: [f64; 4],
    path: Vec<(DropReceiver, [f64; 4])>,
}

struct Held {
    pending: Option<Arc<Permission>>,
    hover: Option<(gdk::Drop, f64, f64, DragAction)>,
    preview: Option<(u64, Vec<(DropReceiver, [f64; 4])>)>,
    id: u64,
    drag: gdk::Drag,
    source: DragSource,
    // A window of this application answered the release, or the platform cancelled the drag.
    settled: bool,
}

fn action(effect: DropEffect) -> DragAction {
    match effect {
        DropEffect::None => DragAction::empty(),
        DropEffect::Copy => DragAction::COPY,
        DropEffect::Move => DragAction::MOVE,
    }
}

struct Display {
    store: Store,
    frame: Cell<u64>,
    serial: Cell<u64>,
    sites: RefCell<Vec<Hit>>,
    held: RefCell<Option<Held>>,
    outside: RefCell<Option<outside::Outside>>,
    tx: Sender<Action>,
    spring: RefCell<spring::Hover>,
}
#[derive(Clone)]
pub(super) struct Controller(Rc<Display>);

impl Display {
    fn send(&self, event: Event) {
        let _ = self.tx.send(Action::Transfer(Box::new(event)));
    }

    fn hits(sites: &[Hit], root: &Widget, x: f64, y: f64) -> Vec<(usize, Widget)> {
        let picked = root.pick(x, y, gtk4::PickFlags::INSENSITIVE);
        std::iter::successors(picked, |w| w.parent())
            .filter_map(|w| {
                let i = sites
                    .iter()
                    .position(|site| site.widget.upgrade().as_ref() == Some(&w))?;
                Some((i, w))
            })
            .collect()
    }

    fn owns(&self, drop: &gdk::Drop) -> bool {
        self.held
            .borrow()
            .as_ref()
            .is_some_and(|h| drop.drag().as_ref() == Some(&h.drag))
    }

    fn settle(&self, drag: &gdk::Drag) {
        if let Some(held) = self.held.borrow_mut().as_mut().filter(|h| h.drag == *drag) {
            held.settled = true;
        }
    }

    fn aim_local(&self, root: &Widget, drop: &gdk::Drop, x: f64, y: f64) -> Option<Aim> {
        if !self.owns(drop) {
            return None;
        }
        let held = self.held.borrow();
        let source = &held.as_ref()?.source;
        if !drop.actions().contains(action(source.effect())) {
            return None;
        }
        self.aim(root, x, y, |receiver| receiver.accepts(source))
    }

    /// The nearest target at this point, if it `accepts` the drag, and what else hears it there.
    fn aim(
        &self,
        root: &Widget,
        x: f64,
        y: f64,
        mut accepts: impl FnMut(&DropReceiver) -> bool,
    ) -> Option<Aim> {
        let mut path = Vec::new();
        let mut chosen = None;
        let sites = self.sites.borrow();
        for (i, w) in Self::hits(&sites, root, x, y) {
            let hit = &sites[i];
            let Some(receiver) = &hit.site.receiver else {
                continue;
            };
            let p = root.compute_point(&w, &Point::new(x as f32, y as f32))?;
            let point = [x, y, f64::from(p.x()), f64::from(p.y())];
            let inside = hit.enabled && w.contains(point[2], point[3]);
            let takes = inside && (!receiver.declared() || accepts(receiver));
            if chosen.is_none() && receiver.declared() {
                if !takes {
                    return None;
                }
                chosen = Some((hit.target, receiver.clone(), point));
            }
            if takes {
                path.push((receiver.clone(), point));
            }
        }
        let (target, receiver, point) = chosen?;
        Some(Aim {
            target,
            receiver,
            point,
            path,
        })
    }

    fn status(&self, root: &Widget, drop: &gdk::Drop, x: f64, y: f64) -> DragAction {
        let aim = self.aim_local(root, drop, x, y);
        let mut held = self.held.borrow_mut();
        let Some(h) = held
            .as_mut()
            .filter(|h| h.pending.is_none() && drop.drag().as_ref() == Some(&h.drag))
        else {
            return DragAction::empty();
        };
        let action = if aim.is_some() {
            action(h.source.effect())
        } else {
            DragAction::empty()
        };
        h.hover = Some((drop.clone(), x, y, action));
        if let Some(aim) = aim.filter(|a| a.path.iter().any(|(site, _)| site.observes())) {
            let frame = self.frame.get();
            if h.preview
                .as_ref()
                .is_none_or(|(f, p)| *f != frame || *p != aim.path)
            {
                h.preview = Some((frame, aim.path.clone()));
                self.send(Event::Preview {
                    id: h.id,
                    frame,
                    target: aim.target,
                    path: aim.path,
                });
            }
        } else if h.preview.take().is_some() {
            self.send(Event::Exit(h.id));
        }
        action
    }

    // Scrolling and a listener's own writes can move or revoke a target
    // without another native motion event.
    fn watch(self: &Rc<Self>, root: &Widget, id: u64) {
        let ui = self.clone();
        root.add_tick_callback(move |root, _| {
            let hover = {
                let held = ui.held.borrow();
                let Some(h) = held.as_ref().filter(|h| h.id == id && h.pending.is_none()) else {
                    return glib::ControlFlow::Break;
                };
                h.hover.clone()
            };
            if let Some((drop, x, y, last)) = hover {
                let action = ui.status(root, &drop, x, y);
                // The source can keep its selected action while the
                // Wayland destination has withdrawn its offer.
                if action != last {
                    drop.status(action, action);
                }
            }
            glib::ControlFlow::Continue
        });
    }

    fn lift(self: &Rc<Self>, root: &gtk4::Overlay) {
        let controller = gtk4::DragSource::new();
        controller.set_actions(DragAction::COPY);
        controller.set_propagation_phase(gtk4::PropagationPhase::Capture);
        let keys = gtk4::EventControllerKey::new();
        keys.set_propagation_phase(gtk4::PropagationPhase::Capture);
        let source = controller.downgrade();
        let ui = self.clone();
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Escape {
                if let Some(source) = source.upgrade().filter(|source| source.drag().is_some()) {
                    // Withdraw an action already selected by X11 before ending the source.
                    if let Some((drop, ..)) =
                        ui.held.borrow().as_ref().and_then(|h| h.hover.as_ref())
                    {
                        drop.status(DragAction::empty(), DragAction::empty());
                    }
                    if let Some(drag) = source.drag() {
                        ui.settle(&drag);
                    }
                    source.drag_cancel();
                    return glib::Propagation::Stop;
                }
            }
            glib::Propagation::Proceed
        });
        if let Some(window) = root.root() {
            window.add_controller(keys);
        }
        let ready = Rc::new(RefCell::new(None));
        let ui = self.clone();
        let preparing = ready.clone();
        controller.connect_prepare(move |controller, x, y| {
            preparing.take();
            if ui.held.borrow().is_some() {
                return None;
            }
            let sites = ui.sites.borrow();
            let root = controller.widget()?;
            let (i, widget) = Self::hits(&sites, &root, x, y)
                .into_iter()
                .find(|(i, _)| sites[*i].site.source.is_some())?;
            let hit = &sites[i];
            let point = Point::new(x as f32, y as f32);
            let local = root.compute_point(&widget, &point)?;
            if !hit.enabled
                || !widget.is_sensitive()
                || !widget.can_target()
                || !widget.contains(local.x().into(), local.y().into())
            {
                return None;
            }
            let (source, lift) = hit.site.source.clone()?;
            let Some(public) = provider::prepare(source.public(), &ui.store) else {
                // GTK would ask again at each motion of this press.
                controller.set_state(gtk4::EventSequenceState::Denied);
                return None;
            };
            let icon = preview::capture(&root, &widget, point, lift, hit.palette);
            controller.set_actions(action(source.effect()));
            preparing.replace(Some((ui.frame.get(), hit.target, source, icon)));
            Some(public)
        });
        let ui = self.clone();
        controller.connect_drag_begin(move |controller, drag| {
            let Some((frame, target, source, icon)) = ready.take() else {
                controller.drag_cancel();
                return;
            };
            if let Some((paintable, x, y)) = icon {
                gtk4::DragIcon::set_from_paintable(drag, &paintable, x, y);
            }
            let id = ui.serial.get() + 1;
            ui.serial.set(id);
            ui.held.replace(Some(Held {
                pending: None,
                hover: None,
                preview: None,
                id,
                drag: drag.clone(),
                source: source.clone(),
                settled: false,
            }));
            let (answer, result) = oneshot::channel();
            if let Some(root) = controller.widget() {
                ui.watch(&root, id);
            }
            ui.send(Event::Begin {
                id,
                frame,
                target,
                source,
                answer,
            });
            let current = controller.downgrade();
            let drag = drag.clone();
            glib::spawn_future_local(async move {
                if !result.await.unwrap_or(false) {
                    if let Some(c) = current
                        .upgrade()
                        .filter(|c| c.drag().as_ref() == Some(&drag))
                    {
                        c.drag_cancel();
                    }
                }
            });
        });
        let ui = self.clone();
        controller.connect_drag_cancel(move |_, drag, _| {
            ui.settle(drag);
            false
        });
        let ui = self.clone();
        controller.connect_drag_end(move |_, drag, _| {
            ui.stop_spring(drag);
            if let Some(held) = ui.held.borrow_mut().take_if(|held| &held.drag == drag) {
                if let Some(open) = held.pending {
                    open.cancel();
                }
                let taken = !held.settled && drag.selected_action() == DragAction::COPY;
                ui.send(Event::End(held.id, taken));
            }
        });
        // GTK 4.14 writes to the source 100 ms after a press, also when the source is gone. Keep
        // it for longer, and let a late GTK timer run before this one.
        controller.connect_begin(|source, _| {
            let source = source.clone();
            let end = std::time::Duration::from_millis(200);
            glib::timeout_add_local_full(end, glib::Priority::LOW, move || {
                let _held = &source;
                glib::ControlFlow::Break
            });
        });
        root.add_controller(controller);
    }

    fn destination(self: &Rc<Self>, root: &gtk4::Overlay) {
        let target = gtk4::DropTargetAsync::new(None, DragAction::COPY | DragAction::MOVE);
        let ui = self.clone();
        target.connect_accept(move |_, drop| ui.owns(drop) || outside::offers_files(drop));
        let ui = self.clone();
        let status = move |controller: &gtk4::DropTargetAsync, drop: &gdk::Drop, x, y| {
            controller
                .widget()
                .map_or(DragAction::empty(), |w| match ui.owns(drop) {
                    true => ui.status(&w, drop, x, y),
                    false => ui.files_status(&w, drop, x, y),
                })
        };
        let enter = status.clone();
        target.connect_drag_enter(move |controller, drop, x, y| {
            // On X11 GDK enters at the origin, before it knows where the pointer is.
            let unknown = (x, y) == (0., 0.);
            let at = unknown.then(|| pointer(controller, drop)).flatten();
            let (x, y) = at.unwrap_or((x, y));
            enter(controller, drop, x, y)
        });
        target.connect_drag_motion(status);
        let ui = self.clone();
        target.connect_drag_leave(move |_, drop| {
            ui.leave_files(Some(drop));
            if let Some(h) = ui
                .held
                .borrow_mut()
                .as_mut()
                .filter(|h| drop.drag().as_ref() == Some(&h.drag))
            {
                h.hover = None;
                if h.preview.take().is_some() {
                    ui.send(Event::Exit(h.id));
                }
            }
        });
        let ui = self.clone();
        target.connect_drop(move |controller, drop, x, y| {
            ui.spring.borrow_mut().leave(drop);
            if let Some(drag) = drop.drag() {
                ui.settle(&drag);
            }
            if !ui.owns(drop) {
                if let Some(root) = controller.widget() {
                    ui.drop_files(&root, drop, x, y);
                }
                return true;
            }
            let Some(Aim {
                target,
                receiver,
                point,
                ..
            }) = controller
                .widget()
                .and_then(|w| ui.aim_local(&w, drop, x, y))
            else {
                // A stationary receiver can withdraw after X11 has already
                // selected an action. Finish our own outstanding drop as refused.
                drop.finish(DragAction::empty());
                return true;
            };
            let (answer, result) = oneshot::channel();
            let open = Arc::new(Permission::default());
            let (id, performed);
            {
                let mut current = ui.held.borrow_mut();
                let Some(held) = current.as_mut().filter(|h| h.pending.is_none()) else {
                    return false;
                };
                id = held.id;
                held.pending = Some(open.clone());
                performed = action(held.source.effect());
            }
            ui.send(Event::Release {
                id,
                frame: ui.frame.get(),
                target,
                receiver,
                point,
                open: open.clone(),
                answer,
            });
            let drop = drop.clone();
            glib::spawn_future_local(async move {
                let limit = glib::timeout_future(
                    open.deadline
                        .saturating_duration_since(std::time::Instant::now()),
                );
                let accepted = match select(result, limit).await {
                    Either::Left((verdict, _)) => verdict.unwrap_or(false),
                    Either::Right(((), pending)) => {
                        !open.cancel() && pending.await.unwrap_or(false)
                    }
                };
                drop.finish(if accepted {
                    performed
                } else {
                    DragAction::empty()
                });
            });
            true
        });
        root.add_controller(target);
    }
}

/// Where the pointer is in the widget now.
fn pointer(controller: &gtk4::DropTargetAsync, drop: &gdk::Drop) -> Option<(f64, f64)> {
    let widget = controller.widget()?;
    let window = widget.native()?;
    let (x, y, _) = drop.surface().device_position(&drop.device())?;
    let (dx, dy) = window.surface_transform();
    let point = gtk4::graphene::Point::new((x - dx) as f32, (y - dy) as f32);
    let at = window.compute_point(&widget, &point)?;
    Some((at.x().into(), at.y().into()))
}

impl Controller {
    pub fn new(root: &gtk4::Overlay, tx: Sender<Action>, store: Store) -> Self {
        let ui = Rc::new(Display {
            store,
            frame: Cell::new(0),
            serial: Cell::new(0),
            sites: RefCell::default(),
            held: RefCell::default(),
            outside: RefCell::default(),
            tx,
            spring: RefCell::default(),
        });
        ui.observe(root);
        ui.lift(root);
        ui.destination(root);
        Self(ui)
    }
    pub fn dragging(&self) -> bool {
        self.0.held.borrow().is_some()
    }

    pub fn reset(&self, frame: u64) {
        self.0.frame.set(frame);
        self.0.sites.borrow_mut().clear();
    }
    pub fn mount(&self, widget: &Widget, c: &Control) {
        let source = c.transfer.as_ref().and_then(|site| site.source.as_ref());
        match source {
            Some(_) => widget.add_css_class(native::yields::LIFTS),
            None => widget.remove_css_class(native::yields::LIFTS),
        }
        if let Some(site) = c.transfer.as_deref() {
            self.0.sites.borrow_mut().push(Hit {
                target: c.target,
                widget: widget.downgrade(),
                site: site.clone(),
                palette: c.palette,
                enabled: c.enabled && !c.hidden,
            });
        }
    }
}

pub(super) struct Permission {
    state: AtomicU8,
    deadline: std::time::Instant,
}

impl Default for Permission {
    fn default() -> Self {
        Self {
            state: AtomicU8::new(Self::PENDING),
            deadline: std::time::Instant::now() + std::time::Duration::from_secs(3),
        }
    }
}

impl Permission {
    const PENDING: u8 = 0;
    const CLAIMED: u8 = 1;
    const CANCELLED: u8 = 2;

    fn claim(&self) -> bool {
        // A busy GTK loop can deliver its timeout after the worker resumes.
        if std::time::Instant::now() >= self.deadline {
            self.cancel();
            return false;
        }
        self.state
            .compare_exchange(
                Self::PENDING,
                Self::CLAIMED,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
    }

    // Once the worker owns the release, only its result may finish the drop.
    fn cancel(&self) -> bool {
        self.state.compare_exchange(
            Self::PENDING,
            Self::CANCELLED,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) != Err(Self::CLAIMED)
    }
}

#[cfg(test)]
#[path = "drag_tests.rs"]
mod tests;
