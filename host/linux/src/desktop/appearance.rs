//! Desktop input stays live while the app has a pinned preference.
use super::{language::Hours, worker::Action, Sender};
use crate::{host::WindowFacts, paint::Palette};
use exact_plan::pointers::{FINGER, MOUSE};
use gtk4::{gdk, gio, glib, prelude::*, Settings, Widget, Window};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct System {
    pub dark: bool,
    /// What GTK draws now, where it is not what this window asked for: dark or light.
    pub toolkit: Option<bool>,
    pub accent: Option<u32>,
    /// The person turned the desktop's animations off.
    pub reduced: bool,
    /// The bits of `exact_plan::pointers`; none when the desktop names no device.
    pub pointers: u32,
    pub hours: Option<Hours>,
}

/// What the window tells its app beside its size.
#[derive(Clone, Copy, Default)]
pub(super) struct Seen {
    pub system: System,
    /// The window fills its display.
    pub full: bool,
    /// The display is turned this way, as `exact_plan::orientation::SCREEN` bits.
    pub turn: u32,
    /// How far the window has scrolled its page to the right and down.
    pub page: [f32; 2],
}

impl Seen {
    pub fn hear(&mut self, action: &Action) {
        match *action {
            Action::Appearance(system) => self.system = system,
            Action::Screen(full) => self.full = full,
            Action::Turned(turn) => self.turn = turn,
            Action::Page(at) => self.page = at,
            _ => {}
        }
    }

    pub fn facts(self) -> WindowFacts {
        WindowFacts {
            full: self.full,
            dark: self.system.dark,
            reduced: self.system.reduced,
            pointers: self.system.pointers,
            screen: self.turn,
            page: self.page,
        }
    }
}

/// The choice that `setScheme` made, if it is not the system's: dark or light.
pub(super) fn pinned(preference: u8) -> Option<bool> {
    match preference {
        1 => Some(false),
        2 => Some(true),
        _ => None,
    }
}

pub(super) fn resolve(preference: u8, system: System) -> Palette {
    let dark = pinned(preference).unwrap_or(system.dark);
    Palette {
        dark,
        toolkit: system.toolkit.unwrap_or(dark),
        // Another window can have given GTK the other look.
        styled: dark || preference == 1 || system.toolkit.is_some(),
        default_accent: system.accent.map(|c| [c; 2]),
        ..Default::default()
    }
}

impl Palette {
    /// GTK draws the other scheme here.
    pub(super) fn apart(&self) -> bool {
        self.dark != self.toolkit
    }

    /// The ground and the ink of a surface that GTK would draw in the other scheme.
    pub(super) fn surface(&self) -> Option<String> {
        let (ground, ink) = (self.canvas(), self.canvas_text());
        self.apart()
            .then(|| format!("background: #{ground:08x}; color: #{ink:08x};"))
    }

    pub(super) fn use_design(
        &mut self,
        plan: &exact_plan::Plan,
        cached: &mut Option<Option<[u32; 2]>>,
    ) {
        let pair = cached.get_or_insert_with(|| exact_core_link::app_accent(plan));
        self.default_accent = pair.or(self.default_accent);
    }
}

fn desktop() -> Option<gio::Settings> {
    let schema =
        gio::SettingsSchemaSource::default()?.lookup("org.gnome.desktop.interface", true)?;
    schema
        .has_key("color-scheme")
        .then(|| gio::Settings::new_full(&schema, gio::SettingsBackend::NONE, None))
}

/// The clock that the person chose. The desktop's default is not a choice: the locale has its own.
pub(super) fn hours(desktop: &gio::Settings) -> Option<Hours> {
    let key = "clock-format";
    desktop.settings_schema().filter(|s| s.has_key(key))?;
    match desktop.user_value(key)?.str()? {
        "12h" => Some(Hours::Twelve),
        "24h" => Some(Hours::TwentyFour),
        _ => None,
    }
}

/// The desktop names its accents and leaves the colors to each toolkit.
pub(super) fn accent(name: &str) -> Option<u32> {
    Some(match name {
        "blue" => 0x3584e4ff,
        "teal" => 0x2190a4ff,
        "green" => 0x3a944aff,
        "yellow" => 0xc88800ff,
        "orange" => 0xed5b00ff,
        "red" => 0xe62d42ff,
        "pink" => 0xd56199ff,
        "purple" => 0x9141acff,
        "slate" => 0x6f8396ff,
        "brown" => 0xb39169ff,
        _ => return None,
    })
}

