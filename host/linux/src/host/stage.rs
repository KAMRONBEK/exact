//! Presentation and retired frame storage for one session (LLP 1231).
use super::*;
#[cfg(feature = "native-fields")]
use exact_core_engine::EditorCommand;

#[cfg(feature = "contrast")]
#[derive(Default)]
pub(super) struct WindowColours {
    pub(super) design: Option<[u32; 2]>,
    pub(super) accent: Option<u32>,
    pub(super) contrast: Option<Box<crate::paint::Contrast>>,
}

pub(super) enum Aim {
    Element(Aimed, String),
    /// A command for the window's own editor, first by the field's `id`.
    #[cfg(feature = "native-fields")]
    Field(String, EditorCommand),
    /// The same once its field has the focus, by node and generation.
    #[cfg(feature = "native-fields")]
    Focused(u32, u32, EditorCommand),
    /// Take the focus from this element, if it is there once the commands before now have run.
    #[cfg(feature = "native-fields")]
    Blur(String),
    #[cfg(feature = "range-text")]
    Replace(String, Box<crate::TextReplacement>),
    #[cfg(feature = "list-seek")]
    Row(Vec<Value>, Option<reveal::Correction>),
    /// A mounted row for the window's own scroller.
    #[cfg(feature = "list-seek")]
    NativeRow(Vec<Value>),
    /// An item that a key reached, its list, and whether it has the focus and waits for a correction.
    #[cfg(feature = "focus-groups")]
    Item((u32, u32), u32, bool),
    /// Its number in `Told`, `showPopover`, `hidePopover` or `togglePopover`, and its arguments.
    #[cfg(feature = "popover-actions")]
    Popover(usize, String, Vec<Value>),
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
    pub(super) fn take_mail(&self, streams: bool) -> Vec<Mail> {
        #[cfg(feature = "paired-arrows")]
        if self.defer_replies {
            return Vec::new();
        }
        self.mailbox.take(streams)
    }

    /// Deliver one compiled-code stream update or `EXACT_REFRESH` wake into the engine.
    #[cfg(feature = "app-code")]
    pub(super) fn deliver_compiled(&mut self, mail: crate::app_code::CompiledMail) {
        use crate::app_code::CompiledMail;
        use exact_library_session::StreamSampleData;
        match mail {
            CompiledMail::StreamOpened { call, lossless } => {
                if let Some(capability) = self.asked.get(&call).cloned() {
                    if self.engine.open_stream_read(&capability, lossless)
                        == exact_engine_api::Verdict::AppRefused
                    {
                        self.asked.remove(&call);
                        self.calls.cancel(call);
                        let failure = exact_engine_api::CallFailure::new(
                            exact_engine_api::CallFailureKind::Unavailable,
                            "compiled source opened a stream, which this caller cannot receive",
                        );
                        let _ = self
                            .engine
                            .deliver(&capability, exact_engine_api::Reply::Called(Err(failure)));
                    }
                }
            }
            CompiledMail::StreamSample {
                call,
                sequence,
                sample,
            } => {
                let Some(capability) = self.asked.get(&call).cloned() else {
                    return;
                };
                match sample {
                    StreamSampleData::Bytes(bytes) => {
                        let _ =
                            self.engine
                                .publish_stream_value_bytes(&capability, sequence, &bytes);
                    }
                    StreamSampleData::Table(table) => {
                        let _ = self
                            .engine
                            .publish_stream_table(&capability, sequence, &table);
                    }
                    StreamSampleData::RawBytes(bytes) => {
                        let _ = self
                            .engine
                            .publish_stream_bytes(&capability, sequence, &bytes);
                    }
                }
                self.drain_input();
                let due = self.engine.armed_deadline();
                if let Some(arm) = due.filter(|arm| arm.time.at_ms <= arm.time.now_ms) {
                    self.engine.post_deadline(arm, arm.time.now_ms);
                }
                self.obey();
            }
            CompiledMail::StreamEnded { call } => {
                if let Some(capability) = self.asked.remove(&call) {
                    let _ = self.engine.finish_actor_read(&capability);
                }
            }
            CompiledMail::StreamFailed { call, failure } => {
                if let Some(capability) = self.asked.remove(&call) {
                    self.engine
                        .deliver(&capability, Reply::Called(Err(failure)));
                }
            }
            CompiledMail::Refresh(names) => {
                let refs: Vec<&str> = names.iter().map(String::as_str).collect();
                let _ = self.engine.refresh_terminal_sources(&refs);
            }
        }
    }

    /// Show the values that a stream sent, each in a turn of its own. The page ends a stream
    /// whose value it cannot take.
    #[cfg(feature = "services")]
    pub(super) fn publish(&mut self, call: u64, line: &crate::providers::Line) {
        let Some(capability) = self.asked.get(&call).cloned() else {
            return;
        };
        let (first, values) = line.take();
        for (sequence, value) in (first..).zip(values) {
            if !self.show_value(call, &capability, sequence, value) {
                return;
            }
        }
    }

    /// Show a value of a function of app.ts, and ask for the next one.
    #[cfg(all(feature = "services", feature = "script-worker"))]
    pub(super) fn show_read(&mut self, call: u64, read: crate::answer::Read) {
        let Some(capability) = self.asked.get(&call).cloned() else {
            return;
        };
        if read.sequence == 1 {
            // The page refuses the value of a reader that it could not open.
            let _ = self.engine.open_actor_read(&capability);
        }
        let value = exact_plan::Value::from_bytes(&read.value).map_err(|e| e.to_string());
        if self.show_value(call, &capability, read.sequence, value) {
            (read.next)();
        }
    }

    /// Whether the page took the value. If not, the call has failed.
    #[cfg(feature = "services")]
    fn show_value(
        &mut self,
        call: u64,
        capability: &exact_core_engine::Capability,
        sequence: u64,
        value: Result<exact_plan::Value, String>,
    ) -> bool {
        let shown = value.and_then(|value| {
            match self
                .engine
                .publish_module_value(capability, sequence, value)
            {
                Verdict::Accepted => Ok(()),
                verdict => Err(format!("the page refused a value: {verdict:?}")),
            }
        });
        if let Err(message) = shown {
            self.calls.cancel(call);
            self.asked.remove(&call);
            let failure = exact_engine_api::CallFailure::new(CallFailureKind::Unavailable, message);
            self.engine.deliver(capability, Reply::Called(Err(failure)));
            return false;
        }
        self.drain_input();
        // A task that follows the value is due now. Run it before the next value.
        let due = self.engine.armed_deadline();
        if let Some(arm) = due.filter(|arm| arm.time.at_ms <= arm.time.now_ms) {
            self.engine.post_deadline(arm, arm.time.now_ms);
        }
        self.obey();
        true
    }

