//! Optional native scene readers selected from property and style declarations.
use crate::sites::{node_bindings, BindingKey};
#[cfg(not(exact_core_no_std))]
use exact_plan::RoutesRow;
use exact_plan::{BindingKind, BindingsRow, EventKind, NodesId, NodesRow, Opcode, Plan, StrId};
use exact_schema::{NodeType, PropId};

/// Whether a field's input handler takes a record after its bound arguments and value.
pub fn takes_input_record(plan: &Plan, node: &NodesRow) -> bool {
    node.handlers.iter().any(|id| {
        let handler = plan.handler(id);
        handler.event == EventKind::Input
            && plan.takes_record(core::iter::once(handler), 1, |_| true)
    })
}

/// Visit-owned lookups marked by the route declaration (LLP 1212.000 D4).
pub fn restoration_resources(plan: &Plan) -> impl Iterator<Item = usize> + '_ {
    plan.resources
        .iter()
        .enumerate()
        .filter_map(|(i, row)| plan.str(row.name).ends_with("#restore").then_some(i))
}

/// Inspect the whole plan, including inactive branches (LLP 1263.003).
pub fn plan_uses_transfers(p: &Plan) -> bool {
    use EventKind::*;
    p.bindings.unique_iter().any(|b| {
        b.kind == BindingKind::Prop && PropId::from_wire(b.id).is_some_and(transfer_property)
    }) || p.handlers.iter().any(|h| {
        matches!(
            h.event,
            Dragstart | Dragend | Dragenter | Dragover | Dragleave | Drop
        )
    })
}

pub fn transfer_property(prop: PropId) -> bool {
    use PropId::*;
    matches!(
        prop,
        Springload
            | Draggable
            | LiftInset
            | LiftRadius
            | LiftBackground
            | TransferText
            | TransferHtml
            | TransferPictures
            | TransferFiles
            | TransferNames
            | TransferType
            | TransferData
            | TransferEffect
            | DropAccept
            | DropReject
    )
}

/// The type of a drag item without public data, which only this app can take (LLP 1263.003 D1).
pub fn private_item(p: &Plan, n: &NodesRow) -> Option<exact_plan::BindingsId> {
    let find = |prop| n.bindings.iter().find(|&id| p.binding(id).is_prop(prop));
    find(PropId::TransferType).filter(|_| find(PropId::TransferText).is_none())
}

/// Ordinals of the lift background on a native DragOffer (LLP 1263.003).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum LiftBackground {
    #[default]
    Auto,
    Transparent,
    Background,
    Grouped,
    SecondaryGrouped,
    TertiaryGrouped,
}

impl LiftBackground {
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "auto" => Self::Auto,
            "transparent" => Self::Transparent,
            "-exact-background" => Self::Background,
            "-exact-grouped-background" => Self::Grouped,
            "-exact-secondary-grouped-background" => Self::SecondaryGrouped,
            "-exact-tertiary-grouped-background" => Self::TertiaryGrouped,
            _ => return None,
        })
    }
}

/// Asset paths must resolve inside the app bundle on every host.
pub fn bundled_tab_icon(src: &str) -> bool {
    src.starts_with("assets/")
        && src.ends_with(".png")
        && !src.split('/').any(|part| matches!(part, "" | "." | ".."))
}

/// HTTPS tab icons must keep their spelling across Foundation URL conversion (LLP 1172.007 E7).
pub fn remote_tab_icon(src: &str) -> bool {
    let Some(rest) = src.strip_prefix("https://") else {
        return false;
    };
    let (authority, tail) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
    let host = match authority.split_once(':') {
        Some((host, port)) if !port.starts_with('+') && port.parse::<u16>().is_ok() => host,
        Some(_) => return false,
        None => authority,
    };
    if !host.split('.').all(|label| {
        !label.is_empty()
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    }) {
        return false;
    }
    let mut bytes = tail.bytes();
    while let Some(b) = bytes.next() {
        let kept = match b {
            b'%' => (0..2).all(|_| bytes.next().is_some_and(|c| c.is_ascii_hexdigit())),
            _ => b.is_ascii_alphanumeric() || b"/?-._~!$&'()*+,;=:@".contains(&b),
        };
        if !kept {
            return false;
        }
    }
    true
}

/// Native fields accept a password or a keyboard from the scene table.
/// Live type changes use the field hint reader's fallback (LLP 1246.000).
pub fn unsupported_field_type<'a>(p: &'a Plan, b: &BindingsRow) -> Option<&'a str> {
    if !b.is_prop(crate::vocab::PropId::Type) {
        return None;
    }
    let word = p.str(StrId(crate::direct(&p.code_at(b.expr), Opcode::Str)?));
    (!word.eq_ignore_ascii_case("password")
        && !crate::catalog::KEYBOARDS
            .iter()
            .any(|k| k.eq_ignore_ascii_case(word)))
    .then_some(word)
}

/// The builder and mounted link resolve the same Settings command (LLP 1253.001).
pub fn appkit_settings_shortcut(keys: &str) -> bool {
    keys.split_whitespace().any(|token| {
        let Some((modifier, key)) = token.split_once('+') else {
            return false;
        };
        (key == "," || key.eq_ignore_ascii_case("comma"))
            && ["meta", "cmd", "command"]
                .iter()
                .any(|m| modifier.eq_ignore_ascii_case(m))
    })
}

