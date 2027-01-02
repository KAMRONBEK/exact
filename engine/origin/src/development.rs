//! What a development host reads on a [`Collecting`] engine, with no compiler: the inner
//! [`CoreEngine`] read without moving it, and the entries that take `&mut` on that engine,
//! none of which lends it to a closure. Each entry ends as [`Collecting`]'s own dispatch
//! ends a turn: it publishes what the turn left owed. Opening from an app compiled with its
//! source map, and what else needs the compiler, is the development package's
//! (`engine/origin/development`).

use super::*;
use exact_style_api::StyleTrace;

impl Collecting {
    /// Read a committed root slot value by name.
    pub fn slot(&self, name: &str) -> Option<&Value> {
        self.engine.slot_by_name(name)
    }

    /// Read a committed root derive value by name.
    pub fn derive(&self, name: &str) -> Option<&Value> {
        self.engine.derive_by_name(name)
    }

    /// Read a settled scalar resource value by name.
    pub fn resource(&self, name: &str) -> Option<&Value> {
        self.engine.resource_by_name(name)
    }

    /// Format a sealed secret handle for `name` using this engine's account seal.
    pub fn sealed_handle(&self, name: &str) -> Option<String> {
        self.engine
            .account_seal()
            .map(|seal| format!("\u{1}{seal}{name}\u{1}"))
    }

    /// The core engine this one runs, for read-only inspection; reading it moves nothing.
    pub fn engine(&self) -> &CoreEngine {
        &self.engine
    }

    #[cfg(all(feature = "development", not(exact_core_product)))]
    pub fn test_clock(&mut self, step: TestClock) -> Result<Option<TestClock>, String> {
        self.turn(|engine| engine.test_clock(step))
    }

    /// [`CoreEngine::restore_window_record`] for the collection's window.
    #[cfg(all(feature = "development", not(exact_core_product)))]
    pub fn restore_window_record(&mut self, record: &str) -> Result<(), String> {
        self.dispatch(|engine| engine.restore_window_record(record))
    }

    /// [`CoreEngine::set_window_account`] for the collection's window.
    #[cfg(all(feature = "development", not(exact_core_product)))]
    pub fn set_window_account(&mut self, account: &str) {
        self.dispatch(|engine| engine.set_window_account(account));
    }

    /// [`CoreEngine::settle_root_state`] for the collection's window.
    #[cfg(all(feature = "development", not(exact_core_product)))]
    pub fn settle_root_state(&mut self, writes: Vec<(SlotsId, Value)>) -> Verdict {
        self.dispatch(|engine| engine.settle_root_state(writes))
    }

    forward_methods! { Collecting;
        /// Update a buffered list between frames without dispatching a scroll turn.
        #[cfg(feature = "intersections")]
        pub fn move_quiet_window(&mut self, node: u32, offset: f64) -> bool;
        /// Take the displayed revision with its matching desktop metadata (LLP 1231.000 D10).
        pub fn take_revision_with_terminal(
            &mut self,
            previous: Option<&exact_core_engine::TerminalCompanion>,
        ) -> Result<Option<(Revision, exact_core_engine::TerminalCompanion)>, String>;
        /// Editor commands belong to the current collection, even when the scene is unchanged.
        pub fn take_editor_commands(&mut self) -> Vec<(String, exact_core_engine::EditorCommand)>;
        /// The scroll commands of the collection's actions, for a window that scrolls by itself.
        pub fn take_scroll_commands(&mut self) -> Vec<(String, Vec<Value>)>;
        /// The popover commands of the collection's actions, for a window that opens popovers itself.
        pub fn take_popover_commands(&mut self) -> Vec<(String, Vec<Value>)>;
        /// Has a committed action replaced the displayed modal scope?
        pub fn take_terminal_dialog_change(&mut self) -> bool;
        pub fn take_prevented(&mut self) -> bool;
        pub fn take_window_close(&mut self) -> bool;
        #[cfg(feature = "motion-results")]
        pub fn take_awaited_motions(&mut self) -> Vec<(u32, u32)>;
        pub fn take_selection_clear(&mut self) -> bool;
        /// The texts of `postMessage` for the canvases of the app's own surfaces, oldest first.
        pub fn take_surface_messages(&mut self) -> Vec<exact_core_engine::SurfaceMessage>;
        /// The `fastSeek` calls of the collection's actions, for a window that plays its videos.
        #[cfg(feature = "gtk-video")]
        pub fn take_video_seeks(&mut self) -> Vec<(String, f64)>;
        /// The sounds of the collection's actions, for a window that plays them.
        pub fn take_sounds(
            &mut self,
            voices: &mut exact_core_engine::sounds::Voices,
        ) -> Vec<exact_core_engine::sounds::Op>;
        /// The next window that the app asked for, on a host that opens one.
        pub fn pop_window_intent(&mut self) -> Option<WindowIntent>;
        pub fn take_clipboard_writes(&mut self, emit: impl FnMut(&str));
        pub fn take_delivery_check(&mut self) -> bool;
        /// Drain committed feedback from the collection's current engine.
        pub fn take_haptics(&mut self, emit: impl FnMut(u8));
        /// Record the host's currently presented modal dialog stack on the inner engine.
        #[cfg(exact_native)]
        pub fn set_presented_dialogs(&mut self, open: &[Node]);
        #[cfg(exact_native)]
        pub fn report_modal_panels(&mut self, panels: &[(Node, u32)]);
        /// Read the most recent native event decision (e.g. `request-close` / `preventDefault()`).
        #[cfg(exact_native)]
        pub fn native_decision(&self) -> exact_scene::NativeDecision;
        /// Install the compiler's site table for the plan with its collection window.
        pub fn development_sites(&mut self, bytes: &[u8]) -> Result<(), String>;
    }

