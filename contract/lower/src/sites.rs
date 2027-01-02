//! The development map's half that only lowering knows (LLP 1035.005 D3,
//! 1035.002 D6): which plan node each element became and, per style row a
//! node binds, whether the binding came from the node's own attribute, from
//! a `class=` style, or from the tag itself. [`lower_all`](crate::lower_all)
//! returns it beside the plan; the plan's bytes never carry any of it.

use contract_syntax::{Component, Expanded, Expr, Instance, Node, Span};
use contract_types::{Ref, Scope, Shapes, Ty};
use exact_kernel_style::StyleId;
use exact_plan::{BindingKind, BindingsRow};
use std::collections::{BTreeMap, BTreeSet};

/// Source information requested by the publication.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CaptureSites {
    /// Lower only the plan.
    None,
    /// Keep mapped sites without collecting omitted style rows.
    Mapped,
    /// Keep mapped sites and omitted style rows.
    WithOmissions,
    /// Keep mapped sites, omitted styles and the source of host admission refusals.
    Admission,
    /// Keep mapped sites without omissions or component caller spans.
    Verification,
    /// Keep mapped sites and omissions and capture attribute arms for their reader.
    Selection,
    /// Keep mapped sites and checked argument types for standalone web drawers.
    Publication {
        /// Include omitted style rows for development provenance.
        omissions: bool,
    },
}

impl CaptureSites {
    /// Whether checking must prepare sites for lowering.
    pub fn is_mapped(self) -> bool {
        self != Self::None
    }
}

impl From<bool> for CaptureSites {
    fn from(mapped: bool) -> Self {
        if mapped {
            Self::WithOmissions
        } else {
            Self::None
        }
    }
}

#[derive(Default, Debug, Clone)]
pub struct BindingSpans {
    literal_props: bool,
    pub props: std::collections::BTreeMap<(u32, u16), Span>,
    pub events: std::collections::BTreeMap<(u32, u32), Span>,
}

/// Host-dependent fields by qualified name, shared by admission and web publication.
pub type EventFields = std::collections::BTreeMap<&'static str, EventField>;

/// The functions expanded in place, by the code body that holds them.
pub type Expansions = std::collections::BTreeMap<Vec<u8>, Vec<exact_plan::asm::Expansion>>;

/// Reads of one event field.
#[derive(Debug, Clone)]
pub struct EventField {
    /// First source location for the host diagnostic.
    pub first: Span,
    /// Handlers that read the field, including through a component action.
    pub actions: std::collections::BTreeSet<exact_plan::ActionsId>,
    /// Actions that need the field only if one of these callback slots reads it.
    pub forwarded:
        std::collections::BTreeMap<exact_plan::ActionsId, std::collections::BTreeSet<u32>>,
}

/// A path in `files=` that the source gives in full or, before its first `${…}`, in part.
#[derive(Clone, Debug)]
pub struct DragPath {
    /// The path, or its literal start.
    pub text: String,
    /// Whether `text` is the full path.
    pub whole: bool,
    /// Where it is written.
    pub span: Span,
}

/// The `::backdrop` rows of a dialog.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Backdrop {
    /// The first of them.
    pub span: Span,
    /// The colour as written.
    pub color: Option<(Span, String)>,
    /// Where the block asks for a blur.
    pub blur: Option<Span>,
    /// The dialog is always an alert.
    pub alert: bool,
    /// The dialog can also open as a popover.
    pub popover: bool,
    /// UIKit can place a painted panel over the document.
    pub painted_panel: bool,
}

// UIKit selects a panel if either scheme has visible paint. A computed
// colour can select a panel even when its value is unknown at check time.
fn panel_background(value: &Expr) -> bool {
    crate::shorthands::literals(value).is_none_or(|choices| {
        choices.into_iter().any(|(text, _)| {
            exact_kernel_style::StyleValue::Text(text.into())
                .color_value(StyleId::BackgroundColor)
                .is_ok_and(|c| c.resolve(false).a() != 0 || c.resolve(true).a() != 0)
        })
    })
}

impl Backdrop {
    pub(crate) fn of(attrs: &[contract_syntax::Attr]) -> Option<Self> {
        use contract_syntax::Expr;
        // A later row replaces an earlier one, as in the plan.
        let last = |name: &str| attrs.iter().rfind(|a| a.name == name);
        let color = last("::backdrop background-color").and_then(|a| match &a.value {
            Expr::Str(text, _) => Some((a.span, text.clone())),
            _ => None,
        });
        let blur = last("::backdrop backdrop-filter").map(|a| a.span);
        let spans = color.iter().map(|(span, _)| *span).chain(blur);
        Some(Self {
            span: spans.min()?,
            color,
            blur,
            alert: last("role")
                .is_some_and(|a| matches!(&a.value, Expr::Str(role, _) if role == "alertdialog")),
            popover: last("popover").is_some(),
            painted_panel: last("background-color").is_some_and(|a| panel_background(&a.value))
                && last("navigationDetent").is_none()
                && last("navigationGrabber")
                    .is_none_or(|a| matches!(&a.value, Expr::Str(s, _) if s == "auto")),
        })
    }
}

