//! The displayed row owns feedback. The app receives recognized holds and releases.
use super::*;
use exact_motion::{
    gesture::{
        GestureCommitKind as Commit, GestureProgramEvent as Event, GestureRuntime, KneePress,
        PointerPhase as Phase, PointerSample,
    },
    Engine,
};
use gtk4::{EventSequenceState, GestureDrag};

// A claimed sequence stays with the sheet. Only the part of the gesture
// that the inner adjustment can consume is removed from the sheet's input.
struct Handoff {
    axis: gtk4::Adjustment,
    min: f64,
    last: f64,
    origin: f64,
    offset: f64,
}

impl Handoff {
    fn pick(widget: &Widget, x: f64, y: f64, min: f64, down: f64) -> Option<Self> {
        let mut hit = widget.pick(x, y, gtk4::PickFlags::DEFAULT)?;
        while hit != *widget {
            if let Some(window) = hit.downcast_ref::<gtk4::ScrolledWindow>() {
                let axis = window.vadjustment();
                let origin = axis.value();
                return Some(Self {
                    axis,
                    min,
                    last: down,
                    origin,
                    offset: origin,
                });
            }
            hit = hit.parent()?;
        }
        None
    }

    fn split(&mut self, point: &mut PointerSample, position: f64) {
        let travel = self.last - point.y;
        self.last = point.y;
        let scroll = if travel > 0. {
            (travel - (position - self.min).max(0.)).max(0.)
        } else {
            travel
        };
        let maximum = (self.axis.upper() - self.axis.page_size()).max(self.axis.lower());
        self.offset = (self.offset + scroll).clamp(self.axis.lower(), maximum);
        point.y += self.offset - self.origin;
    }
}

/// Where the app puts an element with a gesture, and where a contact holds it until it ends.
pub(super) struct Rest {
    origin: Cell<Origin>,
    held: Cell<Option<Held>>,
    kind: api::Gesture,
    returning: RefCell<Option<Return>>,
    clock: Cell<Option<gtk4::TickCallbackId>>,
}

/// A released swipe on its way back. Its engine owns both coordinates.
struct Return {
    key: u64,
    released: f64,
    engine: Engine,
    runtime: GestureRuntime,
}

impl Return {
    /// Where the element is this many seconds after the release, until it rests.
    fn at(&mut self, elapsed: f64, mut held: Held) -> Option<Held> {
        let translate = exact_motion::Property::Translate;
        self.engine.advance(self.released + elapsed).ok()?;
        if !self.engine.is_active(self.key, translate) {
            return None;
        }
        let at = self.engine.value(self.key, translate)?;
        held.offset = [at.x as f32, at.y as f32];
        held.swipe = self.runtime.swipe_percent(&self.engine, self.key, at.x);
        Some(held)
    }
}

/// Where a contact begins.
#[derive(Clone, Copy)]
pub(super) struct Origin {
    pub pose: photo::Pose,
    /// How many replies the app had when it drew the element.
    pub deliveries: u64,
}

#[derive(Clone, Copy)]
pub(super) struct Held {
    pub offset: [f32; 2],
    pub scale: f32,
    pub height: i32,
    pub swipe: Option<f64>,
}

impl Drop for Rest {
    fn drop(&mut self) {
        self.stop_return();
    }
}

impl Rest {
    pub fn new(origin: Origin, kind: api::Gesture) -> Self {
        Self {
            origin: Cell::new(origin),
            held: Cell::default(),
            kind,
            returning: RefCell::default(),
            clock: Cell::default(),
        }
    }

    pub fn origin(&self) -> Origin {
        self.origin.get()
    }

    /// Whether a contact goes on. A frame that only draws the element anew or moves it in the
    /// layout leaves it. A reply ends it, because the element can stand for something else now, and
    /// so does another translation or scale. A swipe keeps its initial width.
    pub fn keeps(&self, began: &Origin) -> bool {
        let now = self.origin.get();
        now.deliveries == began.deliveries
            && now.pose.rests_at(&began.pose)
            && (self.kind == api::Gesture::Swipe || now.pose.width() == began.pose.width())
            && (self.kind != api::Gesture::Height
                || now.pose.held().height == began.pose.held().height)
    }