/// The host labels unnamed windows separately from authored names.
pub fn appkit_window_name(target: &str) -> bool {
    !target.is_empty()
        && !target.starts_with('_')
        && !target
            .strip_prefix("window-")
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

pub fn plan_uses_return_default(plan: &Plan) -> bool {
    plan.bindings.unique_iter().any(|binding| {
        binding.is_prop(PropId::ReturnPresses)
            && literal_string(plan, binding.expr) == Some("default")
    })
}

pub fn handles_view_event(plan: &Plan, tag: &str, event: &str) -> bool {
    plan.nodes.iter().any(|node| {
        node.handlers
            .iter()
            .any(|id| plan.view_event_name(plan.handler(id)) == Some(event))
            && node_bindings(plan, &node).any(|b| {
                b.is_prop(PropId::NativeViewModuleName) && literal_string(plan, b.expr) == Some(tag)
            })
    })
}

pub fn literal_string(plan: &Plan, expr: exact_plan::Code) -> Option<&str> {
    let (body, _) = plan.read_code_at(expr);
    crate::direct(&body, Opcode::Str).map(|id| plan.str(StrId(id)))
}

/// Core opens a new window for these targets on every host that has windows.
pub fn new_window_target(target: &str) -> bool {
    target.eq_ignore_ascii_case("_blank") || target.starts_with("_exact_")
}

/// Whether an AppKit link can open a window.
pub fn plan_uses_window_links(plan: &Plan) -> bool {
    window_links(plan, true, |target| {
        new_window_target(target) || appkit_window_name(target)
    })
}

/// Whether an AppKit link can open a window by its name.
pub fn plan_uses_named_windows(plan: &Plan) -> bool {
    window_links(plan, true, appkit_window_name)
}

/// A computed target can name any window. Only Settings has an implicit target.
pub fn plan_links_to_window(plan: &Plan, name: &str) -> bool {
    window_links(plan, name == "settings", |target| target == name)
}

/// Android sends a press, so Core resolves the window target before root navigation.
pub fn plan_uses_android_window_links(plan: &Plan) -> bool {
    window_links(plan, false, new_window_target)
}

/// Whether a tap on a UIKit link can request a scene. Contract admits `navigate` only on
/// the navigation root. Core gives that handler every followed link before the link's target,
/// also in a shared component, whose declaration has no parent chain back to the root.
pub fn plan_uses_scene_links(plan: &Plan) -> bool {
    !view_root(plan).is_some_and(|root| crate::handles(plan, &root, EventKind::Navigate))
        && window_links(plan, false, new_window_target)
}

// Only internal links open app windows. A computed href or target can
// start opening windows after launch, so only rule out known literals here.
fn window_links(plan: &Plan, include_settings: bool, opens: impl Fn(&str) -> bool) -> bool {
    plan.nodes.iter().any(|node| {
        let mut internal = false;
        let mut target = None;
        let mut settings = false;
        for binding in node_bindings(plan, &node) {
            if binding.is_prop(PropId::Href) {
                internal = literal_string(plan, binding.expr)
                    .is_none_or(|url| url.starts_with('/') && !url.starts_with("//"));
            } else if binding.is_prop(PropId::Target) {
                target = Some(literal_string(plan, binding.expr).is_none_or(&opens));
            } else if include_settings && binding.is_prop(PropId::AccessibilityKeyShortcuts) {
                settings = literal_string(plan, binding.expr).is_none_or(appkit_settings_shortcut);
            }
        }
        internal && target.unwrap_or(settings)
    })
}

pub fn plan_uses_menu_placement(plan: &Plan, token: &str) -> bool {
    let mut bindings = plan.bindings.unique_iter();
    bindings.any(|binding| binding_uses_menu_placement(plan, &binding, token))
}

pub fn binding_uses_menu_placement(plan: &Plan, binding: &BindingsRow, token: &str) -> bool {
    if !binding.is_prop(PropId::MenuPlacement) {
        return false;
    }
    // The compiler computes only the placement of a selection action that comes and goes.
    let Some(value) = literal_string(plan, binding.expr) else {
        return matches!(token, "selection" | "only");
    };
    // A custom title can itself contain a placement token.
    let (before, after) = match value.split_once("menu(") {
        Some((head, title)) => (head, title.split_once(')').map_or("", |(_, tail)| tail)),
        None => (value, ""),
    };
    before
        .split_whitespace()
        .chain(after.split_whitespace())
        .any(|id| id == token)
}

#[derive(Default)]
pub struct KeyListeners {
    pub any: bool,
    pub editor: bool,
    pub multiple: bool,
}

/// Preserve declaration identity for admission and host feature selection.
pub fn listeners(plan: &Plan, event: EventKind) -> impl Iterator<Item = (NodesId, NodesRow)> + '_ {
    (0..)
        .map(NodesId)
        .zip(plan.nodes.iter())
        .filter(move |(_, node)| crate::handles(plan, node, event))
}

/// Whether the app declares `beforeunload`, for a display that sends it only to a view that is
/// always at the root. An error ends the host's sentence.
#[cfg(feature = "before-unload")]
pub fn root_before_unload(plan: &Plan) -> Result<bool, &'static str> {
    let event = EventKind::Beforeunload;
    let mut listeners = listeners(plan, event);
    let Some((_, node)) = listeners.next() else {
        return Ok(false);
    };
    if node.parent.is_some()
        || node.arm.is_some()
        || node.node_type != NodeType::View as u8
        || listeners.next().is_some()
        || plan.handlers.iter().filter(|h| h.event == event).count() != 1
    {
        return Err("needs one beforeunload listener on a permanent root view");
    }
    Ok(true)
}

pub fn key_listeners(plan: &Plan) -> KeyListeners {
    let mut keys = KeyListeners::default();
    let hears = |node: &NodesRow| {
        crate::handles(plan, node, EventKind::Key) || crate::handles(plan, node, EventKind::Keyup)
    };
    for node in plan.nodes.iter().filter(hears) {
        keys.editor |= node.node_type == NodeType::TextInput as u8;
        // Even one listener under a repeated template can have several instances.
        keys.multiple = keys.any
            || core::iter::successors(Some(node), |n| n.parent.map(|id| plan.node(id)))
                .any(|n| n.arm.is_some());
        keys.any = true;
        if keys.editor && keys.multiple {
            break;
        }
    }
    keys
}

/// Whether the host needs a changed width or height that leaves every layout box as it was.
/// An SVG rectangle is drawn at both. A dataset can hold a gesture that targets a height.
pub(crate) fn tracks_dimension(p: &Plan, b: &BindingsRow, at: crate::Mounted<'_>) -> bool {
    use exact_schema::StyleId::{Height, Width};
    let rectangle = cfg!(any(not(exact_core_product), exact_vectors))
        && at.node.node_type == NodeType::SvgRect as u8;
    (b.is_style(Width) && rectangle)
        || (b.is_style(Height) && (rectangle || *at.datasets.get_or_init(|| has_datasets(p))))
}

fn has_datasets(p: &Plan) -> bool {
    #[cfg(test)]
    DATASET_SCANS.with(|n| n.set(n.get() + 1));
    p.bindings.unique_iter().any(|b| b.is_prop(PropId::Dataset))
}

#[cfg(test)]
std::thread_local! {
    pub(crate) static DATASET_SCANS: core::cell::Cell<usize> = const { core::cell::Cell::new(0) };
}

pub fn bound_vector_metrics(plan: &Plan) -> bool {
    use crate::paint_field::{field, PaintField};
    plan.bindings.unique_iter().any(|b| {
        b.kind == BindingKind::Style
            && exact_schema::StyleId::from_bit(b.id.into()).is_some_and(|id| {
                matches!(field::<true>(id.name()), Some(PaintField::VectorMetric(_)))
            })
            && crate::literal_value(plan, &b).is_none()
    })
}

pub fn uses_field_length(plan: &Plan) -> bool {
    node_has(plan, NodeType::TextInput, PropId::Maxlength)
}

/// Whether a write of `popover` moves an element out of the flow of the page: on a `text`, and on
/// a box whose value is computed. A box with a literal value mounts outside the flow.
pub fn uses_text_popover(plan: &Plan) -> bool {
    plan.nodes.iter().any(|n| {
        node_bindings(plan, &n).any(|b| {
            b.is_prop(PropId::Popover)
                && (n.node_type == NodeType::Text as u8 || b.direct_text(plan).is_none())
        })
    })
}

pub fn node_has(plan: &Plan, kind: NodeType, prop: PropId) -> bool {
    plan.nodes.iter().any(|n| {
        n.node_type == kind as u8
            && node_bindings(plan, &n).any(|b| {
                b.kind == BindingKind::Prop
                    && PropId::from_wire(b.id) == Some(prop)
                    && (prop != PropId::Markup || literal_string(plan, b.expr) != Some("none"))
                    && (prop != PropId::Multiple
                        || plan.read_code_at(b.expr).0.as_ref()
                            != [Opcode::Bool as u8, 0, Opcode::Return as u8])
            })
    })
}