    /// Do what the actions of the last turn ask of the host. The next revision that is applied
    /// would discard it.
    pub(super) fn obey(&mut self) {
        self.drain_input();
        #[cfg(feature = "sound-turns")]
        self.take_sounds();
        for (name, arguments) in self.engine.drain_terminal_commands() {
            self.command(&name, &arguments);
        }
    }

    /// Take the sounds of the last turn at its time.
    #[cfg(feature = "sound-turns")]
    pub(super) fn take_sounds(&mut self) {
        let now = self.engine.now_ms();
        let ops = self.engine.take_sounds(self.sounds.voices(now));
        self.sounds.add(self.engine.plan(), now, ops);
    }

    /// Gives `play` what each turn asks for, as soon as the turn ends. The clock must be lent
    /// already.
    #[cfg(feature = "sound-turns")]
    pub fn on_sounds(
        &mut self,
        play: impl FnMut(exact_sounds::Turn, u32, &Plan, &Arc<std::sync::atomic::AtomicU32>) + 'static,
    ) {
        self.sounds.play(self.engine.plan(), Box::new(play));
    }

    /// How many outputs the player has lost or could not open.
    #[cfg(feature = "sound-turns")]
    #[doc(hidden)]
    pub fn lost_sound_outputs(&self) -> u32 {
        self.sounds.lost.load(std::sync::atomic::Ordering::Acquire)
    }

    #[cfg(debug_assertions)]
    #[doc(hidden)]
    pub fn set_fold_geometry(&mut self, folded: bool, x: u32, width: u32) -> Result<(), String> {
        self.engine.set_fold_geometry(folded, x, width);
        self.settle()
    }

    pub fn request_close(&mut self) -> Result<bool, String> {
        self.prevented = false;
        if self.engine.dispatch_before_unload()? {
            self.settle()?;
        }
        Ok(self.closed || !self.prevented)
    }

    #[cfg(feature = "desktop")]
    pub(crate) fn request_desktop_close(&mut self) -> Result<(), String> {
        if self.request_close()? {
            self.closed = true;
            return Ok(());
        }
        // The app may need an answer in a window that a status item hides.
        #[cfg(feature = "kept-window")]
        self.asked_window.get_or_insert(true);
        Ok(())
    }

    pub fn take_close(&mut self) -> bool {
        std::mem::take(&mut self.closed)
    }

    #[cfg(feature = "commands")]
    pub fn take_unselect(&mut self) -> bool {
        std::mem::take(&mut self.unselected)
    }

    /// `true` when the app wants its window in front, `false` when it wants it hidden.
    #[cfg(feature = "kept-window")]
    pub fn take_window(&mut self) -> Option<bool> {
        self.asked_window.take()
    }

    /// `true` when the app wants its window to fill the display, `false` when it wants it back.
    #[cfg(feature = "full-screen")]
    pub fn take_screen(&mut self) -> Option<bool> {
        self.asked_screen.take()
    }

    /// Refill a locally drawn list before resolving the press. Only the
    /// final state is frozen. The list program excludes scroll handlers.
    #[cfg(feature = "desktop")]
    pub(crate) fn press_after_scroll(
        &mut self,
        owner: u32,
        generation: u32,
        positions: [Option<ScrollPosition>; 2],
        index: usize,
        key: &exact_core_plan::lists::program::RowKey,
    ) -> Result<Option<(u32, u32)>, String> {
        if !self.has_scroller(owner) {
            return Ok(None);
        }
        for position in positions.into_iter().flatten() {
            if self.post_scroll(owner, position) {
                self.drain_input();
            }
        }
        let target = self.engine.list_press_target(owner, generation, index, key);
        if let Some((node, _)) = target {
            self.prevented = false;
            self.engine.post(Event::Press { node });
        }
        self.settle_from(target.is_some())?;
        Ok(target)
    }

    /// Whether the page is dark, by the app's choice or else the system's.
    pub fn dark(&self) -> bool {
        #[cfg(feature = "web-links")]
        if let Some(dark) = self.scheme {
            return dark;
        }
        self.dark
    }

    /// The colours of the window, before any scope in the page changes them.
    pub fn palette(&self) -> crate::paint::Palette {
        crate::paint::Palette {
            dark: self.dark(),
            window: self.windowed,
            #[cfg(feature = "contrast")]
            contrast: self.desktop.contrast.as_deref().copied(),
            #[cfg(feature = "contrast")]
            default_accent: self
                .desktop
                .design
                .or_else(|| self.desktop.accent.map(|c| [c; 2])),
            #[cfg(not(feature = "contrast"))]
            default_accent: self.design.as_deref().copied(),
            #[cfg(feature = "clear-ground")]
            clear: self.clear,
            ..Default::default()
        }
    }

    /// Recheck covering panels before the next paint. Their opacity
    /// can change even when layout and the engine revision stay put.
    pub fn set_dark(&mut self, dark: bool) {
        if self.dark != dark {
            self.dark = dark;
            self.recolour();
        }
    }

    /// A contrast theme covers the accent until the theme ends.
    #[cfg(feature = "contrast")]
    pub fn set_contrast(&mut self, contrast: Option<crate::paint::Contrast>) {
        if self.desktop.contrast.as_deref() != contrast.as_ref() {
            self.desktop.contrast = contrast.map(Box::new);
            self.recolour();
        }
    }

    #[cfg(feature = "contrast")]
    pub fn set_desktop(&mut self, desktop: crate::paint::Desktop) {
        use crate::paint::Desktop;
        match desktop {
            Desktop::Contrast(theme) => self.set_contrast(Some(theme)),
            Desktop::Accent(accent) => {
                let covered = self.desktop.contrast.take().is_some();
                let changed = self.desktop.design.is_none() && self.desktop.accent != accent;
                if covered || changed {
                    self.desktop.accent = accent;
                    self.recolour();
                }
            }
        }
    }

    /// Leave the frame clear where the page paints nothing.
    #[cfg(feature = "clear-ground")]
    pub fn clear_ground(&mut self) {
        self.clear = true;
        self.recolour();
    }

    fn recolour(&mut self) {
        self.restore_panes();
        self.refresh_navigation();
        self.stale = true;
    }

    /// Resolve the same nested color scopes for a native control as for the frame.
    pub fn palette_at(&self, node: u32) -> crate::paint::Palette {
        self.palette()
            .at(&self.snapshot, &self.companion, Some(node))
    }

    /// Field background and text in RGBA order for a native dark editor.
    pub fn dark_field_colors(&self, node: u32) -> Option<(u32, u32)> {
        use exact_scene::ColourRole::{Field, FieldText};
        let colors = self.palette_at(node);
        if !colors.dark {
            return None;
        }
        Some((colors.role(Field)?, colors.role(FieldText)?))
    }

