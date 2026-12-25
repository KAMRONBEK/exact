//! The package worker serializes posts and withdrawals for one session (LLP 1231.000 D29).
use super::*;
use gtk4::{gio, glib, prelude::*};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::Duration;
use std::{fs, path::PathBuf};

const MAX_REMINDERS: usize = 128;
pub(crate) const DESKTOP: &str = "org.freedesktop.portal.Desktop";
pub(crate) const PATH: &str = "/org/freedesktop/portal/desktop";
pub(crate) const INTERFACE: &str = "org.freedesktop.portal.Notification";

struct Reminders {
    prefix: glib::GString,
    bus: Option<gio::DBusConnection>,
    posted: BTreeMap<String, Option<PathBuf>>,
    installed: bool,
    closed: Sender<Result<(), String>>,
}

impl Package {
    /// The window has closed when the runner returns. Give the worker a bounded
    /// chance to withdraw its posts before the executable exits.
    pub fn with_reminders(
        bytes: &[u8],
        run: impl FnOnce(Self) -> Result<(), String>,
    ) -> Result<(), String> {
        let (closed, receive) = channel();
        let package = Self::linked(bytes, move || {
            Box::new(Reminders {
                prefix: glib::uuid_string_random(),
                bus: None,
                posted: BTreeMap::new(),
                installed: false,
                closed,
            })
        })?;
        let result = run(package);
        let cleanup = match receive.recv_timeout(Duration::from_secs(3)) {
            Ok(answer) => answer,
            Err(RecvTimeoutError::Disconnected) => Ok(()), // No call opened the worker.
            Err(RecvTimeoutError::Timeout) => Err("Timed out withdrawing Linux reminders".into()),
        };
        result.and(cleanup)
    }
}

fn failure(error: glib::Error) -> String {
    match gio::DBusError::remote_error(&error).as_deref() {
        Some(
            "org.freedesktop.DBus.Error.AccessDenied" | "org.freedesktop.portal.Error.NotAllowed",
        ) => "PermissionDenied: Allow notifications in desktop settings.".into(),
        _ => "Unavailable: Check the session bus and the XDG notification portal.".into(),
    }
}

pub(super) fn validate(args: &Fields, destinations: Option<&Plan>) -> Result<(), String> {
    if let Some(path) = args.get("tapUrl").and_then(Json::as_str) {
        if !exact_linux_api::origin::local_path(path)
            || !destinations.is_some_and(|plan| {
                crate::desktop::LaunchUrl::reminder(path)
                    .check(plan)
                    .is_ok()
            })
        {
            return Err("Use a declared application path such as /notes/1 for tapUrl.".into());
        }
    }
    if args
        .get("id")
        .and_then(Json::as_str)
        .is_none_or(|id| id.trim().is_empty())
        || args
            .values()
            .filter_map(Json::as_str)
            .any(|s| s.contains('\0'))
    {
        return Err("Use a nonempty reminder id and text without null characters".into());
    }
    Ok(())
}

pub(crate) fn installed(dir: &Path) -> bool {
    let Some(id) = dir.file_name().and_then(|id| id.to_str()) else {
        return false;
    };
    gio::DesktopAppInfo::new(&format!("{id}.desktop")).is_some_and(|app| {
        app.boolean("DBusActivatable")
            && std::env::current_exe()
                .and_then(fs::canonicalize)
                .is_ok_and(|exe| {
                    fs::canonicalize(app.executable()).is_ok_and(|launcher| launcher == exe)
                })
    })
}

pub(crate) fn tickets(dir: &Path) -> PathBuf {
    glib::user_runtime_dir()
        .join("exact")
        .join(dir.file_name().unwrap())
        .join("reminders")
}

// Only a ticket minted for this application can name a destination. Unlink
// before delivery so two receivers racing on the same token have one winner.
pub(crate) fn consume(dir: &Path, token: &str, expected: Option<&str>) -> Option<String> {
    if token.contains('\0') || !glib::uuid_string_is_valid(token) {
        return None;
    }
    let path = tickets(dir).join(token);
    let (id, url): (String, String) = serde_json::from_slice(&fs::read(&path).ok()?).ok()?;
    if expected.is_some_and(|s| s != id) || !exact_linux_api::origin::local_path(&url) {
        return None;
    }
    fs::remove_file(path).ok()?;
    Some(url)
}

fn discard(ticket: Option<PathBuf>) {
    if let Some(file) = ticket {
        let _ = fs::remove_file(file);
    }
}

