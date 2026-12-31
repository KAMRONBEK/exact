//! Linux XDG folders, `xdg-desktop-portal` file/folder pickers with persistent document grants,
//! and `inotify` watching (via `exact_service_files::HostFileService`) (LLP 1279 step 5d, P12).

use super::{
    linux_dbus::{close_if_private, connect_bus, dbus_name_available, load_sym, open_so},
    lock,
    pick_state::{decode_bookmark, encode_bookmark, make_picked_item, PickBookkeeping},
};
use crate::app_code::{query_platform_main, DesktopPlatformMainSlot};
use base64::Engine;
use exact_service_files::{AppFolders, FileError, PickRequest, PickedBackend, PickedItem};
use gio::glib::{
    self,
    prelude::*,
    variant::{Handle, ObjectPath, Variant},
};
use serde_json::{json, Value as JsonValue};
use std::{
    collections::HashMap,
    ffi::{c_char, c_int, c_ulong, c_void, CStr, CString, OsString},
    fs,
    os::{
        fd::OwnedFd,
        unix::ffi::{OsStrExt, OsStringExt},
    },
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, Arc, Mutex,
    },
    thread,
};

const PORTAL_BUS: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const FILE_CHOOSER_IFACE: &str = "org.freedesktop.portal.FileChooser";
const REQUEST_IFACE: &str = "org.freedesktop.portal.Request";
const DOC_BUS: &str = "org.freedesktop.portal.Documents";
const DOC_PATH: &str = "/org/freedesktop/portal/documents";
const DOC_IFACE: &str = "org.freedesktop.portal.Documents";
const DOC_FLAG_DIRECTORY: u32 = 8;

/// Computes XDG-compliant per-app directories through `exact_linux_api::app_dir`.
pub fn xdg_app_folders(app_id: &str, dev: bool, assets_dir: Option<PathBuf>) -> AppFolders {
    let data_root = exact_linux_api::xdg_root("XDG_DATA_HOME", ".local/share")
        .unwrap_or_else(|_| std::env::temp_dir().join("exact"));
    let cache_root = exact_linux_api::xdg_root("XDG_CACHE_HOME", ".cache")
        .unwrap_or_else(|_| std::env::temp_dir().join("exact"));
    let temp_root = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(std::env::temp_dir)
        .join("exact");
    let (data, caches, temp) = (
        exact_linux_api::app_dir(&data_root, app_id, dev),
        exact_linux_api::app_dir(&cache_root, app_id, dev),
        exact_linux_api::app_dir(&temp_root, app_id, dev),
    );
    for dir in [&data, &caches, &temp] {
        let _ = fs::create_dir_all(dir);
    }
    AppFolders {
        data,
        caches,
        temp,
        shared: None,
        assets: assets_dir,
    }
}