/// The ordered list keys of a mounted node. The frame address also contains
/// position, branch and component indices, which are local to each declaration.
#[cfg(any(
    all(
        exact_native,
        any(exact_invokers, exact_popover_anchor, exact_list_selection)
    ),
    not(exact_core_no_std)
))]
pub fn invocation_scope(
    core: &exact_core::CoreSession,
    slot: exact_core::SlotId,
) -> alloc::vec::Vec<&str> {
    use exact_core::keyed::Scalar::Utf8;
    let Some(Utf8(address)) = core.repeated_row(slot).and_then(|row| row.key(0)) else {
        return alloc::vec::Vec::new();
    };
    exact_core_regions::template::occurrences(address)
        .filter(|key| key.contains(':'))
        .collect()
}

#[cfg(exact_invokers)]
pub fn uses_invokers(plan: &Plan) -> bool {
    plan.bindings.unique_iter().any(|b| {
        b.is_prop(PropId::Commandfor)
            || b.is_prop(PropId::Popovertarget)
            || b.is_prop(PropId::AccessibilityActions)
            || b.is_prop(PropId::AccessibilityDetails)
            || (cfg!(any(not(exact_core_product), exact_interest))
                && b.is_prop(PropId::Interestfor))
    })
}

#[cfg(any(exact_native, not(exact_core_no_std)))]
const FIELD: u8 = 1;
#[cfg(exact_native)]
const VIEWPORT: u8 = 2;
#[cfg(all(exact_native, exact_scene_admission))]
const TITLE: u8 = 4;
const EFFECT: u8 = 8;
#[cfg(exact_native)]
const DIALOG: u8 = 16;
#[cfg(exact_native)]
const DIALOG_PART: u8 = 32;
const SNAP: u8 = 64;
#[cfg(not(exact_core_no_std))]
pub const PRESENTATION: u8 = 128;

fn view_root(plan: &Plan) -> Option<NodesRow> {
    plan.nodes.iter().find(|node| {
        node.parent.is_none() && node.arm.is_none() && node.surface.is_none() && node.order == 0
    })
}

/// Before the first scene, only a literal on the unconditional root can request cover.
pub fn opening_viewport_cover(plan: &Plan) -> bool {
    view_root(plan).is_some_and(|root| {
        node_bindings(plan, &root).any(|b| {
            b.is_prop(PropId::ViewportFit)
                && crate::literal_value(plan, &b).is_some_and(|v| v.as_str() == Some("cover"))
        })
    })
}

/// A hostless native scene run can explicitly request the iOS column.
pub(crate) fn uikit_scene(host: crate::AdmissionHost, column: Option<crate::StyleColumn>) -> bool {
    host == crate::AdmissionHost::UIKit
        || (cfg!(exact_native)
            && host == crate::AdmissionHost::Portable
            && column == Some(crate::StyleColumn::Ios))
}

const HINT_SIZE_KEY: &str = "exact-placeholder-size";

pub fn placeholder_size(data: &str) -> Option<u8> {
    exact_core_eval::native_props::string_property(data, HINT_SIZE_KEY)?
        .parse()
        .ok()
}

#[cfg(not(exact_core_no_std))]
pub fn hint_size(plan: &Plan) -> bool {
    plan.strings.iter().any(|s| s == HINT_SIZE_KEY)
        && plan.nodes.iter().any(|node| {
            node.node_type == NodeType::TextInput as u8
                && crate::presentation::may_have_dataset_key(plan, &node, HINT_SIZE_KEY)
        })
}

/// A reserved dataset key selects the field reader even on a plain textarea.
#[cfg(not(exact_core_no_std))]
pub fn editor_find(plan: &Plan) -> bool {
    plan.strings.iter().any(|s| s == "exact-find")
        && plan.nodes.iter().any(|node| {
            node.node_type == NodeType::TextInput as u8
                && crate::presentation::may_have_dataset_key(plan, &node, "exact-find")
        })
}

pub(crate) fn with_handlers(plan: &Plan, selection: bool, mask: u8) -> u8 {
    #[cfg(not(exact_core_no_std))]
    {
        let presentation = mask & PRESENTATION != 0
            || crate::presentation::hears_pan(plan)
            || plan
                .nodes
                .iter()
                .any(|n| crate::presentation::template_scale(plan, &n).is_some())
            || (selection && crate::uses_selection_group(plan, false));
        let field = mask & FIELD != 0 || editor_find(plan) || hint_size(plan);
        mask | (u8::from(presentation) * PRESENTATION) | (u8::from(field) * FIELD)
    }
    #[cfg(exact_core_no_std)]
    {
        let _ = (plan, selection);
        mask
    }
}

/// A page's stops belong to the declaration that requested a sheet. Two
/// visits to the same route can mount different declarations.
pub fn page_detents<'a>(plan: &'a Plan, node: &NodesRow) -> Option<&'a str> {
    use crate::sites::literal_text;
    let stops = literal_text(plan, node, PropId::NavigationDetent)?;
    (node.node_type == NodeType::View as u8
        && !stops.trim().is_empty()
        && literal_text(plan, node, PropId::NavigationPresentation) == Some("modal")
        && node_bindings(plan, node).any(|b| b.is_prop(PropId::NavigationKey))
        && !crate::sites::dialog_block(plan, node))
    .then_some(stops)
}

pub(crate) fn page_fits(plan: &Plan, node: &NodesRow) -> bool {
    page_detents(plan, node).is_some_and(|words| {
        words
            .split_ascii_whitespace()
            .any(|word| word == "fit-content")
    })
}

#[cfg(not(exact_core_no_std))]
pub fn page_stops(plan: &Plan) -> impl Iterator<Item = (u32, Vec<String>)> + '_ {
    plan.nodes.iter().enumerate().filter_map(|(i, node)| {
        let words = page_detents(plan, &node)?;
        Some((
            i as u32,
            words.split_ascii_whitespace().map(str::to_owned).collect(),
        ))
    })
}

pub fn needs_sheet_headers(plan: &Plan) -> bool {
    !crate::tags::sheet_headers(plan).is_empty()
}

pub fn uses_scroll_snap(plan: &Plan) -> bool {
    selection_for_native(plan, false) & SNAP != 0
}

pub fn selection(plan: &Plan) -> u8 {
    if cfg!(exact_native) {
        selection_for_native(plan, cfg!(exact_scene_admission))
    } else {
        0
    }
}

/// Computes the `NativeTables` bitmask required when compiling `plan` for a target archive
/// with `exact_native` (and optionally `exact_scene_admission` when `scene_admission == true`),
/// independent of whether the build tool itself was compiled with `--cfg exact_native`.
pub fn selection_for_native(plan: &Plan, scene_admission: bool) -> u8 {
    let bindings = plan.bindings.unique_iter();
    let mask = bindings.fold(0, |mask, b| {
        mask | binding_for(&b, |id| {
            crate::support::native_reader_for(id, scene_admission)
        })
    });
    with_handlers(plan, true, mask)
}