/// Where every row the map describes came from, in plan order.
#[derive(Default, Debug, Clone)]
pub struct Sites {
    /// The compiler's checked design for source links, shared by copies of the map.
    pub design: Option<std::sync::Arc<SiteDesign>>,
    pub(crate) capture_omissions: bool,
    pub(crate) capture_uses: bool,
    /// Checked argument types keyed by the plan's surface row index.
    pub surface_signatures: Option<std::collections::BTreeMap<u32, Vec<crate::SurfaceType>>>,
    /// Whether a surface call whose argument types are unknown is refused.
    pub(crate) needs_signatures: bool,
    /// Declaration choices, compiled separately from the release plan.
    pub selections: Vec<crate::Selection>,
    /// The development evaluator's plan, absent when no choice needs it.
    pub selection_program: Option<exact_plan::Plan>,
    /// Target checks need the original plan and locations when a literal
    /// argument excludes an arm from the published plan.
    pub unpruned: Option<Box<(exact_plan::Plan, Sites)>>,
    pub(crate) pending: Vec<crate::selection::Pending>,
    #[cfg(test)]
    pub(crate) authored_attribute_entries: usize,
    /// Authored attribute arms, independent from declaration choices.
    pub attribute_arms: Vec<crate::AttributeArms>,
    /// Arm evaluator code appended to the declaration evaluator or the release plan.
    pub arm_program: Vec<u8>,
    /// Last authored tokens keyed by diagnostic declaration spans.
    pub extents: std::collections::BTreeMap<Span, Span>,
    /// The expanded app followed by each shared body, whose root has no caller.
    pub instances: Vec<Instance>,
    /// Call sites in plan ID order, including calls in slot fills.
    pub component_uses: Vec<(Span, exact_plan::ComponentUsesId)>,
    /// Radio rows whose development presenter must report a fallback.
    pub required_segments: Vec<(u32, Span)>,
    /// The declaring instance of each plan region.
    pub regions: Vec<u32>,
    /// Each plan region's `if`, `for` or `match` declaration: its first token and its last.
    pub region_spans: Vec<(Span, Span)>,
    region_tags: std::collections::BTreeMap<u32, u32>,
    /// One per plan node, in the `nodes` table's order.
    pub nodes: Vec<NodeSite>,
    /// Ordinary views that request scrolling on every branch, in plan order.
    pub scroll_boxes: Vec<exact_plan::NodesId>,
    /// The plan's slots: the declaring `state` or `mutation`.
    pub slots: Vec<Declared>,
    /// The plan's settled derives and executable instance expressions.
    pub derives: Vec<Declared>,
    /// The plan's resources, including a placeholder's owner declaration.
    pub resources: Vec<Declared>,
    /// The plan's actions, a child's lifted `name#N` included.
    pub actions: Vec<Declared>,
    /// Only root tasks have spans here. Component timers follow them in the plan.
    pub(crate) timers: Vec<Span>,
    pub(crate) sequences: Vec<Span>,
    /// Authored property and event tokens used by host diagnostics.
    pub binding_spans: Option<BindingSpans>,
    /// Names of root tool declarations, in plan order, for host admission.
    pub tool_names: Box<[Span]>,
    /// Drop handlers on fully mounted tile grids.
    pub grid_reorder: std::collections::BTreeSet<Span>,
    /// Reads of host-dependent fields, keyed by qualified name.
    pub event_fields: EventFields,
    /// For the web, which writes a repeated function once.
    pub expansions: Expansions,
    pub(crate) current_action: Option<exact_plan::ActionsId>,
    pub(crate) event_stores: BTreeMap<&'static str, BTreeSet<exact_plan::ActionsId>>,
    saved_fields: BTreeSet<&'static str>,
    /// Suppression checkboxes, once per declaration.
    pub alert_checkboxes: std::collections::BTreeSet<Span>,
    /// First button receiving an ordered snapshot of row keys.
    pub list_action: Option<Span>,
    /// First keyed list selection binding.
    pub list_selection: Option<Span>,
    /// First dialog bound to an item.
    pub dialog_bind: Option<Span>,
    /// First query of a split decision.
    pub split_read: Option<Span>,
    /// First task or request that asks whether its page is on screen.
    pub visit_visible: Option<Span>,
    /// First use of a component on a page that owns a task.
    pub page_task: Option<Span>,
    /// First use of the choice to hide a split's pane, and its spelling.
    pub pane_choice: Option<(String, Span)>,
    /// First width or bound on an inspector column.
    pub inspector_width: Option<Span>,
    /// First preferred width requested by a form sheet.
    pub form_width: Option<Span>,
    /// First explicit placement on a sheet route.
    pub sheet_placement: Option<Span>,
    /// First call that copies a mounted picture.
    pub copy_image: Option<Span>,
    /// The literal canvas argument of each motion request, independent of its mutation key.
    pub motion_canvases: std::collections::BTreeMap<(exact_plan::ActionsId, usize), String>,
    /// Calls that can share app files. A computed list has no literal entries.
    pub share_files:
        std::collections::BTreeMap<(exact_plan::ActionsId, usize), Vec<(Span, String)>>,
    /// The first `"#id"` in the `files=` of each share, keyed the same way.
    pub share_pictures: std::collections::BTreeMap<(exact_plan::ActionsId, usize), Span>,
    /// The `preview=` of each share, keyed the same way.
    pub share_previews: std::collections::BTreeMap<(exact_plan::ActionsId, usize), Span>,
    /// The path of each showFile call, with its value when literal.
    pub shown_files:
        std::collections::BTreeMap<(exact_plan::ActionsId, usize), (Span, Option<String>)>,
    /// A grip that offers both copy and move.
    pub reorder_copy: Option<Span>,
    /// Each file list and the optional public field offered with it.
    pub drag_files: Vec<(Span, Option<&'static str>)>,
    /// What the source says about the paths in them.
    pub drag_paths: Vec<DragPath>,
    /// The rows that a press gives a named child, for the hosts that leave them out.
    pub pressed_children: Vec<(Span, String)>,
    /// First node with inline atoms, for host admission.
    pub atoms: Option<Span>,
    /// First node whose atoms no native host draws: those without `atomFaces`.
    pub undrawn_atoms: Option<Span>,
    /// First field whose decorations change its font, with the name of one and its property.
    pub decoration_font: Option<(Span, String, &'static str)>,
    /// The `::backdrop` of each dialog that has one, for host admission.
    pub backdrops: std::collections::BTreeSet<Backdrop>,
    /// First route that says how it enters or leaves, for host admission.
    pub page_motion: Option<Span>,
    /// First drop that needs a host with section-local row positions.
    pub section_reorder: Option<Span>,
    /// First keyboard dismissal request on a multiline editor.
    pub textarea_dismissal: Option<Span>,
    /// First element suggested to a window's screen reader.
    pub default_focus: Option<Span>,
    /// First text that says how a screen reader reads its words.
    pub speak_as: Option<Span>,
    /// First element whose details a screen reader offers on demand.
    pub access_details: Option<Span>,
    /// First `list` on a range, whose suggestions a host marks along the track.
    pub slider_marks: Option<Span>,
    /// First `list` on a text field.
    pub field_suggestions: Option<Span>,
    /// First date picker with a list.
    pub date_suggestions: Option<Span>,
    /// First date picker with multiple selection.
    pub multiple_dates: Option<Span>,
    /// First file input that takes a folder.
    pub folder_input: Option<Span>,
    /// First file input whose `accept` the app computes.
    pub computed_accept: Option<Span>,
    /// First named group that always opens a menu.
    pub compact_group: Option<Span>,
    /// First editable navigation title.
    pub title_editor: Option<Span>,
    /// First command in the navigation title's menu.
    pub title_menu: Option<Span>,
    /// First header with a user arrangement.
    pub bar_customization: Option<Span>,
    /// First button reserved for a navigation item’s trailing edge or overflow.
    pub bar_placement: Option<Span>,
    /// First priority on a button in the iOS bottom toolbar.
    pub bottom_priority: Option<Span>,
    /// First bar button with a visibility preference.
    pub visibility_priority: Option<Span>,
    /// First bar button with an axis preference.
    pub bar_axis: Option<Span>,
    /// First routed editor with a departure condition.
    pub confirm_leave: Option<Span>,
    /// First route or navigation root that chooses how Back looks.
    pub back_display: Option<Span>,
    /// First search tab that stands apart.
    pub tab_placement: Option<Span>,
    /// First element that defers a system gesture.
    pub gesture_edges: Option<Span>,
    /// First request for Android navigation button contrast.
    pub navigation_icons: Option<Span>,
    /// First date picker that limits selection to listed days.
    pub list_only: Option<Span>,
    /// First `list` on a time, date and time or colour picker.
    pub picker_suggestions: Option<Span>,
    /// First element that says where VoiceOver's touch starts.
    pub activation_point: Option<Span>,
    /// First element naming drag destinations for VoiceOver.
    pub drop_points: Option<Span>,
    /// First element naming drag sources for VoiceOver.
    pub drag_points: Option<Span>,
    /// First button designated for Magic Tap.
    pub magic_tap: Option<Span>,
    /// First button designated for accessibility Escape.
    pub escape_action: Option<Span>,
    /// First button that turns a page for continuous reading.
    pub page_next: Option<Span>,
    /// First list offering a VoiceOver rotor.
    pub list_rotors: Option<Span>,
    /// First button that shares its glass with others.
    pub glass_unions: Option<Span>,
    /// First button with other spoken names.
    pub input_labels: Option<Span>,
    /// First button with a spoken value.
    pub button_value: Option<Span>,
    /// First colour input that edits opacity.
    pub color_alpha: Option<Span>,
    /// First slider whose fill starts at a neutral value.
    pub neutral_value: Option<Span>,
    /// First select that shows a wheel.
    pub select_wheel: Option<Span>,
    /// First range that can hide its thumb.
    pub slider_thumbless: Option<Span>,
    /// First slider with a limit on selectable values.
    pub slider_limits: Option<Span>,
    /// First range drawn as a stepper.
    pub stepper: Option<Span>,
    /// Authored uses of each inline SVG filter element, before component reuse.
    pub svg_filters: std::collections::BTreeMap<&'static str, std::collections::BTreeSet<Span>>,
    /// First explicit default button in a header or alert.
    pub return_default: Option<Span>,
    /// First header button with a system role.
    pub button_role: Option<Span>,
    /// First native button that shows a spinner.
    pub button_spinner: Option<Span>,
    /// First alert with an explicit Quit policy.
    pub alert_quit: Option<Span>,
    /// First alert with a severity.
    pub severity: Option<Span>,
    /// First picture in an alert.
    pub alert_icon: Option<Span>,
    /// First button with a window activation policy.
    pub accepts_first_click: Option<Span>,
    /// First box that moves the window.
    pub app_region: Option<Span>,
    /// Native buttons outside a menu that can stack two texts, for host admission.
    pub button_subtitles: std::collections::BTreeSet<Span>,
    /// First keyframe with independent horizontal and vertical scale.
    pub scale_pair: Option<Span>,
    /// First `transform` list on a box that no row expresses,
    /// and its first function that has no row, for host admission.
    pub transform: Option<(Span, Option<String>)>,
    /// The first list in keyframes, for a diagnostic at the animated function.
    pub animated_transform: Option<(Span, Option<String>)>,
    /// First request for the distances of SwiftUI, for host admission.
    pub system_spacing: Option<Span>,
    /// First Markdown field with a block handle.
    pub block_handles: Option<Span>,
    /// First layout pan that starts only near one side of its box.
    pub pan_start: Option<Span>,
    /// First layout pan that a condition turns on and off.
    pub pan_switch: Option<Span>,
    /// Explicit iframe sizing declarations, including the default `auto`.
    pub frame_sizing: std::collections::BTreeSet<Span>,
    /// First tooltip invoker for host admission.
    pub interest: Option<Span>,
    /// First `aria-actions`, for host admission.
    pub access_actions: Option<Span>,
    /// First `lang`, for host admission.
    pub text_language: Option<Span>,
    /// First bottom bar that reserves room on a named scroller.
    pub bottom_bar: Option<Span>,
    /// First `-exact-scroller-style`, for host admission.
    pub scroller_style: Option<Span>,
    /// First `-exact-scroll-clip-margin`, for host admission.
    pub scroll_clip_margin: Option<Span>,
    /// First `-exact-max-zoom`, for host admission.
    pub max_zoom: Option<Span>,
    /// First request to save or restore a scroll zoom, for host admission.
    pub zoom_state: Option<Span>,
    /// First `placeholder` or `fadeDuration` of an `image`, for host admission.
    pub image_fade: Option<Span>,
    /// Authored translation calls that contribute keys to the locale tables.
    pub translations: Option<std::collections::BTreeSet<Span>>,
    /// Authored commands and sends keyed by action and instruction offset.
    pub commands: Option<std::collections::BTreeMap<(exact_plan::ActionsId, usize), Span>>,
    /// The instance whose action wrote each `showModal` and `close`, keyed as `commands`. Another
    /// component's action can contain the call.
    pub dialog_commands: std::collections::BTreeMap<(exact_plan::ActionsId, usize), u32>,
    /// The instance of the called action whose body is lowered.
    pub(crate) callee: Option<u32>,
    /// Authored writes keyed by action index (high 32 bits) and instruction offset.
    pub writes: Vec<(u64, Span)>,
}

/// Layout facts kept only in the development map. The live route selects its bar.
#[derive(Clone, Copy, Debug)]
pub enum Presentation {
    /// Two direct labels or the first departure from that layout.
    Grouped(Result<&'static str, (Span, &'static str)>, &'static str),
    /// The mounted route decides whether this header projects.
    Header,
    /// A `listStyle` with a word after the style.
    List(&'static str),
}

/// One plan node's declaration.
#[derive(Debug, Clone)]
pub struct NodeSite {
    /// The element in its component's view.
    pub span: Span,
    /// The last authored token of the whole declaration.
    pub end: Span,
    /// The instantiation it was expanded in (`Sites::instances`).
    pub instance: u32,
    /// The shared definition a node belongs to, when it was compiled once.
    pub component_def: Option<exact_plan::ComponentDefsId>,
    /// The plan node it is placed under (its parent in the plan's tree), none for a root: the walk a page makes
    /// up from a selection, a slot's host on it (stage 15 D3).
    pub parent: Option<u32>,
    /// Enclosing compiled-once `slot` host instances (`Sites::instances` indices, outermost first)
    /// when this node was lowered inside a `component_use_frames.slot_arm` (`LLP 1243.002` D4).
    pub slot_hosts: Vec<u32>,
    /// Every style row the node binds, with where the binding came from —
    /// the winner when two bindings named one row.
    pub rows: Vec<(StyleId, Origin)>,
    /// Compatible author bindings removed before plan construction.
    pub omitted: Vec<(StyleId, Span, String)>,
    /// Each host-known state's look rows (`hover`, `focus-visible`), each an
    /// [`Origin::State`] at its part's row (LLP 1122).
    pub looks: Vec<(&'static str, Vec<(StyleId, Origin)>)>,
    /// The button's compile-time appearance decision, absent on other tags.
    pub button: Option<ButtonSite>,
    /// Grouped row or header to explain at inspection time.
    pub presentation: Option<Presentation>,
    /// The part its element is named as (LLP 1139 D2, D5): what the
    /// selection report's `library` joins, since `part=` reaches no host.
    pub part: Option<String>,
    /// The declaring identity of the exported library component whose own
    /// view the element is of (LLP 1139 D0, D5); a slot fill's nodes are
    /// their caller's.
    pub library: Option<String>,
}

/// Development-only button admission and migration facts (LLP 1104 D2, D9).
#[derive(Debug, Clone)]
pub struct ButtonSite {
    /// Whether lowering chose the platform's control.
    pub native: bool,
    /// The first reason a default button became bare; explicit `none` has none.
    pub bare_reason: Option<String>,
    /// A default native button with authored rows beyond layout needs `none`
    /// to preserve its previous appearance during D9's source migration.
    pub migrate: bool,
}

/// A named declaration's site.
#[derive(Debug, Clone)]
pub struct Declared {
    /// The plan's name for it.
    pub name: String,
    /// Where it is declared.
    pub span: Span,
    /// The instantiation whose component declared it.
    pub instance: u32,
    /// Device facts hoisted once for a component, independent of its uses.
    pub component: Option<String>,
}

/// The attribute an author wrote that a row came from (LLP 1122 D6): its
/// span, and its name as written (a shorthand's for an expansion).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    /// The attribute's span.
    pub span: Span,
    /// Its name as written.
    pub name: String,
}

/// Where a bound row came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// The node's own attribute; none where the compiler derived the row.
    Own(Option<Written>),
    /// A `class=Name` style's row, and the style's attribute.
    Class(String, Option<Written>),
    /// The tag's fixed row (`row` sets `flex_direction`).
    Tag,
    /// A state part's row: `:active`'s lowered onto the node as its press
    /// paint (LLP 1121 D8), or a `:hover` or `:focus-visible` look's row;
    /// the node's or its class's, and where it is written.
    State {
        /// The node's or its class's.
        of: Box<Origin>,
        /// The state, as written after its colon.
        state: &'static str,
        /// The state part's row.
        span: Span,
    },
    /// A row a `:disabled` or `:checked` part folds into one value over its base (LLP
    /// 1122): the base's attribute where an author wrote it, none for one the node takes
    /// unwritten, and each part folded over it (each an [`Origin::State`]).
    Folded {
        /// The base's origin and attribute; none where no author wrote it.
        base: Option<Box<Origin>>,
        /// Each part folded over it.
        parts: Vec<Origin>,
    },
}

impl Origin {
    /// The map's spelling: `own`, `class:<Name>`, `tag` (a state part's row,
    /// its node's or class's).
    pub fn label(&self) -> String {
        match self {
            Origin::Own(_) => "own".into(),
            Origin::Class(name, _) => format!("class:{name}"),
            Origin::Tag => "tag".into(),
            Origin::State { of, .. } => of.label(),
            Origin::Folded { base, .. } => {
                base.as_ref().map_or_else(|| "own".into(), |b| b.label())
            }
        }
    }

    /// The attribute the author wrote for it, where there is one: an own
    /// row's or its class's (LLP 1122 D6). A state part's row says its own
    /// place (`State::span`).
    pub fn written(&self) -> Option<&Written> {
        match self {
            Origin::Own(w) | Origin::Class(_, w) => w.as_ref(),
            Origin::Tag | Origin::State { .. } => None,
            Origin::Folded { base, .. } => base.as_ref().and_then(|b| b.written()),
        }
    }
}

/// A state write, a comparison or a source can carry the event inside another value.
pub(crate) fn carries(event: &str, ty: &Ty, shapes: &Shapes) -> bool {
    fn visit<'a>(
        event: &str,
        ty: &'a Ty,
        shapes: &'a Shapes,
        seen: &mut BTreeSet<&'a str>,
    ) -> bool {
        match ty {
            Ty::List(t) | Ty::BoundedList(t, _) | Ty::Option(t) => visit(event, t, shapes, seen),
            Ty::Record(name) if name == event => true,
            Ty::Record(name) if seen.insert(name) => shapes
                .map
                .get(name)
                .is_some_and(|fields| fields.iter().any(|(_, t)| visit(event, t, shapes, seen))),
            Ty::TaggedEnum(name) if seen.insert(name) => shapes.tagged_enums[name]
                .iter()
                .any(|(_, fields)| fields.iter().any(|(_, t)| visit(event, t, shapes, seen))),
            _ => false,
        }
    }
    visit(event, ty, shapes, &mut BTreeSet::new())
}

/// Compact the plan's strings. The bytes of a body name its strings by id, so the functions
/// expanded in it move to the new bytes.
pub(crate) fn compact_strings(plan: &mut exact_plan::Plan, sites: Option<&mut Sites>) {
    let mut none = Expansions::new();
    let expansions = sites.map_or(&mut none, |sites| &mut sites.expansions);
    let mut held = Vec::new();
    if !expansions.is_empty() {
        plan.each_code(&mut |code| {
            if let Some(functions) = expansions.remove(plan.code(code)) {
                held.push((code, functions));
            }
        });
    }
    plan.compact_strings();
    for (code, functions) in held {
        expansions.insert(plan.code(code).to_vec(), functions);
    }
}

#[test]
fn compact_strings_keeps_the_functions_expanded_in_a_body() {
    use exact_plan::{asm, builder::PlanBuilder, TypeKind};
    let mut b = PlanBuilder::new(1, 0);
    let ty = b.primitive(TypeKind::String);
    b.str("dead");
    let mut body = asm::Asm::new();
    body.str(b.str("live"));
    let function = asm::Expansion {
        start: 0,
        end: body.position(),
        locals: 0,
        params: Vec::new(),
        result: TypeKind::String,
    };
    body.expansions.push(function.clone());
    let init = b.code(body);
    b.slot("title", ty, init);
    let mut sites = Sites {
        expansions: std::mem::take(&mut b.expansions),
        ..Sites::default()
    };
    let mut plan = b.finish().unwrap();
    let before = plan.code(init).to_vec();
    compact_strings(&mut plan, Some(&mut sites));
    assert_ne!(plan.code(init), before);
    let expected = Expansions::from([(plan.code(init).to_vec(), vec![function])]);
    assert_eq!(sites.expansions, expected);
}

impl Sites {
    pub(crate) fn compare_events(&mut self, a: &Ty, b: &Ty, shapes: &Shapes, span: Span) {
        // Comparing an option with none never inspects its payload.
        if carries("FocusEvent", a, shapes) && carries("FocusEvent", b, shapes) {
            self.read_event_field("FocusEvent", "within", span, None);
        }
    }