impl Reminders {
    fn connect(&mut self, ctx: &Context) -> Result<gio::DBusConnection, String> {
        if let Some(bus) = &self.bus {
            return Ok(bus.clone());
        }
        let Some(dir) = ctx.data_dir.as_deref().filter(|dir| installed(dir)) else {
            return gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)
                .map_err(failure);
        };
        // Register on a fresh connection, before any toolkit portal call.
        let address =
            gio::dbus_address_get_for_bus_sync(gio::BusType::Session, gio::Cancellable::NONE)
                .map_err(failure)?;
        let bus = gio::DBusConnection::for_address_sync(
            &address,
            gio::DBusConnectionFlags::AUTHENTICATION_CLIENT
                | gio::DBusConnectionFlags::MESSAGE_BUS_CONNECTION,
            None,
            gio::Cancellable::NONE,
        )
        .map_err(failure)?;
        let id = dir.file_name().unwrap().to_str().unwrap();
        bus.call_sync(
            Some(DESKTOP),
            PATH,
            "org.freedesktop.host.portal.Registry",
            "Register",
            Some(&(id, BTreeMap::<String, glib::Variant>::new()).to_variant()),
            Some(glib::VariantTy::UNIT),
            gio::DBusCallFlags::NONE,
            2000,
            gio::Cancellable::NONE,
        )
        .map_err(|_| {
            "Unavailable: Install the matching desktop file and a portal with Registry support."
        })?;
        self.installed = true;
        Ok(bus)
    }
}

impl Service for Reminders {
    fn invoke(&mut self, ctx: &Context, operation: &str, args: &Fields) -> Result<Json, String> {
        let id = args
            .get("id")
            .and_then(Json::as_str)
            .ok_or("Missing reminder id")?;
        let id = format!("{}.{id}", self.prefix);
        if operation == "cancelLocal" {
            if !self.posted.contains_key(&id) {
                return Ok(Json::Null);
            }
            self.bus
                .as_ref()
                .ok_or("Missing reminder connection")?
                .call_sync(
                    Some(DESKTOP),
                    PATH,
                    INTERFACE,
                    "RemoveNotification",
                    Some(&(id.as_str(),).to_variant()),
                    Some(glib::VariantTy::UNIT),
                    gio::DBusCallFlags::NO_AUTO_START,
                    2000,
                    gio::Cancellable::NONE,
                )
                .map_err(failure)?;
            discard(self.posted.remove(&id).flatten());
            return Ok(Json::Null);
        }
        let title = args
            .get("title")
            .and_then(Json::as_str)
            .ok_or("Missing reminder title")?;
        let body = args.get("body").and_then(Json::as_str);
        if self.posted.len() >= MAX_REMINDERS && !self.posted.contains_key(&id) {
            return Err("Unavailable: Reuse an existing reminder id in this session.".into());
        }
        let mut fields = BTreeMap::from([("title", title.to_variant())]);
        if let Some(text) = body {
            fields.insert("body", text.to_variant());
        }
        let bus = self.connect(ctx)?;
        self.bus = Some(bus.clone());
        if ctx.cancelled() {
            return Err("Cancelled".into());
        }
        let mut ticket = None;
        if let Some(url) = args.get("tapUrl").and_then(Json::as_str) {
            let folder = tickets(ctx.data_dir()?);
            let token = glib::uuid_string_random().to_string();
            let file = folder.join(&token);
            let payload = serde_json::to_vec(&(&id, url)).map_err(|e| e.to_string())?;
            fs::create_dir_all(folder)
                .and_then(|_| fs::write(&file, payload))
                .map_err(|e| format!("Cannot save Linux reminder destination: {e}"))?;
            ticket = Some(file);
            let action = if self.installed {
                "app.open-reminder"
            } else {
                "open-reminder"
            };
            fields.insert("default-action", action.to_variant());
            fields.insert("default-action-target", token.to_variant());
        }
        let reply = bus.call_sync(
            Some(DESKTOP),
            PATH,
            INTERFACE,
            "AddNotification",
            Some(&(id.as_str(), fields).to_variant()),
            Some(glib::VariantTy::UNIT),
            gio::DBusCallFlags::NONE,
            2000,
            gio::Cancellable::NONE,
        );
        // A timeout leaves delivery uncertain. The portal may already have the post.
        if reply.is_ok()
            || reply
                .as_ref()
                .is_err_and(|e| e.matches(gio::IOErrorEnum::TimedOut))
        {
            discard(self.posted.insert(id, ticket).flatten());
        } else {
            discard(ticket);
        }
        reply.map(|_| Json::Null).map_err(failure)
    }
}

impl Drop for Reminders {
    fn drop(&mut self) {
        let result = self.bus.as_ref().map_or(Ok(()), |bus| {
            let removals = std::mem::take(&mut self.posted)
                .into_iter()
                .filter_map(|(id, ticket)| {
                    if self.installed && ticket.is_some() {
                        return None;
                    }
                    discard(ticket);
                    Some(id)
                })
                .map(|id| {
                    bus.call_future(
                        Some(DESKTOP),
                        PATH,
                        INTERFACE,
                        "RemoveNotification",
                        Some(&(id,).to_variant()),
                        Some(glib::VariantTy::UNIT),
                        gio::DBusCallFlags::NO_AUTO_START,
                        750,
                    )
                });
            glib::MainContext::new()
                .block_on(futures_util::future::join_all(removals))
                .into_iter()
                .try_for_each(|reply| reply.map(|_| ()).map_err(failure))
        });
        let _ = self.closed.send(result);
    }
}
