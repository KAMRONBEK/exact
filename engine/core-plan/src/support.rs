//! A positive row means this format-6 construct has a lowering at boot.
//! Value, shape and ownership restrictions are checked per occurrence.
use exact_core::{layout_seam::LayoutKind, style_ir::StylePropId as P};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Lower {
    Metadata,
    Literal,
    Property(Field),
    ControlType,
    PlaceholderColour,
    Paint(u16),
    Node(LayoutKind),
    Style(P),
    /// A property the node carries as a column: its ordinal in the kernel schema and
    /// the schema's kind for it.
    Column(u16, K),
}
impl Lower {
    pub(super) fn style(self) -> Option<P> {
        match self {
            Self::Style(p) => Some(p),
            _ => None,
        }
    }
    pub(super) fn column(self) -> bool {
        matches!(self, Self::Column(..))
    }
    pub(super) fn field(self, written: bool) -> Option<Field> {
        match self {
            Self::Style(p) => Some(Field::Style(p, written)),
            Self::Paint(id) => Some(Field::HostStyle(id)),
            Self::PlaceholderColour => Some(Field::HostStyle(
                crate::vocab::StyleId::PlaceholderColor as u16,
            )),
            Self::Property(f) => Some(f),
            Self::Column(id, kind) => Some(Field::Column(id, kind)),
            _ => None,
        }
    }
}
use exact_core::scene_delta::columns::Kind as K;
pub(super) use exact_core::scene_delta::Field;
use exact_core::scene_delta::StringProperty as S;
use Field::{Heading, Role, String as StrField};
use Lower::*;

// `SUPPORT` holds every row a product links whether or not its plan declares it. A row
// with no unit is not among them: `UNREAD` holds each with its style ordinal and its
// selection bit, `unread_key` answers for the rows a product's links select, and
// `unread_style` for the rows a walk over style bindings is told to pass by.
include!(concat!(env!("OUT_DIR"), "/admission.rs"));

/// Every key the table gives a row whatever a product selects: the rows of `SUPPORT` and
/// the rows with no unit.
#[cfg(test)]
pub(crate) fn keys() -> impl Iterator<Item = &'static str> {
    let unread = UNREAD.iter().map(|row| row.0);
    SUPPORT.iter().map(|row| row.0).chain(unread)
}

/// The selection bit of a style's row with no unit, of the whole table.
pub(crate) fn unread_row(style: u16) -> Option<u32> {
    let row = UNREAD.iter().find(|row| row.1 == style)?;
    Some(row.2)
}

/// The kind a property of this ordinal is carried as: each property of the kernel schema
/// without a row of its own. Reached through the columns' link alone.
pub(crate) fn carried(prop: u16) -> Option<K> {
    let at = CARRIED.binary_search_by_key(&prop, |row| row.0).ok()?;
    Some(match CARRIED[at].1 {
        0 => K::Str,
        1 => K::Bool,
        2 => K::Int,
        _ => K::Float,
    })
}

// Host tools can check plans for other hosts. Each device archive admits
// only the providers selected by its plan.
const HOST_TOOL: bool = !cfg!(any(
    target_os = "ios",
    target_os = "android",
    target_family = "wasm",
    all(exact_host_appkit, exact_core_product)
));
pub(crate) const URL_ROWS: bool = HOST_TOOL || crate::ANDROID_URL_BRIDGE;
pub(crate) const SHARE_ROWS: bool = HOST_TOOL || crate::host_facts::NATIVE_SHARE;
pub(crate) const FRAME_ROWS: bool = HOST_TOOL || cfg!(exact_android_frames);
pub(crate) const WHEEL_ROWS: bool = cfg!(any(not(exact_core_product), exact_native));
pub(crate) const FIELD_PAINT: bool = HOST_TOOL || cfg!(exact_field_decorations);
pub(crate) const INLINE_ATOMS: bool = HOST_TOOL || cfg!(exact_inline_atoms);
pub(crate) const VIDEO_POLICY: bool = HOST_TOOL || cfg!(exact_video_policy);
pub(crate) const POPOVER_SIDE: bool = HOST_TOOL || cfg!(exact_popover_side);
pub(crate) const WAKE_ROWS: bool = HOST_TOOL || cfg!(exact_wakelock);
pub(crate) const ORIENTATION_ROWS: bool = HOST_TOOL || cfg!(exact_orientationlock);

const SOUND_ROWS: bool = HOST_TOOL || cfg!(exact_sounds);