    pub(super) fn restore_panes(&mut self) {
        if self.engine.inactive_panes().is_some() {
            self.snapshot.restore_panes();
        }
    }

    pub(super) fn inactive_pane(&self, node: u32) -> bool {
        let owns = |root| root == node || self.inside(node, root);
        self.engine.inactive_panes().is_some() && self.snapshot.inactive_panes().any(owns)
    }

    /// Take the dialogs that are open now.
    pub(super) fn show_dialogs(&mut self) {
        self.engine.forget_removed_modals();
        let open = self.engine.open_modals();
        if self.companion.open_modals != open {
            self.companion.open_modals = open;
            self.refresh_navigation();
            self.stale = true;
        }
    }

    pub(super) fn project_panes(&mut self) {
        if let Some(panes) = self.engine.inactive_panes() {
            self.snapshot.restore_panes();
            let dialogs = crate::paint::open_dialogs(&self.companion);
            let menus = self.menus.layers().map(|m| m.root.node);
            self.snapshot.cover_panes(panes, dialogs.chain(menus));
            self.navigation
                .hidden
                .extend(self.snapshot.inactive_panes());
            self.focus = self.focus.filter(|&id| !self.inactive_pane(id));
        }
    }

    pub(super) fn refresh_navigation(&mut self) {
        let navigation =
            crate::navigation::Navigation::read(&self.snapshot, &self.companion, self.palette());
        self.install_navigation(navigation);
    }

    pub(super) fn install_navigation(&mut self, navigation: crate::navigation::Navigation) {
        if (navigation.visit, &navigation.panels)
            != (self.navigation.visit, &self.navigation.panels)
        {
            self.menus.dismiss(0);
            self.menus.hint = None;
            self.editor = None;
        } else {
            self.menus.refresh(&self.snapshot, &self.companion, |n| {
                navigation.covered(&self.snapshot, n)
            });
        }
        self.navigation = navigation;
        self.project_panes();
        self.navigation.back = self.engine.back_top_visit().is_some();
        self.editor = self.editor.take().filter(|e| {
            let item = self.snapshot.item(e.field.node);
            !self.inert(e.field.node)
                && item.is_some_and(|i| i.node.generation == e.field.generation)
        });
        #[cfg(feature = "status-item")]
        self.place_buttons();
        #[cfg(feature = "app-code")]
        if let Some(dir) = Self::saved_place(&self.engine, &self.calls) {
            if let Some(bytes) = self.engine.export_nav_snapshot() {
                crate::app_code::write_dev_nav(dir, &bytes);
            }
        }
    }

    pub(super) fn command(&mut self, name: &str, arguments: &[Value]) {
        #[cfg(feature = "popover-actions")]
        self.told.note(name, arguments);
        #[cfg(feature = "native-fields")]
        if self.native_aim.is_none()
            && matches!(name, "setSelectionRange" | "setRangeText" | "format")
            && self.engine.windows_forms()
        {
            if let Some((id, command)) = EditorCommand::read(name, arguments) {
                self.aimed.push(Aim::Field(id, command));
            }
            return;
        }
        #[cfg(feature = "range-text")]
        if self.native_aim.is_none() && name == "setRangeText" {
            use exact_core_engine::EditorCommand;
            if let Some((id, EditorCommand::Replace(edit))) = EditorCommand::read(name, arguments) {
                self.aimed.push(Aim::Replace(id, edit));
            }
            return;
        }
        #[cfg(feature = "commands")]
        {
            use exact_core_engine::EditorCommand;
            if let Some((id, edit)) = EditorCommand::read(name, arguments) {
                self.aimed.push(Aim::Element(Aimed::Edit(edit), id));
                return;
            }
            // The ticket follows its command, which has no target if its arguments name no range.
            if name == "setSelectionRange" {
                self.aimed.push(Aim::Element(
                    Aimed::Edit(EditorCommand::NO_RANGE),
                    String::new(),
                ));
                return;
            }
            if name.starts_with(exact_plan::SELECTION_THEN) {
                if let (
                    Some(Aim::Element(Aimed::Edit(EditorCommand::Range { ticket, .. }), _)),
                    Some(Value::Number(n)),
                ) = (self.aimed.last_mut(), arguments.first())
                {
                    *ticket = *n as u32;
                }
                return;
            }
        }
        let word = |at: usize| arguments.get(at).and_then(Value::as_str);
        match (name, word(0)) {
            #[cfg(all(target_os = "linux", feature = "signed-live"))]
            ("deliveryCheck", _) if arguments.is_empty() => self.delivery = Some(Request::Check),
            #[cfg(all(target_os = "linux", feature = "signed-live"))]
            ("deliveryActivate", _) if arguments.is_empty() => {
                self.delivery = Some(Request::Activate)
            }
            #[cfg(feature = "desktop-audio")]
            ("fastSeek", Some(id)) => {
                if let (Some(seek), [_, Value::Number(seconds)]) = (&self.seek, arguments) {
                    if seconds.is_finite() {
                        if let Some(track) = editor_node(&self.companion, id)
                            .and_then(|node| self.companion.audio.get(&node))
                        {
                            seek(track, *seconds);
                        }
                    }
                }
            }
            #[cfg(feature = "videos")]
            ("fastSeek", Some(id)) => {
                if let Some(&Value::Number(second)) = arguments.get(1) {
                    self.seeks.push((id.into(), second));
                }
            }
            ("preventDefault", _) => self.prevented = true,
            #[cfg(feature = "commands")]
            ("removeAllRanges", _) => {
                self.unselected = true;
                self.stale = true;
            }
            ("close", None | Some("")) => self.closed = true,
            ("close", Some(_dialog)) => {
                // The commit has already closed it, and a later command can have opened it again.
                #[cfg(feature = "dialogs")]
                self.note_closed(_dialog);
            }
            #[cfg(feature = "dialogs")]
            ("showModal", Some(dialog)) => self.note_opened(dialog),
            #[cfg(feature = "popover-actions")]
            ("showPopover" | "hidePopover" | "togglePopover", _) => {
                let at = self.told.last();
                self.aimed
                    .push(Aim::Popover(at, name.into(), arguments.to_vec()));
            }
            #[cfg(feature = "kept-window")]
            ("hideWindow", _) => self.asked_window = Some(false),
            #[cfg(feature = "kept-window")]
            ("focus", None) => self.asked_window = Some(true),
            #[cfg(feature = "full-screen")]
            ("requestFullscreen" | "exitFullscreen", _) => {
                self.asked_screen = Some(name == "requestFullscreen");
            }
            #[cfg(feature = "web-links")]
            ("setScheme", Some(scheme)) => {
                self.scheme = match scheme {
                    "light" => Some(false),
                    "dark" => Some(true),
                    _ => None,
                };
                self.recolour();
            }
            #[cfg(any(feature = "pages", feature = "reader"))]
            ("postMessage", Some(text)) => {
                if let [_, id, _] = arguments {
                    let id = id.as_str().unwrap_or_default();
                    self.asks.push((id.into(), asks::Ask::Post(text.into())));
                }
            }
            #[cfg(any(feature = "pages", feature = "reader"))]
            ("reload", Some(id)) => {
                let whole = arguments.get(1) == Some(&Value::Bool(true));
                self.asks.push((id.into(), asks::Ask::Reload { whole }));
            }
            #[cfg(any(feature = "pages", feature = "reader"))]
            ("navigate", Some(id)) => {
                let address = arguments.get(1).and_then(Value::as_str).unwrap_or_default();
                match exact_core_link::reader::page_address(address) {
                    Some(address) => self.asks.push((id.into(), asks::Ask::Navigate(address))),
                    None => {
                        eprintln!("navigate takes an http or https address or about:blank, not {address:?}");
                        self.asks.push((id.into(), asks::Ask::Refused));
                    }
                }
            }
            #[cfg(any(feature = "pages", feature = "reader"))]
            ("traverseHistory", Some(id)) => {
                if let Some(Value::Number(delta)) = arguments.get(1) {
                    self.asks
                        .push((id.into(), asks::Ask::Traverse(*delta as i32)));
                }
            }
            #[cfg(any(feature = "pages", feature = "reader"))]
            ("stopLoading", Some(id)) => self.asks.push((id.into(), asks::Ask::Stop)),
            #[cfg(feature = "native-fields")]
            ("blur", Some(id)) if self.native_aim.is_none() => {
                self.aimed.push(Aim::Blur(id.to_owned()));
            }
            ("blur", _) => {
                self.blur = self.editor.as_ref().map(|e| e.field);
                self.stale |= self.blur.is_some();
                #[cfg(feature = "native-fields")]
                {
                    // A pending replacement would bring the focus back to the field.
                    self.aimed.retain(|aim| {
                        !matches!(
                            aim,
                            Aim::Element(Aimed::Focus, _) | Aim::Field(..) | Aim::Focused(..)
                        )
                    });
                    // Without an open editor the focus is on something that the page draws.
                    if self.blur.is_none() {
                        self.set_focus(None);
                    }
                }
            }
            ("focus", Some(target)) => self
                .aimed
                .push(Aim::Element(Aimed::Focus, target.to_string())),
            #[cfg(feature = "list-seek")]
            ("scrollIntoView", Some(_)) if arguments.len() == 7 => {
                let args = arguments.to_vec();
                if self.native_aim.is_none() {
                    self.aimed.push(Aim::Row(args, None));
                // Mounted now, the row is in the revision that the commands after this one read.
                } else if self.engine.mount_list_row(&args) {
                    self.aimed.push(Aim::NativeRow(args));
                }
            }
            ("scrollBy", _) => {
                if let Some((id, delta)) = reveal::scroll_by(arguments) {
                    self.aimed.push(Aim::Element(Aimed::ScrollBy(delta), id));
                }
            }
            ("scrollIntoView", Some(target)) => {
                let align = reveal::Align::read(&arguments[1..]);
                self.aimed
                    .push(Aim::Element(Aimed::Reveal(align), target.to_string()));
            }
            _ => {}
        }
    }

