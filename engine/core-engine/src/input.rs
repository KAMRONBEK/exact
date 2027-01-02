use super::*;
use exact_core_plan::WINDOWS;
use exact_scene::Snapshot;
#[cfg(exact_native)]
use exact_scene::{NativeDecision, Observed};
#[cfg(all(exact_native, exact_access_focus))]
mod access_focus;
pub(crate) mod delivery;
#[cfg(all(
    not(exact_core_no_std),
    any(
        feature = "pointer-events",
        all(exact_pointer_capture, any(exact_host_appkit, exact_pointer_events))
    )
))]
pub(crate) mod down_route;
pub(crate) mod fields;
#[cfg(any(
    all(exact_native, exact_android_frames),
    exact_reader_links,
    exact_reader_lost,
    feature = "document-reader"
))]
pub(crate) mod frames;
mod host_commands;
#[cfg(exact_native)]
mod keys;
#[cfg(any(exact_native, exact_image_events))]
mod kinds;
#[cfg(all(
    exact_native,
    any(not(exact_core_product), exact_audio_reports, exact_video_picture)
))]
mod media;
#[cfg(exact_native)]
mod native_control;
#[cfg(exact_geometry_observers)]
pub(crate) mod observations;
#[cfg(any(
    exact_native,
    exact_engine_development,
    feature = "pointer-events",
    feature = "contact-input"
))]
mod pointers;
mod secure;
#[cfg(not(exact_core_no_std))]
mod values;
mod windows;
#[cfg(exact_native)]
pub(crate) use kinds::native_kind;
#[cfg(any(
    exact_engine_development,
    feature = "pointer-events",
    feature = "contact-input",
    all(
        exact_native,
        any(
            exact_host_appkit,
            exact_context_events,
            exact_pointer_events,
            exact_hover_pointer,
            test
        )
    )
))]
pub(crate) use pointers::pointer_record;
pub(crate) use secure::MASKED;
#[cfg(any(exact_native, exact_engine_development))]
pub(crate) use secure::{mask, SecureEdit};
#[cfg(not(exact_core_no_std))]
pub(crate) use values::field_kind;
#[cfg(all(feature = "contact-input", not(exact_core_no_std)))]
pub(crate) use values::markdown_selection;
pub(crate) use windows::WindowCommit;