    pub(crate) fn read_event_field(
        &mut self,
        shape: &str,
        field: &str,
        span: Span,
        source: Option<(&Expr, &Scope)>,
    ) {
        let name = match (shape, field) {
            ("MouseEvent", "offsetX") => "MouseEvent.offsetX",
            ("MouseEvent", "offsetY") => "MouseEvent.offsetY",
            ("MouseEvent", "detail") => "MouseEvent.detail",
            ("FocusEvent", "within") => "FocusEvent.within",
            _ => match contract_types::optional_field(shape, field) {
                Some(i) => contract_types::OPTIONAL_EVENT_FIELDS[i],
                None => return,
            },
        };
        if matches!(shape, "FocusEvent" | "PointerEvent")
            && !matches!(source, Some((Expr::Ident(name, _), scope))
                if matches!(scope.lookup(name), Some((Ref::Param(_), _))))
        {
            self.saved_fields.insert(name);
        }
        let read = self.event_fields.entry(name).or_insert_with(|| EventField {
            first: span,
            actions: Default::default(),
            forwarded: Default::default(),
        });
        if let Some(action) = self.current_action {
            read.actions.insert(action);
        }
    }

    pub(crate) fn connect_saved_events(&mut self, plan: &exact_plan::Plan) {
        for (&name, read) in &mut self.event_fields {
            let (record, _) = name.split_once('.').expect("qualified event field");
            let Some(stores) = self.event_stores.get(record) else {
                continue;
            };
            // A parameter can also receive a saved event through an authored
            // argument or a component callback. A direct listener alone cannot.
            if self.saved_fields.contains(name)
                || plan.handlers.iter().any(|h| {
                    read.actions.contains(&h.action)
                        && plan
                            .action(h.action)
                            .params
                            .iter()
                            .take(h.args.len as usize)
                            .any(|p| plan.str(plan.type_(plan.param(p).ty).name) == record)
                })
                || plan
                    .component_use_actions
                    .iter()
                    .any(|a| read.actions.contains(&a.target))
            {
                read.actions.extend(stores);
            }
        }
    }