    /// The moves that actions asked of videos since the last call, in order.
    #[cfg(feature = "videos")]
    pub fn take_seeks(&mut self) -> Vec<(u32, f64)> {
        let seeks = std::mem::take(&mut self.seeks).into_iter();
        let finite = seeks.filter(|(_, second)| second.is_finite());
        let named = finite.filter_map(|(id, at)| Some((editor_node(&self.companion, &id)?, at)));
        named.collect()
    }

    /// A seek names a unique element in the committed action's input frame.
    /// The presenter must still verify the decoder load before seeking.
    #[cfg(feature = "desktop-audio")]
    pub fn on_media_seek(&mut self, seek: impl Fn(&crate::AudioTrack, f64) + 'static) {
        self.seek = Some(Box::new(seek));
    }

    /// A single native input consumes the last replacement for the presented scene.
    #[cfg(feature = "range-text")]
    pub fn take_replacement(&mut self) -> Option<(u32, Box<crate::TextReplacement>)> {
        self.replacement.take()
    }

    /// The commands for the focused field, in order. A focus handler can replace the
    /// named field before the window gets its frame, and its commands go with it.
    #[cfg(feature = "native-fields")]
    pub fn take_field_commands(&mut self) -> Vec<EditorCommand> {
        let live = self
            .focused_field()
            .and_then(|n| Some((n, self.snapshot.item(n)?.node.generation)));
        let mut commands = Vec::new();
        for aim in std::mem::take(&mut self.aimed) {
            match aim {
                Aim::Focused(node, generation, command) => {
                    if live == Some((node, generation)) {
                        commands.push(command);
                    }
                }
                aim => self.aimed.push(aim),
            }
        }
        commands
    }

