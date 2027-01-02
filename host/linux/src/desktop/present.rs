//! Shows a frame in its window.
use super::*;

impl WindowState {
    pub(super) fn present(&mut self, mut frame: Frame) -> Result<(), String> {
        self.mounts.finish_edit();
        #[cfg(feature = "origin")]
        if !self.mount_collection(&frame) {
            return Ok(());
        }
        let ground = self.ground.imp();
        self.receipt.set(frame.receipt);
        let title = frame.title.as_deref().unwrap_or(&self.name);
        if self.window.title().as_deref() != Some(title) {
            self.window.set_title(Some(title));
        }
        let turned = self.url != frame.url;
        if turned {
            // Another page starts at its top.
            self.groups.groups.places.turn();
            self.body.vadjustment().set_value(0.);
            self.body.hadjustment().set_value(0.);
            self.url = frame.url;
        }
        match frame.background {
            _ if cfg!(feature = "uniform") => (),
            Some(Background::Fills(fills)) => {
                ground
                    .node
                    .replace(Some(self.ground.fills(&fills, frame.size)));
                ground.fills.replace(Some((fills, frame.size)));
            }
            Some(Background::Pixels(pixels)) => {
                ground.shapes.borrow_mut().clear();
                ground.fills.take();
                self.set_background(pixels, frame.size)?;
            }
            None => (),
        }
        let ink = frame.palette.canvas_text();
        self.page_ink
            .apply(&self.fixed, format!("color: #{ink:08x};"));
        if frame.watch_focus {
            native::hover::follow_focus(self.window.upcast_ref());
        }
        if frame.pictured && !self.ground.imp().pictured.replace(true) {
            scroll::follow_page(&self.body, scroll::QUARTER, &self.input);
        }
        if frame.observed && !self.ground.imp().follows.replace(true) {
            scroll::follow_page(&self.body, 0., &self.input);
            self.layers.follow(&self.card, &self.input);
        }
        self.card.shown.set(frame.dialog.as_ref().map(|d| d.target));
        let stops = frame.dialog.as_mut().and_then(|d| d.stops.take());
        self.visit.set(frame.back);
        if let Some(back) = &self.back {
            back.set_visible(frame.back.is_some());
        }
        let modal_changed = frame.dialog.is_some() != self.card.is_open();
        if modal_changed && frame.dialog.is_some() {
            let mut shown = self.widgets.values();
            let row = shown.find_map(|n| n.scroll.as_ref()?.focused_row());
            self.groups.groups.cover(&self.window, row);
            // Entries and scrollable editors give focus to an inner widget.
            self.return_to = gtk4::prelude::GtkWindowExt::focus(&self.window)
                .filter(|widget| widget.is_ancestor(&self.body))
                .map(|widget| widget.downgrade());
            gtk4::prelude::GtkWindowExt::set_focus(&self.window, None::<&Widget>);
        }
        if let Some((dialog, modal)) = self
            .card
            .display(&self.body, frame.dialog.is_some())
            .zip(frame.dialog.as_ref())
        {
            let card = &dialog.card;
            if modal.alert {
                card.add_css_class("alert")
            } else {
                card.remove_css_class("alert")
            }
            let plain = || modal.palette.surface().unwrap_or_default();
            let css = modal.material.map_or_else(plain, |colour| format!(
                "background: linear-gradient(#{colour:08x}, #ffffff44), #fafafaf9; border-radius: {}px; box-shadow: 0 12px 36px #13192738;",
                modal.radius
            ));
            self.card_background.apply(card, css);
            card.set_label(
                (!modal.title.is_empty() && modal.material.is_none())
                    .then_some(modal.title.as_str()),
            );
            card.update_property(&[Property::Modal(true), Property::Label(&modal.title)]);
            dialog.content.set_size_request(modal.rect.w, modal.rect.h);
            let veil = modal
                .veil
                .map(|colour| format!("background: #{colour:08x};"));
            self.veil.apply(&dialog.backdrop, veil.unwrap_or_default());
            // It takes the focus and the keys when nothing in it does.
            native::name_node(card.upcast_ref(), modal.target);
            dialog.listen(modal, &self.mounts, &self.input);
            match &self.motion {
                Some(player) if modal.motion.is_some() => player.fade(modal, card.upcast_ref()),
                _ => card.set_opacity(modal.opacity.clamp(0., 1.).into()),
            }
        }
        let mut extent = (320, 360);
        let mut sidebar_height = 1;
        let mut mounts = Vec::new();
        let mut spots = HashMap::new();
        #[cfg(feature = "transfers")]
        self.transfers.reset(frame.receipt.id);
        let ordering = !frame.parts.is_empty();
        let mut parts = frame.parts;
        let mut old = refill(&mut self.widgets, self.spare.take(), frame.controls.len());
        if old.len() == 1 {
            if let Some(layer) = old.values().next().and_then(|n| n.scroll.as_ref()) {
                let from_layer = layer.collect_rows();
                old.extend(from_layer);
            }
        }
        old.extend(self.parked.drain());
        let focused = old
            .iter()
            .find_map(|(t, n)| native::front(&n.widget).has_focus().then_some(*t));
        let mut focus = None;
        let mut held = None;
        let mut autofocus = Vec::new();
        let mut siblings = native::Siblings::new();
        let mut headers = Vec::new();
        #[cfg(feature = "showcase")]
        let mut covered = std::collections::HashSet::new();
        #[cfg(all(feature = "canvas-trial", exact_canvas_draw))]
        if frame
            .projections
            .iter()
            .any(|l| matches!(l, canvas::Layer::Buttons(_)))
            && self
                .window
                .renderer()
                .is_none_or(|r| r.is::<gsk::CairoRenderer>())
        {
            return Err(
                "projected canvas buttons need a GTK renderer with perspective support".into(),
            );
        }
        let controls = frame.controls;
        #[cfg(feature = "commands")]
        let controls = if let Some(workspace) = &mut self.workspace {
            workspace.arrange(controls, frame.size, frame.dialog.is_some())?
        } else {
            controls
        };
        let groups = (frame.groups)
            .then(|| self.groups.groups.facts(&controls))
            .unwrap_or_default();
        let held_groups = &self.groups.groups;
        held_groups.hold(&controls, frame.dialog.is_some());
        let left = held_groups.hold_places(&self.window, focused, &controls);
        let left = left.filter(|place| !turned || !place.vacant());
        let had = gtk4::prelude::GtkWindowExt::focus(&self.window);
        self.layers.hold(had.as_ref());
        let recover = recovery::allowed(self.window.is_active(), &frame.aim, &controls);
        let replacements = focused
            .filter(|_| recover && !modal_changed)
            .and_then(|t| recovery::replacements(&old, t, &controls));
        let on = frame.aim.iter().find_map(|(node, aim)| match aim {
            crate::host::Aimed::TabOn(back) => Some((*node, *back)),
            _ => None,
        });
        let aim = native::aim::bind(frame.aim, &controls, frame.dialog.is_some(), &self.input);
        let mut pending: Option<scroll::NewRow> = None;
        let mut controls = controls.into_iter();
        self.pins.clear();
        while let Some(mut c) = controls.next() {
            #[cfg(feature = "custom-sidebar")]
            let in_sidebar = c.sidebar;
            #[cfg(not(feature = "custom-sidebar"))]
            let in_sidebar = false;
            if c.pinned {
                self.pins.shift(&mut c.rect);
            }
            if let Some(handle) = &mut c.handle {
                handle.deliveries = frame.receipt.deliveries;
            }
            #[cfg(feature = "showcase")]
            if c.parent.is_some_and(|p| covered.contains(&p)) {
                covered.insert(c.target);
                continue;
            }
            let ready = pending.take();
            let target = c.target;
            let popup = c.meta.popover.as_ref().is_some_and(|p| p.target.is_none());
            let reuse = old.get(&target).is_some_and(|w| w.reusable(&c));
            let mut attach_button = false;
            let mut native = if reuse {
                old.remove(&target).unwrap()
            } else {
                let mut new = Native::bind(
                    &c,
                    self.input.clone(),
                    self.serial.clone(),
                    &self.mounts,
                    None,
                    #[cfg(feature = "providers")]
                    &self.views,
                )?;
                if c.kind == Kind::Field {
                    #[cfg(all(feature = "canvas-trial", exact_canvas_draw))]
                    self.projected.watch(&new.widget, &c, &self.input);
                    self.editors.register(&new);
                }
                if c.meta.has_gesture {
                    let attach = self.gesture.ok_or("Linux gesture runner required")?;
                    new.rest = Some(attach(
                        &c,
                        &new.widget,
                        self.input.clone(),
                        frame.receipt.deliveries,
                        self.motion.as_ref().map(|m| m.dragged()),
                    )?);
                }
                if c.meta.interest.is_some() {
                    self.layers.watch_hint(&new.widget, target);
                }
                if popup {
                    self.layers.mount(&frame.layers, &new.widget, target);
                } else if ready.is_none() {
                    if native::button(&new.widget).is_some() {
                        attach_button = true;
                    } else {
                        let parent = self.container(c.parent, c.modal, in_sidebar);
                        let next = controls.as_slice().first();
                        pending = scroll::NewRow::put(parent, &new.widget, &c, next, &old);
                    }
                }
                new
            };
            let mut joins = !reuse;
            if reuse && !popup {
                let home = self.container(c.parent, c.modal, in_sidebar);
                let away = native.widget.parent();
                if away.as_ref() != Some(home.upcast_ref()) {
                    // A box or button that changes its role gets a new widget, and what it
                    // held moves there.
                    if let Some(away) = away.and_downcast::<Fixed>() {
                        held = held.or_else(|| {
                            let inside =
                                |w: &Widget| *w == native.widget || w.is_ancestor(&native.widget);
                            gtk4::prelude::GtkWindowExt::focus(&self.window).filter(inside)
                        });
                        let shown = old.values().chain(self.widgets.values());
                        let selected = disclosure::selections(shown.chain([&native]));
                        away.remove(&native.widget);
                        disclosure::reselect(selected);
                    }
                    self.editors.keep(&native);
                    home.put(&native.widget, 0., 0.);
                    native.parent = c.parent;
                    // The controls in a box that moves into a button need their clicks too.
                    for n in old.values() {
                        if n.widget.is_ancestor(&native.widget) {
                            disclosure::yield_clicks(&n.widget, n.kind);
                        }
                    }
                    joins = true;
                }
            }
            let motion = self.motion.as_ref().filter(|_| c.motion.is_some());
            native.unseen = motion.is_some_and(|m| m.hides(target, &native.widget));
            native.apply(&c, frame.edit, &mut self.sources);
            // GTK exposes buttons, including pickers, when they acquire a parent.
            if attach_button {
                self.container(c.parent, c.modal, in_sidebar).put(
                    &native.widget,
                    c.rect.x.into(),
                    c.rect.y.into(),
                );
            }
            if let Some(layer) = &native.scroll {
                let allow = self.widgets.is_empty()
                    && old.is_empty()
                    && c.port
                        .as_ref()
                        .is_some_and(|p| p.rows.is_some() && !p.across)
                    && !ordering
                    && !c.modal
                    && c.keys.is_none()
                    && c.parent.is_none();
                let program = c.port.as_ref().and_then(|p| p.program.as_ref());
                layer.project_rows(target, &mut controls, &self.input, allow, program, &mut old);
            }
            #[cfg(feature = "providers")]
            if let Some(child) = &mut native.child {
                child.apply(c.child_data()?.1)?;
            }
            let part = parts.remove(&target.node);
            let grip = matches!(part, Some(exact_core_engine::ReorderPart::Handle { .. }));
            let spot = places::Spot {
                at: groups::node(target),
                span: Default::default(),
                widget: native.widget.clone(),
                // `aria-hidden` hides a control from screen readers only.
                stops: c.enabled && !c.meta.negative_tab_index(),
                // The button of a grip and the rows that a list paints have no place of their own.
                holds: !grip && native.holds() && !native.paints_rows(),
            };
            let panel =
                || layers::PANELS && c.meta.popover.as_ref().is_some_and(|p| p.panel.is_some());
            if !popup || panel() {
                spots.insert(target.node, spot);
            }
            if popup {
                if let Some(motion) = &self.motion {
                    motion.place(&c, &native.widget);
                }
                self.widgets.insert(target, native);
                continue;
            }
            #[cfg(feature = "commands")]
            if let Some(workspace) = &self.workspace {
                workspace.observe(&c, &native.widget);
            }
            #[cfg(feature = "commands")]
            if let (Some(forms::Kept::Select(select)), Some(choices)) = (&native.kept, &c.choices) {
                select.update(choices.clone(), frame.receipt.id, &c.name);
            }
            #[cfg(feature = "transfers")]
            self.transfers.mount(&native.widget, &c);
            #[cfg(feature = "showcase")]
            if native.mount(&c) {
                covered.insert(target);
            }
            if let Some(part) = part {
                mounts.push(reorder::Mount {
                    target,
                    widget: native.widget.clone(),
                    rect: c.rect,
                    name: c.name.clone(),
                    opacity: native::hover::widget_opacity(&c),
                    part,
                });
            }
            let container = self.container(c.parent, c.modal, in_sidebar);
            if let Some(rest) = &native.rest {
                rest.settle(gesture::Origin {
                    pose: photo::Pose::from_control(&c)?,
                    deliveries: frame.receipt.deliveries,
                });
            }
            if let Some(row) = ready {
                row.show(container, &native.widget, c.rect);
            } else if let Some(rest) = &native.rest {
                rest.show(container, &native.widget);
            } else if pending.is_none() {
                place(container, &native.widget, c.rect);
            }
            if let Some(motion) = &self.motion {
                motion.place(&c, &native.widget);
            }
            native::record(&mut siblings, container, &native.widget);
            if joins && c.parent.is_some() {
                disclosure::yield_clicks(&native.widget, c.kind);
            }
            if let Some(sticky) = c.sticky {
                if let Some(port) = self
                    .widgets
                    .get(&sticky.owner)
                    .and_then(|w| w.scroll.as_ref())
                {
                    port.pin(&native.widget, c.rect, sticky);
                    headers.push(native.widget.clone());
                }
            }
            if c.pinned {
                self.pins.add(&native.widget);
            } else if !c.modal && c.parent.is_none() {
                if in_sidebar {
                    sidebar_height = sidebar_height.max(c.rect.y.saturating_add(c.rect.h));
                } else {
                    extent.0 = extent.0.max(c.rect.x.saturating_add(c.rect.w));
                    extent.1 = extent.1.max(c.rect.y.saturating_add(c.rect.h));
                }
            }
            if !reuse
                && c.enabled
                && !c.hidden
                && c.modal == frame.dialog.is_some()
                && c.kind == Kind::Field
                && c.meta.preferences.as_ref().is_some_and(|p| p.autofocus)
            {
                autofocus.push(
                    native::editor(&native.widget)
                        .map_or_else(|| native.widget.clone(), |view| view.upcast()),
                );
            }
            // A tab change gives the surviving buttons new input identities, and a button
            // whose parent changes gets a new widget.
            // Restore the keyboard target when the authored node survives.
            if !modal_changed
                && c.enabled
                && (!c.hidden || replacements.is_none())
                && !reuse
                && focused.is_some_and(|old| {
                    old.node == target.node && old.generation == target.generation
                })
            {
                focus = Some(native.widget.clone());
            }
            self.widgets.insert(target, native);
        }
        #[cfg(all(feature = "canvas-trial", exact_canvas_draw))]
        self.projected
            .present(&self.window, frame.projections, &self.widgets)?;
        #[cfg(feature = "commands")]
        if let Some(menus) = self.commands.as_mut() {
            menus.update(frame.commands, &self.widgets);
        }
        #[cfg(feature = "commands")]
        self.unshown
            .follow(&self.window, frame.unshown, &self.input);
        #[cfg(feature = "providers")]
        if self.window.is_active() && frame.dialog.is_none() {
            for mut command in frame.view_commands {
                for child in self.widgets.values_mut().filter_map(|n| n.child.as_mut()) {
                    if child.dispatch(&mut command) {
                        break;
                    }
                }
            }
        }
        details::relate(&mut self.details, frame.details, &self.widgets);
        self.actions.show(frame.actions, &self.widgets);
        self.active.show(frame.active, &self.widgets);
        let folded = frame.folded;
        // The focus in content that closes goes to the button that opens it again.
        let opener = gtk4::prelude::GtkWindowExt::focus(&self.window)
            .filter(|_| !folded.is_empty())
            .and_then(|w| {
                let holds = |n: &Native| w == n.widget || w.is_ancestor(&n.widget);
                // A box around the section can leave with it, and holds the focus too.
                let node = old
                    .iter()
                    .find_map(|(t, n)| folded.get(&t.node).filter(|_| holds(n)))?;
                let opener = self.widgets.iter().find(|(t, _)| t.node == *node)?;
                Some(opener.1.widget.clone()).filter(|w| w.is_sensitive())
            });
        self.parked = old
            .extract_if(|t, n| n.holds_text() && folded.contains_key(&t.node))
            .collect();
        if let Some(motion) = self.motion.as_ref().filter(|_| !frame.lost.is_empty()) {
            motion.lose(&frame.lost);
        }
        self.leave(&mut old, frame.visits, &folded);
        let vacant = left.is_some_and(|place| place.vacant());
        // A list has taken the focus of its own row by now.
        let still = || gtk4::prelude::GtkWindowExt::focus(&self.window) == had;
        if vacant && still()
            || focused.is_some_and(|t| !self.widgets.contains_key(&t))
                && native::aim::focuses(&aim, &self.widgets)
        {
            // GTK would give the focus to another control, and scroll to it. Tab goes on from
            // the place, and the action's own `focus` comes once the frame is drawn.
            gtk4::prelude::GtkWindowExt::set_focus(&self.window, None::<&Widget>);
        }
        let selected = (!self.parked.is_empty())
            .then(|| disclosure::selections(self.parked.values().chain(self.widgets.values())));
        let kept = self.parked.values().map(|n| &n.widget);
        let retiring = old.values().map(|n| &n.widget).chain(kept);
        native::restack(siblings, retiring, &self.layers.root, &self.editors);
        if let Some(selected) = selected {
            disclosure::reselect(selected);
        }
        self.mounts.retire(&old, &self.widgets);
        self.groups.groups.show(groups, &self.widgets);
        let order = frame.order.iter().filter_map(|&(id, span)| {
            let spot = spots.get(&id)?.clone();
            Some(places::Spot { span, ..spot })
        });
        self.groups.groups.places.arrange(order.collect());
        if let Some(motion) = &self.motion {
            motion.lift(frame.lifted, &self.widgets);
            motion.commit(frame.receipt.revision);
            for (target, native) in &self.widgets {
                if let Some(held) = native.rest.as_ref().and_then(|rest| rest.held()) {
                    motion.dragged()(
                        *target,
                        held.offset.map(f64::from),
                        held.swipe.unwrap_or_default(),
                    );
                }
            }
        }
        // The window can place a control before the box that hides it, so ask now.
        let autofocus = autofocus.into_iter().find(|w| !native::concealed(w));
        self.spare = recycle(old, self.widgets.len());
        #[cfg(feature = "uniform")]
        {
            let dialog = frame.dialog.as_ref().map(|modal| modal.target.node);
            let over = (dialog, &*self.card);
            self.stages.present(frame.sheets, over, &self.widgets);
        }
        self.sources.retire();
        for header in headers {
            if let Some(parent) = header.parent() {
                header.insert_before(&parent, None::<&Widget>);
            }
        }
        if frame.blur.is_some_and(|field| self.editors.owns(field)) {
            gtk4::prelude::GtkWindowExt::set_focus(&self.window, None::<&Widget>);
            held = None;
        }
        // A new dialog gives the focus to its first control that can take it, or takes it itself.
        let first = stops.filter(|_| focus.is_none()).map(|stops| {
            let mut stops = stops.iter().filter_map(|target| {
                let own = self.widgets.get(target).map(|n| n.widget.clone());
                let (at, shown, widget) = match own {
                    Some(widget) => (*target, widget.clone(), widget),
                    None => {
                        let word = native::aim::shown_word(&self.widgets, *target)?;
                        let text = word.parent()?;
                        (native::target(&text)?, text, word)
                    }
                };
                // `can-focus` does not tell of a label that is hidden.
                let motion = self.motion.as_ref();
                let hides = motion.is_some_and(|m| m.hides(at, &shown));
                native::stop(&widget).filter(|_| !hides)
            });
            stops.next()
        });
        let menu_focus = (self.layers).update(frame.layers, &self.widgets, autofocus.is_some());
        // A menu whose item opens the dialog would give the focus back to the page behind it.
        let menu_focus = menu_focus.filter(|_| first.is_none());
        if let Some(widget) = menu_focus {
            layers::refocus_in_place(&widget);
        } else if let Some(None) = first {
            // Tab does not come to the dialog, so its card is not focusable.
            let card = self.card.popup().ancestor(gtk4::Frame::static_type());
            gtk4::prelude::RootExt::set_focus(&self.window, card.as_ref());
        } else if let Some(widget) = first.flatten().or(autofocus).or(focus).or(opener).or(held) {
            layers::refocus(&widget);
        } else if modal_changed && frame.dialog.is_none() {
            if let Some(widget) = self
                .return_to
                .take()
                .and_then(|weak| weak.upgrade())
                .filter(|w| {
                    let shows = w.is_visible() && !places::hidden(w);
                    w.is_ancestor(&self.body) && shows && w.is_sensitive()
                })
                .or_else(|| {
                    // The action's own `focus` comes once the frame is drawn.
                    let aimed = native::aim::focuses(&aim, &self.widgets);
                    self.groups.groups.neighbour().filter(|_| !aimed)
                })
            {
                layers::refocus(&widget);
            }
        } else {
            let recovered = replacements.into_iter().flatten().any(|target| {
                self.widgets.get(&target).is_some_and(|n| {
                    !n.hidden() && n.widget.is_sensitive() && n.widget.grab_focus()
                })
            });
            if !recovered
                && !vacant
                && frame.dialog.is_none()
                && focused.is_some_and(|old| !self.widgets.contains_key(&old))
            {
                if let Some(back) = self.back.as_ref().filter(|b| b.is_visible()) {
                    back.grab_focus();
                }
            }
        }
        let closed = modal_changed && frame.dialog.is_none();
        self.groups
            .groups
            .settle_places(&self.window, left, closed, recover);
        if let Some((group, back)) = on {
            self.groups.groups.tab_on(&self.window, group, back);
        }
        #[cfg(feature = "reader")]
        for (node, ask) in frame.asks {
            let mut shown = self.widgets.iter_mut();
            if let Some((_, native)) = shown.find(|(target, _)| target.node == node) {
                native.ask(ask);
            }
        }
        #[cfg(feature = "videos")]
        for (node, second) in frame.seeks {
            let mut shown = self.widgets.iter();
            let shown = shown.find(|(target, _)| target.node == node);
            if let Some(view) = shown.and_then(|(_, n)| n.widget.downcast_ref::<video::View>()) {
                view.seek(second);
            }
        }
        for (target, urgent, message) in frame.live {
            use gtk4::AccessibleAnnouncementPriority::{High, Medium};
            if let Some(native) = self.widgets.get(&target) {
                announce(&native.widget, &message, if urgent { High } else { Medium });
            }
        }
        #[cfg(feature = "commands")]
        if frame.unselect {
            let labels = self
                .widgets
                .values()
                .filter_map(|n| inline::label(&n.widget));
            labels.for_each(|label| label.select_region(0, 0));
        }
        #[cfg(feature = "popover-commands")]
        if !aim.is_empty() {
            self.layers.await_scroll();
        }
        ground.aim.replace(native::aim::mount(
            &self.widgets,
            &self.editors,
            aim,
            frame.edit,
            &self.input,
        ));
        if let Some(update) = &self.reorder {
            update(mounts, frame.receipt);
        }
        self.ground.set_size_request(extent.0, extent.1);
        #[cfg(feature = "custom-sidebar")]
        if let Some(sidebar) = &self.sidebar {
            sidebar.scroll.set_visible(frame.has_sidebar);
            let face = frame.palette.surface().unwrap_or_default();
            sidebar.face.borrow_mut().apply(&sidebar.scroll, face);
            sidebar
                .ground
                .set_size_request(sidebar::MIN_WIDTH, sidebar_height);
        }
        ground.drawn.set(false);
        let receipt = Some(frame.receipt.id);
        #[cfg(feature = "origin")]
        let receipt = receipt.filter(|_| ground.can_present());
        ground.pending.set(receipt);
        self.ground.queue_draw();
        #[cfg(feature = "tray")]
        if let Some(tray) = &mut self.tray {
            tray.update(frame.status, frame.receipt.id);
        }
        if frame.expedite {
            native::draw_input(self.window.upcast_ref());
        }
        Ok(())
    }
}