    /// Take the place that a frame gives the element.
    pub fn settle(&self, origin: Origin) {
        let before = self.origin.replace(origin);
        if !self.keeps(&before) {
            self.stop_return();
            self.held.take();
        }
    }

    fn stop_return(&self) -> bool {
        if let Some(clock) = self.clock.take() {
            clock.remove();
        }
        let returned = self.returning.take().is_some();
        if returned {
            self.held.take();
        }
        returned
    }

    /// Let a released swipe return by frames. Without animations, or if it has nowhere to go,
    /// it rests at once and this is false.
    pub fn release(
        &self,
        key: u64,
        engine: Engine,
        runtime: GestureRuntime,
        animations: bool,
    ) -> bool {
        self.stop_return();
        let returns = animations
            && runtime.swipe_follows_y(key)
            && engine.is_active(key, exact_motion::Property::Translate);
        if returns {
            self.returning.replace(Some(Return {
                key,
                released: engine.now(),
                engine,
                runtime,
            }));
        } else {
            self.held.take();
        }
        returns
    }

    /// The place of a returning swipe this many seconds after its release. At the end, or when
    /// animations go off, that is where the element rests.
    pub fn frame(&self, elapsed: f64, animations: bool) -> Held {
        let home = self.origin().pose.held();
        let held = self
            .returning
            .borrow_mut()
            .as_mut()
            .filter(|_| animations)
            .and_then(|returning| returning.at(elapsed, home));
        if held.is_none() {
            self.returning.take();
        }
        self.held.set(held);
        held.unwrap_or(home)
    }

    pub fn returning(&self) -> bool {
        self.returning.borrow().is_some()
    }

    /// End a return for a new press. The element and what follows it take this place.
    pub fn interrupt(&self) -> Option<Held> {
        self.stop_return().then(|| self.origin().pose.held())
    }

    pub fn catch(
        &self,
        parent: &Fixed,
        widget: &Widget,
        target: Target,
        follow: Option<&motion::Dragged>,
    ) {
        let Some(home) = self.interrupt() else { return };
        self.show(parent, widget);
        if let Some(follow) = follow {
            follow(
                target,
                home.offset.map(f64::from),
                home.swipe.unwrap_or_default(),
            );
        }
    }

    pub fn hold(&self, held: Option<Held>) {
        self.held.set(held);
    }

    /// The translation that a contact gives the element now.
    pub fn held(&self) -> Option<Held> {
        self.held.get()
    }

    pub fn show(&self, parent: &Fixed, widget: &Widget) {
        let pose = self.origin.get().pose;
        let held = self.held.get().unwrap_or(pose.held());
        pose.at(held).apply(parent, widget);
        widget.set_height_request(held.height);
    }
}

struct Drag {
    /// The innermost widget under the press.
    hit: Widget,
    timer: Option<glib::SourceId>,
    claimed: bool,
    press: KneePress,
    handoff: Option<Handoff>,
    resizes: bool,
    position: Option<exact_motion::Value>,
    engine: Engine,
    runtime: GestureRuntime,
    start_ms: u32,
    origin: Origin,
    target: Target,
    follow: Option<motion::Dragged>,
}