/// The accent that the person chose. The desktop's default is not a choice: the GTK theme has its own.
fn chosen_accent(desktop: &gio::Settings) -> Option<u32> {
    let key = "accent-color";
    desktop.settings_schema().filter(|s| s.has_key(key))?;
    accent(desktop.user_value(key)?.str()?)
}

/// Whether the theme of `widget` has light letters on a dark ground. Its name need not say so, and
/// `GTK_THEME` replaces it without a word in the settings.
#[allow(deprecated)]
pub(super) fn draws_dark(widget: &impl IsA<Widget>) -> bool {
    let style = widget.style_context();
    let named = |names: [&str; 2]| names.into_iter().find_map(|name| style.lookup_color(name));
    let light = |c: gdk::RGBA| 0.299 * c.red() + 0.587 * c.green() + 0.114 * c.blue();
    let ink = named(["theme_fg_color", "window_fg_color"]).unwrap_or_else(|| widget.color());
    light(ink) > named(["theme_bg_color", "window_bg_color"]).map_or(0.5, light)
}

/// The theme of GTK, which is one for all windows of an app.
///
/// A theme can have a light and a dark look, or only one of them. So ask for a look, and then read
/// the one that GTK draws.
#[derive(Default)]
pub(super) struct Theme {
    /// The look that GTK's settings preferred before a window asked for one.
    own: Cell<Option<bool>>,
    /// The choices of the open windows, in the order in which they were made.
    pins: RefCell<Vec<(*const Ear, bool)>>,
    /// The look that was last asked for. GTK's setting has another value only when somebody else
    /// wrote it.
    asked: Cell<Option<bool>>,
    /// The preference and the theme's name, and whether that theme is dark without a pin.
    known: RefCell<Option<((bool, Option<glib::GString>), bool)>>,
}

impl Theme {
    fn ask(&self, gtk: &Settings, dark: bool) {
        self.asked.set(Some(dark));
        if gtk.is_gtk_application_prefer_dark_theme() != dark {
            gtk.set_gtk_application_prefer_dark_theme(dark);
        }
    }

    /// Whether the system is dark. GTK then draws the look that the app chose, if its theme can.
    fn read(&self, window: &Window, desktop: Option<&gio::Settings>) -> bool {
        let gtk = window.settings();
        let own = self.own.get();
        let own = own.unwrap_or_else(|| gtk.is_gtk_application_prefer_dark_theme());
        self.own.set(Some(own));
        let scheme = desktop.map(|settings| settings.string("color-scheme"));
        let preferred = match scheme.as_deref() {
            Some("prefer-dark") => true,
            Some("prefer-light") => false,
            _ => own,
        };
        let now = (preferred, gtk.gtk_theme_name());
        let known = self
            .known
            .borrow()
            .as_ref()
            .and_then(|(at, dark)| (*at == now).then_some(*dark));
        let dark = known.unwrap_or_else(|| {
            self.ask(&gtk, preferred);
            draws_dark(window)
        });
        self.known.replace(Some((now, dark)));
        self.settle(&gtk, preferred);
        dark
    }

    fn settle(&self, gtk: &Settings, preferred: bool) {
        let last = self.pins.borrow().last().map(|(_, dark)| *dark);
        self.ask(gtk, last.unwrap_or(preferred));
    }

    fn choose(&self, window: *const Ear, dark: Option<bool>) {
        let mut pins = self.pins.borrow_mut();
        pins.retain(|(other, _)| *other != window);
        pins.extend(dark.map(|dark| (window, dark)));
    }
}

/// What each device adds to the pointers at hand. X always has a pointer of its own for tests,
/// which is no device.
fn pointers(devices: impl IntoIterator<Item = (gdk::InputSource, bool)>) -> u32 {
    use gdk::InputSource as Source;
    let bits = devices.into_iter().map(|device| match device {
        (Source::Touchscreen, _) => FINGER,
        (Source::Mouse | Source::Touchpad | Source::Trackpoint, false) => MOUSE,
        _ => 0,
    });
    bits.fold(0, |all, bit| all | bit)
}