#[cfg(exact_native)]
pub(crate) fn binding(b: &BindingsRow) -> u8 {
    binding_for(b, crate::support::native_reader)
}

fn binding_for(b: &BindingsRow, reader: impl FnOnce(u16) -> u8) -> u8 {
    #[cfg(not(exact_core_no_std))]
    if crate::presentation::resolves_policy(b)
        || crate::presentation::grouped_row(b)
        || (!b.written
            && (b.is_prop(exact_schema::PropId::SwipeLeading)
                || b.is_prop(exact_schema::PropId::SwipeTrailing)))
    {
        return PRESENTATION;
    }
    use exact_schema::StyleId;
    match b.kind {
        BindingKind::Prop => reader(b.id),
        BindingKind::Style
            if b.id == StyleId::Opacity as u16 || b.id == StyleId::PointerEvents as u16 =>
        {
            EFFECT
        }
        BindingKind::Style
            if b.id == StyleId::ScrollSnapType as u16
                || b.id == StyleId::ScrollSnapAlign as u16
                || b.id == StyleId::ScrollSnapStop as u16 =>
        {
            SNAP
        }
        _ => 0,
    }
}

// Derive link selection and admission from the same reader list. A selected
// bit cannot admit a decoded plan if the host removed its reader.
macro_rules! native_readers {
    (
        features { $( $feature:literal => [$($flag:ident),+], )* }
        $( $(#[$attr:meta])* $field:ident: $ty:ty = $bit:ident => $reader:path; )*
    ) => {
        #[derive(Clone, Copy)]
        pub struct NativeTables {
            $($(
                #[cfg(feature = $feature)]
                pub(crate) $flag: bool,
            )+)*
            mask: u8,
            pub(crate) sheet_headers: Option<crate::tags::PrepareHeaders>,
            pub(crate) style_snapshot: bool,
            /// The Windows display owns link and dialog defaults. Its form runner also owns editors.
            pub(crate) windows_display: Option<bool>,
            /// The page is drawn by the uniform renderer, which has more styles than some hosts.
            pub(crate) uniform_renderer: bool,
            pub(crate) preview: bool,
            pub(crate) restart_session: bool,
            record_commands: bool,
            #[cfg(not(any(exact_core_no_std, exact_core_product)))]
            pub(crate) sequence_observer: bool,
            pub(crate) unpainted: bool,
            /// The presenter measures and draws vertical paragraphs.
            pub vertical_text: bool,
            pub selectable_paragraphs: bool,
            /// Transitions can link the presentation reader without the UIKit interaction.
            pub selection_groups: bool,
            #[cfg(any(not(exact_core_product), not(exact_native), target_os = "linux"))]
            pub(crate) host: Option<crate::AdmissionHost>,
            #[cfg(exact_native)]
            check: Option<fn(&Plan, crate::AdmissionHost, &mut crate::Admission)>,
            $(
                #[cfg(exact_native)]
                $(#[$attr])*
                pub $field: Option<$ty>,
            )*
        }

        impl NativeTables {
            pub const fn select<const MASK: u8>() -> Self {
                Self {
                    $($(
                        #[cfg(feature = $feature)]
                        $flag: false,
                    )+)*
                    mask: MASK,
                    sheet_headers: None,
                    style_snapshot: false,
                    windows_display: None,
                    uniform_renderer: false,
                    preview: false,
                    restart_session: false,
                    record_commands: false,
                    #[cfg(not(any(exact_core_no_std, exact_core_product)))]
                    sequence_observer: false,
                    unpainted: false,
                    vertical_text: false,
                    selectable_paragraphs: false,
                    selection_groups: false,
                    #[cfg(any(not(exact_core_product), not(exact_native), target_os = "linux"))]
                    host: None,
                    #[cfg(exact_native)]
                    check: if MASK & (FIELD | VIEWPORT | DIALOG | DIALOG_PART) != 0 {
                        Some(rows::check::<MASK, { cfg!(exact_invokers) }>)
                    } else {
                        None
                    },
                    $(
                        #[cfg(exact_native)]
                        $(#[$attr])*
                        $field: if MASK & $bit != 0 { Some($reader) } else { None },
                    )*
                }
            }

            pub const fn mask(self) -> u8 {
                #[cfg(not(exact_native))]
                return self.mask;
                #[cfg(exact_native)]
                {
                    let mut installed = 0;
                    $(
                        $(#[$attr])*
                        if self.$field.is_some() {
                            installed |= $bit;
                        }
                    )*
                    self.mask & installed
                }
            }
        }
    };
}

native_readers! {
    features {
        "desktop-audio" => [desktop_audio, desktop_video, video_parts, video_cuts, media_time, media_seek, media_volume, media_rate],
        "text-export" => [text_export],
        "range-text" => [range_text],
        "scroll-spacing" => [scroll_spacing],
        "web-links" => [web_links],
        "share-panel" => [share_panel],
        "kept-window" => [kept_window],
        "full-screen" => [full_screen],
        "popover-commands" => [popover_commands],
        "pointer-events" => [pointer_events],
        "intersections" => [intersections],
        "frame-moves" => [frame_moves],
        "gtk-video" => [gtk_video],
        "window-sounds" => [window_sounds],
        "before-unload" => [before_unload],
        "gtk-live" => [live_delivery],
    }
    field: rows::Field = FIELD => rows::field;
    viewport: rows::Viewport = VIEWPORT => rows::viewport;
    #[cfg(exact_scene_admission)]
    title: rows::Reader = TITLE => rows::title;
    effect: rows::Effect = EFFECT => rows::effect;
    dialog: rows::Dialog = DIALOG => rows::dialog;
    dialog_part: rows::Part = DIALOG_PART => rows::part;
    snap: rows::Snap = SNAP => rows::snap;
    presentation: fn(&Plan, Option<crate::StyleLink>) -> crate::presentation::Policies
        = PRESENTATION => crate::presentation::resolve_with;
}

impl NativeTables {
    pub(super) fn portable_metadata(&self, key: &str) -> bool {
        #[cfg(not(any(exact_core_no_std, exact_core_product)))]
        if self.sequence_metadata(key) {
            return true;
        }
        if self.record_commands
            && (matches!(key, "table.sounds" | "command.sendMIDI")
                || key
                    .strip_prefix("command.")
                    .is_some_and(|s| exact_plan::SOUND_COMMANDS.contains(&s)))
        {
            return true;
        }
        match key {
            "handlers.event.paste" => self.unpainted,
            #[cfg(feature = "gtk-video")]
            "command.fastSeek" if self.gtk_video => true,
            #[cfg(feature = "gtk-video")]
            _ if self.gtk_video && PLAYER_EVENTS.iter().any(|row| row.1 == key) => true,
            #[cfg(feature = "window-sounds")]
            _ if self.window_sounds && crate::support::sound(key) => true,
            #[cfg(feature = "desktop-audio")]
            "handlers.event.ended" | "handlers.event.error" => self.desktop_audio,
            #[cfg(feature = "desktop-audio")]
            "handlers.event.play" | "handlers.event.playing" | "handlers.event.pause" => {
                self.desktop_video && self.media_time
            }
            #[cfg(feature = "desktop-audio")]
            "handlers.event.seeked" => self.desktop_video && self.media_seek,
            #[cfg(feature = "desktop-audio")]
            "command.fastSeek" => self.media_seek,
            #[cfg(feature = "desktop-audio")]
            "handlers.event.ratechange" => self.media_rate,
            #[cfg(feature = "desktop-audio")]
            "handlers.event.timeupdate" | "handlers.event.durationchange" => self.media_time,
            #[cfg(feature = "before-unload")]
            "handlers.event.beforeunload" => self.before_unload,
            #[cfg(feature = "range-text")]
            "command.setRangeText" => self.range_text,
            #[cfg(feature = "text-export")]
            "command.saveFile.text" => self.text_export,
            #[cfg(feature = "web-links")]
            "command.openURL" => self.web_links,
            #[cfg(feature = "share-panel")]
            "command.share" | "send.@share" | "completion.@share" => self.share_panel,
            #[cfg(feature = "kept-window")]
            "command.hideWindow" => self.kept_window,
            #[cfg(feature = "full-screen")]
            "command.requestFullscreen.window" | "command.exitFullscreen" => self.full_screen,
            #[cfg(feature = "popover-commands")]
            "command.showPopover"
            | "command.hidePopover"
            | "command.togglePopover"
            | "handlers.event.toggle" => self.popover_commands,
            #[cfg(feature = "pointer-events")]
            "handlers.event.pointerdown"
            | "handlers.event.pointermove"
            | "handlers.event.pointerup"
            | "handlers.event.pointercancel" => self.pointer_events,
            #[cfg(feature = "pointer-events")]
            "handlers.event.pan" | "handlers.event.pancancel" => {
                self.pointer_events && self.windows_display == Some(true)
            }
            #[cfg(feature = "intersections")]
            "handlers.event.intersect" | "handlers.event.resize" => self.intersections,
            #[cfg(feature = "intersections")]
            "handlers.event.truncationchange" if self.intersections => true,
            // Every display of the Windows host reports them.
            "handlers.event.scrollsnapchange" | "handlers.event.truncationchange" => {
                self.windows_display.is_some()
            }
            #[cfg(feature = "frame-moves")]
            "command.navigate"
            | "command.traverseHistory"
            | "command.stopLoading"
            | "handlers.event.currententrychange"
            | "handlers.event.navigatesuccess"
            | "handlers.event.navigateerror" => self.frame_moves,
            _ => false,
        }
    }

    /// A portable listener for the audio element's source and pause state.
    #[cfg(feature = "desktop-audio")]
    pub const DESKTOP_AUDIO: Self = Self {
        desktop_audio: true,
        ..Self::select::<0>()
    };

    /// A desktop media presenter that also paints decoded video frames.
    #[cfg(feature = "desktop-audio")]
    pub const DESKTOP_VIDEO: Self = Self {
        desktop_video: true,
        ..Self::DESKTOP_AUDIO
    };

    /// A video presenter that follows the bounds and repeats selected by the page.
    #[cfg(feature = "desktop-audio")]
    pub const fn with_video_parts(mut self) -> Self {
        self.desktop_audio = true;
        self.desktop_video = true;
        self.video_parts = true;
        self
    }

    /// The presenter joins cuts of a local video on one clock.
    #[cfg(feature = "desktop-audio")]
    pub const fn with_video_cuts(mut self) -> Self {
        self.video_cuts = self.video_parts;
        self
    }

    /// The presenter supplies position and duration for the active load.
    #[cfg(feature = "desktop-audio")]
    pub const fn with_media_time(mut self, enabled: bool) -> Self {
        self.media_time = enabled && self.desktop_audio;
        self.media_seek &= self.media_time;
        self
    }

    /// The timed presenter accepts fastSeek on the current media element.
    #[cfg(feature = "desktop-audio")]
    pub const fn with_media_seek(mut self, enabled: bool) -> Self {
        self.media_seek = enabled && self.media_time;
        self
    }

    /// The presenter applies volume and muted to its own decoder.
    #[cfg(feature = "desktop-audio")]
    pub const fn with_media_volume(mut self, enabled: bool) -> Self {
        self.media_volume = enabled && self.desktop_audio;
        self
    }

    /// The presenter applies playbackRate without replacing the current load.
    #[cfg(feature = "desktop-audio")]
    pub const fn with_media_rate(mut self, enabled: bool) -> Self {
        self.media_rate = enabled && self.desktop_audio;
        self
    }

    #[cfg(feature = "desktop-audio")]
    pub(crate) fn media_target_error(&self, event: EventKind) -> Option<&'static str> {
        use EventKind::*;
        match event {
            Play | Playing | Pause if self.desktop_video && self.media_time => {
                Some("handlers.player-target")
            }
            Seeked if self.desktop_video && self.media_seek => Some("handlers.seeked-target"),
            Ended => Some("handlers.ended-target"),
            Timeupdate | Durationchange if self.media_time => Some("handlers.media-time-target"),
            Ratechange if self.media_rate => Some("handlers.media-rate-target"),
            _ => None,
        }
    }

    /// A picker for one text snapshot. This never admits a file source.
    #[cfg(feature = "text-export")]
    pub const fn with_text_export(mut self) -> Self {
        self.text_export = true;
        self
    }

    #[cfg(feature = "range-text")]
    pub const fn with_range_text(mut self) -> Self {
        self.range_text = true;
        self
    }

    /// A portable scroller that reads each area's margins and its own padding.
    #[cfg(feature = "scroll-spacing")]
    pub const fn with_scroll_spacing(mut self) -> Self {
        self.scroll_spacing = true;
        self
    }

    /// A portable presenter that hands web addresses to the person's browser.
    #[cfg(feature = "web-links")]
    pub const fn with_web_links(mut self) -> Self {
        self.web_links = true;
        self
    }

    /// A portable presenter that opens the system's share panel and reports how it ended.
    #[cfg(feature = "share-panel")]
    pub const fn with_share_panel(mut self) -> Self {
        self.share_panel = true;
        self
    }

    /// A portable presenter whose app can go on without its window.
    #[cfg(feature = "kept-window")]
    pub const fn with_kept_window(mut self) -> Self {
        self.kept_window = true;
        self
    }

    /// A portable presenter whose actions open and close popovers.
    #[cfg(feature = "popover-commands")]
    pub const fn with_popover_commands(mut self) -> Self {
        self.popover_commands = true;
        self
    }

    /// A portable presenter whose window can fill its display.
    #[cfg(feature = "full-screen")]
    pub const fn with_full_screen(mut self) -> Self {
        self.full_screen = true;
        self
    }

    /// A portable presenter that tells an element where the pointer is.
    #[cfg(feature = "pointer-events")]
    pub const fn with_pointer_events(mut self) -> Self {
        self.pointer_events = true;
        self
    }

    /// A portable presenter that tells an element its size, a text whether it is cut, and an
    /// element when it enters or leaves its viewport.
    #[cfg(feature = "intersections")]
    pub const fn with_intersections(mut self) -> Self {
        self.intersections = true;
        self
    }

    /// A portable presenter that moves the page of an `iframe` and hears what it does.
    #[cfg(feature = "frame-moves")]
    pub const fn with_frame_moves(mut self) -> Self {
        self.frame_moves = true;
        self
    }

    /// A GTK presenter that plays bundled videos and reports what their players do.
    #[cfg(feature = "gtk-video")]
    pub const fn with_gtk_video(mut self) -> Self {
        self.gtk_video = true;
        self
    }

    /// A presenter that plays the declared sounds.
    #[cfg(feature = "window-sounds")]
    pub const fn with_sounds(mut self) -> Self {
        self.window_sounds = true;
        self
    }

    #[cfg(feature = "before-unload")]
    pub const fn with_before_unload(mut self) -> Self {
        self.before_unload = true;
        self
    }

    /// The desktop resolves scroll spacing on the same computed boxes as native hosts.
    pub const GTK: Self = Self {
        #[cfg(any(not(exact_core_product), not(exact_native), target_os = "linux"))]
        host: Some(crate::AdmissionHost::Gtk),
        ..Self::select::<{ u8::MAX }>()
    };

    /// Only a GTK presenter with a signed update store can check for a replacement.
    #[cfg(feature = "gtk-live")]
    pub const GTK_LIVE: Self = Self {
        live_delivery: true,
        ..Self::GTK
    };

    /// The test runner can admit a native scene without installing a presenter.
    #[cfg(any(not(exact_native), not(exact_core_product)))]
    pub const UIKIT_TEST: Self = Self {
        host: Some(crate::AdmissionHost::UIKit),
        ..Self::DYNAMIC
    };

    #[cfg(any(not(exact_native), not(exact_core_product)))]
    pub const APPKIT_TEST: Self = Self {
        host: Some(crate::AdmissionHost::AppKit),
        ..Self::DYNAMIC
    };

    #[cfg(exact_native)]
    pub(crate) fn admit(
        self,
        plan: &Plan,
        sheet_host: crate::AdmissionHost,
        admission: &mut crate::Admission,
    ) {
        if let Some(check) = self.check {
            check(plan, sheet_host, admission);
        }
    }
}

#[cfg(not(exact_core_no_std))]
/// Shared dialog and route encoding for the host's sheet grabber.
pub fn grabber(value: &str) -> Option<u32> {
    match value {
        "auto" => Some(0),
        "visible" => Some(1),
        "hidden" => Some(2),
        _ => None,
    }
}

pub(crate) fn sheet_dialog(plan: &Plan, node: &NodesRow) -> bool {
    use crate::vocab::PropId;
    crate::sites::dialog_block(plan, node)
        && !node_bindings(plan, node).any(|b| {
            if b.kind != BindingKind::Prop {
                return false;
            }
            match PropId::from_wire(b.id) {
                Some(PropId::Popover) => true,
                Some(PropId::AccessibilityRole) => {
                    crate::code::binding_closed_values(plan, &b, |v| {
                        (!is_alertdialog_role(v.as_str()?)).then_some(())
                    })
                    .is_none()
                }
                _ => false,
            }
        })
}

/// Native tables check their own sheet bindings. Source checks also validate literal targets.
#[cfg(not(any(exact_core_no_std, all(exact_native, exact_core_product))))]
pub(crate) fn check_dialog_bindings(
    plan: &Plan,
    sheet_host: crate::AdmissionHost,
    #[cfg(not(exact_core_product))] modals: alloc::collections::BTreeSet<StrId>,
    admission: &mut crate::Admission,
    _site: &mut impl FnMut(crate::AdmissionSite, &str),
) {
    #[cfg(not(exact_native))]
    if admission.used.contains_key("prop.navigationDetent")
        || admission.used.contains_key("prop.navigationGrabber")
    {
        if !crate::DIALOG_ROWS {
            admission.count_str("dialog.sheet-unlinked", 1, false);
            return;
        }
        for node in plan.nodes.iter() {
            for binding in node_bindings(plan, &node).filter(|b| b.kind == BindingKind::Prop) {
                check_sheet(plan, &node, &binding, sheet_host, admission);
            }
        }
    }
    #[cfg(not(exact_core_product))]
    if supports_sheets(sheet_host) && admission.used.contains_key("prop.popover") {
        use crate::sites::{dialog_block, literal_text};
        // A literal modal target must immediately precede its command. A jump can
        // bypass that literal, so confirm possible conflicts with the full walk.
        if modals.is_empty() {
            return;
        }
        let possible: alloc::collections::BTreeSet<_> =
            modals.into_iter().map(|id| plan.str(id)).collect();
        let mut confirmed = None;
        for (index, node) in plan.nodes.iter().enumerate() {
            let ordinary = |b: BindingsRow| {
                !b.is_prop(PropId::AccessibilityRole)
                    || crate::code::word_domain::<true>(plan, &b, |s| !is_alertdialog_role(s))
            };
            let Some(id) = literal_text(plan, &node, PropId::Id).filter(|id| possible.contains(id))
            else {
                continue;
            };
            if !dialog_block(plan, &node)
                && node_bindings(plan, &node).all(ordinary)
                && node_bindings(plan, &node).any(|b| b.is_prop(PropId::Popover))
            {
                let targets = confirmed.get_or_insert_with(|| {
                    panel_commands(plan, true)
                        .unwrap_or_default()
                        .into_iter()
                        .map(|c| c.target)
                        .collect::<alloc::collections::BTreeSet<_>>()
                });
                if !targets.contains(id) {
                    continue;
                }
                let key = "command.showModal.target";
                admission.count_str(key, 1, false);
                _site(crate::AdmissionSite::Node(NodesId(index as u32)), key);
            }
        }
    }
}

#[cfg(not(exact_core_no_std))]
fn supports_sheets(host: crate::AdmissionHost) -> bool {
    use crate::AdmissionHost::*;
    matches!(host, UIKit | AppKit | AndroidCanvas)
}

#[cfg(not(exact_core_no_std))]
fn adaptive_panel(plan: &Plan, node: &NodesRow) -> bool {
    use crate::sites::{dialog_block, literal_text};
    let prop = |key| literal_text(plan, node, key);
    uikit_panel_box(node)
        && !dialog_block(plan, node)
        && prop(PropId::Id).is_some_and(|s| !s.is_empty())
        && prop(PropId::Popover).is_some_and(uikit_panel_mode)
        && prop(PropId::NavigationDetent)
            .is_some_and(|s| !s.trim().is_empty() && !s.contains("fit-content"))
        && node_bindings(plan, node).all(|b| {
            !b.is_prop(PropId::AccessibilityRole)
                || crate::code::word_domain::<true>(plan, &b, uikit_panel_role)
        })
}

/// Can the test of a visit's name take this arm? An unknown test can take either arm.
#[cfg(not(exact_core_no_std))]
fn allows_route(
    plan: &Plan,
    ops: &[(Opcode, u64, usize)],
    depth: usize,
    name: &str,
    yes: bool,
    budget: u8,
) -> Option<bool> {
    use Opcode::{
        BindLocal, Bool, DropLocal, Eq, Field, Jump, JumpIfFalse, LoadItem, LoadLocal, Ne, Not, Str,
    };
    Some(match ops {
        [(LoadItem, d, _), (Field, 1, _), (Str, id, _), (op @ (Eq | Ne), _, _)]
        | [(Str, id, _), (LoadItem, d, _), (Field, 1, _), (op @ (Eq | Ne), _, _)]
            if *d as usize == depth =>
        {
            (plan.str(StrId(*id as u32)) == name) == (yes == (*op == Eq))
        }
        [.., (_, _, last)] if budget > 0 => {
            // Only the outer choice jumps past the last instruction.
            let end = ops
                .iter()
                .position(|&(op, target, _)| op == Jump && target as usize > *last)?;
            let no = &ops[end + 1..];
            let other = no.first()?.2;
            let at = ops[..end]
                .iter()
                .position(|&(op, target, _)| op == JumpIfFalse && target as usize == other)?;
            let (left, and, right) = match (&ops[..at], &ops[at + 1..end], no) {
                (left, right, [(Bool, 0, _)]) => (left, true, right),
                (left, [(Bool, 1, _)], right) => (left, false, right),
                // Earlier plans kept the deciding value in a local.
                (left, [(DropLocal, ..), right @ ..], [(LoadLocal, ..), (DropLocal, ..)]) => {
                    match left {
                        [left @ .., (BindLocal, ..), (LoadLocal, ..)] => (left, true, right),
                        [left @ .., (BindLocal, ..), (LoadLocal, ..), (Not, ..)] => {
                            (left, false, right)
                        }
                        _ => return None,
                    }
                }
                _ => return None,
            };
            let allows =
                |part| allows_route(plan, part, depth, name, yes, budget - 1).unwrap_or(true);
            if and == yes {
                allows(left) && allows(right)
            } else {
                allows(left) || allows(right)
            }
        }
        _ => return None,
    })
}

/// The routes among `of` whose visits can show this keyed page. The compiler inlines navigation
/// attributes at each call, so the enclosing arms include the guards at that call. The list is
/// empty for a page outside a loop over a stack.
#[cfg(not(exact_core_no_std))]
pub fn page_routes<'p>(
    plan: &'p Plan,
    node: &NodesRow,
    of: impl Fn(&&RoutesRow) -> bool,
) -> Vec<&'p RoutesRow> {
    use exact_plan::RegionKind;
    use Opcode::Return;
    let mut routes: Vec<_> = plan.routes.iter().filter(of).collect();
    let around = |arm| {
        core::iter::successors(arm, |&arm| plan.region(plan.arm(arm).region).arm)
            .map(|arm| (arm, plan.region(plan.arm(arm).region)))
    };
    let operations = |subject| {
        crate::code::Scan::instructions(plan.code(subject))
            .take_while(|i| i.op != Return)
            .map(|i| (i.op, i.args[0], i.pc))
            .collect::<Vec<_>>()
    };
    for (arm, region) in around(node.arm) {
        if region.kind == RegionKind::Each {
            let id = plan.arm(arm).region.0;
            if crate::code::route_loop(plan, id) == Some(crate::code::RouteLoop::Stack) {
                return routes;
            }
            break;
        }
        if region.kind == RegionKind::When {
            if let Some(depth) = around(region.arm).position(|(_, r)| r.kind == RegionKind::Each) {
                let ops = operations(region.subject);
                let yes = region.arms.iter().next() == Some(arm);
                routes.retain(|r| {
                    allows_route(plan, &ops, depth, plan.str(r.name), yes, 32).unwrap_or(true)
                });
            }
        }
    }
    Vec::new()
}

/// The routes whose stops the `navigationDetent` of a page chooses among (LLP 1212 D3). A page
/// that can also open on a sheet route without stops keeps a literal list as its own.
#[cfg(not(exact_core_no_std))]
pub fn limited_routes<'p>(plan: &'p Plan, node: &NodesRow) -> Vec<&'p RoutesRow> {
    if crate::sites::dialog_block(plan, node)
        || !node_bindings(plan, node).any(|b| b.is_prop(PropId::NavigationKey))
    {
        return Vec::new();
    }
    use exact_plan::RoutePresentation::{ModalOnCompact, Sheet};
    let sheet = |r: &&RoutesRow| matches!(r.presentation, Sheet | ModalOnCompact);
    let routes = page_routes(plan, node, sheet);
    if routes.iter().any(|r| plan.sheet_stops(r).next().is_none()) {
        return Vec::new();
    }
    routes
}