pub(super) fn history(event: &gdk::Event, start: u32) -> impl Iterator<Item = PointerSample> {
    use glib::translate::IntoGlib;
    // A whole swipe can arrive in one display update. Preserve the points
    // before the latest one so the recognizer sees travel past its slop.
    // GTK exposes coalesced coordinates on mouse motion, never touch updates.
    (event.event_type() == gdk::EventType::MotionNotify)
        .then(|| event.history())
        .into_iter()
        .flatten()
        .filter_map(move |coord| {
            if coord.time() == gdk::CURRENT_TIME
                || !coord
                    .flags()
                    .contains(gdk::AxisFlags::X | gdk::AxisFlags::Y)
            {
                return None;
            }
            let x = coord.axes()[gdk::AxisUse::X.into_glib() as usize];
            let y = coord.axes()[gdk::AxisUse::Y.into_glib() as usize];
            let t = f64::from(coord.time().wrapping_sub(start)) / 1000.;
            Some(PointerSample::new(1, Phase::Move, x, y, t))
        })
}

pub(super) fn sample(event: &gdk::Event, phase: Phase, start_ms: u32) -> Option<PointerSample> {
    // The widget moves under the contact. Measure in the stable surface space.
    let (x, y) = event.position()?;
    Some(PointerSample::new(
        1,
        phase,
        x,
        y,
        f64::from(event.time().wrapping_sub(start_ms)) / 1000.,
    ))
}

impl Drop for Drag {
    fn drop(&mut self) {
        if let Some(timer) = self.timer.take() {
            timer.remove();
        }
    }
}

impl Drag {
    fn restore(&self, rest: &Rest, parent: &Fixed, widget: &Widget) {
        rest.hold(None);
        rest.show(parent, widget);
        self.follow(self.origin.pose.held());
    }

    fn finish(&mut self, rest: &Rc<Rest>, parent: &Fixed, widget: &Widget) {
        let target = self.target;
        // The hit widget and the timer belong to the contact, so the frame callback keeps
        // neither.
        let engine = std::mem::take(&mut self.engine);
        let runtime = std::mem::take(&mut self.runtime);
        let animations = widget.settings().is_gtk_enable_animations();
        if !rest.release(u64::from(target.node), engine, runtime, animations) {
            self.restore(rest, parent, widget);
            return;
        }
        let follow = self.follow.take();
        let start = std::time::Instant::now();
        let shown = Rc::downgrade(rest);
        let clock = widget.add_tick_callback(move |widget, _| {
            let Some(shown) = shown.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let parent = widget.parent().and_downcast::<Fixed>();
            let animations = parent.is_some() && widget.settings().is_gtk_enable_animations();
            let held = shown.frame(start.elapsed().as_secs_f64(), animations);
            if let Some(parent) = parent {
                shown.show(&parent, widget);
                if let Some(follow) = &follow {
                    follow(
                        target,
                        held.offset.map(f64::from),
                        held.swipe.unwrap_or_default(),
                    );
                }
            }
            if shown.returning() {
                return glib::ControlFlow::Continue;
            }
            shown.clock.take();
            glib::ControlFlow::Break
        });
        rest.clock.set(Some(clock));
    }

    /// Take the animations that name this drag where it is.
    fn follow(&self, held: Held) {
        if let Some(follow) = self.follow.as_ref().filter(|_| !self.resizes) {
            follow(
                self.target,
                held.offset.map(f64::from),
                held.swipe.unwrap_or_default(),
            );
        }
    }

    /// Where the drag has the element.
    fn held(&self) -> Held {
        let mut held = self.origin.pose.held();
        match self.position {
            Some(at) if self.resizes => held.height = at.x.round() as i32,
            Some(at) => held.offset = [at.x as f32, at.y as f32],
            None => {}
        }
        held.swipe = self.runtime.swipe_percent(
            &self.engine,
            u64::from(self.target.node),
            held.offset[0].into(),
        );
        held
    }

    /// Whether the contact is the gesture's from now on, which ends the press of a button.
    fn claims(&mut self) -> bool {
        let taken = self.press == KneePress::Taken;
        taken && !std::mem::replace(&mut self.claimed, taken)
    }