    #[cfg(feature = "clipboard-order")]
    pub fn take_ordered_clipboard_writes(&mut self) -> Vec<exact_core_engine::ClipboardWrite> {
        self.engine.take_ordered_clipboard_writes()
    }

    /// [`CoreEngine::stream_turn`] for a source of the collection's app.
    #[cfg(all(feature = "development", not(exact_core_product)))]
    pub fn stream_turn(
        &mut self,
        capability: &Capability,
        event: &exact_core_engine::StreamTurn,
    ) -> Verdict {
        match capability {
            Capability::Engine(cap) => self.dispatch(|engine| engine.stream_turn(cap, event)),
            Capability::Source(_) => Verdict::AppRefused,
        }
    }

    #[cfg(all(feature = "app-modules", not(exact_core_product)))]
    pub fn open_actor_read(&mut self, capability: &Capability) -> Verdict {
        self.open_stream_read(capability, false)
    }

    #[cfg(all(feature = "app-modules", not(exact_core_product)))]
    pub fn open_stream_read(&mut self, capability: &Capability, lossless: bool) -> Verdict {
        match capability {
            Capability::Engine(cap) => self.engine.open_stream_read(cap, lossless),
            Capability::Source(_) => Verdict::AppRefused,
        }
    }

    #[cfg(all(feature = "app-modules", not(exact_core_product)))]
    pub fn finish_actor_read(&mut self, capability: &Capability) -> Verdict {
        match capability {
            Capability::Engine(cap) => self.engine.finish_actor_read(cap),
            Capability::Source(_) => Verdict::AppRefused,
        }
    }

    /// Show the value of a module's stream, as [`CoreEngine::publish_module_value`] does.
    #[cfg(feature = "app-modules")]
    pub fn publish_module_value(
        &mut self,
        capability: &Capability,
        sequence: u64,
        value: Value,
    ) -> Verdict {
        match capability {
            Capability::Engine(cap) => {
                self.dispatch(|engine| engine.publish_module_value(cap, sequence, value))
            }
            Capability::Source(_) => Verdict::AppRefused,
        }
    }

    /// Show one plan-encoded sample of a compiled stream.
    #[cfg(all(feature = "app-modules", not(exact_core_product)))]
    pub fn publish_stream_value_bytes(
        &mut self,
        capability: &Capability,
        sequence: u64,
        bytes: &[u8],
    ) -> Verdict {
        match capability {
            Capability::Engine(cap) => {
                self.dispatch(|engine| engine.publish_stream_value_bytes(cap, sequence, bytes))
            }
            Capability::Source(_) => Verdict::AppRefused,
        }
    }

    /// Show one IBSL v1 table sample of a compiled stream without copying across the boundary.
    #[cfg(all(feature = "app-modules", not(exact_core_product)))]
    pub fn publish_stream_table(
        &mut self,
        capability: &Capability,
        sequence: u64,
        table: &exact_engine_api::SharedBytes,
    ) -> Verdict {
        match capability {
            Capability::Engine(cap) => {
                self.dispatch(|engine| engine.publish_stream_table(cap, sequence, table))
            }
            Capability::Source(_) => Verdict::AppRefused,
        }
    }