pub fn probe_desktop_portal() -> Result<(), String> {
    let (conn, is_priv) = connect_bus(gio::BusType::Session, None, gio::Cancellable::NONE)?;
    let res = dbus_name_available(&conn, PORTAL_BUS);
    close_if_private(&conn, is_priv);
    match res {
        Ok(true) => Ok(()),
        Ok(false) => Err(
            "xdg-desktop-portal (org.freedesktop.portal.Desktop) is not running or activatable"
                .into(),
        ),
        Err(e) => Err(format!("cannot query D-Bus for xdg-desktop-portal: {e}")),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PortalBookmark {
    path_bytes: Vec<u8>,
    doc_id: Option<String>,
    writable: bool,
    is_dir: bool,
}

impl PortalBookmark {
    fn from_path(path: &Path, doc_id: Option<String>, writable: bool, is_dir: bool) -> Self {
        Self {
            path_bytes: path.as_os_str().as_bytes().to_vec(),
            doc_id,
            writable,
            is_dir,
        }
    }

    fn path(&self) -> PathBuf {
        PathBuf::from(OsString::from_vec(self.path_bytes.clone()))
    }

    fn encode(&self) -> Result<String, FileError> {
        let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        encode_bookmark(&json!({
            "v": 2,
            "path_b64": b64.encode(&self.path_bytes),
            "doc_id": self.doc_id,
            "writable": self.writable,
            "is_dir": self.is_dir,
        }))
    }

    fn decode(raw: &str) -> Result<Self, FileError> {
        let v = decode_bookmark(raw, "portal document")?;
        let ver = v.get("v").and_then(JsonValue::as_u64).unwrap_or(0);
        let path_bytes = if let Some(s) = v.get("path_b64").and_then(JsonValue::as_str) {
            base64::engine::general_purpose::URL_SAFE_NO_PAD
                .decode(s)
                .map_err(|_| ferr("E_INVALID", "invalid portal bookmark path encoding"))?
        } else if ver == 1 {
            v.get("path")
                .and_then(JsonValue::as_str)
                .unwrap_or("")
                .as_bytes()
                .to_vec()
        } else {
            Vec::new()
        };
        if (ver != 1 && ver != 2) || path_bytes.is_empty() {
            return Err(ferr("E_INVALID", "unsupported bookmark version"));
        }
        Ok(Self {
            path_bytes,
            doc_id: v
                .get("doc_id")
                .and_then(JsonValue::as_str)
                .map(str::to_owned),
            writable: v
                .get("writable")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false),
            is_dir: v
                .get("is_dir")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false),
        })
    }
}

fn format_x11_parent(xid: c_ulong) -> String {
    format!("x11:{xid:x}")
}
fn format_wayland_parent(handle: &str) -> String {
    format!("wayland:{handle}")
}

type PtrFn = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type WlUnexportFn = unsafe extern "C" fn(*mut c_void, *const c_char);
type UnrefFn = unsafe extern "C" fn(*mut c_void);

struct WaylandUnexportGuard {
    slot: DesktopPlatformMainSlot,
    surface: usize,
    handle: String,
    unexport: usize,
    unref: usize,
}

impl Drop for WaylandUnexportGuard {
    fn drop(&mut self) {
        let (surface, handle, unexport, unref) =
            (self.surface, self.handle.clone(), self.unexport, self.unref);
        let run = move |_: &exact_library_session::abi::PlatformHandles| unsafe {
            if let Ok(c) = CString::new(handle) {
                (std::mem::transmute::<usize, WlUnexportFn>(unexport))(
                    surface as *mut c_void,
                    c.as_ptr(),
                );
            }
            (std::mem::transmute::<usize, UnrefFn>(unref))(surface as *mut c_void);
        };
        if query_platform_main(&self.slot, run).is_none() {
            unsafe { (std::mem::transmute::<usize, UnrefFn>(unref))(surface as *mut c_void) };
        }
    }
}