fn at_hand(window: &Window) -> u32 {
    let seat = gtk4::prelude::WidgetExt::display(window).default_seat();
    let devices = seat.map(|seat| seat.devices(gdk::SeatCapabilities::ALL_POINTING));
    pointers(devices.into_iter().flatten().map(|device| {
        let test = device.name().contains("XTEST");
        (device.source(), test)
    }))
}

/// What a window reads its [`System`] from, and the last one that its app heard.
struct Ear {
    window: glib::WeakRef<Window>,
    desktop: Option<gio::Settings>,
    theme: Rc<Theme>,
    pin: Cell<Option<bool>>,
    heard: Cell<System>,
    send: Sender<Action>,
}

impl Ear {
    fn hear(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let system = read(&window, self.desktop.as_ref(), &self.theme, self.pin.get());
        if self.heard.replace(system) != system {
            let _ = self.send.send(Action::Appearance(system));
        }
    }
}

pub(super) struct Watch {
    ear: Rc<Ear>,
    gtk: Settings,
    seat: Option<(gdk::Seat, [glib::SignalHandlerId; 2])>,
    signals: Option<[glib::SignalHandlerId; 3]>,
    desktop: Option<glib::SignalHandlerId>,
}

#[allow(deprecated)]
fn read(
    window: &Window,
    desktop: Option<&gio::Settings>,
    theme: &Theme,
    pin: Option<bool>,
) -> System {
    let dark = theme.read(window, desktop);
    let drawn = draws_dark(window);
    let context = window.style_context();
    let selected = || {
        let c = context
            .lookup_color("accent_bg_color")
            .or_else(|| context.lookup_color("theme_selected_bg_color"))?;
        let rgba = [c.red(), c.green(), c.blue(), c.alpha()];
        Some(u32::from_be_bytes(rgba.map(|v| (v * 255.).round() as u8)))
    };
    System {
        dark,
        toolkit: (drawn != pin.unwrap_or(dark)).then_some(drawn),
        accent: desktop.and_then(chosen_accent).or_else(selected),
        reduced: !window.settings().is_gtk_enable_animations(),
        pointers: at_hand(window),
        hours: desktop.and_then(hours),
    }
}

pub(super) fn current(window: &Window, theme: &Theme) -> System {
    read(window, desktop().as_ref(), theme, None)
}

impl Watch {
    pub fn start(
        window: &Window,
        send: &Sender<Action>,
        theme: &Rc<Theme>,
        initial: System,
    ) -> Self {
        let gtk = window.settings();
        let ear = Rc::new(Ear {
            window: window.downgrade(),
            desktop: desktop(),
            theme: theme.clone(),
            pin: Cell::default(),
            heard: Cell::new(initial),
            send: send.clone(),
        });
        let hear = {
            let ear = ear.clone();
            move |_: &Settings| ear.hear()
        };
        let later = {
            let ear = ear.clone();
            move || {
                let ear = ear.clone();
                glib::idle_add_local_once(move || ear.hear());
            }
        };
        let seat = gtk4::prelude::WidgetExt::display(window)
            .default_seat()
            .map(|seat| {
                let later = later.clone();
                // A seat may still list a device while it says that it left.
                let moved = move |_: &gdk::Seat, _: &gdk::Device| later();
                let added = seat.connect_device_added(moved.clone());
                let removed = seat.connect_device_removed(moved);
                (seat, [added, removed])
            });
        let named = gtk.connect_gtk_theme_name_notify(hear.clone());
        let moves = gtk.connect_gtk_enable_animations_notify(hear);
        let prefer = {
            let ear = ear.clone();
            gtk.connect_gtk_application_prefer_dark_theme_notify(move |gtk| {
                // One window asks, and the others see what came of it. GObject runs a handler again
                // when it writes the setting, so the value tells who wrote it.
                let now = Some(gtk.is_gtk_application_prefer_dark_theme());
                if ear.theme.asked.get() == now {
                    return later();
                }
                ear.theme.own.set(now);
                ear.hear();
            })
        };
        let desktop = ear.desktop.as_ref().map(|os| {
            let ear = Rc::downgrade(&ear);
            os.connect_changed(None, move |_, key| {
                if matches!(key, "color-scheme" | "accent-color" | "clock-format") {
                    ear.upgrade().inspect(|ear| ear.hear());
                }
            })
        });
        ear.hear();
        Self {
            ear,
            gtk,
            seat,
            signals: Some([named, moves, prefer]),
            desktop,
        }
    }