    /// Show one raw `Bytes` sample of a compiled stream without copying across the boundary.
    #[cfg(all(feature = "app-modules", not(exact_core_product)))]
    pub fn publish_stream_bytes(
        &mut self,
        capability: &Capability,
        sequence: u64,
        bytes: &exact_engine_api::SharedBytes,
    ) -> Verdict {
        match capability {
            Capability::Engine(cap) => {
                self.dispatch(|engine| engine.publish_stream_bytes(cap, sequence, bytes))
            }
            Capability::Source(_) => Verdict::AppRefused,
        }
    }

    /// Run a root event of a package, as [`CoreEngine::module_activation`] does.
    #[cfg(feature = "app-modules")]
    pub fn module_activation(
        &mut self,
        package: &str,
        name: &str,
        decode: impl FnOnce(&exact_plan::Plan, exact_plan::TypesId) -> Option<Value>,
    ) -> Verdict {
        self.dispatch(|engine| engine.module_activation(package, name, decode))
    }

    /// Close a presented dialog on a host that admits no Cancel or Close handlers.
    pub fn close_terminal_modal_silently(&mut self, id: &str) -> bool {
        let closed = self.engine.close_terminal_modal_silently(id);
        self.publish_owed();
        closed
    }

    /// [`CoreEngine::surface_event`] for a canvas of the collection's window.
    pub fn surface_event(
        &mut self,
        node: u32,
        generation: u32,
        ended: bool,
        text: &str,
    ) -> Result<(), String> {
        self.dispatch(|engine| engine.surface_event(node, generation, ended, text))
    }

    /// [`CoreEngine::set_surface_record`], which `exactSurface` reads.
    pub fn set_surface_record(&mut self, name: &str, json: Option<&str>) -> Verdict {
        self.dispatch(|engine| engine.set_surface_record(name, json))
    }

    /// [`CoreEngine::video_event`] for a video of the collection's window.
    #[cfg(feature = "gtk-video")]
    pub fn video_event(
        &mut self,
        key: (u32, u32),
        played: (&str, Option<&str>),
        event: exact_plan::EventKind,
        time: Option<f64>,
    ) -> Result<(), String> {
        self.dispatch(|engine| engine.video_event(key, played, event, time))
    }

    pub fn set_modal_bounds(&mut self, group: u32, width: f32, height: f32) -> Verdict {
        self.dispatch(|engine| engine.set_modal_container_bounds(group, width, height))
    }

    pub fn take_host_commands(
        &mut self,
        shown: Option<exact_scene::Acknowledgement>,
    ) -> Vec<exact_core_engine::HostCommand> {
        match shown {
            Some(ack) => self.engine.take_acknowledged_host_commands(ack),
            None => self.engine.take_host_commands(),
        }
    }

    pub fn delivery_checked(
        &mut self,
        status: exact_core_plan::host_facts::DeliveryStatus,
        seq: u64,
        staged: bool,
    ) -> Verdict {
        self.dispatch(|engine| engine.delivery_checked(status, seq, staged))
    }

    /// Acknowledge a presented revision and return any pending imperative dialog commands
    /// (`showModal` / `close`), publishing any owed origin work afterwards.
    #[cfg(exact_native)]
    pub fn acknowledge_dialogs(
        &mut self,
        shown: exact_scene::Acknowledgement,
    ) -> Result<Vec<DialogCommand>, Verdict> {
        let out = self.engine.acknowledge_dialogs(shown);
        self.publish_owed();
        out
    }

    /// Report host-decoded natural image sizes to the inner engine (`exact_origin_view_image_sizes`).
    #[cfg(exact_canvas_images)]
    pub fn image_sizes(&mut self, sizes: &[exact_image_api::ImageSize]) -> Verdict {
        let verdict = self.engine.image_sizes(sizes);
        if verdict == Verdict::Accepted {
            let _ = self.run();
        }
        self.publish_owed();
        verdict
    }

    #[cfg(feature = "development")]
    pub fn test_preference(&mut self, name: &str, value: &str) -> Verdict {
        self.dispatch(|engine| engine.test_preference(name, value))
    }

    #[cfg(all(feature = "development", not(exact_core_product)))]
    pub fn prefer_midi(
        &mut self,
        state: Option<&str>,
        inputs: Option<&[String]>,
        outputs: Option<&[String]>,
    ) -> Result<(), String> {
        self.dispatch(|engine| engine.prefer_midi(state, inputs, outputs))
    }

