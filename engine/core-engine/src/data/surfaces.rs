use super::*;
#[cfg(not(exact_core_no_std))]
use exact_core_plan::SurfaceColour;

/// A host keeps this request until the world answers or the mount closes.
#[cfg(exact_world_models)]
pub struct ModelSend {
    capability: Capability,
    name: Option<String>,
    canvas: Option<(u32, u32)>,
    pub place: String,
    /// An unload has no URL.
    pub url: Option<String>,
}

#[cfg(exact_world_models)]
impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    pub(crate) fn collect_models(&mut self) {
        use exact_plan::{LOAD_MODEL_SEND, UNLOAD_MODEL_SEND};
        if !DATA || self.authored_test() {
            return;
        }
        let Some(session) = self.session.as_mut() else {
            return;
        };
        let mut calls = session.take_calls_to(LOAD_MODEL_SEND);
        calls.extend(session.take_calls_to(UNLOAD_MODEL_SEND));
        // A single action can clear a place and then load its replacement.
        calls.sort_unstable_by_key(|issued| issued.capability.ticket());
        for issued in calls {
            let capability = self.capability(issued.capability);
            let args = Value::from_bytes(&issued.call.args);
            let decoded = args.as_ref().ok().and_then(|args| {
                let Value::List(fields) = args else {
                    return None;
                };
                match (issued.call.source.as_str(), fields.as_slice()) {
                    (LOAD_MODEL_SEND, [name, place, url]) => {
                        Some((name.as_str()?, place.as_str()?, Some(url.as_str()?)))
                    }
                    (UNLOAD_MODEL_SEND, [name, place]) => {
                        Some((name.as_str()?, place.as_str()?, None))
                    }
                    _ => None,
                }
            });
            let name = decoded.map(|(name, ..)| name.to_owned());
            let canvas = name.as_deref().and_then(|name| self.named_canvas(name));
            self.window
                .surface_messages
                .push(SurfaceCommand::Model(Box::new(ModelSend {
                    capability,
                    name,
                    canvas,
                    place: decoded
                        .map(|(_, place, _)| place.to_owned())
                        .unwrap_or_default(),
                    url: decoded.and_then(|(_, _, url)| url.map(str::to_owned)),
                })));
        }
    }

    /// Drain in issue order. A missing target still needs an answer.
    pub fn pop_model_send(&mut self) -> Option<Box<ModelSend>> {
        let commands = &mut self.window.surface_messages;
        commands
            .extract_if(.., |c| matches!(c, SurfaceCommand::Model(_)))
            .next()
            .map(|command| match command {
                SurfaceCommand::Model(send) => send,
                _ => unreachable!(),
            })
    }

    /// Check both the mutation owner and the original mount before dispatch.
    pub fn model_target(&self, send: &ModelSend) -> Option<(u32, u32)> {
        self.check_reply_admitted(&send.capability).ok()?;
        self.model_mount(send)
    }

    fn model_mount(&self, send: &ModelSend) -> Option<(u32, u32)> {
        let (node, generation) = send.canvas?;
        (self.surface_name(node, generation)? == send.name.as_deref()?)
            .then_some((node, generation))
    }

    pub fn answer_model(&mut self, send: Box<ModelSend>, answer: Result<bool, String>) -> Verdict {
        self.answer_model_with_clips(send, answer.map(|shown| shown.then(Vec::new)))
    }

    /// None clears the place. A still model has an empty list of animations.
    /// A replacement canvas cannot answer for the earlier mount.
    pub fn answer_model_with_clips(
        &mut self,
        send: Box<ModelSend>,
        answer: Result<Option<Vec<(String, f64)>>, String>,
    ) -> Verdict {
        let result = match send.name.as_deref() {
            None => Err(CallFailure::new(
                CallFailureKind::BadArguments,
                "Pass a canvas name, a place and, for a load, a URL.",
            )),
            Some(name) if send.canvas.is_none() => Err(CallFailure::new(
                CallFailureKind::Unavailable,
                format!("Show game canvas `{name}` before loading or clearing a model."),
            )),
            Some(name) if self.model_mount(&send).is_none() => {
                let mut message =
                    format!("Game canvas `{name}` closed before the request finished.");
                if let Err(why) = answer {
                    message.push(' ');
                    message.push_str(&why);
                }
                Err(CallFailure::new(CallFailureKind::Unavailable, message))
            }
            Some(_) => answer
                .map(|clips| {
                    let shown = Value::Bool(clips.is_some());
                    let ty = self
                        .session
                        .as_ref()
                        .and_then(|s| s.call_type(send.capability.record));
                    if !ty.is_some_and(|ty| {
                        self.plan.str(self.plan.type_(ty).name) == exact_plan::LOADED_MODEL
                    }) {
                        return shown.to_bytes();
                    }
                    let clips = clips
                        .unwrap_or_default()
                        .into_iter()
                        .map(|(name, duration)| {
                            Value::record(vec![Value::from(name), Value::Number(duration)])
                        });
                    Value::record(vec![shown, Value::list(clips.collect())]).to_bytes()
                })
                .map_err(|why| CallFailure::new(CallFailureKind::Unavailable, why)),
        };
        self.deliver(&send.capability, Reply::Called(result))
    }
}