    pub(crate) fn record_filter(&mut self, tag: &crate::tags::Tag, span: Span) {
        use exact_kernel_style::{NodeType, PropId};
        let name = match (tag.node_type, tag.fixed_props) {
            (NodeType::SvgFilter, _) => "filter",
            (NodeType::SvgFe, [(PropId::Fe, name)]) => *name,
            _ => return,
        };
        self.svg_filters.entry(name).or_default().insert(span);
    }

    pub(crate) fn record_bindings(
        &mut self,
        node: exact_plan::NodesId,
        plan: &exact_plan::Plan,
        attrs: &[contract_syntax::Attr],
        bindings: &[BindingsRow],
        origins: &[Origin],
    ) {
        let Some(spans) = &mut self.binding_spans else {
            return;
        };
        for (binding, origin) in bindings.iter().zip(origins) {
            if binding.kind == BindingKind::Prop
                && (spans.literal_props
                    // Web checks the radius against its material even for a literal.
                    || binding.id == exact_kernel_style::PropId::ProgressiveBlurRadius as u16
                    || !exact_plan::bytecode::is_literal(plan, plan.code(binding.expr)))
            {
                if let Some(written) = origin.written() {
                    spans.props.insert((node.0, binding.id), written.span);
                }
            }
        }
        if !plan.node(node).handlers.is_empty() {
            for attr in attrs.iter().filter(|attr| attr.written) {
                if let Some(event) = exact_plan::EventKind::from_name(&attr.name) {
                    spans.events.insert((node.0, event as u32), attr.span);
                }
            }
        }
    }

