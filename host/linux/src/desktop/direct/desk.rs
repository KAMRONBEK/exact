//! What the desktop asks of every window: its font, its colors and its buttons.
use super::display::Buttons;
use super::*;
use appearance::System;
use gtk4::gio::{self, prelude::*};

/// Settings fixed when the window opens.
#[derive(Clone)]
pub(super) struct Desk {
    pub face: pango::FontDescription,
    pub buttons: Buttons,
}

impl Default for Desk {
    fn default() -> Self {
        Self {
            face: pango::FontDescription::from_string("Sans 10"),
            buttons: Buttons::read(":minimize,maximize,close"),
        }
    }
}

fn settings(id: &str, key: &str) -> Option<gio::Settings> {
    let schema = gio::SettingsSchemaSource::default()?.lookup(id, true)?;
    schema
        .has_key(key)
        .then(|| gio::Settings::new_full(&schema, gio::SettingsBackend::NONE, None))
}

fn system(interface: &gio::Settings) -> System {
    let schema = interface.settings_schema();
    let has = |key| schema.as_ref().is_some_and(|s| s.has_key(key));
    let named = has("accent-color").then(|| interface.string("accent-color"));
    System {
        dark: interface.string("color-scheme") == "prefer-dark",
        // This window paints every control itself.
        toolkit: None,
        accent: named.and_then(|name| appearance::accent(&name)),
        reduced: has("enable-animations") && !interface.boolean("enable-animations"),
        pointers: 0,
        hours: appearance::hours(interface),
    }
}

/// Read the settings on their own thread, which stays to report changes.
pub(super) fn watch(input: Sender<Action>) -> mpsc::Receiver<(Desk, System)> {
    let (send, first) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let context = glib::MainContext::new();
        let _ = context.with_thread_default(|| {
            let mut desk = Desk::default();
            let Some(interface) = settings("org.gnome.desktop.interface", "color-scheme") else {
                let _ = send.send((desk, System::default()));
                return;
            };
            let name = interface.string("font-name");
            if !name.is_empty() {
                desk.face = pango::FontDescription::from_string(&name);
            }
            if let Some(windows) = settings("org.gnome.desktop.wm.preferences", "button-layout") {
                desk.buttons = Buttons::read(&windows.string("button-layout"));
            }
            if send.send((desk, system(&interface))).is_err() {
                return;
            }
            let main = glib::MainLoop::new(Some(&context), false);
            let end = main.clone();
            interface.connect_changed(None, move |interface, key| {
                if matches!(
                    key,
                    "color-scheme" | "accent-color" | "enable-animations" | "clock-format"
                ) && input.send(Action::Appearance(system(interface))).is_err()
                {
                    end.quit();
                }
            });
            main.run();
        });
    });
    first
}

#[cfg(test)]
#[path = "desk_tests.rs"]
mod tests;