unsafe fn export_gtk_surface(
    win: *mut c_void,
) -> Option<(String, Option<(usize, String, usize, usize)>)> {
    if win.is_null() {
        return None;
    }
    let (gtk, gobj) = (
        open_so(c"libgtk-4.so.1").ok()?,
        open_so(c"libgobject-2.0.so.0").ok()?,
    );
    let surface = load_sym::<PtrFn>(gtk, c"gtk_native_get_surface").ok()?(win);
    if surface.is_null() {
        return None;
    }
    let is_a = load_sym::<unsafe extern "C" fn(*mut c_void, usize) -> c_int>(
        gobj,
        c"g_type_check_instance_is_a",
    )
    .ok()?;
    if let (Ok(ty), Ok(xid_fn)) = (
        load_sym::<unsafe extern "C" fn() -> usize>(gtk, c"gdk_x11_surface_get_type"),
        load_sym::<unsafe extern "C" fn(*mut c_void) -> c_ulong>(gtk, c"gdk_x11_surface_get_xid"),
    ) {
        if is_a(surface, ty()) != 0 {
            let xid = xid_fn(surface);
            if xid != 0 {
                return Some((format_x11_parent(xid), None));
            }
        }
    }
    type WlCb = unsafe extern "C" fn(*mut c_void, *const c_char, *mut c_void);
    type WlExp = unsafe extern "C" fn(*mut c_void, WlCb, *mut c_void, Option<UnrefFn>) -> c_int;
    let ty =
        load_sym::<unsafe extern "C" fn() -> usize>(gtk, c"gdk_wayland_surface_get_type").ok()?;
    if is_a(surface, ty()) == 0 {
        return None;
    }
    let exp = load_sym::<WlExp>(gtk, c"gdk_wayland_toplevel_export_handle").ok()?;
    let unexp = load_sym::<WlUnexportFn>(gtk, c"gdk_wayland_toplevel_unexport_handle").ok()?;
    let oref = load_sym::<PtrFn>(gobj, c"g_object_ref").ok()?;
    let ounref = load_sym::<UnrefFn>(gobj, c"g_object_unref").ok()?;

    // The compositor can answer after this function stops waiting, so GDK owns a share of the
    // answer and drops it with the export.
    type Answer = Mutex<Option<Option<String>>>;
    unsafe extern "C" fn on_wl(_: *mut c_void, h: *const c_char, d: *mut c_void) {
        let handle = (!h.is_null())
            .then(|| CStr::from_ptr(h).to_str().ok())
            .flatten()
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        *lock(&*d.cast::<Answer>()) = Some(handle);
    }
    unsafe extern "C" fn drop_answer(d: *mut c_void) {
        drop(Arc::from_raw(d.cast::<Answer>().cast_const()));
    }
    let answer: Arc<Answer> = Arc::default();
    let shared = Arc::into_raw(answer.clone()).cast_mut().cast();
    if exp(surface, on_wl, shared, Some(drop_answer)) == 0 {
        return None;
    }
    let ctx = glib::MainContext::default();
    for _ in 0..64 {
        if lock(&answer).is_some() {
            break;
        }
        if !ctx.iteration(false) {
            thread::sleep(std::time::Duration::from_millis(2));
        }
    }
    let handle = lock(&answer).take().flatten()?;
    Some((
        format_wayland_parent(&handle),
        Some((
            oref(surface) as usize,
            handle,
            unexp as usize,
            ounref as usize,
        )),
    ))
}

fn export_gtk_parent_window(
    slot: &DesktopPlatformMainSlot,
) -> (String, Option<WaylandUnexportGuard>) {
    match query_platform_main(slot, |h| unsafe { export_gtk_surface(h.linux_gtk_window) }).flatten()
    {
        Some((p, Some((surface, handle, unexport, unref)))) => (
            p,
            Some(WaylandUnexportGuard {
                slot: slot.clone(),
                surface,
                handle,
                unexport,
                unref,
            }),
        ),
        Some((p, None)) => (p, None),
        None => (String::new(), None),
    }
}

struct PickCancelState {
    cancelled: bool,
    req_path: Option<String>,
    ctx_loop: Option<(glib::MainContext, glib::MainLoop)>,
    close_sent: bool,
}

#[derive(Clone)]
struct ActivePickCancel {
    bus_override: Option<String>,
    state: Arc<Mutex<PickCancelState>>,
    tx: mpsc::Sender<Result<Vec<String>, FileError>>,
}

fn ferr(code: &'static str, msg: impl Into<String>) -> FileError {
    FileError::new(code, msg)
}

fn dbus_call(
    conn: &gio::DBusConnection,
    (bus, path, iface, method): (&str, &str, &str, &str),
    params: Option<&Variant>,
    timeout_ms: i32,
) -> Result<Variant, glib::Error> {
    conn.call_sync(
        Some(bus),
        path,
        iface,
        method,
        params,
        None,
        gio::DBusCallFlags::NONE,
        timeout_ms,
        gio::Cancellable::NONE,
    )
}

fn send_portal_close(bus_override: Option<&str>, path: &str) {
    if let Ok((conn, is_priv)) =
        connect_bus(gio::BusType::Session, bus_override, gio::Cancellable::NONE)
    {
        let _ = dbus_call(
            &conn,
            (PORTAL_BUS, path, REQUEST_IFACE, "Close"),
            None,
            2_000,
        );
        close_if_private(&conn, is_priv);
    }
}