/// Bound the key before decoding it, even in a session without a key receiver.
#[cfg(exact_native)]
fn check_key_bytes(kind: exact_scene::NativeEvent, len: usize) -> Result<(), &'static str> {
    if kind == exact_scene::NativeEvent::Key && len > MAX_NATIVE_KEY_BYTES {
        return Err("key input exceeds 256 UTF-8 bytes; send one keyboard record");
    }
    Ok(())
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// The canvas must project even changes that may leave the revision unchanged.
    #[cfg(any(exact_android_image_events, feature = "intersections"))]
    pub fn image_scene_pending(&self) -> bool {
        #[cfg(exact_dialogs)]
        if self.has_pending_dialog_commands() {
            return true;
        }
        self.session
            .as_ref()
            .is_some_and(|session| self.view.status.has_scene(session.core()))
    }

    pub(super) fn refused_at_posting(&self, event: &Event) -> Option<Verdict> {
        match event {
            Event::MousePress { release, .. } if !release.valid() => Some(Verdict::AppRefused),
            Event::Field { .. } => Some(Verdict::AppRefused),
            Event::Shown { input, .. } => self.refused_at_posting(input),
            #[cfg(exact_native)]
            Event::Native {
                kind,
                request,
                value,
                ..
            } => {
                if let Some(v) = self.native_payload(*kind, *request, value, None) {
                    return Some(v);
                }
                if !self.native_receiver(*kind) {
                    return Some(Verdict::WrongSession);
                }
                if *kind == exact_scene::NativeEvent::ReorderDrop
                    && exact_scene::parse_reorder_drop_payload(value).is_none()
                {
                    return Some(Verdict::AppRefused);
                }
                None
            }
            #[cfg(exact_native)]
            Event::Submit { .. } => Some(Verdict::AppRefused),
            _ => None,
        }
    }

    pub(super) fn mounted_node(&self, node: u32) -> Option<(&Session<DATA, SELECT>, SlotId)> {
        let session = self.session.as_ref()?;
        let id = self.view.numbers.resolve(&session.reader(), node)?;
        Some((session, id))
    }

    pub(super) fn shown_node(
        &self,
        node: u32,
        generation: u32,
    ) -> Option<(&Session<DATA, SELECT>, SlotId)> {
        let session = self.session.as_ref()?;
        let id = session.shown_target(&self.view.numbers, node, generation)?;
        Some((session, id))
    }

    pub(super) fn test_target(&self, name: &str) -> Option<SlotId> {
        let session = self.session.as_ref()?;
        let first = session.target(name)?;
        #[cfg(exact_engine_development)]
        {
            // Visits and tabs can repeat an ID. Keep a covered match for inspection and
            // explicit refusal when the active surface has no copy.
            let mut named = Vec::new();
            session.for_each_test_identifier(|id, key| {
                if key == name && !self.beyond_inner_list(id) {
                    named.push(id);
                }
            });
            if !named.contains(&first) {
                return named.first().copied();
            }
            if named.len() > 1 && self.visible_mount(first).is_none() {
                let active = named
                    .into_iter()
                    .find(|id| self.visible_mount(*id).is_some());
                return active.or(Some(first));
            }
        }
        Some(first)
    }

    /// Each text and input value in the node's subtree, in displayed order. A text node
    /// without a text binding contributes nothing; a password field's value is masked.
    pub(super) fn texts(&self, node: u32) -> Result<Vec<String>, Verdict> {
        let session = self.session.as_ref().ok_or(Verdict::Ended)?;
        let reader = session.reader();
        let root = self.view.numbers.resolve(&reader, node);
        use exact_core::scene_delta::TextQuery;
        reader
            .shown_texts(root, |id| match self.view.sites.site(session.core(), id) {
                Some((Kind::Text, _)) => session.role(id)?.0.then_some(TextQuery::Text),
                Some((Kind::Field, site)) => Some(TextQuery::Field {
                    mask: self.is_secure_slot(session, id, site).then_some(MASKED),
                }),
                Some((Kind::Progress | Kind::Select, _)) => Some(TextQuery::Field { mask: None }),
                Some((Kind::Color, _)) if exact_core_plan::COLOR_WELLS => {
                    Some(TextQuery::Field { mask: None })
                }
                #[cfg(any(not(exact_core_product), exact_date_input))]
                Some((Kind::Date | Kind::Time | Kind::DateTimeLocal, _)) => {
                    Some(TextQuery::Field { mask: None })
                }
                _ => None,
            })
            .map_err(|_| Verdict::AppRefused)
    }

    pub(super) fn drain(&mut self) {
        while self.run() != Verdict::Idle {}
    }

    #[cfg(any(exact_native, exact_image_events))]
    pub(super) fn mounted_item<'a>(
        scene: &'a exact_scene::Snapshot,
        t: &Target,
    ) -> Option<&'a exact_scene::Item> {
        let item = scene.item(t.node)?;
        let current = (1..=scene.header.revision).contains(&t.revision);
        (current && item.node.generation == t.generation).then_some(item)
    }

    /// An app that hears a composition start hears its end, even if it disabled the field.
    #[cfg(exact_native)]
    fn ends_composition(&self, target: Target, kind: exact_scene::NativeEvent) -> bool {
        cfg!(any(not(exact_core_product), exact_composition))
            && kind == exact_scene::NativeEvent::CompositionEnd
            && self.live_native_slot(target, false).is_some_and(|id| {
                let session = self.session.as_ref().expect("mounted target");
                session.handler(id, EventKind::Compositionstart).is_some()
            })
    }

    /// A navigation's target: as a shown input's, but a link need not take input.
    #[cfg(exact_native)]
    pub(super) fn navigable(
        &self,
        target: Target,
        kind: exact_scene::NativeEvent,
    ) -> Option<SlotId> {
        self.admitted(target, kind, false)
    }

    /// As `navigable`. `reached` says that the control took input when the event was posted, so
    /// only the mount and the revision are judged.
    #[cfg(exact_native)]
    pub(super) fn admitted(
        &self,
        target: Target,
        kind: exact_scene::NativeEvent,
        reached: bool,
    ) -> Option<SlotId> {
        use exact_scene::NativeEvent as E;
        // A drag, press, pinch, hover, scroll or composition ends on its original mount even under a modal.
        let finish = match kind {
            E::DragEnd | E::LocalLeave | E::HoverLeave | E::ScrollDragEnd | E::ScrollSnapChange => {
                native_kind(kind)
            }
            #[cfg(any(not(exact_core_product), exact_pinch))]
            E::PinchRelease => native_kind(kind),
            // Sound goes on behind a modal.
            #[cfg(any(not(exact_core_product), exact_audio_reports))]
            E::Waiting
            | E::Playing
            | E::Play
            | E::Pause
            | E::Ended
            | E::MediaError
            | E::Seeked
            | E::TimeUpdate
            | E::DurationChange
            | E::RateChange => native_kind(kind),
            #[cfg(any(not(exact_core_product), exact_video_picture))]
            E::PictureEnter | E::PictureLeave | E::PictureError => native_kind(kind),
            // A disabled search still owes the end even though its native header covers it.
            E::CompositionEnd if self.ends_composition(target, kind) => native_kind(kind),
            // The file is ready after the app can have covered the canvas or made it inert.
            #[cfg(exact_canvas_capture)]
            E::Capture => native_kind(kind),
            // A button can disable itself while waiting for the handoff.
            #[cfg(any(not(exact_core_product), exact_url_results))]
            E::UrlResult => native_kind(kind),
            _ => None,
        };
        // Which of its two handlers hears the end of a press is known at delivery.
        #[cfg(any(exact_host_appkit, exact_pointer_events))]
        let ends_press = matches!(kind, E::PointerUp | E::PointerCancel);
        #[cfg(not(any(exact_host_appkit, exact_pointer_events)))]
        let ends_press = false;
        if submit::ends(kind, "") {
            if let Some(id) = self.unshown_end(target) {
                return Some(id);
            }
        }
        let id = self.displayed(target, |scene, t| {
            if Self::mounted_item(scene, t).is_none() {
                return false;
            }
            if finish.is_some()
                || ends_press
                || cfg!(exact_mac_before_unload) && kind == E::Beforeunload
            {
                return true;
            }
            // A page loads on behind other content.
            #[cfg(exact_android_frames)]
            if kind == E::Navigate && scene.row::<exact_scene::WebViewSource>(t.node).is_some() {
                return true;
            }
            #[cfg(exact_mac_focus)]
            if self.recorded_blur(target, kind).is_some() {
                return true;
            }
            #[cfg(exact_tab_images)]
            if super::tab_bar::owns_image(scene, t.node, kind) {
                return true;
            }
            reached || self.reachable(scene, t, kind)
        })?;
        if let Some(handler) = finish {
            self.session.as_ref()?.handler(id, handler)?;
        }
        Some(id)
    }

    /// Whether the control takes the event: nothing disables it, covers it or makes it inert.
    #[cfg(exact_native)]
    pub(super) fn reachable(
        &self,
        scene: &Snapshot,
        t: &Target,
        kind: exact_scene::NativeEvent,
    ) -> bool {
        use exact_scene::NativeEvent as E;
        scene.item(t.node).is_some_and(|item| {
            let node = &item.node;
            let field_event = matches!(
                kind,
                E::Focus
                    | E::Blur
                    | E::Key
                    | E::Toggle
                    | E::RequestClose
                    | E::MarkedInput
                    | E::CompositionStart
                    | E::CompositionEnd
            ) || cfg!(exact_selection_events)
                && matches!(kind, E::SelectionChange | E::RangeReplacement);
            let chrome = kind == E::Activate
                // A native tab opens the menu of the button that it covers. It takes its drop and
                // hears that the dropped files could not be copied.
                || matches!(
                    kind,
                    E::Contextmenu
                        | E::LocalEnter
                        | E::LocalOver
                        | E::LocalDrop
                        | E::LocalDropPreviewed
                        | E::FileError
                )
                || kind == E::Navigate && scene.row::<exact_scene::Href>(t.node).is_some()
                || field_event && node.kind == Kind::Field as u32
                || crate::native::TITLE_EDITOR
                    && kind == E::ControlChange
                    && node.kind == Kind::Field as u32
                    && scene.row::<exact_scene::ChromeItem>(t.node)
                        .is_some_and(|(row, _)| row.flags & crate::native::TITLE_FIELD_FLAG != 0);
            // A view reports on its own, so another page over it does not stop the report.
            // A search can also close after its field was disabled.
            (node.flags & exact_scene::flag::DISABLED == 0 || kind == E::Toggle)
                && (!scene.inert(t.node)
                    || chrome && scene.accepts_target(t)
                    // The window toolbar reports its display mode under its own cover.
                    || cfg!(all(exact_host_appkit, any(not(exact_core_product), exact_bar_placement)))
                        && kind == E::ControlChange
                        && scene.role(t.node) == Some(exact_scene::Role::Toolbar)
                        && scene.row::<exact_scene::Covered>(t.node).is_some()
                        && !scene.authored_inert(t.node)
                        && scene.parent(t.node).is_some_and(|parent| {
                            scene.row::<exact_scene::Chrome>(parent).is_some() && !scene.inert(parent)
                        })
                    || matches!(kind, E::Load | E::Message)
                        && matches!(Kind::of(node.kind), Some(Kind::NativeView | Kind::WebView))
                        && !scene.authored_inert(t.node)
                    || exact_core_plan::SURFACES
                        && matches!(kind, E::ImageError | E::Message)
                        && node.kind == Kind::Canvas as u32
                        && !scene.authored_inert(t.node))
        })
    }

    pub(super) fn accepts_shown(&self, target: Target, input: &Event) -> bool {
        let accepts = |scene: &Snapshot, t: &Target| {
            scene.accepts_target_with(t, |node| self.scene_inert(scene, node))
        };
        #[cfg(all(
            any(
                feature = "form-controls",
                feature = "context-input",
                feature = "intersections",
                feature = "popover-show"
            ),
            exact_dynamic_host,
            not(exact_native)
        ))]
        if let Event::Field { action, .. } = input {
            // Receiving a crossing, a size, a secondary click or a control action need not grant a press.
            use exact_engine_api::{ControlEdit, FieldAction};
            #[cfg(feature = "contact-input")]
            let ends = matches!(action, FieldAction::Contact(c) if c.edge.reaches_all());
            #[cfg(not(feature = "contact-input"))]
            let ends = false;
            // Nobody gives this input, so an inert or a disabled element hears it too.
            #[cfg(feature = "intersections")]
            let ends = ends
                || matches!(
                    action,
                    FieldAction::Intersect { .. } | FieldAction::Resize | FieldAction::Truncation
                );
            #[cfg(feature = "popover-show")]
            let ends = ends || matches!(action, FieldAction::Popover { .. });
            let kind = match action {
                #[cfg(feature = "popover-show")]
                FieldAction::Popover { .. } => None,
                #[cfg(feature = "intersections")]
                FieldAction::Intersect { .. } | FieldAction::Resize | FieldAction::Truncation => {
                    None
                }
                #[cfg(feature = "context-input")]
                FieldAction::ContextMenu(_) => None,
                FieldAction::Hover(..) => None,
                FieldAction::Control(ControlEdit::Adjust { .. } | ControlEdit::Commit(_)) => {
                    Some(Kind::Range)
                }
                #[cfg(feature = "contact-input")]
                FieldAction::Contact(_) | FieldAction::Select(_) => None,
                FieldAction::Dialog(d) if d.command.is_none() => Some(Kind::Box),
                #[cfg(feature = "pull-refresh")]
                FieldAction::Refresh => Some(Kind::Scroll),
                _ => return self.displayed(target, accepts).is_some(),
            };
            return self
                .displayed(target, |scene, t| {
                    t.revision <= scene.header.revision
                        && scene.item(t.node).is_some_and(|item| {
                            let node = &item.node;
                            node.generation == t.generation
                                && (kind.is_none() || Kind::of(node.kind) == kind)
                                && (ends
                                    || node.flags & exact_scene::flag::DISABLED == 0
                                        && !self.scene_inert(scene, t.node))
                        })
                })
                .is_some();
        }
        let _ = input;
        self.displayed(target, accepts).is_some()
    }

    pub(super) fn displayed(
        &self,
        target: Target,
        accepts: impl Fn(&Snapshot, &Target) -> bool,
    ) -> Option<SlotId> {
        self.displayed_by(
            target,
            |engine, t| accepts(&engine.view.scene.snapshot(), &t),
            &accepts,
        )
    }

    // Each publisher checks its own revision. The mount and any unpublished
    // route changes belong to the engine.
    pub(super) fn displayed_by(
        &self,
        mut target: Target,
        published: impl FnOnce(&Self, Target) -> bool,
        accepts: impl Fn(&Snapshot, &Target) -> bool,
    ) -> Option<SlotId> {
        let (s, id) = self.shown_node(target.node, target.generation)?;
        if self.view.status.recovering() || !published(self, target) {
            return None;
        }
        if self.view.last.is_some() && self.view.status.offset_only(s.core()) {
            return Some(id);
        }
        if self.view.status.dirty() && self.plan.router.is_some() {
            // A design replacement discards the base and requires a fresh walk.
            if self.view.last.is_some() {
                let base = s.core().scene_base();
                if !self.view.status.routed()
                    && (base.head == base.frozen.unwrap_or(base.acknowledged)
                        || self.pending_preserves_published_input(s, base.head, Some(target.node)))
                {
                    return Some(id);
                }
                #[cfg(exact_native)]
                return self.with_input_scene(|scene| {
                    target.revision = scene.header.revision;
                    accepts(scene, &target).then_some(id)
                })?;
            }
            let (projection, _) = self.view.project::<EDITS>(&s.style_reader()).ok()?;
            #[cfg(exact_native)]
            {
                let mut producer =
                    Producer::new(self.view.scene.session(), self.view.generation).ok()?;
                producer.walked(projection.tables).ok()?;
                target.revision = producer.snapshot().header.revision;
                return accepts(producer.snapshot(), &target).then_some(id);
            }
            #[cfg(not(exact_native))]
            {
                let mut fresh = Scene::new(self.view.scene.session(), self.view.generation).ok()?;
                fresh.make(None, &projection.tables).ok()?;
                let shown = fresh.snapshot();
                target.revision = shown.header.revision;
                return accepts(&shown, &target).then_some(id);
            }
        }
        Some(id)
    }

    pub(super) fn slot_generation(&self, id: SlotId) -> Option<u32> {
        let reader = self.session.as_ref()?.style_reader();
        let mount = reader.reader().get(id)?.mount_generation;
        Some(if const { SELECT & WINDOWS != 0 } {
            reader.list_generation(id).unwrap_or(mount)
        } else {
            mount
        })
    }

    pub(super) fn edit_kind(&self, id: SlotId) -> Option<EventKind> {
        let session = self.session.as_ref()?;
        [EventKind::Input, EventKind::Change]
            .into_iter()
            .find(|&kind| session.handler(id, kind).is_some())
    }

    pub(super) fn hostless_input(&self) -> bool {
        !cfg!(exact_native) || self.authored_test()
    }

    pub(super) fn authored_test(&self) -> bool {
        #[cfg(exact_engine_development)]
        if let Some(dev) = &self.inspect.dev {
            return dev.authored;
        }
        false
    }

    pub(super) fn dispatch(&mut self, event: &mut Event, writes: &mut Vec<Write>) -> Verdict {
        self.dispatch_event(
            event,
            writes,
            #[cfg(exact_engine_development)]
            None,
        )
    }

    pub(super) fn dispatch_event(
        &mut self,
        event: &mut Event,
        writes: &mut Vec<Write>,
        #[cfg(exact_engine_development)] mut detail: Option<&mut Detail>,
    ) -> Verdict {
        #[cfg(exact_engine_development)]
        if let Event::Text { node, .. } | Event::Append { node, .. } | Event::Paste { node, .. } =
            event
        {
            if let Some(verdict) = self.authored_edit_focus(*node, writes, detail.as_deref_mut()) {
                return verdict;
            }
            // Record the whole replacement, as for an ordinary text edit.
            if let Event::Append { node, text } = event {
                *event = Event::Text {
                    node: *node,
                    text: match self.authored_append(*node, text) {
                        Ok(value) => value,
                        Err(verdict) => return verdict,
                    },
                };
            }
        }
        let Some(session) = &mut self.session else {
            return if matches!(event, Event::Observed { .. }) {
                Verdict::Dropped
            } else {
                Verdict::Ended
            };
        };
        match event {
            #[cfg(any(not(exact_dynamic_host), exact_native))]
            Event::Field { .. } => Verdict::AppRefused,
            #[cfg(all(exact_dynamic_host, not(exact_native)))]
            Event::Field { node, action } => self.dispatch_field(*node, action, writes),
            Event::KeyboardHeight { points } => self.posted_keyboard(*points, writes),
            #[cfg(exact_engine_development)]
            Event::Pick { node, wire } => self.authored_pick(*node, wire.as_deref(), writes),
            #[cfg(exact_engine_development)]
            Event::Key { node, key } => self.authored_key(*node, key, writes),
            #[cfg(exact_engine_development)]
            Event::Reveal { node, to } => self.authored_reveal(*node, *to, writes),
            #[cfg(exact_engine_development)]
            Event::Pan { node, by } => self.authored_pan(*node, *by, writes),
            #[cfg(exact_engine_development)]
            Event::Drag { node, by } => self.authored_drag(*node, *by, writes),
            #[cfg(exact_engine_development)]
            Event::Drop { grip, onto } => self.authored_drop(*grip, *onto, writes),
            #[cfg(exact_engine_development)]
            Event::Touch(touch) => self.authored_touch(*touch, writes),
            #[cfg(exact_engine_development)]
            Event::Capture(reply) => self.authored_capture(reply, writes),
            #[cfg(exact_engine_development)]
            Event::View(sent) => self.authored_view_event(sent, writes),
            #[cfg(exact_engine_development)]
            Event::Tool { name, arguments } => self.authored_tool(name, arguments, writes),
            #[cfg(exact_engine_development)]
            Event::Module { event, payload } => self.authored_module_event(event, payload, writes),
            #[cfg(all(not(exact_core_no_std), not(exact_engine_development)))]
            Event::Pick { .. } => Verdict::AppRefused,
            #[cfg(not(any(exact_core_product, exact_core_no_std)))]
            Event::Append { .. } => Verdict::AppRefused,
            #[cfg(not(any(exact_core_product, exact_core_no_std, exact_engine_development)))]
            Event::Key { .. }
            | Event::Reveal { .. }
            | Event::Pan { .. }
            | Event::Drag { .. }
            | Event::Drop { .. }
            | Event::Touch(_)
            | Event::Capture(_)
            | Event::View(_)
            | Event::Tool { .. }
            | Event::Module { .. } => Verdict::AppRefused,
            #[cfg(not(any(feature = "motion-results", exact_core_product, exact_core_no_std)))]
            Event::MotionEnd { .. } => Verdict::AppRefused,
            Event::Clock { by_ms } => {
                if by_ms.is_none() && self.timing.clock.is_some() {
                    return Verdict::AppRefused;
                }
                let delta = by_ms.unwrap_or(0.);
                let before = session.now();
                if !delta.is_finite() || delta < 0. || session.advance(delta).is_err() {
                    return Verdict::AppRefused;
                }
                // The record names the advance the clock settled, after rounding.
                *by_ms = Some(session.now() - before);
                Verdict::Accepted
            }
            Event::Press { node }
            | Event::MousePress { node, .. }
            | Event::Text { node, .. }
            | Event::Enter { node }
            | Event::Paste { node, .. }
            | Event::ContextMenu { node, .. } => {
                let session = self.session.as_ref().expect("mounted target");
                let reader = session.reader();
                let Some(id) = self.view.numbers.resolve(&reader, *node) else {
                    return Verdict::CommitRefused;
                };
                if self.slot_inert(&reader, id) || self.view.slot_disabled(&reader, id) {
                    return Verdict::Dropped;
                }
                // A key goes to the focused element, which can have `aria-disabled`.
                #[cfg(exact_engine_development)]
                if !matches!(event, Event::Enter { .. }) && self.aria_disabled(&reader, id) {
                    return Verdict::Dropped;
                }
                let paste = matches!(event, Event::Paste { .. });
                let (kind, payload) = if let Event::Text { text, .. } | Event::Paste { text, .. } =
                    event
                {
                    let Some(row) = reader.get(id) else {
                        return Verdict::Dropped;
                    };
                    let props = &row.properties;
                    let site = self.view.sites.site(session.core(), id);
                    let kind = self.edit_kind(id).unwrap_or(EventKind::Input);
                    #[cfg(exact_engine_development)]
                    let kind = {
                        if matches!(site, Some((Kind::Field, _))) && self.authored_test() {
                            return self.authored_text(id, kind, props, text, paste, writes);
                        }
                        self.authored_kind(id, kind)
                    };
                    // In HTML, `readonly` does not apply to a colour.
                    if !matches!(site, Some((Kind::Color, _))) && self.locked_field(id) {
                        return Verdict::Dropped;
                    }
                    if paste {
                        return Verdict::AppRefused;
                    }
                    #[cfg(any(not(exact_core_product), exact_date_input, exact_color_input))]
                    if let Some((k, _)) = site.filter(|(kind, _)| controls::settles_text(*kind)) {
                        return self.dispatch_settled_text(
                            id,
                            k,
                            text,
                            writes,
                            #[cfg(exact_engine_development)]
                            detail,
                        );
                    }
                    #[cfg(not(exact_core_product))]
                    if let Some((control, _)) = site.filter(|(kind, _)| *kind != Kind::Field) {
                        if let Some(verdict) = self.dispatch_hostless_control(
                            id,
                            Some((control, text)),
                            writes,
                            #[cfg(exact_engine_development)]
                            detail,
                        ) {
                            return verdict;
                        }
                    }
                    #[cfg(all(exact_native, any(not(exact_core_product), exact_search_tokens)))]
                    if matches!(site, Some((Kind::Select, _)))
                        && props.flag(PropId::Multiple as u16) == Some(true)
                    {
                        // An undo can restore several tokens. Only accept a subsequence of the
                        // current options, each identified by its NUL-terminated value.
                        if !text.is_empty() && !text.ends_with('\0') {
                            return Verdict::Dropped;
                        }
                        let order = reader.child_order(id);
                        let mut options =
                            (0..order.len()).filter_map(|i| reader.get(order.get(i)?));
                        let mut values = Vec::new();
                        for value in text.split_terminator('\0') {
                            if !options.any(|o| {
                                o.properties
                                    .string(StringProperty::Value)
                                    .is_some_and(|s| s == value)
                            }) {
                                return Verdict::Dropped;
                            }
                            values.push(Value::str(value));
                        }
                        return self.deliver_action(id, kind, Some(Value::list(values)), writes);
                    }
                    let control = site.and_then(|(_, site)| self.view.sites.control(site));
                    let value = if carried::control_is(Some(props), control, "range") {
                        match text.trim().parse::<f64>() {
                            Ok(n) if n.is_finite() => Value::Number(n),
                            _ => {
                                #[cfg(not(exact_core_product))]
                                {
                                    let reason = refusal::Reason::Named(controls::RANGE_TAKES);
                                    self.log.refused.push((self.recorded(), reason));
                                }
                                return Verdict::CommitRefused;
                            }
                        }
                    } else {
                        Value::str(text)
                    };
                    (kind, Some(value))
                } else {
                    #[cfg(exact_engine_development)]
                    let session = match self.authored_activation(id, event, writes) {
                        Some(verdict) => return verdict,
                        None => self.session.as_ref().expect("mounted target"),
                    };
                    if !matches!(event, Event::Press { .. } | Event::MousePress { .. }) {
                        return Verdict::AppRefused;
                    }
                    // A checkbox edit can hide the control or cover it before its press.
                    #[cfg(all(feature = "form-controls", exact_dynamic_host, not(exact_native)))]
                    if matches!(
                        self.view.sites.site(session.core(), id),
                        Some((Kind::Checkbox, _))
                    ) && self.visible_mount(id).is_none()
                    {
                        return Verdict::Dropped;
                    }
                    #[cfg(all(
                        exact_dynamic_host,
                        not(any(exact_core_no_std, target_os = "android", target_os = "ios"))
                    ))]
                    if self.admitted.links().windows_events()
                        && (session.handler(id, EventKind::Press).is_some()
                            || matches!(
                                self.view.sites.site(session.core(), id),
                                Some((Kind::Button | Kind::Pressable, _))
                            ))
                    {
                        return self.display_press(id, event, writes);
                    }
                    if session.handler(id, EventKind::Press).is_none() {
                        if let Some(verdict) = self.press_default(id, writes) {
                            return verdict;
                        }
                        #[cfg(not(exact_core_product))]
                        if let Some(verdict) = self.dispatch_hostless_control(
                            id,
                            None,
                            writes,
                            #[cfg(exact_engine_development)]
                            detail,
                        ) {
                            return verdict;
                        }
                        if self.leads_nowhere(id) {
                            return Verdict::Dropped;
                        }
                    }
                    #[cfg(not(any(exact_core_no_std, target_os = "android", target_os = "ios")))]
                    if let Event::MousePress { release, .. } = *event {
                        return self.deliver_press(id, id, Some(release), writes);
                    }
                    (EventKind::Press, None)
                };
                self.deliver_action(id, kind, payload, writes)
            }
            #[cfg(exact_engine_development)]
            Event::Back if let Some(verdict) = self.authored_back(writes) => verdict,
            Event::Back if self.plan.router.is_none() => Verdict::Accepted,
            #[cfg(all(exact_native, exact_host_appkit))]
            Event::Back if self.view.sites.history_policy && self.back_withheld() => {
                Verdict::Dropped
            }
            #[cfg(all(not(exact_core_no_std), any(exact_native, not(exact_core_product))))]
            Event::Back if back_guard::enabled(self.view.sites.back_guards, &self.plan) => {
                self.dispatch_back_guard(writes)
            }
            Event::Back => self.back(writes),
            #[cfg(all(not(exact_core_no_std), any(exact_native, target_os = "ios")))]
            Event::Traverse {
                shown,
                outlet,
                source,
                destination,
            } => self.traverse(*shown, *outlet, *source, *destination, writes),
            Event::DismissModal { .. } if self.plan.router.is_none() => Verdict::Accepted,
            Event::DismissModal { modal_root_visit } => {
                self.dismiss_modal_writes(*modal_root_visit, writes)
            }
            Event::Scroll {
                node,
                motion,
                position,
            } => {
                let result = self.scroll_event(*node, *motion, position.is_none(), writes);
                *position = result.ok().flatten();
                result.map_or_else(|v| v, |_| Verdict::Accepted)
            }
            Event::Shown { .. } => Verdict::Dropped,
            #[cfg(feature = "motion-results")]
            Event::MotionEnd {
                revision,
                ticket,
                finished,
            } => {
                let outcome = if *finished { "finished" } else { "cancelled" };
                let ran = self.finish_motion(*revision, (*ticket).into(), outcome, writes);
                ran.unwrap_or(Verdict::Dropped)
            }
            Event::Observed { record, .. } if record.session != self.view.scene.session() => {
                Verdict::WrongSession
            }
            Event::Observed { record, .. } if record.generation != self.view.generation => {
                Verdict::StaleGeneration
            }
            Event::Observed { record, value } => self.observed(*record, value, writes),
            #[cfg(exact_native)]
            Event::Native {
                target,
                kind,
                request,
                value,
            } => self.dispatch_native(*target, *kind, *request, value, writes),
            #[cfg(exact_image_events)]
            Event::Native {
                target,
                kind,
                value,
                ..
            } => {
                use exact_scene::NativeEvent;
                if !matches!(kind, NativeEvent::Load | NativeEvent::ImageError) {
                    return Verdict::AppRefused;
                }
                let event = kinds::native_kind(*kind).expect("image event");
                self.dispatch_content(*target, *kind, event, value, writes)
            }
            #[cfg(exact_native)]
            Event::Submit { target } => self.submit_field(*target, writes),
        }
    }

    #[cfg(all(
        exact_native,
        any(exact_android_frames, exact_reader_links, exact_reader_lost)
    ))]
    fn deliver_reader_action(
        &mut self,
        id: SlotId,
        event: EventKind,
        record: Value,
        writes: &mut Vec<Write>,
    ) -> (Verdict, bool) {
        // Spend only this action's veto. A remote Apple page waits for the result.
        let prior = self.session.as_mut().unwrap().drain_commands();
        let result = self.deliver_action(id, event, Some(record), writes);
        let session = self.session.as_mut().unwrap();
        let allowed = session.drain_named_commands("preventDefault").is_empty();
        session.restore_commands(prior);
        (result, allowed)
    }

    #[cfg(any(exact_native, exact_image_events))]
    fn dispatch_content(
        &mut self,
        target: Target,
        kind: exact_scene::NativeEvent,
        event_kind: EventKind,
        value: &str,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        use exact_scene::NativeEvent;
        let session = self.session.as_ref().expect("mounted target");
        let Some(id) = self.live_native_slot(target, true) else {
            return Verdict::Dropped;
        };
        // Field Return goes through submit_field. A native view
        // supplies its own Submit. Only an image and an app's surface can fail.
        let (node, image) = match self.view.sites.site(session.core(), id) {
            Some((k, n)) => (Some(k), n.node_type == NodeType::Image as u8),
            None => (None, false),
        };
        #[cfg(exact_android_frames)]
        if node == Some(Kind::WebView) && self.stale_document(kind, target, value) {
            return Verdict::Dropped;
        }
        // An earlier timer can change the source or close a dialog in this turn.
        #[cfg(exact_android_image_events)]
        if image
            && matches!(kind, NativeEvent::Load | NativeEvent::ImageError)
            && self.image_scene_pending()
        {
            return Verdict::Dropped;
        }
        let surface = exact_core_plan::SURFACES && node == Some(Kind::Canvas);
        if (kind == NativeEvent::ImageError && !image && !surface)
            || node == Some(Kind::Field)
            || (kind == NativeEvent::Submit && node != Some(Kind::NativeView))
        {
            return Verdict::Dropped;
        }
        if session.handler(id, event_kind).is_none() {
            return Verdict::Accepted;
        }
        let payload = match event_kind {
            EventKind::Message => Some(Value::str(value)),
            EventKind::Error if surface => Some(Value::str(value)),
            EventKind::Error => Some(Value::str("error")),
            #[cfg(all(exact_load_sizes, not(exact_core_no_std)))]
            EventKind::Load if image => self.load_size(target.node, value),
            _ => None,
        };
        self.deliver_action(id, event_kind, payload, writes)
    }

    #[cfg(exact_native)]
    fn dispatch_native(
        &mut self,
        target: Target,
        kind: exact_scene::NativeEvent,
        request: u64,
        value: &mut String,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        use exact_scene::NativeEvent;
        #[cfg(exact_android_frames)]
        if let Some(verdict) = self.frame_event(target, kind, value, writes) {
            return verdict;
        }
        let session = self.session.as_ref().expect("mounted target");
        if !self.native_receiver(kind) {
            return Verdict::AppRefused;
        }
        #[cfg(any(not(exact_core_product), exact_reveal_results))]
        if kind == NativeEvent::RevealEnd {
            #[cfg(exact_motion_results)]
            if let Some(verdict) = self.finish_motion(target.revision, request, value, writes) {
                return verdict;
            }
            return self.finish_reveal(request, value, writes);
        }
        #[cfg(any(not(exact_core_product), exact_text_ranges))]
        if kind == NativeEvent::RangeCommit {
            return self.finish_range_commit(request, value, writes);
        }
        #[cfg(all(
            not(exact_core_no_std),
            any(not(exact_core_product), exact_share_results)
        ))]
        if kind == NativeEvent::ShareEnd {
            let result = match value.as_str() {
                "completed" | "cancelled" => Ok(Value::str(value).to_bytes()),
                "failed" => Err(CallFailure::new(
                    CallFailureKind::Unavailable,
                    "Share failed",
                )),
                _ => return Verdict::AppRefused,
            };
            return self.finish_command_call(exact_plan::SHARE_SEND, request, result, writes);
        }
        #[cfg(exact_canvas_capture)]
        if kind == NativeEvent::Capture {
            return self.finish_capture(target, value, writes);
        }
        let Some(event_kind) = native_kind(kind) else {
            return self.dispatch_native_size(target, request, value);
        };
        let listener = |event| {
            let slot = if event == EventKind::Dragleave
                || matches!(kind, NativeEvent::HoverLeave | NativeEvent::DragEnd)
                || cfg!(any(not(exact_core_product), exact_url_results))
                    && kind == NativeEvent::UrlResult
            {
                session.shown_target(&self.view.numbers, target.node, target.generation)
            } else {
                self.live_native_slot(target, !self.ends_composition(target, kind))
            };
            slot.filter(|&id| session.handler(id, event).is_some())
        };
        match kind {
            NativeEvent::DetentChange => {
                let Some((root, _)) = self.view.entries.rows.get(&request) else {
                    return Verdict::Dropped;
                };
                // The router projects visits before the scene assigns their mounted nodes.
                let Some((mounted, _)) = self
                    .view
                    .scene
                    .snapshot()
                    .rows::<exact_scene::Entry>()
                    .get(&request)
                else {
                    return Verdict::Dropped;
                };
                if mounted.node != target.node
                    || mounted.route != root.route
                    || mounted.modal_group != root.modal_group
                    || root.modal_group == 0
                    || self.view.entries.rows.values().any(|(r, _)| {
                        r.modal_group == root.modal_group && r.stack_order() < root.stack_order()
                    })
                {
                    return Verdict::Dropped;
                }
                let Some(id) = listener(event_kind) else {
                    return Verdict::Dropped;
                };
                let Some(route) = root
                    .route
                    .checked_sub(1)
                    .and_then(|i| self.plan.routes.get(i as usize))
                else {
                    return Verdict::Dropped;
                };
                let Ok(index) = value.parse::<usize>() else {
                    return Verdict::AppRefused;
                };
                let word = if self.plan.str(route.detents).is_empty() {
                    session
                        .core()
                        .declaration(id)
                        .and_then(|site| {
                            exact_core_plan::native_tables::page_detents(
                                &self.plan,
                                &self.plan.node(exact_plan::NodesId(site)),
                            )
                        })
                        .and_then(|s| s.split_ascii_whitespace().nth(index))
                } else {
                    self.plan.sheet_stops(&route).nth(index)
                };
                let Some(word) = word else {
                    return Verdict::Dropped;
                };
                self.deliver_action(id, event_kind, Some(Value::str(word)), writes)
            }
            NativeEvent::Navigate => {
                let Some(id) = self.live_native_slot(target, true) else {
                    return Verdict::Dropped;
                };
                #[cfg(any(exact_reader_links, exact_reader_lost))]
                if matches!(
                    self.view.sites.site(session.core(), id),
                    Some((Kind::WebView, _))
                ) {
                    let scene = self.view.scene.snapshot();
                    let Some((_, source)) = scene.row::<exact_scene::WebViewSource>(target.node)
                    else {
                        return Verdict::Dropped;
                    };
                    let Some((event_kind, record)) = kinds::reader_navigation(request, value)
                    else {
                        return Verdict::AppRefused;
                    };
                    if session.handler(id, event_kind).is_none()
                        || !self.webview_source_matches(scene.header.session, target, source)
                    {
                        return Verdict::Dropped;
                    }
                    let waiting = (request >> 63 != 0).then(|| source.to_owned());
                    let (verdict, allow) =
                        self.deliver_reader_action(id, event_kind, record, writes);
                    if let Some(previous) = waiting {
                        let allow = allow
                            && verdict == Verdict::Accepted
                            && self.document_source(id).as_deref() == Some(previous.as_str());
                        #[cfg(all(exact_document_commands, not(exact_core_no_std)))]
                        let allow = allow && !self.reloads_page(target.node);
                        self.view.native_decision = NativeDecision::new(
                            request,
                            target.node,
                            target.generation,
                            u32::from(allow),
                        );
                    }
                    return verdict;
                }
                let link_target = session
                    .reader()
                    .get(id)
                    .and_then(|row| carried::target_prop(&row.properties));
                let verdict = match self.press_before_link(id, writes) {
                    Some(verdict) => verdict,
                    None => self.navigate_link(id, value, link_target.as_deref(), writes),
                };
                if verdict == Verdict::Accepted {
                    self.view.native_decision =
                        NativeDecision::new(request, target.node, target.generation, 0);
                }
                verdict
            }
            #[cfg(exact_mac_before_unload)]
            NativeEvent::Beforeunload => {
                self.dispatch_native_dialog(target, event_kind, request, value, writes)
            }
            NativeEvent::Activate
            | NativeEvent::Close
            | NativeEvent::Toggle
            | NativeEvent::RequestClose => {
                self.dispatch_native_dialog(target, event_kind, request, value, writes)
            }
            NativeEvent::Focus | NativeEvent::Blur => {
                let check = kind == NativeEvent::Focus;
                let id = self.live_native_slot(target, check);
                #[cfg(exact_mac_focus)]
                let id = id.or_else(|| self.recorded_blur(target, kind));
                let Some(id) = id else {
                    return Verdict::Dropped;
                };
                #[cfg(exact_mac_focus)]
                if self.view.sites.focus_bubbles {
                    if let Err(verdict) = self.observe_focus(id, check) {
                        return verdict;
                    }
                }
                let related = self.focus_other(submit::focus_wire(value), check);
                self.dispatch_focus(id, check, related, writes, Verdict::Accepted)
            }
            NativeEvent::LocalDrop
            | NativeEvent::LocalDropPreviewed
            | NativeEvent::LocalEnter
            | NativeEvent::LocalOver
            | NativeEvent::LocalLeave => {
                if request != 0 && !cfg!(any(test, exact_drag_results)) {
                    return Verdict::AppRefused;
                }
                let delivery = |event| {
                    let id = listener(event)?;
                    let reader = session.reader();
                    let row = reader.get(id)?;
                    let payload =
                        crate::native::local_drop(&row.properties, value, event, &self.plan)?;
                    Some((id, event, payload))
                };
                // A queued edit can disable the target or add the same member.
                // Only a receiver with an open preview still needs its leave.
                let Some((id, event, payload)) = delivery(event_kind).or_else(|| {
                    if kind == NativeEvent::LocalDropPreviewed {
                        delivery(EventKind::Dragleave)
                    } else {
                        None
                    }
                }) else {
                    return Verdict::Dropped;
                };
                let verdict = self.deliver_action(id, event, Some(payload), writes);
                #[cfg(any(test, exact_drag_results))]
                if request != 0 && event == EventKind::Drop && verdict == Verdict::Accepted {
                    self.window
                        .drops
                        .record(request, crate::transfer::operation(value).1);
                }
                verdict
            }
            #[cfg(any(test, exact_drag_results))]
            NativeEvent::DragEnd if request == 0 && !value.is_empty() => {
                let Some(id) = listener(event_kind) else {
                    return Verdict::Dropped;
                };
                let Some(record) = self.window.drops.ended(value) else {
                    return Verdict::AppRefused;
                };
                self.deliver_action(id, event_kind, Some(record), writes)
            }
            NativeEvent::DragStart | NativeEvent::DragEnd => {
                if request != 0 || !value.is_empty() {
                    return Verdict::AppRefused;
                }
                let Some(id) = listener(event_kind) else {
                    return Verdict::Dropped;
                };
                self.deliver_action(id, event_kind, None, writes)
            }
            NativeEvent::Load
            | NativeEvent::ImageError
            | NativeEvent::Message
            | NativeEvent::Submit => self.dispatch_content(target, kind, event_kind, value, writes),
            #[cfg(any(not(exact_core_product), exact_audio_reports))]
            NativeEvent::Play
            | NativeEvent::Pause
            | NativeEvent::Ended
            | NativeEvent::MediaError
            | NativeEvent::Seeked
            | NativeEvent::TimeUpdate
            | NativeEvent::Waiting
            | NativeEvent::Playing
            | NativeEvent::DurationChange
            | NativeEvent::RateChange => {
                self.dispatch_media(target, event_kind, request, value, writes)
            }
            #[cfg(any(not(exact_core_product), exact_video_picture))]
            NativeEvent::PictureEnter | NativeEvent::PictureLeave | NativeEvent::PictureError => {
                self.dispatch_media(target, event_kind, request, value, writes)
            }
            #[cfg(all(exact_host_appkit, exact_selection_events))]
            NativeEvent::RangeReplacement if request == 0 => {
                self.dispatch_text_edit(target, value, writes)
            }
            #[cfg(exact_selection_events)]
            NativeEvent::SelectionChange | NativeEvent::RangeReplacement => {
                self.dispatch_selection(target, event_kind, request, value, writes)
            }
            #[cfg(exact_geometry_observers)]
            NativeEvent::Resize | NativeEvent::Intersect | NativeEvent::Truncation => {
                self.observe(target, event_kind, request, value, writes)
            }
            #[cfg(exact_atom_press)]
            NativeEvent::AtomPress => {
                let Some(id) = listener(event_kind) else {
                    return Verdict::Dropped;
                };
                let reader = session.reader();
                let row = reader.get(id);
                let Some(event) = row.and_then(|r| carried::atoms::press(&r.properties, value))
                else {
                    return Verdict::Dropped;
                };
                self.deliver_action(id, event_kind, Some(event), writes)
            }
            NativeEvent::Refresh | NativeEvent::ScrollDragStart => {
                self.dispatch_scroll_action(target, event_kind, request, value, writes)
            }
            #[cfg(exact_reader_place)]
            NativeEvent::DocumentScroll => {
                let id = listener(event_kind).filter(|&id| {
                    matches!(
                        self.view.sites.site(session.core(), id),
                        Some((Kind::WebView, _))
                    )
                });
                let place = value.split_once(' ').and_then(|(left, top)| {
                    let place = [left.parse::<f64>().ok()?, top.parse::<f64>().ok()?];
                    place.iter().all(|v| v.is_finite()).then_some(place)
                });
                let (Some(id), Some(place)) = (id, place) else {
                    return Verdict::Dropped;
                };
                self.deliver_action_args(id, event_kind, &place.map(Value::Number), writes)
            }
            #[cfg(exact_scroll_drags)]
            NativeEvent::ScrollDragEnd => {
                self.dispatch_scroll_drag_end(target, request, value, writes)
            }
            #[cfg(exact_access_focus)]
            NativeEvent::AccessibilityFocus => self.move_access_focus(target, value, writes),
            #[cfg(any(exact_scroll_zoom, not(exact_core_product)))]
            NativeEvent::ZoomEnd => {
                let Some(id) = listener(event_kind) else {
                    return Verdict::Dropped;
                };
                let Some(args) = gesture_commit::parse_n(value, 3) else {
                    return Verdict::AppRefused;
                };
                if request != 0
                    || !(1.0..=f32::MAX as f64).contains(&args[0])
                    || !args[1..].iter().all(|n| (0.0..=1.0).contains(n))
                {
                    return Verdict::AppRefused;
                }
                self.deliver_action_args(
                    id,
                    event_kind,
                    &[args[0], args[1], args[2]].map(Value::Number),
                    writes,
                )
            }
            #[cfg(exact_snap_changes)]
            NativeEvent::ScrollSnapChange => {
                self.dispatch_snap_change(target, request, value, writes)
            }
            #[cfg(any(exact_host_appkit, exact_pointer_events))]
            NativeEvent::PointerUp | NativeEvent::PointerCancel => {
                self.dispatch_press_end(target, kind, value, writes)
            }
            #[cfg(any(not(exact_core_product), exact_composition))]
            NativeEvent::MarkedInput
            | NativeEvent::CompositionStart
            | NativeEvent::CompositionEnd => {
                let Some(id) = listener(event_kind) else {
                    return Verdict::Dropped;
                };
                if !matches!(
                    self.view.sites.site(session.core(), id),
                    Some((Kind::Field, _))
                ) {
                    return Verdict::Dropped;
                }
                if kind != NativeEvent::MarkedInput {
                    return self.composition(id, event_kind, request, value, writes);
                }
                if self.locked_field(id) {
                    return Verdict::Dropped;
                }
                let sample = self.prepare_input(Some(id));
                let result =
                    self.session
                        .as_mut()
                        .unwrap()
                        .dispatch_marked(id, Value::str(value), sample);
                self.finish_input(id, event_kind, None, result, writes)
            }
            #[cfg(any(
                not(exact_core_product),
                exact_file_error,
                all(exact_host_appkit, exact_mac_file_drops)
            ))]
            NativeEvent::FileError => {
                #[cfg(any(not(exact_core_product), all(exact_file_folders, exact_file_error)))]
                let reason = controls::import_failure(value);
                #[cfg(all(exact_core_product, not(all(exact_file_folders, exact_file_error))))]
                let reason = value.is_empty().then_some(controls::COPY_FAILED);
                let Some(reason) = reason else {
                    return Verdict::AppRefused;
                };
                if request != 0 {
                    return Verdict::AppRefused;
                }
                let Some(id) = listener(event_kind) else {
                    return Verdict::Dropped;
                };
                let file = matches!(
                    self.view.sites.site(session.core(), id),
                    Some((Kind::File, _))
                );
                let file_target = cfg!(any(
                    all(exact_host_appkit, exact_mac_file_drops),
                    exact_android_file_drops
                )) && session.reader().get(id).is_some_and(|row| {
                    crate::transfer::with_drop_policy(&row.properties, |policy, _| {
                        exact_core_plan::file_drop_filter(policy)
                    }) == Some(true)
                });
                if !file && !file_target {
                    return Verdict::Dropped;
                }
                if !file && !value.is_empty() {
                    return Verdict::AppRefused;
                }
                self.deliver_action_args(id, event_kind, &[Value::str(reason)], writes)
            }
            #[cfg(any(not(exact_core_product), exact_file_cancel))]
            NativeEvent::FileCancel => {
                if request != 0 || !value.is_empty() {
                    return Verdict::AppRefused;
                }
                let Some(id) = self.live_native_slot(target, true) else {
                    return Verdict::Dropped;
                };
                if !matches!(
                    self.view.sites.site(session.core(), id),
                    Some((Kind::File, _))
                ) {
                    return Verdict::Dropped;
                }
                self.cancel_file_pick(id, writes)
            }
            #[cfg(any(not(exact_core_product), exact_url_results))]
            NativeEvent::UrlResult => {
                if request != 0
                    || !matches!(
                        value.as_str(),
                        "available" | "unavailable" | "opened" | "failed"
                    )
                {
                    return Verdict::AppRefused;
                }
                let Some(id) = listener(event_kind) else {
                    return Verdict::Dropped;
                };
                self.deliver_action(id, event_kind, Some(Value::str(value)), writes)
            }
            NativeEvent::Contextmenu | NativeEvent::ControlInput | NativeEvent::ControlChange => {
                self.dispatch_native_control(target, kind, event_kind, value, writes)
            }
            #[cfg(exact_host_appkit)]
            NativeEvent::HistorySwipe => self.history_swipe(target, request, value, writes),
            #[cfg(exact_paste)]
            NativeEvent::Paste => {
                let Some(id) = listener(event_kind) else {
                    return Verdict::Dropped;
                };
                let generation = (cfg!(exact_paste_items)
                    && exact_core_plan::paste_items_required(&self.plan))
                .then(|| {
                    self.receiver
                        .epoch
                        .construction(self.view.scene.session())
                        .generation
                });
                let record = controls::clipboard_event(
                    value,
                    request,
                    cfg!(exact_paste_html) && exact_core_plan::paste_html_required(&self.plan),
                    generation,
                    exact_core_plan::relative_paths(&self.plan),
                );
                let Some(record) = record else {
                    return Verdict::AppRefused;
                };
                self.deliver_action(id, event_kind, Some(record), writes)
            }
            NativeEvent::Key => self.dispatch_native_key(target, request, value, writes),
            NativeEvent::HoverEnter | NativeEvent::HoverLeave => {
                let Some(id) = listener(event_kind) else {
                    return Verdict::Dropped;
                };
                self.dispatch_hover(target, id, kind, value, writes)
            }
            NativeEvent::ReorderDrop => self.dispatch_native_reorder_drop(target, value, writes),
            // Only the gesture parser admits the remaining native records.
            _ => self.dispatch_gesture(target, kind, event_kind, value, writes),
        }
    }

    pub(super) fn sample_turn_clock(&mut self) -> Option<f64> {
        #[cfg(not(exact_core_no_std))]
        if let Some(sample) = self.timing.arm.turn_sample {
            return Some(sample);
        }
        self.timing.clock.as_mut().map(|clock| clock())
    }
}

#[cfg(all(exact_native, exact_host_appkit))]
pub(crate) mod wheel;

#[path = "input_scroll.rs"]
pub(crate) mod input_scroll;

#[cfg(exact_native)]
#[path = "gesture_commit.rs"]
mod gesture_commit;
#[cfg(all(exact_native, exact_layout_pan))]
pub(super) use gesture_commit::pan_off;

#[cfg(any(
    exact_native,
    not(exact_core_product),
    exact_date_input,
    all(feature = "form-controls", not(exact_core_no_std))
))]
pub(super) mod controls;

#[cfg(all(not(exact_core_no_std), any(exact_native, not(exact_core_product))))]
mod back_guard;

#[cfg(exact_selection_events)]
mod selection;

#[cfg(feature = "contact-input")]
pub(crate) mod contact;

mod native_dialog;