    /// Give GTK the look that the app chose for the frame that shows next.
    pub fn pin(&self, dark: Option<bool>) {
        if self.ear.pin.replace(dark) != dark {
            self.ear.theme.choose(Rc::as_ptr(&self.ear), dark);
            self.ear.hear();
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        if let Some(signals) = self.signals.take() {
            for id in signals {
                self.gtk.disconnect(id);
            }
        }
        if let Some((seat, signals)) = self.seat.take() {
            for id in signals {
                seat.disconnect(id);
            }
        }
        if let (Some(os), Some(id)) = (&self.ear.desktop, self.desktop.take()) {
            os.disconnect(id);
        }
        // The windows that stay open get back the look that they chose.
        if self.ear.pin.get().is_some() {
            let theme = &self.ear.theme;
            theme.choose(Rc::as_ptr(&self.ear), None);
            let preferred = theme.known.borrow().as_ref().map(|((dark, _), _)| *dark);
            if let Some(preferred) = preferred {
                theme.settle(&self.gtk, preferred);
            }
        }
    }
}

#[cfg(all(
    test,
    feature = "canvas-trial",
    feature = "commands",
    feature = "origin"
))]
#[path = "theme_tests.rs"]
mod theme_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use gdk::InputSource as Source;

    #[test]
    fn each_device_adds_its_pointer() {
        let (touch, mouse) = ((Source::Touchscreen, false), (Source::Mouse, false));
        assert_eq!(pointers([touch]), FINGER);
        assert_eq!(pointers([mouse]), MOUSE);
        assert_eq!(pointers([(Source::Touchpad, false)]), MOUSE);
        assert_eq!(pointers([touch, mouse]), FINGER | MOUSE);
        assert_eq!(pointers([touch, (Source::Mouse, true)]), FINGER);
        assert_eq!(pointers([(Source::Keyboard, false)]), 0);
    }

    #[test]
    fn seeded_accents_are_opaque_and_unknown_names_keep_the_default() {
        for name in ["blue", "orange", "slate"] {
            assert_eq!(accent(name).unwrap() & 255, 255);
        }
        assert_eq!(accent("plaid"), None);
    }

    #[cfg(all(feature = "canvas-trial", feature = "origin"))]
    #[gtk4::test]
    #[ignore = "requires a GTK display"]
    fn the_window_hears_a_chosen_accent() {
        let name = "appearance::tests::the_window_hears_a_chosen_accent";
        super::super::language::tests::at_a_desk(name, || {
            let window = Window::new();
            let interface = desktop().unwrap();
            let gtk = Rc::<Theme>::default();
            let theme = current(&window, &gtk).accent;
            assert!(theme.is_some());
            let (input, heard) = std::sync::mpsc::channel();
            let _watch = Watch::start(&window, &input, &gtk, current(&window, &gtk));
            for name in ["red", "blue"] {
                interface.set_string("accent-color", name).unwrap();
                while glib::MainContext::default().iteration(false) {}
                let Some(Action::Appearance(system)) = heard.try_iter().last() else {
                    panic!("the window heard no {name}")
                };
                assert_eq!(system.accent, accent(name));
            }
            interface.reset("accent-color");
            assert_eq!(current(&window, &gtk).accent, theme);
        });
    }

    #[cfg(all(feature = "canvas-trial", feature = "origin"))]
    #[gtk4::test]
    #[ignore = "requires a GTK display"]
    fn the_window_hears_a_chosen_clock() {
        let name = "appearance::tests::the_window_hears_a_chosen_clock";
        super::super::language::tests::at_a_desk(name, || {
            let window = Window::new();
            let interface = desktop().unwrap();
            let gtk = Rc::<Theme>::default();
            assert_eq!(current(&window, &gtk).hours, None);
            let (input, heard) = std::sync::mpsc::channel();
            let _watch = Watch::start(&window, &input, &gtk, current(&window, &gtk));
            for (clock, hours) in [("24h", Hours::TwentyFour), ("12h", Hours::Twelve)] {
                interface.set_string("clock-format", clock).unwrap();
                while glib::MainContext::default().iteration(false) {}
                let last = heard.try_iter().last();
                assert!(matches!(last, Some(Action::Appearance(s)) if s.hours == Some(hours)));
                assert_eq!(current(&window, &gtk).hours, Some(hours));
            }
        });
    }
}