impl ActivePickCancel {
    fn cancel(&self) {
        let (path_to_close, ctx_loop) = {
            let mut st = lock(&self.state);
            st.cancelled = true;
            let p = (!st.close_sent)
                .then(|| st.req_path.clone())
                .flatten()
                .inspect(|_| st.close_sent = true);
            (p, st.ctx_loop.clone())
        };
        let _ = self
            .tx
            .send(Err(ferr("E_CANCELLED", "file picker cancelled")));
        if let Some(p) = path_to_close {
            send_portal_close(self.bus_override.as_deref(), &p);
        }
        if let Some((ctx, lp)) = ctx_loop {
            ctx.invoke(move || lp.quit());
        }
    }
}

fn run_portal_pick_inner(
    ctx: &glib::MainContext,
    bus: Option<&str>,
    parent: &str,
    token: &str,
    req: &PickRequest,
    tx: &mpsc::Sender<Result<Vec<String>, FileError>>,
    state: &Arc<Mutex<PickCancelState>>,
) -> Result<(), FileError> {
    if lock(state).cancelled {
        return Err(ferr("E_CANCELLED", "file picker cancelled"));
    }
    let (conn, is_priv) = connect_bus(gio::BusType::Session, bus, gio::Cancellable::NONE)
        .map_err(|e| ferr("E_UNAVAILABLE", format!("{PORTAL_BUS} unavailable: {e}")))?;
    let res = (|| -> Result<(), FileError> {
        if !dbus_name_available(&conn, PORTAL_BUS).unwrap_or(false) {
            return Err(ferr("E_UNAVAILABLE", "xdg-desktop-portal is unavailable"));
        }
        let main_loop = glib::MainLoop::new(Some(ctx), false);
        let sender = conn
            .unique_name()
            .map(|s| s.as_str().trim_start_matches(':').replace('.', "_"))
            .unwrap_or_default();
        let expected_path = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");
        let (tx_sig, loop_sig) = (tx.clone(), main_loop.clone());
        let _sub = conn.subscribe_to_signal(
            Some(PORTAL_BUS),
            Some(REQUEST_IFACE),
            Some("Response"),
            Some(&expected_path),
            None,
            gio::DBusSignalFlags::NONE,
            move |sig| {
                let out = match sig.parameters.get::<(u32, HashMap<String, Variant>)>() {
                    None => Err(ferr("E_IO", "malformed portal Response")),
                    Some((1, _)) => Err(ferr("E_CANCELLED", "user cancelled file picker")),
                    Some((st, _)) if st != 0 => {
                        Err(ferr("E_IO", format!("portal chooser status {st}")))
                    }
                    Some((_, r)) => Ok(r
                        .get("uris")
                        .and_then(|v| v.get::<Vec<String>>())
                        .unwrap_or_default()),
                };
                let _ = tx_sig.send(out);
                loop_sig.quit();
            },
        );
        {
            let mut st = lock(state);
            if st.cancelled {
                return Ok(());
            }
            st.req_path = Some(expected_path);
        }
        let params = build_open_file_params(parent, token, req);
        let reply = dbus_call(
            &conn,
            (PORTAL_BUS, PORTAL_PATH, FILE_CHOOSER_IFACE, "OpenFile"),
            Some(&params),
            10_000,
        )
        .map_err(|e| ferr("E_UNAVAILABLE", format!("portal OpenFile failed: {e}")))?;
        let returned_path = reply
            .get::<(ObjectPath,)>()
            .map(|(p,)| p.as_str().to_owned());
        let (close_now, should_run) = {
            let mut st = lock(state);
            if let Some(actual) = returned_path {
                st.req_path = Some(actual);
            }
            if st.cancelled {
                let p = (!st.close_sent)
                    .then(|| st.req_path.clone())
                    .flatten()
                    .inspect(|_| st.close_sent = true);
                (p, false)
            } else {
                st.ctx_loop = Some((ctx.clone(), main_loop.clone()));
                (None, true)
            }
        };
        if let Some(p) = close_now {
            send_portal_close(bus, &p);
        }
        if should_run {
            main_loop.run();
        }
        lock(state).ctx_loop = None;
        Ok(())
    })();
    close_if_private(&conn, is_priv);
    res
}

