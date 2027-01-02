//! A pointer and a finger (LLP 1231 D11), aimed at the frame presented. The rules are the
//! cases exact2 holds its own presenter to (`host/painted/src/presenter/touch_tests.rs`),
//! which are the web's and Android's.

#[cfg(feature = "popover-actions")]
use super::popovers;
use super::{Calls, Host, Http};
use crate::keys::{Held, Keys};
#[cfg(any(feature = "pointer-events", feature = "shortcut-menu"))]
use crate::paint::Corner;
use crate::paint::Target;
#[cfg(any(
    feature = "context-popovers",
    all(feature = "pointer-events", not(feature = "shortcut-menu"))
))]
use exact_core_engine::PointerHandlers;
#[cfg(any(feature = "pointer-events", feature = "shortcut-menu"))]
use exact_engine_api::MenuRequest;
use exact_engine_api::{Engine, Event, MouseRelease, PointerType, Verdict};
use exact_scene::flag;
use std::time::{Duration, Instant};

#[derive(Default)]
pub(crate) struct Clicks {
    target: Option<(u32, u32)>,
    down: Option<(Instant, f32, f32)>,
    pub(crate) count: u32,
    /// Whether the press came from a finger.
    pub(crate) touch: bool,
}

impl Clicks {
    pub(crate) fn begin(&mut self, target: Option<(u32, u32)>, x: f32, y: f32, at: Instant) {
        let repeated = self.target == target
            && self.down.is_some_and(|(last, u, v)| {
                at.duration_since(last) < Duration::from_millis(400)
                    && (x - u).abs() < 5.
                    && (y - v).abs() < 5.
            });
        self.count = if repeated {
            self.count.saturating_add(1)
        } else {
            1
        };
        self.target = target;
        self.down = Some((at, x, y));
    }

    /// The kind of the pointer in the bits of `MouseRelease::modifiers`.
    pub(crate) fn pointer(&self) -> u8 {
        u8::from(self.touch) << 4
    }
}

impl Held {
    #[cfg(any(feature = "pointer-events", feature = "shortcut-menu"))]
    /// The bits of a pointer event, which have Scroll Lock in place of the pointer.
    pub(crate) fn pointer_bits(self) -> u8 {
        self.bits() | (self.locks & exact_core_plan::POINTER_SCROLL_LOCK)
    }

    /// Four held modifiers and the two lock keys of a press.
    pub(crate) fn bits(self) -> u8 {
        self.shift as u8
            | (self.control as u8) << 1
            | (self.alt as u8) << 2
            | (self.meta as u8) << 3
            | (self.locks & (exact_core_plan::CAPS_LOCK | exact_core_plan::NUM_LOCK))
    }

    pub(crate) fn release(
        self,
        client: [f32; 2],
        border: Option<[f32; 2]>,
        detail: u32,
    ) -> MouseRelease {
        MouseRelease {
            client,
            border,
            modifiers: self.bits(),
            detail,
        }
    }
}

#[cfg(feature = "slider")]
mod slider;
#[cfg(feature = "slider")]
pub(super) use slider::Slider;
#[cfg(feature = "slider")]
pub use slider::SliderValue;

/// How far a finger may drift from where it came down and still tap, in pixels: Android's
/// touch slop (`ViewConfiguration.getScaledTouchSlop`, 8 dp).
pub const TOUCH_SLOP: f32 = 8.0;

/// A finger on the display.
#[derive(Clone, Copy)]
pub(super) struct Contact {
    id: i32,
    down: (f32, f32),
    last: (f32, f32),
    /// The control under the finger as it came down.
    pub(super) target: Option<u32>,
    pub(super) canceled: bool,
    /// Once the finger has left the slop: the scroller it moves, and where it last was.
    pan: Option<(Option<u32>, f32)>,
}