/// A literal list owned by the page applies only when the route has no stops of its own.
#[cfg(not(exact_core_no_std))]
pub fn owns_page_stops(plan: &Plan, node: &NodesRow) -> bool {
    page_detents(plan, node).is_some() && limited_routes(plan, node).is_empty()
}

/// Whether a page of the plan limits the stops of its sheet route.
#[cfg(not(exact_core_no_std))]
pub fn limits_sheet_stops(plan: &Plan) -> bool {
    plan.nodes.iter().any(|node| {
        node_bindings(plan, &node).any(|b| b.is_prop(PropId::NavigationDetent))
            && !limited_routes(plan, &node).is_empty()
    })
}

/// Whether every value of the page's list names stops of the routes that it limits, each once.
/// A page that limits none passes.
#[cfg(not(exact_core_no_std))]
pub fn names_known_stops(plan: &Plan, node: &NodesRow, binding: &BindingsRow) -> bool {
    let routes = limited_routes(plan, node);
    routes.is_empty() || known_stops(plan, binding, &routes)
}

#[cfg(not(exact_core_no_std))]
fn known_stops(plan: &Plan, binding: &BindingsRow, routes: &[&RoutesRow]) -> bool {
    let known = |value: exact_plan::Value| {
        let words: Vec<_> = value.as_str()?.split_ascii_whitespace().collect();
        let declared = |word: &&str| routes.iter().any(|r| plan.sheet_stop(r, word).is_some());
        let once = |(i, word): (usize, &&str)| !words[..i].contains(word);
        (!words.is_empty()
            && words.iter().all(|w| declared(w))
            && words.iter().enumerate().all(once))
        .then_some(())
    };
    // The scene names the stops of a route in 32 bits.
    routes.iter().all(|r| plan.sheet_stops(r).count() <= 32)
        && crate::code::binding_closed_values(plan, binding, known).is_some()
}

