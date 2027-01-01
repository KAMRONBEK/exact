//! Explicit one-in-flight publication loan for `android/hybrid` (`LLP 1247.000` D1–D2).
//!
//! Tracks at most one unacknowledged delta in flight to Kotlin with a strictly increasing
//! per-publication `flight_seq` so consecutive theme-only refreshes and engine revisions can
//! never alias settlement identity.

#[cfg(feature = "uniform")]
#[path = "flight/uniform.rs"]
pub(crate) mod uniform;
use crate::Session;
use exact_engine_api::{Acknowledgement, Engine, Verdict};

/// Publication lifecycle held by [`Session`] (`P12`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FlightState {
    #[default]
    Idle,
    InFlight {
        flight_seq: u64,
        session: u64,
        revision: u64,
        generation: u32,
        whole: bool,
        theme_only: bool,
    },
}

impl FlightState {
    fn publication(self) -> Option<(u64, Acknowledgement, bool)> {
        match self {
            Self::Idle => None,
            Self::InFlight {
                flight_seq,
                session,
                revision,
                generation,
                theme_only,
                ..
            } => {
                let ack = Acknowledgement::new(session, revision, generation);
                Some((flight_seq, ack, theme_only))
            }
        }
    }

    fn matching(self, key: (u64, u64, u32)) -> Option<(Acknowledgement, bool)> {
        let (seq, ack, theme_only) = self.publication()?;
        ((seq, ack.revision, ack.generation) == key).then_some((ack, theme_only))
    }

    #[inline]
    pub fn is_in_flight(self) -> bool {
        !matches!(self, Self::Idle)
    }

    #[inline]
    pub fn seq(self) -> u64 {
        self.publication().map_or(0, |(seq, _, _)| seq)
    }
}

/// No URL starts with NUL. Only the engine writes the picture header, so even text with
/// embedded NULs cannot name a node. Tie the node IDs to the scene that resolved them.
#[cfg(exact_android_share)]
fn share_entry(request: exact_core_engine::ShareRequest<u32>, revision: u64) -> Option<String> {
    use std::fmt::Write;
    if request.pictures.len() > 16 {
        return None;
    }
    let mut entry = String::from("\0");
    if !request.pictures.is_empty() {
        write!(entry, "{revision}").ok()?;
        for node in request.pictures {
            write!(entry, ",{}", node as i32).ok()?;
        }
    }
    // U+0001 starts each file, with the number of pictures before it.
    #[cfg(exact_share_files)]
    for (at, path) in &request.paths {
        if path.contains('\u{1}') {
            return None;
        }
        write!(entry, "\u{1}{at} {path}").ok()?;
    }
    let mut text = request.text;
    if let Some(url) = request.url {
        if crate::window::url_scheme(&url)?.eq_ignore_ascii_case("file") {
            return None;
        }
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(&url);
    }
    let title = request.title.replace('\0', "");
    write!(entry, "\0{title}\0{text}").ok()?;
    Some(entry)
}

