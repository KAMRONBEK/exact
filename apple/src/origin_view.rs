// Both origin products expose these operations through their own view handles.
// Each entry names the plain origin symbol first and the account symbol second.
// The view supplies access to its engine and decides when to post input.
impl View {
    fn remember<T>(&mut self, result: Result<T, impl Into<String>>) -> Option<T> {
        match result {
            Ok(value) => Some(value),
            Err(error) => {
                self.error = error.into();
                None
            }
        }
    }

    fn verdict(
        &mut self,
        remedy: &str,
        f: impl FnOnce(&mut ViewEngine) -> Verdict,
        accepted: &[Verdict],
    ) -> bool {
        self.call(|engine| {
            let verdict = f(engine);
            accepted
                .contains(&verdict)
                .then_some(())
                .ok_or_else(|| format!("{verdict:?}; {remedy}"))
        })
        .is_some()
    }

    /// The engine that a view shows, for an entry that posts nothing.
    fn engine(&mut self) -> Result<Reached<'_>, String> {
        let shown = self.shown()?;
        Ok(Reached {
            engine: shown.engine_mut(),
        })
    }

    fn record(&mut self, result: Result<(), String>) {
        self.remember(result);
    }

    /// Pass on what the host measured: 1 if a revision is owed, 0 if nothing changed and -1
    /// if the engine refused it.
    fn report_layout(
        &mut self,
        report: impl FnOnce(&mut exact_apple_session::CoreEngine) -> Verdict,
    ) -> i32 {
        let owed = self.call(|engine| {
            let before = engine.next_turn_index();
            let mut why = None;
            let verdict = engine.measured(|core| {
                // An earlier refusal must not explain this one.
                core.take_measure_error();
                let verdict = report(core);
                why = core.take_measure_error();
                verdict
            });
            let ran = engine.next_turn_index() != before;
            match verdict {
                Verdict::Accepted => Ok(true),
                Verdict::Idle | Verdict::StaleGeneration => Ok(ran),
                _ => {
                    let why = why
                        .as_deref()
                        .unwrap_or("supply finite dimensions and insets");
                    Err(format!("{verdict:?}; {why}"))
                }
            }
        });
        self.prune();
        if owed != Some(false) {
            // A handler that ran may have asked for something.
            self.post_released();
        }
        owed.map_or(-1, i32::from)
    }

    fn run_engine(&mut self) -> bool {
        let accepted = [Verdict::Accepted, Verdict::Idle, Verdict::Dropped];
        let ran = self.verdict("inspect the engine record", Engine::run, &accepted);
        self.prune();
        ran
    }
}

struct Reached<'a> {
    engine: &'a mut exact_apple_session::CoreEngine,
}

type CommandReceiver = unsafe extern "C" fn(*mut c_void, u32, u32);

impl View {
    unsafe fn commands(
        &mut self,
        ack: Option<Acknowledgement>,
        context: *mut c_void,
        emit: CommandReceiver,
    ) -> u32 {
        let Some(commands) = self.call(|engine| {
            let commands = engine.take_host_commands(ack);
            exact_apple_session::log_limits(engine);
            Ok(commands)
        }) else {
            return 0;
        };
        let count = commands.len() as u32;
        for (kind, arg) in commands
            .into_iter()
            .flat_map(exact_apple_session::window::host_command_wire)
        {
            emit(context, kind, arg);
        }
        count
    }
}

entry!(exact_origin_view_take_host_commands | exact_account_view_take_host_commands(v, context: *mut c_void, emit: CommandReceiver) -> u32 {
    v.commands(None, context, emit)
});

entry!(exact_origin_view_acknowledge_host_commands | exact_account_view_acknowledge_host_commands(v, ack: *const Acknowledgement, context: *mut c_void, emit: CommandReceiver) -> u32 {
    v.commands(Some(*ack), context, emit)
});