    pub(super) fn apply_aims(&mut self) {
        // A frame in flight can hold back the revision that shows a new canvas. Its messages stay
        // in the engine until then.
        #[cfg(feature = "surfaces")]
        self.messages.extend(self.engine.take_surface_messages());
        for aim in std::mem::take(&mut self.aimed) {
            let (name, target) = match aim {
                Aim::Element(name, target) => (name, target),
                #[cfg(feature = "native-fields")]
                Aim::Field(id, command) => {
                    let Some(node) = editor_node(&self.companion, &id) else {
                        continue;
                    };
                    if matches!(command, EditorCommand::Format(_))
                        && !self
                            .companion
                            .node(node)
                            .is_some_and(|meta| meta.markup_markdown)
                    {
                        continue;
                    }
                    if matches!(
                        command,
                        EditorCommand::Replace(_) | EditorCommand::Format(_)
                    ) {
                        if !self.editable(node) || !self.accepts_text(node) {
                            continue;
                        }
                        if self.focus != Some(node) {
                            self.focus_on(node);
                        }
                        if self.focus == Some(node) {
                            self.blur = None;
                        }
                    }
                    if self.focused_field() == Some(node) {
                        #[cfg(feature = "field-ranges")]
                        self.field_commanded(node, &command);
                        let generation = self.snapshot.item(node).unwrap().node.generation;
                        self.aimed.push(Aim::Focused(node, generation, command));
                    }
                    continue;
                }
                #[cfg(feature = "native-fields")]
                Aim::Focused(..) => {
                    self.aimed.push(aim);
                    continue;
                }
                #[cfg(feature = "native-fields")]
                Aim::Blur(id) => {
                    let meta = self.focus.and_then(|node| self.companion.node(node));
                    if meta.is_some_and(|m| m.id.as_deref() == Some(&*id)) {
                        self.set_focus(None);
                    }
                    continue;
                }
                #[cfg(feature = "range-text")]
                Aim::Replace(id, edit) => {
                    self.replacement = editor_node(&self.companion, &id)
                        .filter(|&node| {
                            self.enabled(node) && self.editable(node) && !self.inert(node)
                        })
                        .map(|node| (node, edit));
                    continue;
                }
                #[cfg(feature = "list-seek")]
                Aim::Row(args, measured) => {
                    self.seek_row(args, measured);
                    continue;
                }
                #[cfg(feature = "focus-groups")]
                Aim::Item(item, list, focused) => {
                    self.reach(item, list, focused);
                    continue;
                }
                #[cfg(feature = "popover-actions")]
                Aim::Popover(at, name, args) => {
                    self.moving(at, |host| host.run_popover_command(&name, &args));
                    continue;
                }
                #[cfg(feature = "list-seek")]
                Aim::NativeRow(args) => {
                    let row = reveal::row_aim(&self.engine, &args);
                    if let Some((requests, (list, aim))) = self.native_aim.as_mut().zip(row) {
                        requests.push((list, Aimed::ScrollWithin(aim)));
                        self.stale = true;
                    }
                    continue;
                }
            };
            let node = match name {
                #[cfg(feature = "commands")]
                Aimed::Edit(_) => editor_node(&self.companion, &target),
                Aimed::ScrollBy(_) => {
                    let inert = |node| self.inert(node);
                    let (companion, scene) = (&self.companion, &self.snapshot);
                    reveal::scroller_in_front(&self.engine, companion, scene, &target, inert)
                }
                _ => reveal::named(&self.companion, &target, |node| self.inert(node)),
            };
            let Some(node) = node else {
                #[cfg(feature = "commands")]
                if let Aimed::Edit(edit) = &name {
                    self.decline(edit);
                }
                #[cfg(feature = "list-seek")]
                if let (Aimed::Focus, Some(Aim::Row(args, Some(check)))) =
                    (name, self.aimed.last_mut())
                {
                    if args[1].as_str() == Some(&target) {
                        check.focus_from = Some((self.focus, self.ring));
                    }
                }
                continue;
            };
            if let Some(requests) = &mut self.native_aim {
                // A field that takes the focus scrolls itself into view, in GTK by the place that
                // it had before its list moved. So the list moves to its row after that.
                #[cfg(feature = "list-seek")]
                let placed = |(_, aim): &_| matches!(aim, Aimed::ScrollWithin(_));
                #[cfg(not(feature = "list-seek"))]
                let placed = |_: &_| false;
                let row = requests.iter().position(placed);
                let at = row.filter(|_| matches!(name, Aimed::Focus));
                let at = at.unwrap_or(requests.len());
                requests.insert(at, (node, name));
                self.stale = true;
                continue;
            }
            match name {
                Aimed::Focus => self.focus_on(node),
                Aimed::Reveal(align) => self.align(node, align),
                Aimed::ScrollBy(delta) => {
                    let [_x, y] = delta.map(f32::from_bits);
                    #[cfg(feature = "pointing")]
                    for (axis, by) in [
                        (crate::bars::Axis::Across, _x),
                        (crate::bars::Axis::Down, y),
                    ] {
                        self.move_by(node, axis, by);
                    }
                    #[cfg(not(feature = "pointing"))]
                    self.scroll_node(node, y);
                }
                #[cfg(feature = "commands")]
                Aimed::Edit(edit) => self.decline(&edit),
                // `open_pickers` hands it to GTK.
                #[cfg(feature = "commands")]
                Aimed::Picker => {}
                #[cfg(all(target_os = "linux", feature = "desktop"))]
                Aimed::TabOn(_) => {}
                #[cfg(feature = "list-seek")]
                Aimed::ScrollWithin(_) => {}
            }
        }
    }

    fn focus_on(&mut self, node: u32) {
        #[cfg(feature = "dialogs")]
        if !self.enter_dialog(node) {
            return;
        }
        self.set_focus(Some(node));
        // GTK brings the focus into view itself.
        #[cfg(any(feature = "pointing", not(feature = "desktop")))]
        self.reveal(node);
    }