    #[cfg(all(feature = "development", not(exact_core_product)))]
    pub fn deliver_midi(&mut self, input: &str, offsets: &[(f64, Vec<u8>)]) -> Result<(), String> {
        self.dispatch(|engine| engine.deliver_midi(input, offsets))
    }

    /// Read the app's data source again as `CoreEngine::refresh_app_sources` does, then
    /// publish what its turn left owed.
    #[cfg(feature = "development")]
    pub fn refresh_app_sources(&mut self) -> bool {
        self.dispatch(|engine| engine.refresh_app_sources())
    }

    /// Refresh named app-owned sources via [`CoreEngine::refresh_terminal_sources`].
    #[cfg(feature = "development")]
    pub fn refresh_terminal_sources(&mut self, sources: &[&str]) -> bool {
        self.dispatch(|engine| engine.refresh_terminal_sources(sources) == Ok(true))
    }

    /// [`CoreEngine::refresh_account`] for the collection's window.
    #[cfg(all(feature = "development", not(exact_core_product)))]
    pub fn refresh_account(&mut self) -> bool {
        self.dispatch(CoreEngine::refresh_account)
    }

    /// Dispatch a development carrier's text as `CoreEngine::type_from_host` does, then
    /// publish what its turns left owed.
    pub fn type_from_host(&mut self, test_id: &str, text: String) -> Result<Option<bool>, Verdict> {
        self.dispatch(|engine| engine.type_from_host(test_id, text))
    }

    /// Deliver an ordinary reply as `CoreEngine::deliver_recorded` does, `admitted` seeing it
    /// at admission so the session's journal records it as an ordinary session's does,
    /// then publish what its turn left owed. A refused reply publishes nothing.
    pub fn deliver_recorded(
        &mut self,
        capability: &Capability,
        reply: Reply,
        admitted: impl FnOnce(&Reply),
    ) -> Result<Verdict, Verdict> {
        self.admit(capability)?;
        let before = self.engine.next_turn_index();
        let delivered = match capability {
            Capability::Engine(capability) => {
                self.engine.deliver_recorded(capability, reply, admitted)
            }
            Capability::Source(capability) => self.admit_served(capability).map(|()| {
                admitted(&reply);
                self.deliver_served(capability, reply)
            }),
        };
        if matches!(capability, Capability::Engine(_)) {
            self.after_turns(before);
        }
        self.publish_owed();
        delivered
    }

    /// The style trace `trace` reads on the core engine this one runs, of `property` on
    /// `node` from the selection table `table`, then what it left owed. `trace` is a
    /// function: it captures nothing it could exchange the lent engine with, and returns only
    /// a trace, so the engine owed the publication is the one checked.
    ///
    /// ```compile_fail,E0308
    /// # use exact_core_engine::CoreEngine;
    /// # use exact_engine_origin::Collecting;
    /// # use exact_style_api::StyleTrace;
    /// fn detach(engine: &mut Collecting, spare: &mut CoreEngine) {
    ///     let swap = |lent: &mut CoreEngine, _: u32, _: &str, _: &[u8]| -> Result<StyleTrace, String> {
    ///         std::mem::swap(lent, spare);
    ///         Err(String::new())
    ///     };
    ///     let _ = engine.style_traced(swap, (0, "", &[]));
    /// }
    /// ```
    pub fn style_traced(
        &mut self,
        trace: fn(&mut CoreEngine, Node, &str, &[u8]) -> Result<StyleTrace, String>,
        (node, property, table): (Node, &str, &[u8]),
    ) -> Result<StyleTrace, String> {
        let traced = trace(&mut self.engine, node, property, table);
        self.publish_owed();
        traced
    }

    /// Where plan node `id` (kind 0) or region `id` (kind 2) is written, as the inner
    /// engine places it, then what it left owed.
    #[cfg(any(test, feature = "development"))]
    pub fn located(&mut self, kind: u8, id: u64) -> Option<exact_core_engine::Place> {
        let place = self.engine.located(kind, id);
        self.publish_owed();
        place
    }

    /// The plan an engine opened on `envelope` runs: the envelope's plan with the root slot
    /// that holds the presented window.
    pub fn running_plan(envelope: &[u8]) -> Result<Plan, String> {
        let opened = development_plan(envelope, Admission::Open).map_err(|e| e.to_string())?;
        let declaration = opened.declaration().clone();
        let mut plan = opened.into_plan();
        feed_window(&mut plan, &declaration)?;
        Ok(plan)
    }
}