/// Per-session Linux `xdg-desktop-portal` file/folder picker + persistent document grants (P12).
pub struct LinuxPortalPicker {
    app_id: String,
    bus_override: Option<String>,
    platform_main: DesktopPlatformMainSlot,
    parent_override: Option<String>,
    next_token: AtomicU64,
    book: PickBookkeeping<ActivePickCancel>,
}

impl LinuxPortalPicker {
    pub fn new(app_id: String) -> Self {
        Self::new_with_platform(app_id, Arc::default())
    }

    pub fn new_with_platform(app_id: String, platform_main: DesktopPlatformMainSlot) -> Self {
        Self {
            app_id,
            bus_override: std::env::var("EXACT_LINUX_PORTAL_BUS")
                .ok()
                .filter(|s| !s.is_empty()),
            platform_main,
            parent_override: None,
            next_token: AtomicU64::new(0),
            book: PickBookkeeping::default(),
        }
    }

    pub fn with_bus_override(mut self, bus_override: Option<String>) -> Self {
        self.bus_override = bus_override;
        self
    }

    pub fn with_parent_window_override(mut self, parent: String) -> Self {
        self.parent_override = Some(parent);
        self
    }

    fn register_document_grant(
        &self,
        conn: &gio::DBusConnection,
        path: &Path,
        writable: bool,
    ) -> (Option<String>, PathBuf) {
        if let Some(doc_id) = extract_portal_doc_id(path) {
            return (Some(doc_id), path.to_path_buf());
        }
        if !dbus_name_available(conn, DOC_BUS).unwrap_or(false) {
            return (None, path.to_path_buf());
        }
        let Ok(file) = fs::File::open(path) else {
            return (None, path.to_path_buf());
        };
        let fd_list = gio::UnixFDList::from_array([OwnedFd::from(file)]);
        let perms: &[&str] = if writable {
            &["read", "write"]
        } else {
            &["read"]
        };
        let params = Variant::tuple_from_iter([
            Variant::array_from_iter::<Handle>([Handle(0).to_variant()]),
            document_add_full_flags(path.is_dir()).to_variant(),
            self.app_id.to_variant(),
            perms.to_variant(),
        ]);
        let doc_id = conn
            .call_with_unix_fd_list_sync(
                Some(DOC_BUS),
                DOC_PATH,
                DOC_IFACE,
                "AddFull",
                Some(&params),
                None,
                gio::DBusCallFlags::NONE,
                2_000,
                Some(&fd_list),
                gio::Cancellable::NONE,
            )
            .ok()
            .and_then(|(reply, _)| reply.child_value(0).get::<Vec<String>>())
            .and_then(|ids| ids.into_iter().next().filter(|s| !s.is_empty()));
        (doc_id, path.to_path_buf())
    }

    fn verify_portal_doc_grant(&self, doc_id: &str) -> bool {
        let Ok((conn, is_priv)) = connect_bus(
            gio::BusType::Session,
            self.bus_override.as_deref(),
            gio::Cancellable::NONE,
        ) else {
            return true;
        };
        let ok = !dbus_name_available(&conn, DOC_BUS).unwrap_or(false)
            || dbus_call(
                &conn,
                (DOC_BUS, DOC_PATH, DOC_IFACE, "Info"),
                Some(&(doc_id,).to_variant()),
                2_000,
            )
            .is_ok();
        close_if_private(&conn, is_priv);
        ok
    }
}

fn document_add_full_flags(is_dir: bool) -> u32 {
    (1 | 2 | 4) | if is_dir { DOC_FLAG_DIRECTORY } else { 0 }
}