    fn motion(&mut self, event: &gdk::Event) -> Option<(bool, bool)> {
        let start = self.start_ms;
        let history = history(event, start);
        let mut lift = false;
        for mut point in history.chain(sample(event, Phase::Move, start)) {
            if let Some(transfer) = &mut self.handoff {
                if let Some(value) = self.position {
                    transfer.split(&mut point, value.y);
                } else {
                    transfer.last = point.y;
                }
            }
            point.time_s = point.time_s.max(self.runtime.arena().now());
            let changes = self.runtime.step(point, &mut self.engine).ok()?;
            self.press.step(&changes, &self.runtime);
            for change in changes {
                match change {
                    Event::Commit(c) if c.kind == Commit::LongPress => lift = true,
                    Event::Present { value, .. } => self.position = Some(value),
                    _ => {}
                }
            }
        }
        Some((self.claims(), lift))
    }
}

/// The innermost widget of a window under an event.
pub(super) fn hit(widget: &Widget, event: &gdk::Event) -> Option<Widget> {
    pick(widget, event, gtk4::PickFlags::DEFAULT)
}

pub(super) fn pick(widget: &Widget, event: &gdk::Event, flags: gtk4::PickFlags) -> Option<Widget> {
    // Pick where GTK routed the event. Converting to the scaled child's
    // coordinates first can round a point on its edge outside the child.
    let native = widget.native()?;
    let (dx, dy) = native.surface_transform();
    let (x, y) = event.position()?;
    native.pick(x - dx, y - dy, flags)
}

/// Whether a widget is a control that keeps its own press.
pub(super) fn is_control(widget: &Widget) -> bool {
    widget.is::<gtk4::Editable>()
        || widget.is::<gtk4::TextView>()
        || widget.is::<gtk4::Range>()
        || widget.is::<gtk4::DropDown>()
        || widget.is::<gtk4::CheckButton>()
        || widget.is::<gtk4::Switch>()
}

pub(super) fn gesture_target(widget: &Widget, event: &gdk::Event) -> Option<Widget> {
    let hit = hit(widget, event)?;
    let mut child = hit.clone();
    while child != *widget {
        if is_control(&child) {
            return None;
        }
        child = child.parent()?;
    }
    Some(hit)
}

pub(super) fn button_around(widget: &Widget) -> Option<Button> {
    widget.ancestor(Button::static_type()).and_downcast()
}

/// Gives the contact to the gesture, which cancels the press of a button. GTK shows everything
/// under a held pointer as pressed until the release, so that look ends here.
pub(super) fn claim(gesture: &impl IsA<gtk4::Gesture>, hit: &Widget) -> bool {
    let claimed = gesture.set_state(EventSequenceState::Claimed);
    let mut shown = claimed.then(|| hit.clone());
    while let Some(widget) = shown {
        widget.unset_state_flags(gtk4::StateFlags::ACTIVE);
        shown = widget.parent();
    }
    claimed
}

fn row(gesture: &GestureDrag) -> Option<(Fixed, Widget)> {
    let widget = gesture.widget()?;
    Some((widget.parent()?.downcast().ok()?, widget))
}

/// The recognizers of an element. A swipe here returns on release, so `commit` moves nothing.
pub(super) fn register(key: u64, spec: &str) -> Option<GestureRuntime> {
    let mut runtime = GestureRuntime::new();
    runtime.register_dsl(key, spec).ok()?;
    runtime.return_swipes(key);
    Some(runtime)
}

/// Names the gesture of an element that a held finger is for.
pub(super) const HOLDS: &str = "exact-holds";

pub(super) type Attach =
    fn(&Control, &Widget, Sender<Action>, u64, Option<motion::Dragged>) -> Result<Rc<Rest>, String>;