fn read<'a>(bytes: *const u8, len: usize) -> Result<&'a str, String> {
    let bytes = match len {
        0 => &[],
        // SAFETY: the applier lends this buffer for the duration of the entry.
        _ => unsafe { slice::from_raw_parts(bytes, len) },
    };
    std::str::from_utf8(bytes).map_err(|e| format!("{e}; supply UTF-8"))
}

fn location<'a>(url: *const u8, len: usize) -> Result<std::borrow::Cow<'a, str>, String> {
    let url = read(url, len)?;
    Ok(exact_apple_session::strip_app_scheme(url))
}

#[cfg(any(not(target_os = "ios"), exact_ios_development))]
entry!(exact_origin_view_development_sites | exact_account_view_development_sites(v, bytes: *const u8, len: usize) -> bool {
    let table = if len == 0 { &[] } else { slice::from_raw_parts(bytes, len) };
    v.call(|engine| engine.development_sites(table)).is_some()
});

#[cfg(exact_native_measure)]
entry!(exact_origin_view_native_destination | exact_account_view_native_destination(s, host: *const exact_apple_session::native_destination::Host) -> bool {
    exact_apple_session::native_destination::update(s.engine().ok().map(|v| v.engine), host)
});

entry!(exact_origin_view_set_split_width | exact_account_view_set_split_width(s, route: u32, width: u32) -> i32 {
    s.report_layout(|engine| engine.set_split_width(route, width))
});

entry!(exact_origin_view_resize | exact_account_view_resize(s, width: f32, height: f32, font: f32) -> bool {
    s.verdict(
        "supply positive finite viewport and body font",
        |engine| engine.resize(Viewport { width, height, font }),
        &[Verdict::Accepted],
    )
});

entry!(exact_origin_view_take | exact_account_view_take(s) -> *mut c_void {
    s.call(Engine::take_revision)
        .flatten()
        .map_or(ptr::null_mut(), |revision| Box::into_raw(Box::new(revision)).cast())
});

entry!(exact_origin_view_delivery_checked | exact_account_view_delivery_checked(s, status: exact_apple_session::DeliveryStatus, seq: u64, staged: bool) -> bool {
    s.verdict("check the delivery state", |engine| engine.delivery_checked(status, seq, staged), &[Verdict::Accepted])
});

#[cfg(any(test, exact_restoration_state))]
entry!(exact_origin_view_export_nav | exact_account_view_export_nav(s, len: *mut usize) -> *const u8 {
    *len = 0;
    if !s.can_save_window() {
        return ptr::null();
    }
    let Some(record) = s.engine().ok().and_then(|view| view.engine.export_nav_snapshot()) else {
        return ptr::null();
    };
    s.output = record;
    *len = s.output.len();
    s.output.as_ptr()
});

#[cfg(any(test, exact_restoration_state))]
entry!(exact_origin_view_restore_nav | exact_account_view_restore_nav(s, bytes: *const u8, len: usize) -> bool {
    if !s.can_save_window() || bytes.is_null() || len == 0 {
        return false;
    }
    let mut ran = false;
    let result = s.shown().and_then(|engine| {
        let before = engine.next_turn_index();
        let result = engine.engine_mut().restore_nav_snapshot(slice::from_raw_parts(bytes, len));
        engine.settle(before);
        ran = engine.next_turn_index() != before;
        result
    });
    if ran {
        s.prune();
        s.post_released();
    }
    s.remember(result).is_some()
});

entry!(exact_origin_view_error | exact_account_view_error(s, len: *mut usize) -> *const u8 {
    s.output = std::mem::take(&mut s.error).into();
    *len = s.output.len();
    s.output.as_ptr()
});

entry!(exact_origin_view_press | exact_account_view_press(s, target: *const Target) -> bool {
    let target = *target;
    s.input(target, Event::Press { node: target.node })
});