#[cfg(not(exact_core_no_std))]
fn check_sheet(
    plan: &Plan,
    node: &NodesRow,
    binding: &BindingsRow,
    sheet_host: crate::AdmissionHost,
    admission: &mut crate::Admission,
) {
    use exact_schema::PropId;
    let valid: fn(&str) -> bool = match PropId::from_wire(binding.id) {
        Some(PropId::NavigationDetent) => |s| exact_schema::detents::validate(s).is_ok(),
        Some(PropId::NavigationGrabber) => |s| grabber(s).is_some(),
        _ => return,
    };
    use crate::AdmissionHost::{AndroidCanvas, Portable, UIKit};
    // A portable document keeps its popover and validates the optional sheet metadata.
    let panel = (sheet_host == UIKit || (!cfg!(exact_native) && sheet_host == Portable))
        && adaptive_panel(plan, node);
    if binding.is_prop(PropId::NavigationDetent)
        && !panel
        && (matches!(sheet_host, UIKit | AndroidCanvas)
            || cfg!(exact_native) && sheet_host == Portable)
    {
        let routes = limited_routes(plan, node);
        if !routes.is_empty() {
            if !known_stops(plan, binding, &routes) {
                admission.count_str("value.prop.navigationDetent-stops", 1, false);
            }
            return;
        }
    }
    let dialog = panel || supports_sheets(sheet_host) && sheet_dialog(plan, node);
    let routed = binding.id == PropId::NavigationGrabber as u16
        && !crate::sites::dialog_block(plan, node)
        && node_bindings(plan, node).any(|b| b.is_prop(PropId::NavigationKey))
        && crate::route_sheets(plan);
    let page = matches!(sheet_host, UIKit | Portable) && page_detents(plan, node).is_some();
    if !dialog && !routed && !page {
        let key = crate::binding_name(binding);
        *admission.missing.entry(key).or_default() += 1;
    } else if crate::code::binding_closed_values(plan, binding, |v| {
        let word = v.as_str()?;
        (valid(word) || panel && binding.is_prop(PropId::NavigationDetent) && word == "auto")
            .then_some(())
    })
    .is_none()
    {
        admission.count(format!("value.{}", crate::binding_name(binding)), 1, false);
    }
}

