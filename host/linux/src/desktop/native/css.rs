//! Style sheets for one widget: its fill, corners and borders.
use super::*;
use std::fmt::Write;

#[derive(Default)]
pub(in crate::desktop) struct Background(pub(super) Option<(gtk4::CssProvider, String)>);

impl Background {
    pub fn apply(&mut self, w: &impl IsA<Widget>, properties: String) {
        self.set(w, properties, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }

    /// Style the widget over what `apply` gives it.
    pub fn cover(&mut self, w: &Widget, properties: String) {
        self.set(w, properties, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION + 1);
    }

    // Keep the provider local to the widget and its session.
    fn set(&mut self, w: &impl IsA<Widget>, properties: String, priority: u32) {
        let sheet = if properties.is_empty() {
            properties
        } else {
            format!("* {{{properties}}}")
        };
        self.load(w, sheet, priority);
    }

    /// Replace what `apply` gave the widget with a whole style sheet.
    pub(super) fn style(&mut self, w: &impl IsA<Widget>, sheet: String) {
        self.load(w, sheet, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }

    #[allow(deprecated)]
    fn load(&mut self, w: &impl IsA<Widget>, sheet: String, priority: u32) {
        if sheet.is_empty() && self.0.is_none() {
            return;
        }
        let (css, old) = self.0.get_or_insert_with(|| {
            let css = gtk4::CssProvider::new();
            w.style_context().add_provider(&css, priority);
            (css, String::new())
        });
        if sheet != *old {
            css.load_from_string(&sheet);
            // Clearing the last declaration can leave a cached background
            // in the next child snapshot, even after the style is empty.
            if sheet.is_empty() {
                w.queue_draw();
            }
            *old = sheet;
        }
    }
}

/// The ground of a panel, a menu or a header that stays in view. It is GTK's, unless GTK draws the
/// other scheme.
pub(super) fn push_surface(css: &mut String, c: &Control) {
    let panel = || c.meta.popover.as_ref()?.panel.as_ref();
    let panel = cfg!(feature = "context-menus") && panel().is_some_and(|p| p.default_surface);
    let menu = c.role == Role::Menu;
    if panel {
        css.push_str("border-radius: 8px;");
    }
    if panel || menu {
        css.push_str(
            "background-color: @theme_bg_color; box-shadow: 0 4px 12px #0003, 0 0 0 1px #0002;",
        );
    }
    let own = c.palette.surface();
    if let Some(own) = own.filter(|_| panel || menu || c.sticky.is_some()) {
        css.push_str(&own);
    }
}

pub(super) fn push_fill(css: &mut String, kind: Kind, rgba: u32) {
    write!(css, "background: #{rgba:08x};").unwrap();
    if kind == Kind::Pressable {
        // The scene owns the fill, including any intermediate colors.
        css.push_str(" transition: none;");
    }
}

// A percentage of a box that is not square, and a corner that follows the box around it, can have
// another radius down than across.
pub(in crate::desktop) fn push_radii(css: &mut String, p: &exact_scene::Paint) {
    write!(
        css,
        "border-radius: {}px {}px {}px {}px / {}px {}px {}px {}px;",
        p.top_left_x,
        p.top_right_x,
        p.bottom_right_x,
        p.bottom_left_x,
        p.top_left_y,
        p.top_right_y,
        p.bottom_right_y,
        p.bottom_left_y
    )
    .unwrap();
}

// Insets keep GTK from adding border widths to the engine's allocation.
pub(super) fn push_insets(css: &mut String, p: &exact_scene::Paint) {
    let start = css.len();
    for (x, y, colour) in [
        (0., p.top, p.top_light),
        (-p.right, 0., p.right_light),
        (0., -p.bottom, p.bottom_light),
        (p.left, 0., p.left_light),
    ] {
        if (x != 0. || y != 0.) && colour & 255 != 0 {
            let prefix = if css.len() == start {
                "box-shadow: "
            } else {
                ", "
            };
            write!(css, "{prefix}inset {x}px {y}px 0 #{colour:08x}").unwrap();
        }
    }
    if css.len() != start {
        css.push(';');
    }
}