entry!(exact_origin_view_text | exact_account_view_text(s, target: *const Target, bytes: *const u8, len: usize) -> bool {
    let target = *target;
    let decoded = read(bytes, len);
    let Some(text) = s.remember(decoded) else {
        return false;
    };
    s.input(target, Event::Text { node: target.node, text: text.into() })
});

#[cfg(exact_native)]
entry!(exact_origin_view_native | exact_account_view_native(
    s,
    target: *const Target,
    kind: u32,
    request: u64,
    bytes: *const u8,
    len: usize
) -> bool {
    let target = *target;
    let Some(kind) = exact_scene::NativeEvent::of(kind) else {
        s.error = format!("unknown native event kind {kind}");
        return false;
    };
    let decoded = read(bytes, len);
    let Some(text) = s.remember(decoded) else {
        return false;
    };
    let value = text.to_owned();
    s.input(
        target,
        Event::Native {
            target,
            kind,
            request,
            value,
        },
    )
});

#[cfg(exact_native)]
entry!(exact_origin_view_acknowledge_dialogs | exact_account_view_acknowledge_dialogs(
    s,
    ack: *const Acknowledgement,
    context: *mut c_void,
    receive: exact_apple_session::captured_session::DialogReceiver
) -> bool {
    s.call(|engine| {
        let commands = engine.acknowledge_dialogs(*ack)
            .map_err(|v| format!("dialog acknowledgement {v:?}; acknowledge the applied revision"))?;
        exact_apple_session::captured_session::deliver_dialog_commands(commands, context, receive)
    }).is_some()
});

// A list lets go of its end only for a movement of the reader's own.
entry!(exact_origin_view_scroll_interactive | exact_account_view_scroll_interactive(v, active: bool) -> () {
    let _ = v.engine().map(|reached| reached.engine.set_scroll_interactive(active));
});

// The door's engine never rebinds a row to another key, so no image or scroll view of a
// row is ever renewed for the host to reset.
entry!(exact_origin_view_take_renewed | exact_account_view_take_renewed(v, context: *mut c_void, emit: extern "C" fn(*mut c_void, u32)) -> () {
    let _ = (v, context, emit);
});

#[cfg(exact_tier2_text)]
entry!(exact_origin_view_font_ref | exact_account_view_font_ref(v, face: u32, size: u32) -> *const c_void {
    v.engine().map_or(ptr::null(), |view| exact_apple_session::tier2_text::font_ref(view.engine, face, size))
});

#[cfg(exact_tier2_text)]
entry!(exact_origin_view_tier2_invalidate_env | exact_account_view_tier2_invalidate_env(v) -> u64 {
    v.engine().map_or(0, |view| exact_apple_session::tier2_text::invalidate_env(view.engine))
});

// The session's entries for what a host measures, over this kind of view.
macro_rules! measured_entries {
    ($prefix:literal) => {
        pub(crate) mod measured {
            use super::View;
            use exact_engine_api::{InsetViewport as _, SafeAreaInsets};
            use std::ffi::c_void;

            exact_apple_session::view_geometry_entries!(
                View,
                export_name = concat!($prefix, "next_view_geometry"),
                export_name = concat!($prefix, "update_view_geometry")
            );
            exact_apple_session::scroll_geometry_entries!(
                View,
                export_name = concat!($prefix, "next_scroll_sample"),
                export_name = concat!($prefix, "update_scroll_geometry")
            );
            exact_apple_session::viewport_entries!(@shared $prefix, View, all());
            #[cfg(all(target_os = "macos", exact_native))]
            exact_apple_session::appkit_inset_entry!(@window $prefix, View);
            exact_apple_session::controller_entry!($prefix, View, all());

            /// # Safety
            /// The view is live and exclusive.
            #[cfg(exact_native)]
            #[export_name = concat!($prefix, "viewport_cover")]
            pub unsafe extern "C" fn exact_session_viewport_cover(raw: *mut c_void) -> bool {
                (*raw.cast::<View>())
                    .engine()
                    .is_ok_and(|e| e.engine.viewport_cover())
            }
        }
    };
}