impl<
        C: Calls,
        H: Http,
        const DATA: bool,
        const EDITS: bool,
        const ROUTES: bool,
        const SELECT: u32,
    > Host<C, H, DATA, EDITS, ROUTES, SELECT>
{
    /// Without pointer events, only an action that takes no record is admitted.
    #[cfg(not(any(feature = "pointer-events", feature = "shortcut-menu")))]
    pub fn context_menu(
        &mut self,
        at: Option<[(f32, f32); 2]>,
        _keys: Held,
        _pointer: PointerType,
    ) -> Result<(), String> {
        self.pointer_leave();
        let target = match at {
            Some([(x, y), _]) => self.hit(x, y),
            None => self.focus.filter(|&id| {
                let mut controls = self.presented.iter().flat_map(|frame| &frame.controls);
                controls.any(|c| c.node == id && !c.rect.intersect(c.clip).is_empty())
            }),
        };
        if let Some(node) = target.filter(|&n| !self.inert(n) && self.enabled(n)) {
            self.engine.terminal_context_menu(node)?;
            self.settle()?;
        }
        Ok(())
    }

    /// A secondary press never activates the control's primary action.
    /// `at` is the painted cell under the pointer and the point in it. A key has neither, and
    /// requires a visible part of the focused control.
    #[cfg(any(feature = "pointer-events", feature = "shortcut-menu"))]
    pub fn context_menu(
        &mut self,
        at: Option<[(f32, f32); 2]>,
        keys: Held,
        pointer: PointerType,
    ) -> Result<(), String> {
        self.pointer_leave();
        let shown = |id: &u32| {
            let mut controls = self.presented.iter().flat_map(|frame| &frame.controls);
            controls.find_map(|c| {
                let r = c.rect.intersect(c.clip);
                (c.node == *id && !r.is_empty()).then_some(r)
            })
        };
        let focus = self.focus.filter(|_| at.is_none());
        let focus = focus.and_then(|id| Some((id, shown(&id)?)));
        let middle = |r: crate::frame::Rect| {
            let half = |from: i32, size: i32| from as f32 + size as f32 / 2.;
            (half(r.x, r.w), half(r.y, r.h))
        };
        let (target, client, keys) = match at {
            Some([hit, at]) => (self.menu_hit(hit), Some(at), keys),
            // A browser reports no modifier for Shift+F10 either.
            None => {
                let locks = keys.locks;
                let client = focus.map(|(_, r)| middle(r));
                (
                    focus.map(|(id, _)| id),
                    client,
                    Held {
                        locks,
                        ..Held::NONE
                    },
                )
            }
        };
        let target = target.filter(|&n| !self.inert(n));
        #[cfg(feature = "context-popovers")]
        let menu = {
            let anchor = match (at, focus) {
                (Some([(x, y), _]), _) => [x.floor() as i32, y.floor() as i32, 0, 0],
                (None, Some((_, r))) => [r.x, r.y, r.w, r.h],
                (None, None) => [0; 4],
            };
            let owner = self.asked(target, at, |p| p.opens);
            owner.and_then(|n| self.context_binding(n, anchor))
        };
        #[cfg(all(feature = "pointer-events", not(feature = "shortcut-menu")))]
        let target = self.asked(target, at, |p| p.menu);
        #[cfg(feature = "shortcut-menu")]
        let (target, opener) = {
            self.shortcut = None;
            self.prevented = false;
            let near = |n| self.companion.context_owners(&self.snapshot, n);
            let (action, menu) = target.map_or((None, None), near);
            let owner = menu.and_then(|n| self.shortcut_owner(n));
            (action, owner.zip(target))
        };
        #[cfg(feature = "context-popovers")]
        {
            self.prevented = false;
        }
        if let Some((node, (x, y))) = target.zip(client) {
            let border = self.corner_of(node).map(|corner| corner.offset(x, y));
            let mut at = keys.release([x, y], border, 1);
            at.modifiers = keys.pointer_bits();
            let request = MenuRequest {
                at,
                pointer,
                // The system asks when the button comes up.
                buttons: 0,
                focus: focus.map(|(id, _)| id),
            };
            self.engine.terminal_menu_request(node, &request)?;
            self.settle()?;
        }
        #[cfg(feature = "shortcut-menu")]
        if let Some((owner, asked)) = opener.filter(|_| !self.prevented) {
            self.shortcut = self.read_shortcut(owner, asked).map(std::sync::Arc::new);
        }
        #[cfg(feature = "context-popovers")]
        if let Some(menu) = menu.filter(|_| !self.prevented) {
            self.open_context(&menu);
        }
        Ok(())
    }

    /// The closest element from `target` outward that passes `hears`, unless the click is on a
    /// field inside it, which keeps its own menu.
    #[cfg(any(
        feature = "context-popovers",
        all(feature = "pointer-events", not(feature = "shortcut-menu"))
    ))]
    fn asked(
        &self,
        target: Option<u32>,
        at: Option<[(f32, f32); 2]>,
        hears: fn(PointerHandlers) -> bool,
    ) -> Option<u32> {
        let mut around = std::iter::successors(target, |&n| self.snapshot.parent(n));
        let found =
            around.find(|&n| self.enabled(n) && !self.inert(n) && hears(self.handlers(n)))?;
        let on = match at {
            Some([(x, y), _]) => self.hit(x, y),
            None => self.focus,
        };
        let field = on.is_some_and(|f| self.editable(f) && self.inside(f, found));
        (!field).then_some(found)
    }

    /// What a secondary press at a point is on.
    #[cfg(any(feature = "pointer-events", feature = "shortcut-menu"))]
    fn menu_hit(&self, (x, y): (f32, f32)) -> Option<u32> {
        #[cfg(all(feature = "pointer-events", not(feature = "shortcut-menu")))]
        return {
            let on = self.pointer_target(x, y, PointerHandlers::asks);
            let on = on.map(|(node, _)| node);
            // A panel can stand outside the box of the element that it is in.
            let control = self.hit(x, y);
            let control = control.filter(|&c| on.is_none_or(|n| self.inside(c, n)));
            control.or(on)
        };
        #[cfg(feature = "shortcut-menu")]
        self.hit(x, y)
    }

    /// The corner of an element in the frame presented.
    #[cfg(any(feature = "pointer-events", feature = "shortcut-menu"))]
    fn corner_of(&self, node: u32) -> Option<Corner> {
        let frame = self.presented()?;
        #[cfg(feature = "pointer-events")]
        if let Some((at, (c, _))) =
            (frame.pointers.iter().enumerate()).find(|(_, (c, _))| c.node == node)
        {
            return Some(frame.corner(Target::Pointer(at), c.rect));
        }
        let mut controls = frame.controls.iter().enumerate();
        let (at, c) = controls.find(|(_, c)| c.node == node)?;
        Some(frame.corner(Target::Control(at), c.rect))
    }

    /// Press `node` as the frame shows it.
    pub fn press(&mut self, node: u32) -> Result<(), String> {
        if let Some(clicks) = &mut self.clicks {
            clicks.target = None;
        }
        self.press_with(node, Event::Press { node })
    }

    fn post_press(&mut self, event: Event) -> Result<(), String> {
        let posted = self.engine.post(event);
        if posted != Verdict::Queued {
            return Err(format!("press refused: {posted:?}"));
        }
        self.settle_from(true)
    }

    pub(crate) fn press_with(&mut self, node: u32, event: Event) -> Result<(), String> {
        if !self.enabled(node) || self.inert(node) {
            return Ok(());
        }
        self.press_command(node, event)
    }

    /// A press already checked against the page or the system menu's live rows.
    pub(super) fn press_command(&mut self, node: u32, event: Event) -> Result<(), String> {
        #[cfg(feature = "popover-actions")]
        let (presser, serial) = (self.mount(node), self.menus.serial);
        self.press_target(node, event)?;
        #[cfg(feature = "popover-actions")]
        popovers::note_presser(&mut self.menus, presser, serial);
        #[cfg(feature = "popover-commands")]
        self.settle_popovers()?;
        Ok(())
    }

    fn press_target(&mut self, node: u32, event: Event) -> Result<(), String> {
        let meta = self.companion.nodes.get(&node);
        #[cfg(feature = "toggles")]
        if matches!(
            self.kind(node),
            Some(exact_scene::Kind::Select | exact_scene::Kind::File | exact_scene::Kind::Color)
        ) {
            self.opened = Some(node);
            return Ok(());
        }
        if meta.is_some_and(|m| m.popover.is_some()) {
            let Some(mut binding) = self.menu_binding(node) else {
                return Ok(());
            };
            if meta.is_some_and(|m| m.has_press) || self.engine.bubbles_presses() {
                self.prevented = false;
                self.post_press(event)?;
                // The action can rename the button. It can also replace the button or the menu.
                let next = self.menu_binding(node).filter(|n| n.same_menu(&binding));
                let Some(next) = next.filter(|_| !self.prevented) else {
                    return Ok(());
                };
                binding = next;
            }
            self.activate_menu(binding);
            return Ok(());
        }
        self.run(node, event)
    }

    /// What a press on `node` does, apart from opening a menu.
    pub(super) fn run(&mut self, node: u32, event: Event) -> Result<(), String> {
        let control =
            matches!(&event, Event::MousePress { release, .. } if release.modifiers & 2 != 0);
        let meta = self.companion.nodes.get(&node);
        if meta.is_some_and(|m| !m.has_press && m.href.is_some()) {
            if self.engine.bubbles_presses() {
                self.prevented = false;
                self.post_press(event)?;
                if self.prevented || !self.enabled(node) || self.inert(node) {
                    return Ok(());
                }
            }
            return self.follow_link(node, control);
        }
        let command = meta.and_then(|m| m.dialog_command.clone());
        self.prevented = false;
        if command.is_none() || meta.is_some_and(|m| m.has_press) || self.engine.bubbles_presses() {
            self.post_press(event)?;
        }
        if let Some((action, id)) = command.filter(|_| !self.prevented && self.enabled(node)) {
            // A dialog that is inert itself stays closed. An inert page does not stop it.
            let opens = self.companion.nodes.iter().any(|(&node, m)| {
                m.id.as_ref() == Some(&id)
                    && m.semantic_tag.as_deref() == Some("dialog")
                    && self
                        .snapshot
                        .item(node)
                        .is_some_and(|d| d.node.flags & flag::AUTHOREDINERT == 0)
            });
            match action.as_str() {
                "show-modal" if opens => {
                    #[cfg(feature = "popover-actions")]
                    self.told.note("showModal", &[exact_plan::Value::str(&id)]);
                    self.engine.show_terminal_modal(&id);
                    self.settle()?;
                }
                "close" | "request-close" => self.close_dialog(&id, action == "request-close")?,
                _ => {}
            }
        }
        Ok(())
    }

    /// `_control` says that the person held Control, which asks for a new window.
    fn follow_link(&mut self, node: u32, _control: bool) -> Result<(), String> {
        let Some(path) = self.companion.node(node).and_then(|m| m.href.as_deref()) else {
            return Ok(());
        };
        if path.starts_with('/') && !path.starts_with("//") {
            #[cfg(any(
                feature = "app-windows",
                all(target_os = "linux", feature = "commands")
            ))]
            if _control && super::siblings::opens(self.engine.plan()) {
                self.engine.open_new_window(path);
                return self.settle();
            } else if self.engine.open_link_window(node, path) {
                return self.settle();
            }
            let fragment = path.split_once('#').map(|(_, part)| part.to_owned());
            if self.engine.open(path).is_ok() {
                self.finish_link(fragment)?;
            }
        } else {
            #[cfg(feature = "web-links")]
            self.browse(path);
        }
        Ok(())
    }

    /// The pointer's button went down at a point of the frame presented. The focus moves
    /// to the control there, and is shown only on a field; a press on no control takes the
    /// focus from where it was.
    pub fn pointer_down(&mut self, x: f32, y: f32) -> Result<(), String> {
        self.pointer_down_at(x, y, Instant::now())
    }

    /// `at` times the down for the click count.
    pub fn pointer_down_at(&mut self, x: f32, y: f32, at: Instant) -> Result<(), String> {
        self.press_down(x, y, at, self.menus.serial)
    }

    /// `popovers` is [`Menus::serial`] before the listeners of this press ran. The press closes no
    /// popover that they opened.
    ///
    /// [`Menus::serial`]: exact_core_engine::terminal_menus::Menus::serial
    pub(super) fn press_down(
        &mut self,
        x: f32,
        y: f32,
        at: Instant,
        #[cfg_attr(not(feature = "status-item"), allow(unused_variables))] popovers: u64,
    ) -> Result<(), String> {
        self.pointer_leave();
        #[cfg(feature = "pointing")]
        if self.grip_bar(x, y) {
            return self.settle();
        }
        self.pressed = self.hit(x, y);
        if let Some(clicks) = &mut self.clicks {
            let target = self
                .pressed
                .and_then(|id| Some((id, self.snapshot.item(id)?.node.generation)));
            clicks.begin(target, x, y, at);
            clicks.touch = false;
        }
        #[cfg(feature = "status-item")]
        let before = self.focus;
        self.aim(self.pressed);
        #[cfg(feature = "status-item")]
        self.dismiss_outside_panel(x, y, before, popovers);
        #[cfg(feature = "dialogs")]
        self.press_outside(x, y);
        #[cfg(feature = "slider")]
        self.begin_slider(x, y);
        self.settle()
    }

    /// A passive repaint can wait until the current press resolves.
    pub fn pointer_pressed(&self) -> bool {
        self.pressed.is_some()
    }

    /// The pointer's button came up at a point: the control it went down on is pressed if
    /// the pointer is still on it.
    pub fn pointer_up(&mut self, x: f32, y: f32) -> Result<(), String> {
        self.pointer_up_with(x, y, Held::of(self.modifiers))
    }

    /// Use the modifiers sampled with the release, before returning to the display loop.
    pub fn pointer_up_with(&mut self, x: f32, y: f32, held: Held) -> Result<(), String> {
        self.pointer_release((x, y), (x, y), Some(held))
    }

    /// A scaled display can hit a rounded layout cell while reporting a finer press position.
    pub fn pointer_release(
        &mut self,
        (x, y): (f32, f32),
        at: (f32, f32),
        held: Option<Held>,
    ) -> Result<(), String> {
        let held = held.unwrap_or_else(|| Held::of(self.modifiers));
        #[cfg(feature = "pointing")]
        if self.release_bar() {
            self.settle()?;
            return self.settle_hover();
        }
        #[cfg(feature = "slider")]
        if self.slider.is_some() {
            #[cfg(not(feature = "pointer-events"))]
            return self.release_slider(x);
            #[cfg(feature = "pointer-events")]
            return self.pointer_lift((x, y), at, held);
        }
        #[cfg(feature = "pointer-events")]
        self.release_hold(at, held)?;
        match self.pressed.take() {
            Some(node) if !self.click_canceled && self.hit(x, y) == Some(node) => {
                self.activate(node, (x, y), at, held)
            }
            Some(_) => {
                if let Some(clicks) = &mut self.clicks {
                    clicks.target = None;
                }
                Ok(())
            }
            #[cfg(feature = "dialogs")]
            None => self.release_outside(x, y),
            #[cfg(not(feature = "dialogs"))]
            None => Ok(()),
        }
    }

    /// The pointer left the display or the seat lost its pointer: nothing stays pressed.
    pub fn pointer_leave(&mut self) {
        #[cfg(feature = "pointing")]
        self.release_bar();
        #[cfg(feature = "slider")]
        if self.slider.take().is_some() {
            self.stale = true;
        }
        if self.pressed.is_some() {
            if let Some(clicks) = &mut self.clicks {
                clicks.target = None;
            }
        }
        self.pressed = None;
        #[cfg(feature = "dialogs")]
        if let Some(dialogs) = &mut self.dialogs {
            dialogs.outside = None;
        }
        self.click_canceled = false;
    }

    /// The wheel turned over a point by `dy` pixels, down when positive: the innermost
    /// scroller there that can move that way moves.
    pub fn wheel(&mut self, x: f32, y: f32, dy: f32) -> Result<(), String> {
        self.wheel_series(x, y, dy, std::iter::empty())
    }

    /// Sample consecutive turns at one point in one direction. Stop polling at
    /// an edge or on overlapping ports so the next turn can choose another target.
    pub fn wheel_series(
        &mut self,
        x: f32,
        y: f32,
        dy: f32,
        more: impl Iterator<Item = f32>,
    ) -> Result<(), String> {
        if let Some((node, single)) = self.scroll_target((x, y), dy) {
            #[cfg(feature = "pointing")]
            if self.stopped_swipe() || self.snaps(node, crate::bars::Axis::Down) {
                return self.wheel_turn(x, y, crate::bars::Axis::Down, dy);
            }
            if let Some((_, most)) = self.port(node) {
                let mut next = self.offset(node);
                for delta in std::iter::once(dy).chain(more) {
                    let before = next;
                    next = (before + delta).clamp(0., most);
                    if !single || next == before || next == 0. || next == most {
                        break;
                    }
                }
                self.user_scroll(node, next, most);
            }
        }
        self.settle()
    }

    /// A finger came down at a point of the frame presented. One finger is followed: a
    /// second, while the first is down, is not.
    pub fn touch_down(&mut self, id: i32, x: f32, y: f32) {
        let target = self.hit(x, y);
        if let Some(clicks) = self.clicks.as_deref_mut() {
            *clicks = Clicks {
                touch: true,
                ..Clicks::default()
            };
        }
        self.contact.get_or_insert(Contact {
            id,
            down: (x, y),
            last: (x, y),
            target,
            canceled: false,
            pan: None,
        });
    }

    /// The finger moved. Within the slop of where it came down it is still a tap. Past
    /// it the finger pans: the innermost scroller under where it came down that can move
    /// that way follows it from there, and the lift presses nothing.
    pub fn touch_move(&mut self, id: i32, x: f32, y: f32) -> Result<(), String> {
        let Some(mut contact) = self.contact.filter(|contact| contact.id == id) else {
            return Ok(());
        };
        match contact.pan {
            None => {
                let (dx, dy) = (x - contact.down.0, y - contact.down.1);
                if dx.hypot(dy) <= self.slop {
                    contact.last = (x, y);
                    self.contact = Some(contact);
                    return Ok(());
                }
                let target = self.scroll_target(contact.down, -dy).map(|(node, _)| node);
                contact.target = None;
                contact.pan = Some((target, y));
            }
            Some((scroller, last)) => {
                if let Some(scroller) = scroller {
                    self.scroll_node(scroller, last - y);
                }
                contact.pan = Some((scroller, y));
            }
        }
        self.contact = Some(contact);
        self.settle()
    }

    /// The finger lifted. A tap moves the focus to the control it came down on, as a
    /// pointer's press does, and presses it.
    pub fn touch_up(&mut self, id: i32) -> Result<(), String> {
        let Some(contact) = self.contact.filter(|contact| contact.id == id) else {
            return Ok(());
        };
        self.contact = None;
        // A finger may drift within the slop. Check where it came down
        // in case the page moved under it before the lift.
        if contact.pan.is_some()
            || contact.canceled
            || contact.target.is_some()
                && self.hit(contact.down.0, contact.down.1) != contact.target
        {
            return Ok(());
        }
        self.aim(contact.target);
        match contact.target {
            Some(node) => {
                let (x, y) = contact.last;
                self.activate(node, (x, y), (x, y), Held::of(self.modifiers))
            }
            None => self.settle(),
        }
    }

    /// The display took the finger away: nothing is pressed.
    pub fn touch_cancel(&mut self) {
        self.contact = None;
    }

    /// Use `slop` as the distance a finger may drift and still tap, for a display whose
    /// system gives its own, or for a check that seeds another.
    pub fn slop_with(&mut self, slop: f32) {
        self.slop = slop;
    }

    /// A disabled control still shields the controls below it.
    pub(super) fn hit(&self, x: f32, y: f32) -> Option<u32> {
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        let (x, y) = (x.floor() as i32, y.floor() as i32);
        let frame = self.presented()?;
        let mut controls = frame.controls.iter().enumerate();
        let hit = controls
            .rfind(|(at, _)| frame.control_covers(*at, x, y))
            .map(|(at, c)| (at, c.node));
        #[cfg(feature = "toggles")]
        let hit = hit.filter(|&(_, node)| !self.container(node)).or_else(|| {
            // A box or a text that only takes the focus leaves a press to the label that is
            // in it or around it.
            let near = |label: u32| {
                hit.is_none_or(|(_, node)| {
                    label == node || self.inside(label, node) || self.inside(node, label)
                })
            };
            let mut labels = frame.labels.iter().enumerate();
            let label = labels.rfind(|(at, c)| {
                c.covers(x, y) && frame.shows(Target::Label(*at), x, y) && near(c.node)
            });
            let labelled = label.and_then(|(_, label)| {
                let mut controls = frame.controls.iter();
                let at = controls.position(|c| {
                    !c.pointer_ignored && !self.container(c.node) && self.inside(c.node, label.node)
                })?;
                Some((at, label.node))
            });
            labelled.or(hit)
        });
        #[cfg(feature = "pointer-events")]
        let hit = hit.filter(|&(at, node)| {
            // An element that takes the pointer and lies over the control.
            !frame.pointers.iter().enumerate().any(|(i, (p, before))| {
                *before > at
                    && p.covers(x, y)
                    && frame.shows(Target::Pointer(i), x, y)
                    && !self.inside(p.node, node)
                    && self.handlers(p.node).takes_press()
            })
        });
        hit.map(|(at, _)| frame.controls[at].node)
    }

    /// The scrollers at a point that take input, from the back to the front.
    pub(super) fn ports_at(
        &self,
        x: i32,
        y: i32,
    ) -> impl DoubleEndedIterator<Item = &crate::paint::Scroller> + Clone + '_ {
        let shown = self.presented.iter();
        let ports = shown.flat_map(move |p| {
            let ports = p.scrollers.iter().enumerate();
            let at = move |(at, s): &(usize, &crate::paint::Scroller)| {
                s.port.contains(x, y) && p.shows(Target::Scroller(*at), x, y)
            };
            ports.filter(at).map(|(_, s)| s)
        });
        ports.filter(|s| !self.inert(s.node))
    }

    /// The scroll target and whether it is the only port at the point. At an edge only
    /// an ancestor can take over. Otherwise keep the top port for a pan that reverses.
    fn scroll_target(&self, (x, y): (f32, f32), by: f32) -> Option<(u32, bool)> {
        let (x, y) = (x.floor() as i32, y.floor() as i32);
        let mut hits = self.ports_at(x, y).rev().peekable();
        let top = hits.next()?.node;
        let single = hits.peek().is_none();
        if single || self.room(top, by) {
            return Some((top, single));
        }
        let parent = hits.find(|s| self.inside(top, s.node) && self.room(s.node, by));
        Some((parent.map_or(top, |s| s.node), false))
    }

    /// Move the focus as a press at `target` does: to an enabled control that takes the
    /// focus, and from everything for a press on none. A disabled control leaves the
    /// focus where it is. A focus a pointer placed is not shown, but on a field.
    fn aim(&mut self, target: Option<u32>) {
        #[cfg(feature = "native-fields")]
        if self.engine.windows_forms()
            && target.is_some_and(|n| {
                !self.editable(n) && self.companion.retains_focus(&self.snapshot, n)
            })
        {
            return;
        }
        #[cfg(feature = "focus-groups")]
        self.leave_stop();
        let flags = |node: u32| self.snapshot.item(node).map_or(0, |item| item.node.flags);
        let takes = flag::FOCUSABLE | flag::EDITABLE;
        let before = self.painted_focus();
        self.focus = match target {
            Some(node) if flags(node) & flag::DISABLED != 0 => return,
            #[cfg(feature = "app-surfaces")]
            Some(node) if self.kind(node) == Some(exact_scene::Kind::Canvas) => Some(node),
            Some(node) if flags(node) & takes != 0 || self.text_action(node) => Some(node),
            _ => None,
        };
        #[cfg(feature = "dialogs")]
        self.start_tab_at(None);
        self.ring = false;
        self.stale |= before != self.painted_focus();
    }

    /// Move the focus as a press on this button does, without pressing it.
    #[cfg(feature = "status-item")]
    pub fn focus_by_press(&mut self, button: u32) {
        self.aim(Some(button));
    }

    /// Press `node` as a click or a tap does. A field is not pressed: with no keyboard to
    /// type on, the system's keyboard is put up for it.
    fn activate(
        &mut self,
        node: u32,
        (x, y): (f32, f32),
        at: (f32, f32),
        held: Held,
    ) -> Result<(), String> {
        if self.enabled(node) && self.editable(node) {
            if matches!(self.keys, Keys::Keypad(_)) {
                self.ask_keyboard(node);
            }
        } else if self.enabled(node)
            && (self.pressable(node) || (self.engine.bubbles_presses() && self.button(node)))
        {
            let Some(clicks) = &self.clicks else {
                return self.press(node);
            };
            let border = self
                .presented()
                .and_then(|frame| {
                    let parts = frame.controls.iter().enumerate();
                    let mut parts = parts.filter(|(_, c)| c.node == node);
                    let first = parts.next()?;
                    let covers = |at| frame.control_covers(at, x.floor() as i32, y.floor() as i32);
                    let mut shown = first;
                    if cfg!(feature = "text-links") && !covers(first.0) {
                        // A tap can drift just outside the link without becoming a pan.
                        shown = parts.find(|(at, _)| covers(*at)).unwrap_or(first);
                    }
                    Some(frame.corner(Target::Control(shown.0), shown.1.rect))
                })
                .map(|corner| corner.offset(at.0, at.1));
            let mut release = held.release([at.0, at.1], border, clicks.count.max(1));
            release.modifiers |= clicks.pointer();
            return self.press_with(node, release.press(node));
        }
        self.settle()
    }
}

#[cfg(feature = "drag-source")]
impl<C: Calls, H: Http> Host<C, H> {
    /// Transfer a live pointer press at its original position to the drag presenter.
    pub fn take_drag_source(
        &mut self,
        at: (f32, f32),
    ) -> Option<exact_core_engine::drag::DragSource> {
        let node = self.pressed?;
        if self.stale() || self.click_canceled || self.hit(at.0, at.1) != Some(node) {
            return None;
        }
        let source = self.engine.drag_source(node)?;
        self.pointer_leave();
        Some(source)
    }
}
