//! What a presenter reports of a node: gestures, typed and marked text, focus, sizes and pointers.
use super::*;

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    pub fn terminal_reorders(&self) -> Vec<ReorderPart> {
        let Some(session) = self.session.as_ref() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        reorder::collect_reorder(
            &session.style_reader(),
            &session.reader(),
            &self.view.numbers,
            |slot| {
                self.view
                    .sites
                    .site(session.core(), slot)
                    .map(|(_, site)| site)
            },
            |part, _| out.push(part),
        );
        out
    }

    pub fn terminal_reorder(
        &mut self,
        node: u32,
        generation: u32,
        payload: &str,
    ) -> Result<(), String> {
        let Some((target, args)) = exact_scene::parse_reorder_drop_payload(payload)
            .and_then(|p| self.prepare_drop(node, generation, p))
        else {
            return Ok(());
        };
        self.companion_dispatch_at(target, EventKind::Reorderdrop, None, &args)
    }

    pub fn terminal_gesture(
        &mut self,
        node: u32,
        event: EventKind,
        args: &[Value],
    ) -> Result<(), String> {
        use EventKind::*;
        match (event, args) {
            (Swipeleft | Swiperight | Longpress, [])
            | (Dblclick, [Value::Record(_)])
            | (Transformrelease, [_, _, _, _, _, _])
            | (Panrelease, [_, _, Value::Record(_)])
            | (Detentrelease | Heightrelease, [_, _]) => {
                self.companion_dispatch(node, event, None, args)
            }
            _ => Err("invalid companion gesture".into()),
        }
    }

    /// Run the `pan` of an element with a distance, or its `panrelease` with a velocity. A
    /// `pancancel` without an action is a `panrelease` at rest.
    #[cfg(feature = "pointer-events")]
    pub fn terminal_pan(
        &mut self,
        node: u32,
        event: EventKind,
        values: [f32; 2],
    ) -> Result<(), String> {
        let Some((session, slot)) = self.mounted_node(node) else {
            return Ok(());
        };
        let (event, values) = match event {
            EventKind::Pancancel if session.handler(slot, event).is_some() => {
                return self.companion_dispatch(node, event, None, &[]);
            }
            EventKind::Pancancel => (EventKind::Panrelease, [0.; 2]),
            EventKind::Pan | EventKind::Panrelease => (event, values),
            _ => return Err("invalid companion pan".into()),
        };
        let values = values.map(|v| Value::Number(v.into()));
        self.companion_dispatch(node, event, None, &values)
    }

    // Text delivery already falls back to change when there is no input
    // handler. Only a field with both handlers needs a separate commit.
    pub fn terminal_needs_commit(&self, node: u32) -> bool {
        self.mounted_node(node).is_some_and(|(session, slot)| {
            session.handler(slot, EventKind::Input).is_some()
                && session.handler(slot, EventKind::Change).is_some()
        })
    }

    pub fn terminal_composition_start(&mut self, node: u32, text: &str) -> Result<(), String> {
        let Some((session, slot)) = self.mounted_node(node) else {
            return Ok(());
        };
        let kind = EventKind::Compositionstart;
        if session.handler(slot, kind).is_none() || self.locked_field(slot) {
            return Ok(());
        }
        self.companion_dispatch_at(
            slot,
            kind,
            None,
            &[Value::str(text), Value::record(vec![Value::str("")])],
        )
    }

    /// Whether the field hears `paste`, and then whether its action reads the HTML.
    pub fn terminal_pastes(&self, node: u32) -> Option<bool> {
        let (session, slot) = self.mounted_node(node)?;
        session.handler(slot, EventKind::Paste)?;
        Some(exact_core_plan::paste_html_required(&self.plan))
    }

    /// `html` counts only where an action reads it. No file comes with the text.
    pub fn terminal_paste(
        &mut self,
        node: u32,
        text: &str,
        html: Option<&str>,
    ) -> Result<(), String> {
        let Some(reads_html) = self.terminal_pastes(node) else {
            return Ok(());
        };
        let (_, slot) = self.mounted_node(node).expect("a field that hears `paste`");
        if self.locked_field(slot) {
            return Ok(());
        }
        let mut fields = vec![Value::str(text), Value::list(vec![])];
        if reads_html {
            fields.push(html.map_or(Value::NONE, |html| Value::some(Value::str(html))));
        }
        let event = Value::record(fields);
        self.companion_dispatch_at(slot, EventKind::Paste, Some(event), &[])
    }

    pub fn terminal_marked(&mut self, node: u32, text: &str) -> Result<(), String> {
        let Some((_, slot)) = self.mounted_node(node) else {
            return Ok(());
        };
        if self.edit_kind(slot) != Some(EventKind::Input) {
            return self.terminal_change(node, text);
        }
        if self.locked_field(slot) {
            return Ok(());
        }
        self.sync_geometry_frames();
        let session = self.session.as_mut().expect("mounted field");
        let changed = session
            .dispatch_marked(slot, Value::str(text), None)
            .map_err(|e| format!("marked input failed: {e:?}"))?;
        self.after_companion_event(&changed);
        Ok(())
    }

    pub fn terminal_change(&mut self, node: u32, text: &str) -> Result<(), String> {
        if (self.mounted_node(node)).is_some_and(|(_, id)| self.locked_field(id)) {
            return Ok(());
        }
        self.companion_event(node, EventKind::Change, Some(Value::str(text)))
    }

    /// `other` is the node and generation of the other element of the move.
    pub fn terminal_focus(
        &mut self,
        node: u32,
        entered: bool,
        other: Option<(u32, u32)>,
    ) -> Result<(), String> {
        let Some((_, id)) = self.mounted_node(node) else {
            return Ok(());
        };
        let route = self
            .focus_route(id, entered, self.focus_other(other, entered))
            .map_err(|e| format!("invalid focus target: {e:?}"))?;
        for (slot, event, payload) in route {
            if self.focus_listener_live(slot) {
                self.companion_dispatch_at(slot, event, payload, &[])?;
            }
        }
        Ok(())
    }

    /// For displays that admit one permanent root listener.
    pub fn dispatch_before_unload(&mut self) -> Result<bool, String> {
        let event = exact_plan::EventKind::Beforeunload;
        let Some(slot) = self.view.sites.roots.iter().copied().find(|&root| {
            self.session
                .as_ref()
                .is_some_and(|s| s.handler(root, event).is_some())
        }) else {
            return Ok(false);
        };
        self.companion_dispatch_at(slot, event, None, &[])?;
        Ok(true)
    }

    pub fn terminal_context_menu(&mut self, node: u32) -> Result<(), String> {
        self.companion_event(node, EventKind::Contextmenu, None)
    }

    /// Run a `contextmenu` action, which can take the record of the request.
    #[cfg(feature = "pointer-events")]
    pub fn terminal_menu_request(
        &mut self,
        node: u32,
        request: &exact_engine_api::MenuRequest,
    ) -> Result<(), String> {
        let Some(record) = self.menu_record(node, request) else {
            return Ok(());
        };
        self.companion_dispatch(node, EventKind::Contextmenu, None, &[record])
    }

    pub fn terminal_hover(
        &mut self,
        node: u32,
        bounds: Option<[f32; 4]>,
        crossing: Option<&exact_engine_api::Crossing>,
    ) -> Result<(), String> {
        let args = self.hover_args(node, bounds, crossing);
        self.companion_dispatch(node, EventKind::Hover, None, &args)
    }

    /// Report that an element entered or left its viewport.
    #[cfg(feature = "intersections")]
    pub fn terminal_intersect(
        &mut self,
        node: u32,
        inside: bool,
        ratio: f64,
    ) -> Result<(), String> {
        let entry = crate::intersections::entry(inside, ratio);
        self.companion_dispatch(node, EventKind::Intersect, None, &[entry])
    }

    /// Report the current size of an element to its `resize` action.
    #[cfg(feature = "box-sizes")]
    pub fn terminal_resize(&mut self, node: u32) -> Result<(), String> {
        let Some(content) = self.content_box(node) else {
            return Ok(());
        };
        let args = crate::content_box::arguments(content);
        self.companion_dispatch(node, EventKind::Resize, None, &args)
    }

    /// Send a mouse event to the element that the host chose.
    #[cfg(feature = "pointer-events")]
    pub fn terminal_pointer(
        &mut self,
        node: u32,
        event: EventKind,
        sample: PointerSample,
        moved: [f32; 2],
        captured: bool,
    ) -> Result<(), String> {
        let button = match event {
            EventKind::Pointerdown | EventKind::Pointerup | EventKind::Pointercancel => 0.,
            EventKind::Pointermove => -1.,
            _ => return Err("invalid companion pointer event".into()),
        };
        // A mouse without a pressure sensor reports 0.5 while a button is down.
        let (buttons, pressure) = if sample.pressed { (1., 0.5) } else { (0., 0.) };
        let session = self.session.as_ref().ok_or("no session")?;
        let target = || {
            if captured {
                self.view.numbers.resolve(&session.reader(), node)
            } else {
                self.under(node, sample.border)
            }
        };
        let facts = session.pointer_facts(
            target,
            moved.map(f64::from),
            sample.border.map(f64::from),
            sample.modifiers,
        );
        let record = crate::input::pointer_record(
            ("mouse", 1.),
            sample.border.map(f64::from),
            sample.client.map(f64::from),
            button,
            buttons,
            pressure,
            sample.modifiers,
            facts,
        );
        self.companion_dispatch(node, event, None, &[record])
    }

    /// Tell the capture listeners around a press of the mouse, and then the nearest `pointerdown`.
    /// The result is the innermost element that hears the pointer, and so the end of the press. The
    /// outer `None` is a press with no capture listener around it, which the host tells the element
    /// that holds it.
    #[cfg(feature = "pointer-events")]
    pub fn terminal_press(
        &mut self,
        node: u32,
        sample: PointerSample,
    ) -> Result<Option<Option<u32>>, String> {
        let press = crate::input::down_route::Press {
            pointer: "mouse",
            pressure: 0.5,
            border: sample.border,
            client: sample.client,
            modifiers: sample.modifiers,
        };
        let heard = self.hear_press(node, &press, |engine, slot, event, record| {
            engine.companion_dispatch_at(slot, event, None, &[record])
        })?;
        let number = |slot| self.view.numbers.held(slot);
        Ok(heard.map(|heard| heard.keeper.and_then(number)))
    }

    /// Runs the action of a canvas for a text that its surface sent, or for why it ended.
    pub fn surface_event(
        &mut self,
        node: u32,
        generation: u32,
        ended: bool,
        text: &str,
    ) -> Result<(), String> {
        if self.surface_name(node, generation).is_none() {
            return Ok(());
        }
        let event = if ended {
            EventKind::Error
        } else {
            EventKind::Message
        };
        self.companion_event(node, event, Some(Value::str(text)))
    }

    #[cfg(feature = "desktop-capture")]
    pub fn surface_capture(
        &mut self,
        node: u32,
        generation: u32,
        path: &str,
        [w, h]: [u32; 2],
        error: &str,
        message: &str,
    ) -> Result<(), String> {
        if self.surface_name(node, generation).is_none() {
            return Ok(());
        }
        self.companion_event(
            node,
            EventKind::Capture,
            Some(Value::record(vec![
                Value::str(path),
                Value::Number(w.into()),
                Value::Number(h.into()),
                Value::str(error),
                Value::str(message),
            ])),
        )
    }
}
