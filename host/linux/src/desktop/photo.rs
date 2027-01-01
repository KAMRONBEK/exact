//! A photo keeps the runtime between taps. Each touch sequence has its own contact.
use super::*;
use exact_motion::{
    gesture::{
        GestureCommitKind::{PanRelease, Pinch},
        GestureProgramEvent as Event, GestureRuntime, PointerPhase as Phase, PointerSample,
    },
    Change, Engine, Property as Slot, Value,
};
use glib::Propagation::{self, Proceed, Stop};
use gtk4::{graphene::Point, gsk::Transform, EventControllerLegacy};

#[derive(Clone, Copy)]
pub(super) struct Pose {
    rect: crate::Rect,
    pub offset: [f32; 2],
    scale: f32,
}

impl Pose {
    pub fn from_control(c: &Control) -> Result<Self, String> {
        let scale = c.meta.scale.unwrap_or(1.);
        if scale <= 0. || !scale.is_finite() {
            return Err("Linux gestures need a positive scale".into());
        }
        Ok(Self {
            rect: c.rect,
            offset: c
                .meta
                .translation
                .ok_or("Linux gestures need pixel translations")?,
            scale,
        })
    }

    /// Whether an element with this pose rests where one with the other does.
    /// Its box can have moved or grown.
    pub fn rests_at(&self, other: &Self) -> bool {
        let read = |p: &Self| (p.offset, p.scale);
        read(self) == read(other)
    }

    pub fn held(&self) -> gesture::Held {
        gesture::Held {
            offset: self.offset,
            scale: self.scale,
            height: self.rect.h,
            swipe: None,
        }
    }

    pub fn at(self, held: gesture::Held) -> Self {
        Self {
            offset: held.offset,
            scale: held.scale,
            ..self
        }
    }

    /// The layout width, which a scale does not change.
    pub fn width(self) -> f64 {
        f64::from(self.rect.w)
    }

    fn center(self) -> Point {
        Point::new(
            self.rect.x as f32 + self.rect.w as f32 / 2.,
            self.rect.y as f32 + self.rect.h as f32 / 2.,
        )
    }

    pub fn apply(self, parent: &Fixed, widget: &Widget) {
        let [x, y] = self.offset;
        let center = self.center();
        let transform = Transform::new()
            .translate(&Point::new(center.x() + x, center.y() + y))
            .scale(self.scale, self.scale)
            .translate(&Point::new(
                -(self.rect.w as f32) / 2.,
                -(self.rect.h as f32) / 2.,
            ));
        parent.set_child_transform(widget, Some(&transform));
    }
}

/// A place on the surface of a widget, in the widget.
pub(super) fn widget_point(widget: &Widget, x: f64, y: f64) -> Option<[f64; 2]> {
    let window = widget.native()?;
    let (dx, dy) = window.surface_transform();
    let point = Point::new((x - dx) as f32, (y - dy) as f32);
    let local = window.compute_point(widget, &point)?;
    Some([local.x().into(), local.y().into()])
}

struct Photo {
    origin: gesture::Origin,
    /// The element has changed since. The contact only follows the press of a button to its end.
    stale: bool,
    start: u32,
    center: [f64; 2],
    runtime: GestureRuntime,
    engine: Engine,
    contacts: HashMap<Option<gdk::EventSequence>, u32>,
    click: Option<gtk4::GestureClick>,
    committed: bool,
    next: u32,
    pose: Pose,
}

impl Drop for Photo {
    fn drop(&mut self) {
        self.cancel_click();
    }
}

impl Photo {
    // Unlike a GTK gesture, this controller must cancel the press itself.
    fn cancel_click(&mut self) {
        if let Some(click) = self.click.take() {
            click.reset();
        }
    }

    fn new(
        origin: gesture::Origin,
        start: u32,
        parent: &Fixed,
        key: u64,
        spec: &str,
    ) -> Option<Self> {
        let pose = origin.pose;
        let window = parent.native()?.downcast::<Window>().ok()?;
        let (dx, dy) = window.surface_transform();
        let center = parent.compute_point(&window, &pose.center())?;
        let center = [f64::from(center.x()) + dx, f64::from(center.y()) + dy];
        let mut runtime = GestureRuntime::new();
        runtime.register_dsl(key, spec).ok()?;
        let mut engine = Engine::new();
        let [x, y] = pose.offset;
        for (property, value) in [
            (Slot::Translate, Value::new(f64::from(x), f64::from(y))),
            (Slot::Scale, Value::scalar(f64::from(pose.scale))),
        ] {
            engine
                .observe(Change {
                    node: key,
                    property,
                    value,
                    velocity: None,
                })
                .ok()?;
        }
        Some(Self {
            origin,
            stale: false,
            start,
            center,
            runtime,
            engine,
            contacts: HashMap::new(),
            click: None,
            committed: false,
            next: 0,
            pose,
        })
    }