/// Keep the capability with its canvas until the host drains the turn.
pub(crate) enum SurfaceCommand {
    #[cfg(exact_world_models)]
    Model(Box<ModelSend>),
    Post(SurfaceMessage),
    #[cfg(exact_world_motion)]
    Motion {
        canvas: Option<(u32, u32)>,
        capability: Box<Capability>,
    },
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    fn posts(&mut self) -> impl Iterator<Item = SurfaceMessage> + '_ {
        self.window
            .surface_messages
            .extract_if(.., |c| matches!(c, SurfaceCommand::Post(_)))
            .map(|command| match command {
                #[cfg(exact_world_models)]
                SurfaceCommand::Model(_) => unreachable!(),
                SurfaceCommand::Post(message) => message,
                #[cfg(exact_world_motion)]
                SurfaceCommand::Motion { .. } => unreachable!(),
            })
    }

    /// Drains queued `postMessage(text, target)` commands in FIFO order (LLP 1221.000 D4.3).
    pub fn take_surface_messages(&mut self) -> Vec<SurfaceMessage> {
        self.posts().collect()
    }

    /// The arguments that a mounted canvas passes its surface now: for each its name, its type
    /// and its value, each a little-endian `u32` length and that many bytes.
    #[cfg(not(exact_core_no_std))]
    pub fn surface_args(&self, node: u32, generation: u32) -> Option<Vec<u8>> {
        self.surface_args_with(node, generation, &mut |_| None)
    }

    /// Resolve each colour at this canvas, after checking its generation.
    #[cfg(not(exact_core_no_std))]
    fn surface_args_with(
        &self,
        node: u32,
        generation: u32,
        colour: &mut dyn FnMut(SurfaceColour<'_>) -> Option<[u8; 4]>,
    ) -> Option<Vec<u8>> {
        let session = self.session.as_ref()?;
        let slot = session.shown_target(&self.view.numbers, node, generation)?;
        let shown = session.evaluate_canvas_surfaces(&[slot], &self.surface_names());
        let (.., names, values) = shown.into_iter().find(|(canvas, ..)| *canvas == slot)?;
        self.surface_fields(slot, &names, &values, colour)
    }

    /// The arguments with each colour resolved by what `read` answers for the canvas's place:
    /// for 0 whether it is dark, for `u32::MAX` a local accent, and for any other key the scene
    /// role of that number. A colour is RGBA, and a larger number stands for none.
    #[cfg(not(exact_core_no_std))]
    pub fn placed_surface_args(
        &self,
        node: u32,
        generation: u32,
        read: impl FnMut(u32) -> u64,
    ) -> Option<Vec<u8>> {
        self.placed_surface_args_with(node, generation, read, None, |_| None)
    }

    /// As `placed_surface_args`, with a host lookup for platform colours. A missing
    /// name or asset uses the fallback in the scheme of this canvas.
    #[cfg(not(exact_core_no_std))]
    pub fn placed_surface_args_with(
        &self,
        node: u32,
        generation: u32,
        mut read: impl FnMut(u32) -> u64,
        host: Option<&str>,
        mut platform: impl FnMut(&str) -> Option<u32>,
    ) -> Option<Vec<u8>> {
        self.surface_args_with(node, generation, &mut |colour| {
            if colour.value.eq_ignore_ascii_case("AccentColor") {
                if let Ok(accent) = u32::try_from(read(u32::MAX)) {
                    return Some(accent.to_be_bytes());
                }
            }
            let value = colour.own.as_ref().unwrap_or(&colour.value);
            if let Some(rgba) = host
                .and_then(|host| exact_core_plan::platform_name(value, host))
                .and_then(&mut platform)
            {
                return Some(rgba.to_be_bytes());
            }
            let dark = read(0) != 0;
            if let Some(rgba) = exact_core_plan::scheme_colour(value, dark) {
                return Some(rgba.to_be_bytes());
            }
            let id = exact_core_plan::surface_role(value)?;
            let role = &exact_schema::COLOR_ROLES[id];
            let fallback = if dark { role.dark } else { role.light };
            Some(
                u32::try_from(read(id as u32 + 1))
                    .unwrap_or(fallback)
                    .to_be_bytes(),
            )
        })
    }

    #[cfg(not(exact_core_no_std))]
    fn surface_names(&self) -> alloc::collections::BTreeSet<String> {
        let surfaces = self.plan.surfaces.iter();
        surfaces.map(|s| self.plan.str(s.name).to_owned()).collect()
    }

    /// Each mounted canvas that names a surface, in document order: its node, its generation, the
    /// name, and what [`surface_args`](Self::surface_args) answers for it.
    #[cfg(not(exact_core_no_std))]
    pub fn shown_surfaces(&self) -> Vec<(u32, u32, String, Vec<u8>)> {
        self.shown_surfaces_with(|_, _| None)
    }

    /// [`shown_surfaces`](Self::shown_surfaces) for a plan that passes colours. `colour` answers
    /// the sRGB red, green, blue and alpha of a colour at a node. A canvas is left out while one
    /// of its colours has no answer.
    #[cfg(not(exact_core_no_std))]
    pub fn shown_surfaces_with(
        &self,
        mut colour: impl FnMut(u32, SurfaceColour<'_>) -> Option<[u8; 4]>,
    ) -> Vec<(u32, u32, String, Vec<u8>)> {
        let Some(session) = self.session.as_ref() else {
            return Vec::new();
        };
        let roots = &self.view.sites.roots;
        let shown = session.evaluate_canvas_surfaces(roots, &self.surface_names());
        let reader = session.reader();
        let rows = shown.into_iter().filter_map(|(slot, name, names, values)| {
            let held = self.view.numbers.held(slot);
            let node = held.or_else(|| reader.number(slot))?;
            let generation = self.node_generation(node)?;
            let args = self.surface_fields(slot, &names, &values, &mut |c| colour(node, c))?;
            Some((node, generation, name, args))
        });
        rows.collect()
    }

    /// The colour that `text` names, with the dials and the modes of the canvas in `slot`.
    #[cfg(not(exact_core_no_std))]
    fn surface_colour<'a>(&'a self, slot: SlotId, text: &'a str) -> Option<SurfaceColour<'a>> {
        exact_core_plan::surface_colour_value(&self.plan, text, |at| {
            #[cfg(exact_theme_modes)]
            {
                let core = self.session.as_ref()?.core();
                let mode = core.mode_at(slot)?;
                exact_core_plan::modes::shown(&self.plan, core.modes(), mode, at)
            }
            #[cfg(not(exact_theme_modes))]
            {
                let _ = (slot, at);
                None
            }
        })
    }

    #[cfg(not(exact_core_no_std))]
    fn surface_fields(
        &self,
        slot: SlotId,
        names: &[String],
        values: &[Value],
        colour: &mut dyn FnMut(SurfaceColour<'_>) -> Option<[u8; 4]>,
    ) -> Option<Vec<u8>> {
        let site = self.session.as_ref()?.node_site(slot)?;
        let args = self.plan.surface(self.plan.node(site).surface?).args;
        let mut out = Vec::new();
        for ((arg, name), value) in args.iter().zip(names).zip(values) {
            let (number, rgba);
            let list: Vec<u8>;
            let (kind, value): (&str, &[u8]) = match value {
                value if self.plan.is_surface_color(arg) => {
                    rgba = colour(self.surface_colour(slot, value.as_str()?)?)?;
                    ("color", &rgba)
                }
                Value::Number(n) => {
                    number = n.to_le_bytes();
                    ("number", &number)
                }
                Value::Bool(value) => ("boolean", if *value { &[1] } else { &[0] }),
                Value::Option(_) => ("value that may be absent", &[]),
                // A shader's vector. The items of a list have one type, so another list is empty here.
                Value::List(items) => {
                    let numbers = items.iter().filter_map(|item| match item {
                        Value::Number(n) => Some(n.to_le_bytes()),
                        _ => None,
                    });
                    list = numbers.flatten().collect();
                    ("list", &list)
                }
                Value::Record(_) => ("record", &[]),
                value => match value.as_str() {
                    Some(text) => ("string", text.as_bytes()),
                    None => ("unit", &[]),
                },
            };
            for field in [name.as_bytes(), kind.as_bytes(), value] {
                out.extend((field.len() as u32).to_le_bytes());
                out.extend(field);
            }
        }
        Some(out)
    }

    /// The name that a mounted canvas gives its surface.
    #[cfg(any(exact_world_models, not(exact_core_no_std)))]
    pub fn surface_name(&self, node: u32, generation: u32) -> Option<&str> {
        let session = self.session.as_ref()?;
        let slot = session.shown_target(&self.view.numbers, node, generation)?;
        let surface = self.plan.node(session.node_site(slot)?).surface?;
        Some(self.plan.str(self.plan.surface(surface).name))
    }

    /// The directions of a scroll that `touch-action` leaves to the page when it starts on a
    /// mounted canvas: 1 for left and right, plus 2 for up and down.
    #[cfg(not(exact_core_no_std))]
    pub fn surface_pans(&self, node: u32, generation: u32) -> Option<u32> {
        let open = self.surface_pan_directions(node, generation)?;
        if !cfg!(exact_android_canvas) && !matches!(open, 3 | 12 | 15) {
            return None;
        }
        Some(u32::from(open & 3 != 0) | u32::from(open & 12 != 0) << 1)
    }

    /// Page directions allowed on this canvas, in the bit order of `presentation::open_pans`.
    #[cfg(not(exact_core_no_std))]
    pub fn surface_pan_directions(&self, node: u32, generation: u32) -> Option<u32> {
        let session = self.session.as_ref()?;
        let slot = session.shown_target(&self.view.numbers, node, generation)?;
        let bindings = self.plan.node(session.node_site(slot)?).bindings;
        let action = bindings.iter().map(|id| self.plan.binding(id)).find(|b| {
            b.kind == exact_plan::BindingKind::Style
                && b.id == exact_core_plan::vocab::StyleId::TouchAction as u16
        })?;
        match exact_core_plan::literal_value(&self.plan, &action)?.as_str()? {
            "auto" | "manipulation" => Some(15),
            word => exact_core_plan::presentation::open_pans(word).filter(|&o| o != 0),
        }
    }

    /// Pops the oldest queued `postMessage(text, target)` command in FIFO order.
    pub fn pop_surface_message(&mut self) -> Option<crate::SurfaceMessage> {
        self.posts().next()
    }

    // A host command needs the mount identity, even when no surface arguments were evaluated.
    #[cfg(any(exact_world_models, exact_world_motion))]
    fn named_canvas(&self, name: &str) -> Option<(u32, u32)> {
        let session = self.session.as_ref()?;
        let reader = session.reader();
        for row in reader.preorder(&self.view.sites.roots) {
            let (row, _) = row.ok()?;
            let Some(site) = session.node_site(row.id) else {
                continue;
            };
            let Some(surface) = self.plan.node(site).surface else {
                continue;
            };
            if self.plan.str(self.plan.surface(surface).name) == name {
                let node = self
                    .view
                    .numbers
                    .held(row.id)
                    .or_else(|| reader.number(row.id))?;
                return Some((node, self.slot_generation(row.id)?));
            }
        }
        None
    }

    #[cfg(exact_world_motion)]
    pub(crate) fn collect_motion(&mut self) {
        if !DATA || self.authored_test() {
            return;
        }
        let Some(session) = self.session.as_mut() else {
            return;
        };
        for issued in session.take_calls_to(exact_plan::PERMISSION_SEND) {
            let canvas = match Value::from_bytes(&issued.call.args) {
                Ok(Value::List(args)) => args
                    .get(1)
                    .and_then(Value::as_str)
                    .and_then(|name| self.named_canvas(name)),
                _ => None,
            };
            let capability = Box::new(self.capability(issued.capability));
            self.window
                .surface_messages
                .push(SurfaceCommand::Motion { canvas, capability });
        }
    }

    /// The next request and its live canvas. A missing canvas still needs a failure reply.
    #[cfg(exact_world_motion)]
    pub fn motion_target(&self) -> Option<Option<u32>> {
        self.window.surface_messages.iter().find_map(|command| {
            let SurfaceCommand::Motion { canvas, .. } = command else {
                return None;
            };
            Some(
                canvas
                    .and_then(|(node, generation)| self.shown_node(node, generation).map(|_| node)),
            )
        })
    }

    /// Called synchronously by the world host. Only the browser can return a denial.
    #[cfg(exact_world_motion)]
    pub fn answer_motion(&mut self, available: Option<bool>) -> bool {
        let Some(target) = self.motion_target() else {
            return false;
        };
        let request = self
            .window
            .surface_messages
            .extract_if(.., |c| matches!(c, SurfaceCommand::Motion { .. }))
            .next();
        let Some(SurfaceCommand::Motion { capability, .. }) = request else {
            unreachable!()
        };
        let result = match target.and(available) {
            Some(found) => Ok(Value::str(if found { "granted" } else { "unavailable" }).to_bytes()),
            None => Err(CallFailure::new(
                CallFailureKind::Unavailable,
                "The game canvas is not mounted.",
            )),
        };
        self.deliver(&capability, Reply::Called(result)) == Verdict::Accepted
    }

    /// Update or clear one `exactSurface(name)` JSON record.
    ///
    /// Security invariants (LLP 1183.011 / LLP 1230 D8):
    /// - Refuses payloads over `MAX_SURFACE_BYTES` (16 MiB) before copying `json`.
    /// - When the active plan does not declare `exactSurface(name)`, ignores the update
    ///   with zero allocation / copy (unread records are not stored).
    /// - Validates JSON syntax, duplicate-key refusal, and schema conformance before storing,
    ///   preserving the previously committed record on refusal.
    pub fn set_surface_record(&mut self, name: &str, json: Option<&str>) -> Verdict {
        if !DATA {
            return Verdict::Dropped;
        }
        if let Some(text) = json {
            if text.len() > exact_core_plan::host_facts::MAX_SURFACE_BYTES {
                return Verdict::AppRefused;
            }
        }
        #[cfg(exact_visible_visits)]
        if name == exact_core_plan::host_facts::NAVIGATION_SURFACE && self.plan.router.is_some() {
            return Verdict::Accepted;
        }
        if !exact_core_plan::host_facts::plan_reads_surface(self.plan.as_ref(), name) {
            return Verdict::Accepted;
        }
        let current = self
            .host
            .facts
            .as_deref()
            .or_else(|| self.session.as_ref()?.host_facts());
        if current
            .and_then(|f| f.surfaces.get(name))
            .map(String::as_str)
            == json
        {
            return Verdict::Accepted;
        }
        if let Some(text) = json {
            if !exact_core_plan::host_facts::validate_surface_record(self.plan.as_ref(), name, text)
            {
                return Verdict::AppRefused;
            }
        }
        // Preserve the other facts from boot without refreshing their readers.
        let initial = current
            .filter(|_| self.host.facts.is_none())
            .cloned()
            .map(Box::new);
        let changed = match self.session.as_mut() {
            Some(session) => match session.set_surface_record(name, json) {
                Ok(changed) => changed,
                Err(_) => return Verdict::CommitRefused,
            },
            None => false,
        };
        self.host
            .facts
            .get_or_insert_with(|| initial.unwrap_or_default())
            .replace_surface(name, json.map(String::from));
        if changed {
            self.publish_turn(false);
        }
        Verdict::Accepted
    }
}