/// The sound table and its commands need a player, which only the Apple hosts link (LLP 1096).
pub(crate) fn sound(key: &str) -> bool {
    SOUND_ROWS
        && (key == "table.sounds"
            || key
                .strip_prefix("command.")
                .is_some_and(|name| exact_plan::SOUND_COMMANDS.contains(&name)))
}

/// Each screen property needs a reader on this host (LLP 1172.008.001).
pub(crate) fn screen(host: crate::AdmissionHost, key: &str, mask: u32) -> Option<Lower> {
    use crate::{vocab::PropId, AdmissionHost::*};
    let (bit, prop) = match (host, key) {
        (UIKit | Portable, "prop.orientationlock") if ORIENTATION_ROWS => {
            (crate::ORIENTATIONLOCK, PropId::Orientationlock)
        }
        (UIKit | AppKit | AndroidCanvas | Portable, "prop.wakelock") if WAKE_ROWS => {
            (crate::WAKELOCK, PropId::Wakelock)
        }
        _ => return None,
    };
    (mask & bit != 0).then_some(Column(prop as u16, K::Str))
}

/// Host-specific columns have a storage kind even when another host refuses the key.
pub(crate) fn held_kind(prop: u16) -> Option<K> {
    carried(prop).or_else(|| {
        ((FIELD_PAINT && prop == crate::vocab::PropId::Decorations as u16)
            || (INLINE_ATOMS && prop == crate::vocab::PropId::AtomFaces as u16)
            || (VIDEO_POLICY
                && prop == crate::vocab::PropId::AudiovisualBackgroundPlaybackPolicy as u16)
            || (WAKE_ROWS && prop == crate::vocab::PropId::Wakelock as u16)
            || (ORIENTATION_ROWS && prop == crate::vocab::PropId::Orientationlock as u16)
            || (cfg!(any(not(exact_core_product), exact_mac_type_select))
                && prop == crate::vocab::PropId::TypeSelect as u16)
            || (WHEEL_ROWS && prop == crate::vocab::PropId::NavigationHistory as u16))
            .then_some(K::Str)
    })
}

/// The name of the property a field of a node's own is lowered from.
pub(crate) fn named(field: Field) -> Option<&'static str> {
    let own = |row: &&(&str, Lower)| matches!(row.1, Lower::Property(f) if f == field);
    SUPPORT.iter().find(own)?.0.strip_prefix("prop.")
}

/// Android shares growing textareas with the Apple hosts.
/// Only the Apple hosts read property transitions.
pub(crate) fn lookup_for(key: &str, uikit: bool, host: crate::AdmissionHost) -> Option<Lower> {
    let appkit = host == crate::AdmissionHost::AppKit;
    let apple = uikit || appkit;
    let canvas = host == crate::AdmissionHost::AndroidCanvas;
    let apple_canvas = apple || canvas;
    match key {
        #[cfg(any(not(exact_core_product), exact_mac_type_select))]
        "prop.typeSelect" if appkit => {
            Some(Column(crate::vocab::PropId::TypeSelect as u16, K::Str))
        }
        #[cfg(any(not(exact_core_product), exact_native))]
        "prop.audiovisualBackgroundPlaybackPolicy"
            if VIDEO_POLICY && (host == crate::AdmissionHost::UIKit || canvas) =>
        {
            Some(Column(
                crate::vocab::PropId::AudiovisualBackgroundPlaybackPolicy as u16,
                K::Str,
            ))
        }
        #[cfg(any(not(exact_core_product), exact_native))]
        "prop.navigationHistory" if appkit => Some(Column(
            crate::vocab::PropId::NavigationHistory as u16,
            K::Str,
        )),
        "prop.decorations" if FIELD_PAINT && host == crate::AdmissionHost::UIKit => {
            Some(Column(crate::vocab::PropId::Decorations as u16, K::Str))
        }
        #[cfg(any(not(exact_core_product), exact_inline_atoms))]
        "prop.atomFaces" if INLINE_ATOMS && apple => {
            Some(Column(crate::vocab::PropId::AtomFaces as u16, K::Str))
        }
        "style.cursor" if appkit => Some(Paint(crate::vocab::StyleId::Cursor as u16)),
        "style.transition" if !apple => Some(Metadata),
        // The system places UIKit menus, so an app without a panel links no side.
        "style.position_area" if !apple || !POPOVER_SIDE => Some(Metadata),
        #[cfg(any(not(exact_core_product), exact_geometry_observers))]
        "handlers.event.resize" if !appkit => None,
        #[cfg(any(not(exact_core_product), exact_geometry_observers))]
        "handlers.event.intersect" if !appkit && host != crate::AdmissionHost::UIKit => None,
        "handlers.event.toggle" if !appkit => None,
        "command.showPopover" | "command.hidePopover" if !apple => None,
        "style.resize" | "style.overscroll_behavior_y" if !appkit => None,
        #[cfg(any(not(exact_core_product), exact_vector_clips, exact_vector_gradients))]
        "node.SvgDefs" if host != crate::AdmissionHost::UIKit => None,
        #[cfg(any(not(exact_core_product), exact_vector_clips))]
        "node.SvgClipPath" | "node.SvgMask" | "style.clip_path" | "style.svg_mask"
            if host != crate::AdmissionHost::UIKit =>
        {
            None
        }
        #[cfg(any(not(exact_core_product), exact_vector_gradients))]
        "node.SvgLinearGradient"
        | "node.SvgRadialGradient"
        | "node.SvgStop"
        | "style.stop_color"
        | "style.stop_opacity"
            if host != crate::AdmissionHost::UIKit =>
        {
            None
        }
        #[cfg(any(not(exact_core_product), exact_vectors))]
        "style.transform" if !apple_canvas => None,
        "style.field_sizing" if !apple_canvas => None,
        "style.fit" if host == crate::AdmissionHost::Gtk => None,
        "style.scroll_behavior" if !uikit => None,
        #[cfg(any(not(exact_core_product), exact_native))]
        "style.animation_timeline"
        | "style.animation_range"
        | "style.timeline_scope"
        | "style.scroll_timeline_name"
        | "style.scroll_timeline_axis"
            if !uikit =>
        {
            None
        }
        "style.scroll_snap_stop" if !uikit && !canvas => None,
        "style.press_haptic" if host != crate::AdmissionHost::UIKit => Some(Metadata),
        _ => lookup(key),
    }
}