impl Session {
    fn queue_commands(&mut self, shown: Option<Acknowledgement>) {
        use exact_core_engine::HostCommand::*;
        if !cfg!(any(
            exact_android_open_url,
            exact_list_reveals,
            exact_field_commands,
            all(exact_native, exact_android_frames),
            exact_media_seek,
            exact_canvas_capture,
            exact_show_picker,
            exact_motion_transaction,
            exact_video_picture,
            exact_app_scheme,
            exact_motion_results,
            not(exact_core_product)
        )) {
            return;
        }
        // The engine applies a task's setScheme only when the host takes it here.
        let commands = match shown {
            Some(ack) => self.engine.take_acknowledged_host_commands(ack),
            None => self.engine.take_host_commands(),
        };
        for command in commands {
            match command {
                #[cfg(exact_android_open_url)]
                OpenUrl(url) => {
                    // NUL marks a share, and U+0001 a file. The Activity refuses an empty URL in
                    // their place.
                    let marked = cfg!(exact_android_share) && url.starts_with('\0')
                        || cfg!(exact_show_file) && url.starts_with('\u{1}');
                    let url = if marked { String::new() } else { url };
                    self.engine.android_launches().push(url);
                }
                #[cfg(exact_android_share)]
                Share(request) => {
                    let share = request
                        .and_then(|r| share_entry(*r, self.snapshot.header.revision))
                        .unwrap_or_else(|| "\0\0\0".into());
                    self.engine.android_launches().push(share);
                }
                #[cfg(all(exact_android_open_url, exact_show_file))]
                ShowFile(file) => {
                    let (path, title) = *file;
                    // The Activity refuses an empty path in the place of one that holds its mark.
                    let path = if path.contains('\0') { "" } else { &path };
                    let title = title.replace('\0', "");
                    let entry = format!("\u{1}{path}\0{title}");
                    self.engine.android_launches().push(entry);
                }
                #[cfg(all(exact_native, exact_android_frames))]
                Frame(..) => self.host_commands.push(command),
                #[cfg(exact_media_seek)]
                SeekMedia(..) => self.host_commands.push(command),
                #[cfg(exact_video_picture)]
                FloatVideo(..) => self.host_commands.push(command),
                #[cfg(exact_canvas_capture)]
                CaptureCanvas(..) => self.host_commands.push(command),
                #[cfg(exact_show_picker)]
                ShowPicker { .. } => self.host_commands.push(command),
                #[cfg(exact_list_reveals)]
                Reveal(..) | RevealInsets(..) | ScrollBy(..) => self.host_commands.push(command),
                #[cfg(all(exact_list_reveals, any(not(exact_core_product), exact_reveal_results)))]
                RevealTicket(..) => self.host_commands.push(command),
                #[cfg(all(
                    exact_native,
                    exact_android_canvas,
                    exact_choice_keys,
                    exact_field_commands
                ))]
                ChoiceFocus(_) => self.host_commands.push(command),
                #[cfg(exact_field_commands)]
                Focus(_) | Blur | BlurField(_) | SelectText(_) | TextRange(..) => {
                    self.host_commands.push(command)
                }
                #[cfg(all(exact_field_commands, exact_set_range_text))]
                ReplaceText(..) => self.host_commands.push(command),
                #[cfg(all(exact_field_commands, exact_markdown_field))]
                Format(..) => self.host_commands.push(command),
                // The scene of an acknowledged revision has already carried its tickets.
                #[cfg(exact_motion_results)]
                AwaitMotion(ticket, node) if shown.is_none() => self.awaited.push((ticket, node)),
                // The engine has stored it.
                SetScheme(_) => {}
                _ => {}
            }
        }
    }

    /// Current publication flight state (`LLP 1247.000` D1).
    #[inline]
    pub fn flight_state(&self) -> FlightState {
        self.flight
    }

    /// Monotonic publication sequence of the currently in-flight delta (`0` when `Idle`).
    #[inline]
    pub fn in_flight_seq(&self) -> u64 {
        self.flight.seq()
    }

    /// A flight, queued refresh or unsuccessful take still needs delivery.
    pub fn has_pending_revision(&self) -> bool {
        #[cfg(all(
            exact_native,
            exact_android_canvas,
            exact_canvas_images,
            any(exact_android_image_events, not(exact_core_product))
        ))]
        if self.engine.image_scene_pending() {
            return true;
        }
        #[cfg(all(exact_native, exact_dialogs))]
        if self.dialogs.pending_tail_sync || !self.dialogs.deferred_invokers.is_empty() {
            return true;
        }
        #[cfg(any(
            exact_list_reveals,
            exact_field_commands,
            exact_android_frames,
            exact_media_seek,
            exact_canvas_capture,
            exact_show_picker,
            exact_motion_transaction,
            exact_video_picture
        ))]
        if !self.host_commands.is_empty() {
            return true;
        }
        #[cfg(exact_motion_results)]
        if !self.awaited.is_empty() {
            return true;
        }
        let refresh = self.pending_theme_refresh || self.need_whole_delta;
        self.take_failed || self.flight.is_in_flight() || refresh
    }

    /// Invalidate incremental wire-encoder caches so the next delta must start clean (`LLP 1247.000` D2).
    pub(crate) fn invalidate_encoder_caches(&mut self) {
        self.sent_nodes.clear();
        self.clear_sent_geom();
        self.sent_children.clear();
        self.sent_inert.clear();
        self.sent_entry_nodes.clear();
        self.cover_roots.clear();
        self.prev_quiet.clear();
        self.gesture_nodes.clear();
        self.prev_gesture_styles.clear();
        #[cfg(all(feature = "tier2-text", exact_tier2_text))]
        {
            self.tier2_delta.reset();
        }
        #[cfg(all(exact_native, exact_video))]
        self.live_videos.clear();
        #[cfg(all(exact_native, exact_audio))]
        self.sent_audio.clear();
        #[cfg(exact_vectors)]
        self.live_vectors.clear();
        #[cfg(all(exact_native, exact_transforms))]
        self.live_transforms.clear();
        #[cfg(all(exact_native, exact_gradients))]
        self.gradient_schemes.clear();
        #[cfg(all(exact_native, exact_markdown_labels))]
        self.atom_schemes.clear();
        #[cfg(all(exact_native, exact_field_decorations))]
        self.decoration_schemes.clear();
        #[cfg(all(exact_native, exact_backdrop_blur))]
        self.sent_backdrops.clear();
        #[cfg(all(exact_native, exact_dialogs))]
        self.dialogs.clear_cache();
        #[cfg(all(exact_native, exact_scene_admission))]
        self.sent_scopes.clear();
        #[cfg(any(
            exact_dynamic_colours,
            all(exact_native, any(exact_material_backdrop, not(target_os = "android")))
        ))]
        self.dynamic_colours.clear_accent_text();
        #[cfg(all(exact_native, exact_native_views))]
        {
            self.live_native_views.clear();
            self.live_native_view_flags.clear();
        }
    }

    /// Acknowledge the currently in-flight delta once Kotlin has applied it on the UI thread (`LLP 1247.000` D1).
    pub fn acknowledge_delta(&mut self, seq: u64, revision: u64, generation: u32) -> bool {
        let Some((ack, theme_only)) = self.flight.matching((seq, revision, generation)) else {
            return false;
        };
        #[cfg(all(exact_native, exact_dialogs))]
        let mut dialog_commands = Vec::new();
        if !theme_only {
            #[cfg(all(exact_native, exact_dialogs))]
            if self.dialogs.dialog_commands_enabled {
                match exact_engine_api::DialogCommands::acknowledge_dialogs(
                    crate::core_engine::core(&mut self.engine),
                    ack,
                ) {
                    Ok(cmds) => dialog_commands = cmds,
                    Err(_) => return false,
                }
            } else if self.engine.acknowledge(ack) != Verdict::Accepted {
                return false;
            }
            #[cfg(not(all(exact_native, exact_dialogs)))]
            if self.engine.acknowledge(ack) != Verdict::Accepted {
                return false;
            }
            self.queue_commands(Some(ack));
        }
        #[cfg(exact_motion_results)]
        self.awaited.clear();
        self.flight = FlightState::Idle;
        self.need_whole_delta = false;
        #[cfg(all(exact_native, exact_dialogs))]
        if !theme_only {
            if !dialog_commands.is_empty() {
                let _ = self.apply_dialog_commands(&dialog_commands);
            }
            self.flush_deferred_invokers(self.dialogs.last_now_ms);
        }
        #[cfg(all(exact_native, exact_geometry_observers))]
        if !theme_only {
            self.report_sizes();
        }
        true
    }

    /// Refuse the currently in-flight delta after a UI decode/apply failure, invalidating
    /// incremental encoder caches and requesting a whole snapshot from `CoreEngine` (`LLP 1247.000` D2).
    pub fn refuse_delta(&mut self, seq: u64, revision: u64, generation: u32) -> bool {
        let Some((ack, theme_only)) = self.flight.matching((seq, revision, generation)) else {
            return false;
        };
        let skip_reset = self.seed_skip_encoder_reset_on_refuse;
        if !skip_reset {
            self.invalidate_encoder_caches();
        }
        if !theme_only {
            // Only the suffix belongs to the refused revision. Earlier tickets from
            // a turn without a revision still need to reach the recovered canvas.
            #[cfg(exact_motion_results)]
            let retry = self.awaited.len() - self.engine.scene_motions(ack).count();
            if self.engine.refuse(ack) != Verdict::Accepted {
                return false;
            }
            #[cfg(exact_motion_results)]
            self.awaited.truncate(retry);
            #[cfg(all(
                exact_native,
                exact_dialogs,
                any(
                    exact_list_reveals,
                    exact_field_commands,
                    exact_android_frames,
                    exact_media_seek,
                    exact_canvas_capture,
                    exact_show_picker,
                    exact_video_picture
                )
            ))]
            self.host_commands.clear();
            self.need_whole_delta = !skip_reset;
        } else {
            self.pending_theme_refresh = true;
        }
        self.flight = FlightState::Idle;
        true
    }

    /// Acknowledge whatever publication is currently in flight (test convenience helper).
    pub fn acknowledge_in_flight(&mut self) -> bool {
        self.flight
            .publication()
            .is_some_and(|(seq, ack, _)| self.acknowledge_delta(seq, ack.revision, ack.generation))
    }

    /// Take the next pending scene revision, apply it to Rust's snapshot, and encode the
    /// incremental binary delta for Android's HWUI canvas renderer.
    ///
    /// At most one publication stays in flight at a time (`LLP 1247.000` D1); intermediate engine
    /// mutations coalesce inside `CoreEngine` until Kotlin calls [`Session::acknowledge_delta`] or
    /// [`Session::refuse_delta`].
    pub fn take_delta(&mut self) -> Option<&[u8]> {
        if self.flight.is_in_flight() {
            return None;
        }
        // The writer wakes the owner when the first window of records is ready.
        // Later writes can show their changes before the store answers.
        #[cfg(any(exact_collection, not(any(target_os = "android", exact_core_product))))]
        if self.next_flight_seq == 0 && self.engine.awaiting_records() {
            return None;
        }
        // Deliver the accepted scene's commands with its dialog stack before
        // another revision can replace their targets.
        #[cfg(all(
            exact_native,
            exact_dialogs,
            any(
                exact_list_reveals,
                exact_field_commands,
                exact_android_frames,
                exact_media_seek,
                exact_canvas_capture,
                exact_show_picker,
                exact_video_picture
            )
        ))]
        if !self.host_commands.is_empty() {
            let h = self.snapshot.header;
            self.encode_tail_only(h.revision, h.generation);
            self.loan(false, true);
            return Some(&self.delta_buf);
        }
        self.take_failed = false;
        #[cfg(all(exact_native, exact_dialogs))]
        let check_radius = self.engine.dialog_styles_pending();
        let mut chosen = None;
        for _attempt in 0..2 {
            let previous = self
                .dynamic_test_ids
                .then_some(|node| self.test_ids.get(&node).map(String::as_str));
            match self.engine.take_revision_with_test_ids(previous) {
                Ok(Some((rev, renamed))) => {
                    let h = rev.header;
                    let ack = Acknowledgement::new(h.session, h.revision, h.generation);
                    #[cfg(not(exact_dynamic_colours))]
                    {
                        #[cfg(not(exact_no_scene_colours))]
                        let has_colour_roles = !rev.colour_roles.is_empty();
                        #[cfg(exact_no_scene_colours)]
                        let has_colour_roles = false;
                        #[cfg(exact_canvas_images)]
                        let has_symbol_ink = rev.imagery.iter().any(|s| s.symbol_ink != 0);
                        #[cfg(not(exact_canvas_images))]
                        let has_symbol_ink = false;
                        if has_colour_roles || has_symbol_ink {
                            self.error =
                                "scene emitted colour roles without --cfg exact_dynamic_colours"
                                    .into();
                            let _ = self.engine.refuse(ack);
                            return None;
                        }
                    }
                    let rev_has_pos_only_move = rev.header.whole == 0
                        && !self.pending_theme_refresh
                        && !self.need_whole_delta
                        && !self.sent_nodes.is_empty()
                        && self.rev_has_pure_position_move(&rev);
                    #[cfg(all(exact_native, any(exact_exit_motion, not(target_os = "android"))))]
                    let leaving = crate::exit_motion::leaving(&self.snapshot, &rev);
                    if let Err(err) = self.snapshot.apply(&rev) {
                        self.error = err;
                        let _ = self.engine.refuse(ack);
                        self.invalidate_encoder_caches();
                        self.need_whole_delta = true;
                        continue;
                    }
                    #[cfg(feature = "uniform")]
                    if let Some(uniform) = &mut self.tier2_delta.uniform {
                        uniform.apply(&rev, &self.engine);
                    }
                    #[cfg(all(exact_native, any(exact_exit_motion, not(target_os = "android"))))]
                    {
                        self.leaving = leaving;
                    }
                    #[cfg(all(
                        exact_native,
                        any(exact_page_keyframes, not(target_os = "android"))
                    ))]
                    {
                        self.snapshot_page_motion =
                            crate::page_motion::read(&self.snapshot, &self.engine);
                    }
                    #[cfg(any(exact_back_fence, not(target_os = "android")))]
                    if !self.snapshot.entries().is_empty() {
                        self.snapshot_back_top = self.engine.back_top_visit();
                        self.snapshot_back_popped = self.engine.back_popped_visits();
                        self.snapshot_col_rects = self.column_rects();
                        #[cfg(not(exact_native))]
                        {
                            self.snapshot_selected_orders = self.engine.selected_tab_orders();
                        }
                        #[cfg(exact_native)]
                        {
                            self.snapshot_back_guarded = self.engine.back_top_is_guarded();
                        }
                    } else {
                        self.snapshot_back_top = None;
                        self.snapshot_back_popped.clear();
                        self.snapshot_col_rects.clear();
                        #[cfg(not(exact_native))]
                        {
                            self.snapshot_selected_orders = None;
                        }
                        #[cfg(exact_native)]
                        {
                            self.snapshot_back_guarded = false;
                        }
                    }
                    #[cfg(all(exact_native, exact_hrefs))]
                    {
                        self.snapshot_auth_epoch = self.engine.seen_auth_epoch();
                    }
                    chosen = Some((rev, ack, renamed, rev_has_pos_only_move));
                    break;
                }
                Ok(None) => {
                    self.queue_commands(None);
                    break;
                }
                Err(err) => {
                    self.error = err;
                    self.take_failed = true;
                    return None;
                }
            }
        }
        // The rows that show are known once the scene is laid out, and the page that
        // `scrollBy(x, y)` moves once the commands are drained.
        #[cfg(exact_android_diagnostics)]
        while let Some(warning) = self.engine.next_limit() {
            crate::log_warning(Some(warning));
        }
        #[cfg(any(exact_app_scheme, not(exact_core_product)))]
        self.follow_app_scheme();
        #[cfg(all(exact_native, exact_dialogs))]
        if check_radius || chosen.is_some() {
            self.dialogs.sync_radius(&self.engine);
        }
        let Some((rev, ack, renamed, rev_has_pos_only_move)) = chosen else {
            let hdr = self.snapshot.header;
            if self.roots.is_empty() {
                return None;
            }
            #[cfg(all(exact_native, exact_dialogs))]
            self.flush_deferred_invokers(self.dialogs.last_now_ms);
            let whole = self.pending_theme_refresh || self.need_whole_delta;
            #[cfg(all(exact_native, exact_audio, exact_audio_level))]
            let renamed = self.sound_renamed();
            #[cfg(not(all(exact_native, exact_audio, exact_audio_level)))]
            let renamed = false;
            if whole {
                self.pending_theme_refresh = false;
                self.encode_whole_from_snapshot(hdr.revision, hdr.generation);
            } else if renamed || self.has_pending_revision() {
                self.encode_tail_only(hdr.revision, hdr.generation);
            } else {
                return None;
            }
            self.loan(whole, true);
            return Some(&self.delta_buf);
        };
        #[cfg(any(
            exact_list_reveals,
            exact_field_commands,
            exact_android_frames,
            exact_media_seek,
            exact_canvas_capture,
            exact_show_picker,
            exact_motion_transaction,
            exact_video_picture
        ))]
        self.engine
            .take_scene_commands(ack, &mut self.host_commands);
        // Take it before a dialog can hold the other commands: it belongs to this scene alone.
        #[cfg(exact_motion_transaction)]
        self.host_commands.retain(|command| {
            let other = *command != exact_core_engine::HostCommand::StillTransitions;
            self.still |= !other;
            other
        });
        #[cfg(exact_motion_results)]
        for (ticket, node) in self.engine.scene_motions(ack) {
            #[cfg(all(exact_native, any(exact_exit_motion, not(target_os = "android"))))]
            let node = (self.leaving.iter())
                .find(|exit| exit.own == node)
                .map_or(node, |exit| exit.shown);
            self.awaited.push((ticket, node));
        }
        let renewed = self.engine_mut().take_renewed_views();
        #[cfg(all(exact_native, exact_dialogs))]
        {
            let (retired, changed) = self.dialogs.reconcile(&self.snapshot);
            if changed {
                self.sync_presented_dialogs_to_engine(&retired);
            }
            if !self.dialogs.dialog_commands_enabled && !self.dialogs.deferred_invokers.is_empty() {
                self.flush_deferred_invokers(self.dialogs.last_now_ms);
            }
        }
        let force_whole = self.pending_theme_refresh || self.need_whole_delta;
        self.pending_theme_refresh = false;
        let whole = rev.header.whole != 0 || force_whole;
        #[cfg(all(
            exact_native,
            exact_dialogs,
            any(
                exact_list_reveals,
                exact_field_commands,
                exact_android_frames,
                exact_media_seek,
                exact_canvas_capture,
                exact_show_picker,
                exact_video_picture
            )
        ))]
        let held = (self.engine.has_in_flight_dialog_commands()
            || !self.dialogs.deferred_invokers.is_empty())
        .then(|| std::mem::take(&mut self.host_commands));
        self.encode_delta_with_ids(&rev, &renewed, &renamed, force_whole, rev_has_pos_only_move);
        #[cfg(all(
            exact_native,
            exact_dialogs,
            any(exact_route_sheets, not(exact_core_product))
        ))]
        self.release_route_sheets();
        #[cfg(all(
            exact_native,
            exact_dialogs,
            any(
                exact_list_reveals,
                exact_field_commands,
                exact_android_frames,
                exact_media_seek,
                exact_canvas_capture,
                exact_show_picker,
                exact_video_picture
            )
        ))]
        if let Some(commands) = held {
            self.host_commands = commands;
        }
        if self.seed_eager_ack {
            let _ = self.engine.acknowledge(ack);
            self.need_whole_delta = false;
        } else {
            self.loan(whole, false);
        }
        Some(&self.delta_buf)
    }

    fn loan(&mut self, whole: bool, theme_only: bool) {
        let hdr = self.snapshot.header;
        self.next_flight_seq += 1;
        self.flight = FlightState::InFlight {
            flight_seq: self.next_flight_seq,
            session: hdr.session,
            revision: hdr.revision,
            generation: hdr.generation,
            whole,
            theme_only,
        };
    }

    /// Roll back an in-flight loan when copying the delta across the JNI boundary fails before
    /// Kotlin ever receives the payload, so subsequent frames are not withheld indefinitely.
    pub fn rollback_failed_take(&mut self) -> bool {
        self.flight
            .publication()
            .is_some_and(|(seq, ack, _)| self.refuse_delta(seq, ack.revision, ack.generation))
    }

    /// Take the next pending delta AND immediately acknowledge it (hostless test helper).
    pub fn take_and_acknowledge_delta(&mut self) -> Option<Vec<u8>> {
        let bytes = self.take_delta()?.to_vec();
        let _ = self.acknowledge_in_flight();
        Some(bytes)
    }

    #[doc(hidden)]
    pub fn set_seed_eager_ack_for_test(&mut self, eager: bool) {
        self.seed_eager_ack = eager;
    }

    #[doc(hidden)]
    pub fn set_seed_skip_encoder_reset_on_refuse_for_test(&mut self, skip: bool) {
        self.seed_skip_encoder_reset_on_refuse = skip;
    }
}