/// The id of a file below the document portal's mount, `/run/user/<uid>/doc/<id>/` or
/// `/run/flatpak/doc/<id>/`. A folder of the person can also be named `doc`.
fn extract_portal_doc_id(path: &Path) -> Option<String> {
    let runtime = Path::new("/run/user");
    let below = match path.strip_prefix(runtime) {
        Ok(rest) => rest.strip_prefix(rest.components().next()?).ok()?,
        Err(_) => path.strip_prefix("/run/flatpak").ok()?,
    };
    let id = below.strip_prefix("doc").ok()?.components().next()?;
    let id = id.as_os_str().to_str()?;
    id.bytes()
        .all(|b| b.is_ascii_alphanumeric())
        .then(|| id.to_owned())
}

fn decode_file_uri(uri: &str) -> Option<PathBuf> {
    let path_part = uri
        .strip_prefix("file://")?
        .strip_prefix("localhost")
        .unwrap_or_else(|| uri.strip_prefix("file://").unwrap());
    if !path_part.starts_with('/') {
        return None;
    }
    let hex = |b: u8| match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    };
    let (bytes, mut out, mut i) = (path_part.as_bytes(), Vec::with_capacity(path_part.len()), 0);
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    (!out.is_empty() && !out.contains(&0)).then(|| PathBuf::from(OsString::from_vec(out)))
}

fn build_open_file_params(parent_window: &str, token: &str, req: &PickRequest) -> Variant {
    let title = if req.is_dir {
        "Choose Folder"
    } else {
        "Choose File"
    };
    let mut opts = HashMap::<&str, Variant>::from([
        ("handle_token", token.to_variant()),
        ("directory", req.is_dir.to_variant()),
        ("multiple", (!req.is_dir && req.multiple).to_variant()),
        ("modal", true.to_variant()),
    ]);
    if !req.is_dir && !req.types.is_empty() {
        let rules: Vec<(u32, String)> = req
            .types
            .iter()
            .filter_map(|raw| {
                let t = raw.trim();
                if t.is_empty() {
                    None
                } else if t.contains('/') {
                    Some((1, t.to_owned()))
                } else {
                    Some((
                        0,
                        format!("*.{}", t.trim_start_matches('.').trim_start_matches("*.")),
                    ))
                }
            })
            .collect();
        if !rules.is_empty() {
            opts.insert("filters", vec![("Allowed Files", rules)].to_variant());
        }
    }
    (parent_window, title, opts).to_variant()
}

impl PickedBackend for LinuxPortalPicker {
    fn pick(&self, request: &PickRequest) -> Result<Vec<PickedItem>, FileError> {
        self.pick_for(0, 0, request)
    }