/// A value that a host refuses when it draws. It moves no box.
pub(crate) fn drawing_value(key: &str) -> bool {
    matches!(
        key,
        "value.style.clip_path" | "value.style.svg_mask" | "value.style.transform"
    )
}

/// A style that moves no box in a session with no presenter, which measures every font alike.
/// A style that would move one stays refused, because an authored test can measure it.
pub(crate) fn moves_no_box(key: &str) -> bool {
    key == "value.style.outline_style"
        || drawing_value(key)
        || key
            .strip_prefix("style.")
            .and_then(crate::vocab::StyleId::from_name)
            .is_some_and(|id| !id.affects_layout() || id.name().starts_with("font_"))
}

pub(crate) fn binding(kind: exact_plan::BindingKind, id: u16) -> Option<Lower> {
    let rows = match kind {
        exact_plan::BindingKind::Prop => PROP_RULES,
        exact_plan::BindingKind::Style => STYLE_RULES,
    };
    SUPPORT.get(*rows.get(id as usize)? as usize).map(|r| r.1)
}

/// A style index past SUPPORT names a missing rule by its byte offset in UNLINKED_STYLES.
/// This keeps one copy of the names already present in admission keys.
pub(crate) fn style_name(id: u16) -> Option<&'static str> {
    let index = *STYLE_RULES.get(id as usize)? as usize;
    if let Some(row) = SUPPORT.get(index) {
        return row.0.strip_prefix("style.");
    }
    UNLINKED_STYLES
        .get(index - SUPPORT.len()..)?
        .split_once('\0')
        .map(|(name, _)| name)
}

pub(crate) fn node(id: u8) -> Option<Lower> {
    SUPPORT
        .get(*NODE_RULES.get(id as usize)? as usize)
        .map(|r| r.1)
}

/// The table's row of a key. An opcode has no row: admission asks the links' names for it
/// where it counts the key.
pub(crate) fn lookup(key: &str) -> Option<Lower> {
    if let Some(name) = key.strip_prefix("stdlib.") {
        return exact_plan::Stdlib::from_name(name)
            // Only the AppKit selection presenter supplies measured ranges.
            .filter(|f| {
                *f != exact_plan::Stdlib::RangeFrame && exact_core_eval::calls::supports(*f)
            })
            .map(|_| Literal);
    }
    if key == "slots.init"
        || key
            .strip_prefix("types.kind.")
            .is_some_and(|name| exact_plan::TypeKind::from_name(name).is_some())
    {
        return Some(Metadata);
    }
    SUPPORT.iter().find(|(name, _)| *name == key).map(|r| r.1)
}