    /// Append the body's local instance tree once. A shared declaration has no single outer call.
    pub(crate) fn shared_body(&mut self, body: &Component, instances: Option<&[Instance]>) -> u32 {
        let base = self.instances.len() as u32;
        if let Some(instances) = instances {
            self.instances
                .extend(instances.iter().cloned().map(|mut instance| {
                    instance.parent = instance.parent.map(|parent| base + parent);
                    instance
                }));
        } else {
            self.instances.push(Instance {
                component: body.name.clone(),
                number: 0,
                parent: None,
                call: body.span,
                span: None,
            });
            let capture = self.capture_uses;
            self.instances
                .extend(Node::walk(&body.view).filter_map(|node| {
                    let Node::Use { name, span, .. } = node else {
                        return None;
                    };
                    Some(Instance {
                        component: name.clone(),
                        number: 0,
                        parent: Some(base),
                        call: *span,
                        span: capture.then_some(*span),
                    })
                }));
        }
        base
    }

    /// Whether this compile captures development caller locations.
    pub fn captures_callers(&self) -> bool {
        self.capture_uses
    }

    pub(crate) fn region(&mut self, tag: u32, span: Span, active: Option<u32>) {
        self.regions.push(
            active
                .or_else(|| self.region_tags.get(&tag).copied())
                .unwrap_or(0),
        );
        let end = self.extents.get(&span).copied().unwrap_or(span);
        self.region_spans.push((span, end));
    }