    fn step(
        &mut self,
        mut point: PointerSample,
        widget: &Widget,
        target: Target,
        tx: &Sender<Action>,
    ) -> Option<()> {
        let key = u64::from(target.node);
        let (x, y) = (point.x, point.y);
        point.x -= self.center[0];
        point.y -= self.center[1];
        point.time_s = point.time_s.max(self.runtime.arena().now());
        let events = if point.phase == Phase::Down {
            if self.runtime.arena().active_contact_count() > 0 {
                self.cancel_click();
            }
            self.runtime.step_down(point, &[key], &mut self.engine)
        } else {
            // The contact origin stays fixed for slop. The widget may scroll between taps.
            self.runtime
                .step_at(point, &|_| widget_point(widget, x, y), &mut self.engine)
        }
        .ok()?;
        for event in events {
            match event {
                Event::Present {
                    property: Slot::Translate,
                    value,
                    ..
                } => self.pose.offset = [value.x as f32, value.y as f32],
                Event::Present {
                    property: Slot::Scale,
                    value,
                    ..
                } => self.pose.scale = value.x as f32,
                Event::Lifecycle {
                    kind: exact_motion::gesture::GestureEventKind::Began,
                    ..
                } => self.cancel_click(),
                // No Linux app hears a pinch, and `photo-transform` reports the scale.
                Event::Commit(c) if matches!(c.kind, Pinch(_)) => {}
                Event::Commit(c) if !self.stale => {
                    // A pan alone leaves the element where the app puts it.
                    self.committed |= !matches!(c.kind, PanRelease { .. });
                    let _ = tx.send(Action::Gesture(target, self.origin.deliveries, c.kind));
                }
                _ => {}
            }
        }
        Some(())
    }

    fn feed(
        &mut self,
        event: &gdk::Event,
        widget: &Widget,
        sequence: Option<gdk::EventSequence>,
        phase: Phase,
        target: Target,
        tx: &Sender<Action>,
    ) -> Option<Propagation> {
        if phase == Phase::Cancel {
            return None;
        }
        if phase == Phase::Down {
            if self.contacts.len() >= 2 || self.contacts.contains_key(&sequence) {
                return None;
            }
            self.next = self.next.checked_add(1)?;
            self.contacts.insert(sequence.clone(), self.next);
        }
        let id = *self.contacts.get(&sequence)?;
        let current = gesture::sample(event, phase, self.start)?;
        for mut point in gesture::history(event, self.start).chain([current]) {
            point.pointer_id = id;
            self.step(point, widget, target, tx)?;
        }
        let pressed = self.click.is_some();
        if phase == Phase::Up {
            self.contacts.remove(&sequence);
            self.click = None;
        }
        Some(if pressed { Proceed } else { Stop })
    }
}

pub(super) fn attach(
    widget: &Widget,
    spec: String,
    target: Target,
    tx: Sender<Action>,
    rest: Rc<gesture::Rest>,
    follow: Option<motion::Dragged>,
) {
    let controller = EventControllerLegacy::new();
    controller.set_propagation_phase(gtk4::PropagationPhase::Capture);
    let state = Rc::new(RefCell::new(None::<Photo>));
    let tracker = state.clone();
    let unmapped = rest.clone();
    controller.connect_event(move |controller, event| {
        use gdk::EventType::*;
        let primary = || {
            event
                .downcast_ref::<gdk::ButtonEvent>()
                .is_some_and(|e| e.button() == 1)
        };
        let (phase, sequence) = match event.event_type() {
            ButtonPress if primary() => (Phase::Down, None),
            ButtonRelease if primary() => (Phase::Up, None),
            MotionNotify => (Phase::Move, None),
            TouchBegin => (Phase::Down, Some(event.event_sequence())),
            TouchUpdate => (Phase::Move, Some(event.event_sequence())),
            TouchEnd => (Phase::Up, Some(event.event_sequence())),
            TouchCancel => (Phase::Cancel, Some(event.event_sequence())),
            GrabBroken => (Phase::Cancel, None),
            _ => return Proceed,
        };
        if phase == Phase::Move && event.time() == gdk::CURRENT_TIME {
            return Proceed;
        }
        let Some(widget) = controller.widget() else {
            return Proceed;
        };
        let Some(parent) = widget.parent().and_downcast::<Fixed>() else {
            return Proceed;
        };
        let show = |held: Option<Pose>| {
            rest.hold(held.map(|pose| pose.held()));
            rest.show(&parent, &widget);
            if let Some(follow) = &follow {
                let offset = held.unwrap_or(rest.origin().pose).offset;
                follow(target, offset.map(f64::from), 0.);
            }
        };
        let mut state = tracker.borrow_mut();
        if let Some(photo) = state.as_mut() {
            photo.stale = !rest.keeps(&photo.origin);
        }
        // Keep tracking a pending GTK click until the finger lifts or the gesture takes it.
        state.take_if(|s| s.stale && s.click.is_none());
        if phase == Phase::Down {
            let Some(hit) = gesture::gesture_target(&widget, event) else {
                return Proceed;
            };
            if state.is_none() {
                let key = u64::from(target.node);
                *state = Photo::new(rest.origin(), event.time(), &parent, key, &spec);
            }
            // Only the first contact can press a button. A pinch can start on another one.
            if let Some(photo) = state.as_mut().filter(|p| p.contacts.is_empty()) {
                photo.click = gesture::button_around(&hit).and_then(|b| native::aim::click(&b));
            }
        }
        let Some(photo) = state.as_mut() else {
            return Proceed;
        };
        let all = phase == Phase::Cancel && sequence.is_none();
        if phase != Phase::Down && !all && !photo.contacts.contains_key(&sequence) {
            return Proceed;
        }
        let Some(propagation) = photo.feed(event, &widget, sequence, phase, target, &tx) else {
            state.take();
            show(None);
            return Stop;
        };
        if photo.stale {
            return propagation;
        }
        show(Some(photo.pose).filter(|_| !photo.contacts.is_empty() || photo.committed));
        if photo.contacts.is_empty() {
            // What a gesture leaves on display waits for the next frame.
            rest.hold(None);
        }
        if photo.contacts.is_empty() && (photo.committed || photo.runtime.next_deadline().is_none())
        {
            state.take();
        }
        propagation
    });
    widget.connect_unmap(move |_| {
        state.borrow_mut().take();
        unmapped.hold(None);
    });
    widget.add_controller(controller);
}

#[cfg(test)]
#[path = "../../tests/desktop/photo.rs"]
mod tests;