    fn pick_for(
        &self,
        opening: u64,
        request_id: u64,
        request: &PickRequest,
    ) -> Result<Vec<PickedItem>, FileError> {
        let token = format!(
            "exact_{}_{}",
            std::process::id(),
            self.next_token.fetch_add(1, Ordering::Relaxed) + 1
        );
        let (tx, rx) = mpsc::channel();
        let state = Arc::new(Mutex::new(PickCancelState {
            cancelled: false,
            req_path: None,
            ctx_loop: None,
            close_sent: false,
        }));
        self.book.begin(
            opening,
            request_id,
            ActivePickCancel {
                bus_override: self.bus_override.clone(),
                state: state.clone(),
                tx: tx.clone(),
            },
        )?;
        let (parent, _wl) = match &self.parent_override {
            Some(p) => (p.clone(), None),
            None => export_gtk_parent_window(&self.platform_main),
        };
        let (bus, req_c) = (self.bus_override.clone(), request.clone());
        let worker = thread::Builder::new()
            .name("exact-linux-portal-pick".into())
            .spawn(move || {
                let ctx = glib::MainContext::new();
                let _ = ctx.with_thread_default(|| {
                    if let Err(err) = run_portal_pick_inner(
                        &ctx,
                        bus.as_deref(),
                        &parent,
                        &token,
                        &req_c,
                        &tx,
                        &state,
                    ) {
                        let _ = tx.send(Err(err));
                    }
                });
            })
            .map_err(|e| FileError::new("E_IO", format!("spawn portal picker thread: {e}")))?;

        let uris_res = rx
            .recv()
            .unwrap_or_else(|_| Err(ferr("E_CANCELLED", "file picker closed")));
        self.book.cancels.finish(opening, request_id);
        let _ = worker.join();
        let uris = uris_res?;
        if uris.is_empty() {
            return Err(ferr("E_CANCELLED", "user cancelled file picker"));
        }
        let (conn, is_priv) = connect_bus(
            gio::BusType::Session,
            self.bus_override.as_deref(),
            gio::Cancellable::NONE,
        )
        .map_err(|e| ferr("E_UNAVAILABLE", e))?;
        let mut items = Vec::with_capacity(uris.len());
        for uri in uris {
            let Some(path) = decode_file_uri(&uri) else {
                continue;
            };
            let (doc_id, resolved) = self.register_document_grant(&conn, &path, request.writable);
            let bookmark =
                PortalBookmark::from_path(&resolved, doc_id, request.writable, resolved.is_dir())
                    .encode()?;
            items.push(make_picked_item(resolved, bookmark, 0));
        }
        close_if_private(&conn, is_priv);
        if items.is_empty() {
            return Err(ferr("E_IO", "portal returned no usable file URIs"));
        }
        Ok(items)
    }

    fn cancel_pick(&self, opening: u64, request_id: u64) {
        self.book
            .cancels
            .cancel(opening, request_id, |a| a.cancel());
    }
    fn cancel_opening(&self, opening: u64) {
        self.book.cancels.cancel_opening(opening, |a| a.cancel());
    }

    fn open_picked(&self, bookmark: &str, writable: bool) -> Result<PickedItem, FileError> {
        let bm = PortalBookmark::decode(bookmark)?;
        if writable && !bm.writable {
            return Err(ferr("E_DENIED", "picked document grant is read-only"));
        }
        if let Some(doc_id) = &bm.doc_id {
            if !self.verify_portal_doc_grant(doc_id) {
                return Err(ferr(
                    "E_DENIED",
                    format!("portal document grant `{doc_id}` is no longer valid"),
                ));
            }
        }
        self.book.open_lease(bm.path(), bookmark)
    }

    fn release_picked(&self, lease_id: u64) {
        self.book.release_lease(lease_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn b16_b17_b18_portal_parent_non_utf8_and_directory_flag() {
        let path = decode_file_uri("file:///tmp/dir/bad%FF%FEname.txt").unwrap();
        assert_eq!(path.as_os_str().as_bytes(), b"/tmp/dir/bad\xFF\xFEname.txt");
        let dec = PortalBookmark::decode(
            &PortalBookmark::from_path(&path, Some("doc1".into()), true, false)
                .encode()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            dec.path().as_os_str().as_bytes(),
            b"/tmp/dir/bad\xFF\xFEname.txt"
        );
        assert_eq!((dec.doc_id.as_deref(), dec.writable), (Some("doc1"), true));
        assert_eq!(document_add_full_flags(false) & DOC_FLAG_DIRECTORY, 0);
        assert_eq!(
            document_add_full_flags(true) & DOC_FLAG_DIRECTORY,
            DOC_FLAG_DIRECTORY
        );
        for (path, id) in [
            ("/run/user/1000/doc/1a2b/a.txt", Some("1a2b")),
            ("/run/flatpak/doc/1a2b/a.txt", Some("1a2b")),
            ("/srv/doc/notes/a.txt", None),
            ("/usr/share/doc/bash/README", None),
        ] {
            assert_eq!(extract_portal_doc_id(Path::new(path)).as_deref(), id);
        }
        assert_eq!(format_x11_parent(0x2a0_0003), "x11:2a00003");
        assert_eq!(format_wayland_parent("abc-123"), "wayland:abc-123");
    }
}