    /// `command` hears the other commands by name.
    #[cfg(any(
        feature = "commands",
        feature = "surface-snapshots",
        feature = "toggles"
    ))]
    pub(super) fn resolved_commands(&mut self, commands: Vec<exact_core_engine::HostCommand>) {
        for command in commands {
            #[cfg(feature = "surface-snapshots")]
            if let exact_core_engine::HostCommand::CaptureCanvas(node, capture) = command {
                if let Some(generation) = self.engine.node_generation(node) {
                    self.captures.push((node, generation, capture));
                }
                continue;
            }
            #[cfg(any(feature = "commands", feature = "toggles"))]
            if let exact_core_engine::HostCommand::ShowPicker {
                id,
                opener: _opener,
                ..
            } = command
            {
                // Only a file input opens while the page does not show it.
                if self.kind(id) != Some(Kind::File) && !self.displayed(id) {
                    continue;
                }
                // The panel took the front from the window that the picker belongs to.
                #[cfg(all(feature = "status-item", feature = "kept-window"))]
                if self.placed.as_ref().is_some_and(|p| p.pressed(_opener)) {
                    let (scene, gtk) = (&self.snapshot, self.native_aim.is_some());
                    if self.picker_inert(id)
                        || !super::opens_picker(scene, &self.companion, &self.engine, id, gtk)
                    {
                        continue;
                    }
                    self.asked_window = Some(true);
                }
                // The window takes it as a press on the input.
                #[cfg(feature = "toggles")]
                if self.native_aim.is_none()
                    && !self.picker_inert(id)
                    && matches!(self.kind(id), Some(Kind::File | Kind::Color | Kind::Select))
                {
                    self.opened = Some(id);
                }
                #[cfg(feature = "commands")]
                if let Some(requests) = &mut self.native_aim {
                    requests.push((id, Aimed::Picker));
                    self.stale = true;
                }
            }
        }
    }

    /// Tell the action of a `setSelectionRange`, or the log for a `format`, that no field took it.
    #[cfg(feature = "commands")]
    fn decline(&mut self, edit: &exact_core_engine::EditorCommand) {
        super::unformatted(edit, super::NO_MARKDOWN);
        if let &exact_core_engine::EditorCommand::Range { ticket, .. } = edit {
            if ticket != 0 {
                self.engine.terminal_selected(ticket, "unavailable");
                self.posted = true;
            }
        }
    }

    #[cfg(feature = "list-seek")]
    fn seek_row(&mut self, args: Vec<Value>, measured: Option<reveal::Correction>) {
        let Some((node, aim)) = reveal::row_aim(&self.engine, &args) else {
            return;
        };
        let [least, greatest] = aim.within.map(f64::from_bits);
        let Some((_, most)) = self.port(node) else {
            return;
        };
        let Some(item) = self.snapshot.item(node) else {
            return;
        };
        let list = (node, item.node.generation);
        if measured.as_ref().is_some_and(|check| check.list != list) {
            return;
        }
        let wanted = |at: f32| f64::from(at).clamp(least, greatest) as f32;
        #[cfg(feature = "pointing")]
        let across = aim
            .across
            .then(|| self.pan_to(node, wanted(self.offset_across(node))));
        #[cfg(not(feature = "pointing"))]
        let across = None;
        let posted =
            across.unwrap_or_else(|| self.scroll_to(node, wanted(self.offset(node)), most));
        self.align_row(node, aim);
        // A distant row and the end of its list can both be estimates.
        // Apply the same alignment once after measuring that window.
        if measured.is_none() && posted {
            let check = reveal::Correction {
                list,
                focus_from: None,
            };
            self.aimed.push(Aim::Row(args, Some(check)));
        } else if measured.and_then(|check| check.focus_from) == Some((self.focus, self.ring)) {
            let Some(row) = args[1].as_str().and_then(|id| self.find(id)) else {
                return;
            };
            if self.inside(row, node) && self.enabled(row) && !self.inert(row) {
                self.set_focus(Some(row));
            }
        }
    }

    /// Register this session with the app before opening its URL. `admitted` comes from
    /// [`Host::admit`] and holds the app's own plan.
    pub fn boot_window_measured(
        (app, admitted): (&Arc<ExactApp>, &Admitted<DATA, SELECT>),
        (id, url): (u64, &str),
        backends: (C, H),
        size: (u32, u32),
        wake: impl Fn() + Send + Sync + 'static,
        platform: Box<dyn StyledPlatform>,
    ) -> Result<Self, String> {
        let measured = (platform, |_: &mut _| ());
        Self::boot_window_with((app, admitted), (id, url), backends, size, wake, measured)
    }

    /// The same, and `prepare` tells the engine more before it lays out the first page.
    pub fn boot_window_with(
        (app, admitted): (&Arc<ExactApp>, &Admitted<DATA, SELECT>),
        (id, url): (u64, &str),
        backends: (C, H),
        size: (u32, u32),
        wake: impl Fn() + Send + Sync + 'static,
        (platform, prepare): (
            Box<dyn StyledPlatform>,
            impl FnOnce(&mut CoreEngine<DATA, EDITS, ROUTES, SELECT>),
        ),
    ) -> Result<Self, String> {
        let (plan, links) = admitted.selection();
        assert!(Arc::ptr_eq(app.plan(), &plan));
        assert!(links.routes.is_none_or(|r| r.location.is_some()));
        #[cfg(feature = "place")]
        let mut backends = backends;
        #[cfg(feature = "place")]
        let place = crate::place::reads_wall_clock(app.plan())
            .then(|| backends.0.place())
            .flatten()
            .map(crate::place::Clock::start)
            .transpose()?;
        let inputs = mount::inputs(size, platform);
        let mut engine = CoreEngine::with_admission(|| Ok(admitted.clone()), id, inputs)?;
        prepare(&mut engine);
        #[cfg(feature = "saved-state")]
        if let Some(settings) = backends.0.settings() {
            engine.set_root_settings(settings);
        }
        #[cfg(feature = "place")]
        if let Some(clock) = &place {
            let seed = std::hash::BuildHasher::hash_one(&std::hash::RandomState::new(), id) as u32;
            engine.update_host_facts(|facts| {
                clock.apply(facts);
                facts.seed = seed.into();
            });
        }
        engine.attach_app(app.clone(), id == 1, wake);
        let mut host = Self::opened(engine, url, backends, size)?;
        host.windowed = true;
        #[cfg(feature = "reminder-clicks")]
        let clicks = host
            .calls
            .connect_reminders(crate::providers::Opener::to(&host.mailbox));
        #[cfg(not(feature = "reminder-clicks"))]
        let clicks = 0;
        #[cfg(feature = "event-streams")]
        if let Some(declared) = host.calls.event_streams() {
            host.read_streams(declared);
        }
        #[cfg(feature = "place")]
        {
            host.place = place;
        }
        host.settle_with(false, true, clicks)?;
        Ok(host)
    }

    #[cfg(feature = "desktop-audio")]
    pub fn audio_event(
        &mut self,
        track: &crate::AudioTrack,
        event: crate::AudioEvent,
    ) -> Result<(), String> {
        self.engine.audio_event(track, event)?;
        self.settle()
    }

    #[cfg(feature = "copy-output")]
    pub fn copy_selection(&self, text: &str) {
        if let Some(write) = &self.copy {
            write(text)
        }
    }

    /// Receive committed writes from the first turn of a press.
    /// The embedding must still verify its grant and foreground window.
    #[cfg(feature = "copy-output")]
    pub fn on_copy(&mut self, write: impl Fn(&str) + 'static) {
        self.copy = Some(Box::new(write));
    }

    /// Receive the address of a pressed link, or of an `openURL` in the first
    /// turn of a press. The embedding checks that its window has the person's
    /// attention.
    #[cfg(feature = "web-links")]
    pub fn on_browse(&mut self, browse: impl Fn(&str) + 'static) {
        self.on_launch(move |request| {
            if let Launch::Web(address) = request {
                browse(address)
            }
        });
    }

    /// Receive web links and file previews. The viewer checks the read grant.
    #[cfg(feature = "web-links")]
    pub fn on_launch(&mut self, browse: impl Fn(Launch<'_>) + 'static) {
        self.browse = Some(Box::new(browse));
    }

    #[cfg(feature = "web-links")]
    pub(super) fn browse(&self, address: &str) {
        if let Some(browse) = self.browse.as_ref().filter(|_| crate::web_address(address)) {
            browse(Launch::Web(address));
        }
    }

    #[cfg(feature = "web-links")]
    pub(super) fn open_url(&mut self, commands: &[(String, Vec<Value>)]) {
        let asked = commands.iter().find(|(name, _)| name == "openURL");
        if let Some(address) = asked.and_then(|(_, args)| args.first()?.as_str()) {
            #[cfg(all(feature = "desktop", feature = "web-links"))]
            if crate::web_address(address) {
                self.links.push(address.into());
            }
            self.browse(address);
        }
    }

    #[cfg(feature = "web-links")]
    pub(super) fn preview_file(&self, commands: &[(String, Vec<Value>)]) {
        let Some(launch) = &self.browse else { return };
        let Some((_, args)) = commands.iter().find(|(name, _)| name == "showFile") else {
            return;
        };
        if let [path, title] = args.as_slice() {
            if let Some(path) = path.as_str() {
                launch(Launch::File {
                    path,
                    title: title.as_str().unwrap_or_default(),
                });
            }
        }
    }

    /// Receive the first text save of a committed press. The embedding
    /// checks the grant, foreground window and chosen destination.
    #[cfg(feature = "text-export")]
    pub fn on_text_export(&mut self, export: impl Fn(&str, &str) + 'static) {
        self.export = Some(Box::new(export));
    }

    #[cfg(feature = "text-export")]
    pub(super) fn export_text(&self, commands: &[(String, Vec<Value>)]) {
        let Some(export) = &self.export else { return };
        let Some((_, args)) = commands.iter().find(|(name, _)| name == "saveFile") else {
            return;
        };
        if let [id, Value::Option(None), name, text] = args.as_slice() {
            if let (Some(_), Some(name), Some(text)) = (id.as_str(), name.as_str(), text.as_str()) {
                export(name, text);
            }
        }
    }

    pub(super) fn painted_focus(&self) -> (Option<u32>, Option<u32>) {
        let field = self.focus.filter(|&focus| self.editable(focus));
        let ring = self.focus.filter(|_| self.ring).or(field);
        // The document in an `iframe` shows where the keyboard is.
        #[cfg(feature = "pages")]
        let ring = ring.filter(|&node| self.kind(node) != Some(Kind::WebView));
        (ring, field.filter(|_| self.keys == Keys::Keyboard))
    }

    /// Paint the session as it stands. The frame takes input once it is presented. The
    /// focus is shown where a key put it; where a pointer put it, only a field shows it.
    pub fn stage(&self) -> Painted {
        self.stage_with(|_, _, _| false)
    }

    /// How many pictures of declared sources the resources hold.
    #[cfg(any(feature = "web-reads", all(target_os = "linux", feature = "reads")))]
    pub fn pictures_held(&self) -> usize {
        self.http.pictures().map_or(0, |pictures| pictures.count())
    }

    #[cfg(feature = "picture-cache")]
    pub(super) fn observe_picture_account(&self) -> Result<(), String> {
        if let Some(cache) = self.http.pictures().and_then(|p| p.cache.as_ref()) {
            cache.observe(self.root_string(&cache.account).unwrap_or_default())?;
        }
        Ok(())
    }

    pub(super) fn deliver_fetch(&mut self, capability: Capability, reply: Reply) {
        #[cfg(feature = "loopback")]
        if let Some(local) = &mut self.loopback {
            local.finished(&capability);
        }
        self.http.finished(&capability);
        #[cfg(feature = "post-attention")]
        let success = matches!(
            reply,
            Reply::Response {
                status: 200..=299,
                ..
            }
        );
        let _result = self.engine.deliver(&capability, reply);
        #[cfg(feature = "post-attention")]
        if let Some(a) = self.loopback.as_mut().and_then(|l| l.attention.as_mut()) {
            if a.ticket == Some(capability.ticket()) {
                a.ticket = None;
                a.ready = success
                    && _result == Verdict::Accepted
                    && self.engine.derive_by_name(a.success) == Some(&Value::Bool(true));
            }
        }
    }

    /// Check per-request consent at submission and the app's success
    /// condition when that same POST delivers its terminal response.
    #[cfg(feature = "post-attention")]
    pub fn post_attention(
        &mut self,
        gate: &'static str,
        success: &'static str,
    ) -> Result<(), String> {
        let local = self
            .loopback
            .as_mut()
            .ok_or("post attention requires loopback")?;
        let off = Some(&Value::Bool(false));
        if self.engine.slot_by_name(gate) != off || self.engine.derive_by_name(success) != off {
            return Err("post attention needs a boolean state and derive that start false".into());
        }
        local.attention = Some(crate::reads::PostAttention {
            gate,
            success,
            ticket: None,
            ready: false,
        });
        Ok(())
    }

    #[cfg(feature = "post-attention")]
    pub fn take_post_attention(&mut self) -> bool {
        self.loopback
            .as_mut()
            .and_then(|l| l.attention.as_mut())
            .is_some_and(|a| std::mem::take(&mut a.ready))
    }

    pub fn root_string(&self, name: &str) -> Option<&str> {
        self.engine.slot_by_name(name)?.as_str()
    }

    /// An action can retire a control while its last frame still awaits presentation.
    pub fn live_generation(&self, node: u32) -> Option<u32> {
        self.engine.node_generation(node)
    }

    /// Smooth resized stills, averaging a grid of samples for large reductions.
    #[cfg(feature = "smooth-pictures")]
    pub fn smooth_pictures_with(&mut self, pictures: Pictures) {
        self.pictures_with(pictures);
        self.sampling = crate::frame::Sampling::Smooth;
    }

    /// Ask for each source only until it has a picture, and again if it leaves and returns.
    #[cfg(all(feature = "smooth-pictures", feature = "web-reads"))]
    pub fn still_pictures_with(&mut self, pictures: Pictures) {
        self.stills = true;
        self.smooth_pictures_with(pictures);
    }

    /// A platform that returns true for a node draws its face over the frame.
    pub fn stage_with(&self, native: impl FnMut(u32, Kind, Rect) -> bool) -> Painted {
        self.stage_in(Vec::new(), native)
    }

    /// Paint into retired storage. The displayed pixels and input targets stay live.
    pub fn stage_in(
        &self,
        pixels: Vec<u32>,
        mut native: impl FnMut(u32, Kind, Rect) -> bool,
    ) -> Painted {
        self.stage_native(pixels, &mut native, |_| Effect::default())
    }

    pub fn stage_native(
        &self,
        pixels: Vec<u32>,
        native: &mut impl crate::paint::Native,
        effect: impl Fn(u32) -> Effect,
    ) -> Painted {
        self.stage_native_layers::<false>(pixels, native, None, effect)
    }

    /// How a node draws its box away from its layout.
    #[cfg(feature = "poses")]
    pub fn pose(&self, node: u32) -> Option<crate::paint::Pose> {
        let node = self.snapshot.item(node)?.node;
        let size = [node.width, node.height];
        let (_, paint) = self.engine.painted_motion(node.node, size)?;
        exact_core_engine::resting_pose(&paint?, size).map(crate::paint::Pose)
    }

    pub fn stage_native_layers<const HARDWARE: bool>(
        &self,
        pixels: Vec<u32>,
        native: &mut impl crate::paint::Native,
        batch: Option<&mut Vec<crate::paint::Quad>>,
        effect: impl Fn(u32) -> Effect,
    ) -> Painted {
        self.stage_presented_layers::<HARDWARE>(pixels, native, batch, effect, None)
    }

    /// Also draw the pictures of elements no longer in the scene.
    pub fn stage_presented_layers<const HARDWARE: bool>(
        &self,
        pixels: Vec<u32>,
        native: &mut impl crate::paint::Native,
        batch: Option<&mut Vec<crate::paint::Quad>>,
        effect: impl Fn(u32) -> Effect,
        #[cfg(feature = "motion-ends")] motion: Option<&motion::Motion>,
        #[cfg(not(feature = "motion-ends"))] _motion: Option<&()>,
    ) -> Painted {
        paint_with::<HARDWARE>(
            &self.view(),
            self.sampling,
            &self.navigation,
            self.palette(),
            None,
            pixels,
            native,
            batch,
            &effect,
            #[cfg(feature = "motion-ends")]
            motion.map_or(&[], motion::Motion::leaving),
            None,
            Default::default(),
        )
    }

    /// Only for a presenter that samples the offsets on every committed turn.
    pub fn project_positions(&mut self) -> Option<()> {
        self.engine.project_positions()
    }

    pub fn presentation_offsets(&self) -> Option<(u64, &[(u32, i16, i16)])> {
        self.engine.presentation_offsets()
    }

    /// Draw without native controls or per-frame effects. Only a presented
    /// frame of this revision can supply offscreen input targets.
    pub fn stage_static_layers<'a, const HARDWARE: bool>(
        &self,
        pixels: Vec<u32>,
        quads: impl Into<Option<&'a mut Vec<crate::paint::Quad>>>,
    ) -> Painted {
        let previous = self.presented.as_ref().filter(|_| self.unshown.is_none());
        crate::paint::paint_static::<HARDWARE>(
            &self.view(),
            self.sampling,
            &self.navigation,
            self.palette(),
            pixels,
            quads.into(),
            previous,
        )
    }

    /// With a hardware clear, a nonempty batch carries only the dimensions
    /// of its base. An empty batch always carries the complete CPU image.
    pub fn stage_layers<const HARDWARE: bool>(
        &self,
        pixels: Vec<u32>,
        quads: &mut Vec<crate::paint::Quad>,
        effect: impl Fn(u32) -> Effect,
    ) -> Painted {
        self.stage_native_layers::<HARDWARE>(pixels, &mut |_, _, _| false, Some(quads), effect)
    }

    /// Hold the applied snapshot while a display owns the staged frame.
    /// Timers and deliveries can still run, even when a hidden window stops drawing.
    pub fn hold_presentation(&mut self) {
        self.awaiting_display = true;
        self.stale = false;
    }

    /// A guarded reset can retire a hidden frame that GTK will never paint.
    #[cfg(all(target_os = "linux", feature = "commands"))]
    pub(crate) fn revoke_presentation(&mut self) -> Result<(), String> {
        self.cancel_height()?;
        self.presented = None;
        self.editor = None;
        self.blur = None;
        self.scroll.clear();
        #[cfg(feature = "pointing")]
        self.across.clear();
        #[cfg(feature = "follow-end")]
        self.follow.clear();
        self.typed.clear();
        self.menus.dismiss(0);
        self.menus.hint = None;
        self.focus = None;
        // An applied revision may still be waiting for its first staging.
        // Refuse that revision too. Its controls refer to the previous visit.
        self.awaiting_display = false;
        if let Some(revision) = self.unshown.take() {
            if self.engine.refuse(self.acknowledgement(revision)) != Verdict::Accepted {
                return Err("Unable to retire the guarded window revision".into());
            }
        }
        self.settle()?;
        Ok(())
    }

    /// Borrow the applied revision and its current input and scroll state for painting.
    pub fn view(&self) -> View<'_> {
        let (focus, caret) = self.painted_focus();
        View {
            snapshot: &self.snapshot,
            companion: &self.companion,
            menus: Some(&self.menus),
            scroll: &self.scroll,
            #[cfg(feature = "pointing")]
            across: Some(&self.across),
            focus,
            caret,
            typed: &self.typed,
            #[cfg(feature = "slider")]
            slider: self.slider_position(),
            #[cfg(feature = "slider")]
            suggestions: Some(&self.engine),
            #[cfg(feature = "pull-refresh")]
            pulls: self.pulls.as_deref(),
            pictures: &self.given,
            #[cfg(feature = "artwork")]
            artwork: self.artwork.as_deref().map(|a| (a, &a.drawings)),
            #[cfg(feature = "dialogs")]
            actions: self.dialogs.as_ref().and_then(|d| d.actions),
            plan: self.engine.plan(),
            #[cfg(feature = "places")]
            places: self.places,
            #[cfg(feature = "custom-sidebar")]
            size: self.frame_size(),
            #[cfg(not(feature = "custom-sidebar"))]
            size: self.size,
            #[cfg(feature = "custom-sidebar")]
            sidebar_host: self.sidebar_host(),
        }
    }

    /// `painted` has been handed to the display: input is aimed at it from now on. The
    /// revision it shows is acknowledged, and what the session changed while the frame
    /// was on its way is applied, for the next frame.
    pub fn present(&mut self, painted: Painted) -> Result<(), String> {
        self.present_recycling(painted).map(drop)
    }

    /// Present and give the caller the pixels of the frame this one replaced.
    pub fn present_recycling(&mut self, painted: Painted) -> Result<Vec<u32>, String> {
        let previous = self.present_replacing(painted)?;
        Ok(previous.map(|old| old.frame.pixels).unwrap_or_default())
    }

    /// Present a frame, and return the one that it replaces.
    pub fn present_replacing(&mut self, painted: Painted) -> Result<Option<Painted>, String> {
        #[cfg(feature = "follow-end")]
        if self.unshown.is_some() {
            self.observe_followers(&painted);
        }
        let mut previous = self.presented.replace(painted);
        self.presented.as_ref().unwrap().recycle(&mut previous);
        let held = std::mem::take(&mut self.awaiting_display);
        self.stale &= held;
        let revision = self.unshown.take();
        if let Some(revision) = revision {
            let shown = self.acknowledgement(revision);
            self.engine.acknowledge(shown);
            #[cfg(any(
                feature = "commands",
                feature = "surface-snapshots",
                feature = "toggles"
            ))]
            {
                let commands = self.engine.take_acknowledged_host_commands(shown);
                self.resolved_commands(commands);
            }
        }
        if held || revision.is_some() {
            self.settle_shown()?;
        }
        Ok(previous)
    }

    /// Paint and present in one step, where nothing is between the two: a test, or a
    /// frame written to a file.
    pub fn frame(&mut self) -> Result<&Frame, String> {
        let staged = self.stage();
        self.present(staged)?;
        Ok(&self
            .presented
            .as_ref()
            .expect("a frame was just presented")
            .frame)
    }
}

#[cfg(test)]
#[path = "stage_tests.rs"]
mod tests;