/// Command IDs resolve across mounted views by lowest node number. Inline runs
/// cannot be command targets and are outside the core's admitted tree.
#[cfg(exact_native)]
#[doc(hidden)]
#[derive(Default)]
pub struct CommandTargets(std::collections::BTreeMap<String, u32>);

#[cfg(exact_native)]
impl CommandTargets {
    pub fn record(&mut self, id: String, node: u32) {
        self.0
            .entry(id)
            .and_modify(|first| *first = (*first).min(node))
            .or_insert(node);
    }

    pub fn resolve(&self, id: &str) -> Option<u32> {
        self.0.get(id).copied()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

mod media;
pub use media::*;
mod panels;
pub use panels::*;
mod popovers;
pub use popovers::*;
#[cfg(exact_native)]
mod rows;
mod selections;
#[cfg(any(not(exact_core_product), exact_core_dynamic, exact_mac_table))]
mod workspace;
#[cfg(any(not(exact_core_product), exact_core_dynamic, exact_mac_table))]
pub use workspace::*;

/// The scroller's direction determines the start edge (CSS Scroll Snap 1 §6.1).
#[cfg(exact_native)]
pub(crate) fn physical_snap_align(align: u32, rtl: bool) -> u32 {
    match align {
        1 | 2 if rtl => 3 - align,
        _ => align,
    }
}

/// Resolve scroll spacing for both reveal and snap, in 1/64 points.
/// Percentages use the settled scrollport, before native insets.
pub fn scroll_edges(
    core: &exact_core::CoreSession,
    slot: exact_core::SlotId,
    margin: bool,
) -> [i32; 4] {
    use exact_core::style_ir::StylePropId as P;
    let Some(style) = core.computed_style(slot) else {
        return [0; 4];
    };
    if margin {
        return style.scroll_margins();
    }
    let mut edges = [0; 4];
    let mut port = None;
    for (i, prop) in P::SCROLL_PADDING.into_iter().enumerate() {
        let Some(value) = style.extension(prop) else {
            continue;
        };
        let Some(port) = port.get_or_insert_with(|| core.scroll_port(slot)) else {
            continue;
        };
        let basis = if i % 2 == 0 { port.height } else { port.width };
        let units = crate::vocab::f64_round(f64::from(basis * 64.)) as i32;
        if let Ok(Some(length)) = value.length(units) {
            edges[i] = length.max(0);
        }
    }
    edges
}

/// Sizing always requires a textarea. Selection also accepts single-line editors
/// when the product links field events.
pub(super) fn editor(plan: &Plan, node: &NodesRow, single_line: bool) -> bool {
    node.node_type == NodeType::TextInput as u8
        && (single_line
            || crate::sites::literal_text(plan, node, PropId::SemanticTag) == Some("textarea"))
}

/// Whether the drag of a `textarea` can put its keyboard away (`keyboardDismissMode`).
pub fn textarea_dismissal(plan: &Plan) -> bool {
    plan.nodes.iter().any(|node| {
        editor(plan, &node, false)
            && node_bindings(plan, &node).any(|b| b.is_prop(PropId::KeyboardDismissMode))
    })
}

/// Whether `node_type` is a `<scroll>` or `<list>` node eligible for pull-to-refresh.
pub fn is_refresh_owner(node_type: u8) -> bool {
    node_type == NodeType::ScrollView as u8 || node_type == NodeType::List as u8
}

/// Whether `node` binds a non-`None` `refreshing=` prop.
pub fn node_binds_refreshing(p: &Plan, node: &NodesRow) -> bool {
    node.bindings.iter().any(|id| binding_is_refreshing(p, id))
}

pub fn binding_is_refreshing(p: &Plan, id: exact_plan::BindingsId) -> bool {
    let b = p.binding(id);
    b.is_prop(crate::vocab::PropId::Refreshing)
        && p.code_at(b.expr) != [Opcode::None as u8, Opcode::Return as u8]
}

/// Whether the host must read the size of a file: for a `load` action that takes it, or for layout.
/// An intrinsic bound can need the image ratio even with two definite dimensions.
#[inline]
pub fn uses_image_sizes(plan: &Plan) -> bool {
    use crate::Declaration::Set;
    use exact_core::style_ir::{image_needs_measurement, specifies_image_size, StyleValue};
    use exact_schema::StyleId::*;
    let bounds = [MinWidth, MaxWidth, MinHeight, MaxHeight];
    plan.nodes.iter().any(|node| {
        if crate::sites::takes_load_size(plan, &node) {
            return true;
        }
        let last = |key| {
            node_bindings(plan, &node)
                .filter(|b| b.is_style(key))
                .last()
        };
        let specified = |key| {
            if key == Height {
                return crate::style_selection::definite_image_height(plan, node);
            }
            last(key).is_some_and(|b| {
                // A numeric ratio can be zero.
                key == Width && !crate::may_return_unit(plan, &b, "")
                    || crate::lists::every_value(plan, &b, |v| {
                        let parsed = crate::parse_scalar_open(plan, &b, v);
                        matches!(parsed, Some(Set(v)) if specifies_image_size(v))
                    })
            })
        };
        let intrinsic_bound = |b: BindingsRow| {
            crate::may_return_unit(plan, &b, "-content")
                && !crate::lists::every_value(plan, &b, |v| {
                    let parsed = crate::parse_scalar_open(plan, &b, v);
                    !matches!(parsed, Some(Set(StyleValue::Keyword(_))))
                })
        };
        node.node_type == NodeType::Image as u8
            && (image_needs_measurement([Width, Height, AspectRatio].map(specified))
                || bounds.into_iter().filter_map(last).any(intrinsic_bound))
    })
}