    /// Every plan region has its declaring instance and span, in plan order.
    /// A region lowered without its site shifts every later region's owner
    /// onto the wrong declaration, so the map is refused instead.
    pub(crate) fn check_regions(&self, regions: usize, at: Span) -> Result<(), crate::LowerError> {
        if self.regions.len() == regions && self.region_spans.len() == regions {
            return Ok(());
        }
        Err(crate::LowerError {
            id: "lower-region-sites",
            message: format!(
                "the plan has {regions} regions but lowering recorded {} region owners and {} \
                 region spans; record `Sites::region` beside each region the lowering creates",
                self.regions.len(),
                self.region_spans.len()
            ),
            span: at,
        })
    }

    /// The declarations' sites from the expansion; nodes are pushed as the
    /// lowering emits them.
    pub(crate) fn declared(
        file: &contract_syntax::File,
        ex: &Expanded,
        page_task: Option<Span>,
        capture: CaptureSites,
    ) -> Sites {
        let root = &ex.root;
        let declared = |name: &str, span: Span, instance: u32| Declared {
            name: name.to_string(),
            span,
            instance,
            component: None,
        };
        let resource = |name: &str, r: &contract_syntax::ResourceDecl| {
            let mut site = declared(name, r.span, 0);
            site.component = r
                .name
                .rsplit_once('@')
                .map(|(_, component)| component.to_string());
            site
        };
        let for_host = matches!(
            capture,
            CaptureSites::Admission | CaptureSites::Publication { .. }
        );
        Sites {
            capture_omissions: matches!(
                capture,
                CaptureSites::WithOmissions
                    | CaptureSites::Admission
                    | CaptureSites::Selection
                    | CaptureSites::Publication { omissions: true }
            ),
            capture_uses: capture != CaptureSites::Verification,
            surface_signatures: (for_host || capture == CaptureSites::WithOmissions)
                .then(Default::default),
            needs_signatures: matches!(capture, CaptureSites::Publication { .. }),
            binding_spans: for_host.then(|| BindingSpans {
                literal_props: capture == CaptureSites::Admission,
                ..Default::default()
            }),
            tool_names: if capture == CaptureSites::Admission {
                root.tools
                    .iter()
                    .map(|tool| file.names.name(tool.span))
                    .collect()
            } else {
                Box::default()
            },
            translations: (capture == CaptureSites::Admission).then(Default::default),
            commands: matches!(
                capture,
                CaptureSites::WithOmissions
                    | CaptureSites::Admission
                    | CaptureSites::Publication { .. }
            )
            .then(Default::default),
            extents: file.names.extents.clone(),
            instances: ex.instances.clone(),
            region_tags: ex.region_instances.clone(),
            visit_visible: ex.visit_visible,
            page_task,
            timers: root.tasks.iter().map(|task| task.span).collect(),
            sequences: root
                .sequences
                .iter()
                .map(|sequence| sequence.span)
                .collect(),
            slots: root
                .states
                .iter()
                .zip(&ex.state_instances)
                .map(|(s, i)| declared(&s.name, s.span, *i))
                .chain(root.mutations.iter().flat_map(|m| {
                    let count = if ex.instance_mutations.contains(&m.name) {
                        3
                    } else {
                        1
                    };
                    std::iter::repeat_n(declared(&m.name, m.span, 0), count)
                }))
                .collect(),
            derives: root
                .derives
                .iter()
                .map(|d| declared(&d.name, d.span, 0))
                .collect(),
            resources: root
                .resources
                .iter()
                .map(|r| resource(&r.name, r))
                .chain(root.resources.iter().filter_map(|r| {
                    r.placeholder
                        .as_ref()
                        .filter(|p| p.source != contract_types::placeholder::EMPTY)
                        .map(|_| resource(&format!("{}#else", r.name), r))
                }))
                .collect(),
            actions: root
                .actions
                .iter()
                .zip(&ex.action_instances)
                .map(|(a, i)| declared(&a.name, a.span, *i))
                .collect(),
            ..Self::default()
        }
    }
}

/// A node's site: its element, every style row it binds, by origin, and
/// its looks' rows.
pub(crate) fn node_site(
    span: Span,
    instance: u32,
    parent: Option<u32>,
    button: Option<ButtonSite>,
    bindings: &[BindingsRow],
    origins: &[Origin],
    looks: Vec<(&'static str, Vec<(StyleId, Origin)>)>,
) -> NodeSite {
    NodeSite {
        span,
        end: span,
        instance,
        component_def: None,
        parent,
        slot_hosts: Vec::new(),
        rows: style_rows(bindings, origins),
        omitted: Vec::new(),
        looks,
        button,
        presentation: None,
        part: None,
        library: None,
    }
}

/// The style rows of `bindings`, each with its origin.
pub(crate) fn style_rows(bindings: &[BindingsRow], origins: &[Origin]) -> Vec<(StyleId, Origin)> {
    bindings
        .iter()
        .zip(origins)
        .filter(|(b, _)| b.kind == BindingKind::Style)
        .filter_map(|(b, o)| StyleId::from_bit(b.id as u32).map(|row| (row, o.clone())))
        .collect()
}

#[cfg(test)]
#[path = "sites/region_tests.rs"]
mod region_tests;

/// The app and package design that produced this plan's theme.
#[derive(Debug)]
pub struct SiteDesign {
    /// Values and references from the fold that supplied the plan.
    pub folded: exact_forma::Folding,
    pub(crate) app: Option<u32>,
    pub(crate) packages: Vec<u32>,
}

impl SiteDesign {
    /// Translate a merged declaration line back to its design file.
    pub fn location(&self, line: u32) -> Result<(usize, u32), String> {
        if let Some(span) = crate::theme::packages::span(&self.packages, line, 1) {
            return Ok((span.source_id as usize, span.line));
        }
        let source = self.app.ok_or("missing design source")?;
        Ok((source as usize, line))
    }

    /// Inline entries, component defaults and synthetic expressions have no design line.
    pub fn authored(&self, line: u32) -> bool {
        line < crate::params::LINE && (self.app.is_some() || crate::package_line(line).is_some())
    }
}