pub(super) fn attach(
    c: &Control,
    widget: &Widget,
    tx: Sender<Action>,
    deliveries: u64,
    follow: Option<motion::Dragged>,
) -> Result<Rc<Rest>, String> {
    let pose = photo::Pose::from_control(c)?;
    let (kind, spec) = c
        .meta
        .dataset
        .as_deref()
        .and_then(api::gesture_spec)
        .ok_or("unsupported mounted gesture")?;
    let rest = Rc::new(Rest::new(Origin { pose, deliveries }, kind));
    if c.kind != Kind::Box || !c.group {
        return Err("Linux gesture needs a container".into());
    }
    let target = c.target;
    // A button's contents take no pointer unless one of them has a gesture. The gesture then
    // comes before the button's click, which would otherwise keep each release to itself.
    // GTK ends the press when the gesture claims the contact.
    widget.connect_map(|widget| {
        let Some(button) = button_around(widget) else {
            return;
        };
        if let (Some(content), Some(click)) = (button.child(), native::aim::click(&button)) {
            content.set_can_target(true);
            click.set_propagation_phase(gtk4::PropagationPhase::Bubble);
        }
    });
    if kind == api::Gesture::Photo {
        photo::attach(widget, spec, target, tx, rest.clone(), follow);
        return Ok(rest);
    }
    let key = u64::from(target.node);
    let gesture = GestureDrag::new();
    if spec.contains("long-press") {
        gesture.set_name(Some(HOLDS));
    }
    gesture.set_propagation_phase(gtk4::PropagationPhase::Capture);
    let active = Rc::new(RefCell::new(None::<Drag>));
    let begin = active.clone();
    let shown = rest.clone();
    let lift_tx = tx.clone();
    gesture.connect_drag_begin(move |g, x, y| {
        let Some((parent, widget)) = row(g) else {
            return;
        };
        let Some(event) = g.current_event() else {
            return;
        };
        let Some(hit) = gesture_target(&widget, &event) else {
            g.set_state(EventSequenceState::Denied);
            return;
        };
        let Some(down) = sample(&event, Phase::Down, event.time()) else {
            return;
        };
        let Some(mut runtime) = register(key, &spec) else {
            g.set_state(EventSequenceState::Denied);
            return;
        };
        let mut engine = Engine::new();
        shown.catch(&parent, &widget, target, follow.as_ref());
        let origin = shown.origin();
        runtime.measure(key, origin.pose.width());
        let resizes = kind == api::Gesture::Height;
        let (property, value) = if resizes {
            (
                exact_motion::Property::Height,
                exact_motion::Value::scalar(f64::from(origin.pose.held().height)),
            )
        } else {
            let [dx, dy] = origin.pose.offset;
            (
                exact_motion::Property::Translate,
                exact_motion::Value::new(f64::from(dx), f64::from(dy)),
            )
        };
        let rest = exact_motion::Change {
            node: key,
            property,
            value,
            velocity: None,
        };
        if engine.observe(rest).is_err() || runtime.step_down(down, &[key], &mut engine).is_err() {
            g.set_state(EventSequenceState::Denied);
            return;
        }
        let handoff = runtime
            .handoff_detent_bounds(key)
            .and_then(|(min, _)| Handoff::pick(&widget, x, y, min, down.y));
        // A stationary finger produces no further GTK motion before the hold.
        let timer = runtime.next_deadline().map(|deadline| {
            let sequence = Rc::downgrade(&begin);
            let sender = lift_tx.clone();
            let gesture = g.downgrade();
            let display = shown.clone();
            let delay = std::time::Duration::from_millis((deadline * 1000.).ceil() as u64);
            glib::timeout_add_local_once(delay, move || {
                let Some(active) = sequence.upgrade() else {
                    return;
                };
                let mut held = active.borrow_mut();
                let Some(drag) = held.as_mut() else { return };
                drag.timer.take();
                let deliveries = drag.origin.deliveries;
                if drag.claimed || !display.keeps(&drag.origin) {
                    return;
                }
                let Ok(events) = drag.runtime.advance(deadline, &mut drag.engine) else {
                    return;
                };
                if !events
                    .iter()
                    .any(|e| matches!(e, Event::Commit(c) if c.kind == Commit::LongPress))
                {
                    return;
                }
                drag.claimed = true;
                let hit = drag.hit.clone();
                drop(held);
                if let Some(g) = gesture.upgrade() {
                    if claim(&g, &hit) {
                        let lift = Action::Gesture(target, deliveries, Commit::LongPress);
                        let _ = sender.send(lift);
                    } else {
                        active.borrow_mut().take();
                    }
                }
            })
        });
        *begin.borrow_mut() = Some(Drag {
            hit,
            timer,
            claimed: false,
            press: KneePress::default(),
            handoff,
            resizes,
            position: None,
            runtime,
            engine,
            start_ms: event.time(),
            origin,
            target,
            follow: follow.clone(),
        });
    });
    let moving = active.clone();
    let shown = rest.clone();
    let motion_tx = tx.clone();
    gesture.connect_drag_update(move |g, _, _| {
        let Some((parent, widget)) = row(g) else {
            return;
        };
        let Some(event) = g.current_event() else {
            return;
        };
        // Moving a row can produce a synthetic motion with no timestamp.
        // Treating it as a clock wrap would put it after the real release.
        if event.time() == gdk::CURRENT_TIME {
            return;
        }
        let mut held = moving.borrow_mut();
        let Some(drag) = held.as_mut() else { return };
        if !shown.keeps(&drag.origin) {
            held.take();
            return;
        }
        let Some((claims, lift)) = drag.motion(&event) else {
            drag.restore(&shown, &parent, &widget);
            held.take();
            return;
        };
        let hit = drag.hit.clone();
        let deliveries = drag.origin.deliveries;
        let place = drag.held();
        drag.follow(place);
        let scroll = drag.handoff.as_ref().map(|h| (h.axis.clone(), h.offset));
        drop(held);
        if claims && !claim(g, &hit) {
            moving.borrow_mut().take();
            return;
        }
        if lift {
            let _ = motion_tx.send(Action::Gesture(target, deliveries, Commit::LongPress));
        }
        shown.hold(Some(place));
        shown.show(&parent, &widget);
        if let Some((axis, offset)) = scroll {
            axis.set_value(offset);
        }
    });
    let cancelled = active.clone();
    let shown = rest.clone();
    gesture.connect_cancel(move |g, _| {
        let Some(mut drag) = cancelled.borrow_mut().take() else {
            return;
        };
        drag.runtime.cancel_node(key, &mut drag.engine);
        if shown.keeps(&drag.origin) {
            if let Some((parent, widget)) = row(g) {
                drag.finish(&shown, &parent, &widget);
            }
        }
    });
    let shown = rest.clone();
    gesture.connect_drag_end(move |g, _, _| {
        let Some(mut drag) = active.borrow_mut().take() else {
            return;
        };
        if !shown.keeps(&drag.origin) {
            return;
        }
        let Some((parent, widget)) = row(g) else {
            return;
        };
        let events = g
            .current_event()
            .and_then(|event| {
                if !matches!(
                    event.event_type(),
                    gdk::EventType::ButtonRelease | gdk::EventType::TouchEnd
                ) {
                    return None;
                }
                let mut up = sample(&event, Phase::Up, drag.start_ms)?;
                up.time_s = up.time_s.max(drag.runtime.arena().now());
                if let Some(transfer) = &drag.handoff {
                    up.y += transfer.offset - transfer.origin;
                }
                drag.runtime.step(up, &mut drag.engine).ok()
            })
            .unwrap_or_else(|| drag.runtime.cancel_node(key, &mut drag.engine));
        let waited = drag.press == KneePress::Waits;
        drag.press.step(&events, &drag.runtime);
        drag.finish(&shown, &parent, &widget);
        // The button hears this release next, unless its swipe claims it. A tap leaves it.
        if waited && drag.claims() {
            claim(g, &drag.hit);
        }
        for event in events {
            if let Event::Commit(commit) = event {
                let _ = tx.send(Action::Gesture(target, drag.origin.deliveries, commit.kind));
            }
        }
    });
    widget.add_controller(gesture);
    Ok(rest)
}
