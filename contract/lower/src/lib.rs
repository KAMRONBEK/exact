//! Lowering: the typed, analyzed AST → a plan.
//!
//! @ref LLP 1004 D2 (tables and bytecode, byte-identically, in the kernel's
//! vocabulary) / D4 (a `resource` names a source and its arguments) / D6
//! (the corpus compares canonical bytes)
//!
//! Input: the type-checked expansion, where every component use is replaced by the used
//! component's view with its props substituted by the use's argument
//! expressions and its bound names renamed apart, so the plan has one
//! component and no prop table — a child component is a view over its props
//! (LLP 1004 D3 as scoped by analysis). **Tables**: shapes, slots, derives,
//! resources, actions, timers, then the view as nodes, regions, arms,
//! bindings, and handlers through the tag/attribute table ([`tags`]).
//! **Code**: every expression through one assembler ([`expr`]).
//!
//! Row order is source order everywhere, so two compilations of one source
//! are byte-identical.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod a11y_merge;
mod access_actions;
mod action_bodies;
mod alert_parts;
pub mod anatomy;
mod asserts;
pub use asserts::{compile_assert_plan, compile_route_pages_plan, AssertItem, RoutePagesItem};
mod atoms;
mod attrs;
mod bar_words;
mod binding_rows;
pub(crate) use binding_rows::{prop_row, style_row, IMPLIED};
mod box_transform;
mod bundled;
mod labelled_by;
pub use bundled::{image_svg_paths, may_select_svg, visit_svg_images, SvgImages};
mod button_spinner;
mod buttons;
mod cells;
mod child_looks;
mod chrome;
mod class;
mod collection;
mod components;
mod components_admit;
mod components_admit_sites;
mod components_census;
mod components_costs;
pub use components_admit::preview_types;
pub use components_census::{ComponentCensus, FramingCensus, FramingStage};
pub use components_costs::CostOutput;
mod components_drawings;
mod components_empty;
mod components_frames;
mod components_frames_exprs;
mod components_inputs;
mod components_signatures;
pub use components_signatures::action_annotations;
mod components_slots;
mod components_styles;
mod components_svg_tint;
pub use collection::{check_collection_port, strip_reorder_refusal};
mod color_profile;
mod contain;
mod containment;
mod control_roles;
pub mod controls;
pub mod cx;
pub use cx::{LowerCapture, LowerOptions, LowerReads, StopMode, HOSTLESS_KEYBOARD, LINT_VIEWPORT};
pub mod dataset;
mod decorations;
mod disabled_look;
mod drawn;
pub mod editor_grammar;
mod edits;
mod entry;
pub mod part_colors;
pub use entry::{
    lower, lower_admitted, lower_admitted_with_options, lower_all, lower_all_inline,
    lower_all_with_options, lower_at_tier, lower_inline, lower_with_collection_port,
    lower_with_collection_port_captured, lower_with_collection_port_finalizing_account,
    lower_with_collection_port_mapped, ComponentTier, LoweredPlan, Program,
};
mod error;
pub mod expr;
mod fetches;
mod kept_mutations;
pub use fetches::{header_secrets, send_using};
mod disclosure;
mod fields;
mod fieldset;
mod findings;
mod font_axes;
mod fonts;
use fonts::{DeclaredFont, FontUse};
pub mod formats;
mod frames;
pub use frames::app_file;
mod gesture_handlers;
mod grouped;
mod handlers;
mod headings;
mod icon_svg;
pub mod icons;
mod identity;
mod image_fade;
mod images;
mod intersect;
mod keyframes;
mod lint;
mod list_actions;
mod live_time;
mod match_view;
mod media;
mod media_rows;
mod menu_look;
mod menu_rows;
mod menus;
pub use menus::opposite as opposite_shortcut;
mod metrics;
mod module_sources;
pub mod motion;
mod native;
mod native_typed;
mod nodes;
mod options;
mod origin;
mod overflow;
mod pages;
pub mod params;
mod plurals;
pub use plurals::message_edits;
mod popover_surface;
mod region_nodes;
mod repeats;
#[cfg(test)]
mod repeats_tests;
mod resource_args;
mod roles;
pub use roles::applied as applied_role;
mod root_names;
mod route_parts;
mod routes;
mod row_look;
mod scale;
mod scroll_bounds;
mod scroll_zoom;
mod search;
mod selection;
mod shape_types;
mod sharing;
mod shorthands;
mod sites;
mod skipped_lists;
mod sounds;
mod spacing;
mod spelling;
mod state_looks;
mod states;
mod static_data;
mod stmts;
mod strings;
mod style_hosts;
pub mod style_names;
mod surface_signatures;
pub use surface_signatures::SurfaceType;
mod svg;
mod swipe_rows;
mod symbols;
mod system_spacing;
mod tables;
mod tagged_enums;
pub mod tags;
mod task_frames;
pub mod termination;
mod text_children;
mod theme;
mod timers;
pub use timers::timer_interval;
mod tips;
mod tools;
pub use tools::SKIPPED as TOOL_SKIPS;
mod transform_motion;
mod type_tokens;
mod values;
pub mod var_tokens;
pub mod warning_rank;
pub use shorthands::style_values;
mod visible_keys;
mod visit_status;
pub mod vocab;
mod warnings;
pub use class::rows as style_class_rows;
pub use dataset::{data_words, hatch_words};
pub(crate) use error::{err, err_one, next_local, operand};
pub use error::{LowerError, OPERAND_LIMIT};
pub use fields::Profile;
pub use identity::compiler_identity;
use lint::unknown_tag;
pub use lint::{lint, lint_unused, lint_unused_with_views, lint_with_views, shown};
pub use native::{is_module_tag, module_tags, names_tokens_outside_views};
pub use native_typed::{DeclaredView, EVENT_MARKER};
pub use selection::{AttributeArms, Selection};
pub use sites::{
    Backdrop, ButtonSite, CaptureSites, Declared, DragPath, EventFields, Expansions, NodeSite,
    Origin, Presentation, SiteDesign, Sites, Written,
};
pub use states::PRESS_OPACITY_TO;
pub use stmts::{local_effect, merge_updates, EFFECTS};
pub use swipe_rows::expand_row_deletes;
pub use theme::{design_refusals, lint_folding, native_palette, vocab as forma_vocab};

/// The base scale's names.
pub const BASE_SCALE: [&str; 9] = theme::packages::BASE;

/// A line of a design joined with its packages' (LLP 1121 D11): the
/// package design's index and its line in that file; none for the app's.
pub fn package_line(line: u32) -> Option<(usize, u32)> {
    theme::packages::band(line)
}

/// `design` (the app's, or none) with its packages' designs' tokens joined,
/// as the build folds them (LLP 1121 D11); what it refuses of them is the
/// build's to say.
pub fn with_package_designs(
    design: Option<exact_forma::Design>,
    packages: &[contract_syntax::DesignSource],
) -> Option<exact_forma::Design> {
    theme::packages::merge(design, packages).0
}

/// [`with_package_designs`], and what the build refuses of the packages'
/// designs before the fold (each at its line in its file).
pub fn join_package_designs(
    design: Option<exact_forma::Design>,
    packages: &[contract_syntax::DesignSource],
) -> (Option<exact_forma::Design>, Vec<LowerError>) {
    theme::packages::merge(design, packages)
}
/// What the build refuses of a folded joined design's package tokens: a
/// name, a pair or a dial that isn't theirs to name (LLP 1121 D11).
pub fn package_references(
    folding: &exact_forma::Folding,
    packages: &[contract_syntax::DesignSource],
    all: &[params::ParamToken],
    identities: &[String],
) -> Vec<LowerError> {
    theme::packages::references(folding, packages, all, identities)
}
pub use termination::{
    termination_bounds, Assumptions, Bound, Input, Inputs, Site, SiteBound, LIST_STEP_LIMIT,
};
/// Package `band`'s `line` as a joined design numbers it, and a message's
/// `line N` in a band as its file's line (LLP 1121 D11).
pub use theme::packages::{banded as package_band_line, unband as package_unband};
/// What a design is checked against (LLP 1121 D2): the schema's roles.
pub use theme::retained::DesignScan;
pub use theme::rows;
pub use warnings::described::undescribed;
pub use warnings::{unshown_app, visits::walks_visits, warnings, MAX_WARNINGS};

use contract_syntax::{Attr, Expr, File, FnDecl, Node, Owner, Span};
use contract_types::{Ref, Scope, Ty, Types};
use exact_kernel_style::{NodeType, StyleId};
use exact_plan::asm::Asm;
use exact_plan::builder::PlanBuilder;
use exact_plan::{
    ArmsId, BindingKind, BindingsRow, Code, EventKind, NodesId, Plan, StacksId, TypeKind, TypesId,
    Value,
};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub(crate) struct Lowerer<'a> {
    file: &'a File,
    authored_choices: Option<selection::Authored<'a>>,
    pub b: PlanBuilder,
    window_margin_themes: std::cell::OnceCell<Vec<exact_kernel_style::style::theme::Table>>,
    margin_values: &'a BTreeMap<Span, (Span, Box<str>)>,
    field_defaults: Option<&'a contract_syntax::FieldDefaults>,
    pub theme: Vec<theme::ThemeEntry>,
    inherited_dials: Vec<(String, exact_forma::Kind)>,
    /// What the action being lowered holds in the plan so far.
    held: contract_syntax::inline::calls::Cost,
    /// Whether a state can hold an event with fields that only some handlers fill.
    saves_events: std::cell::OnceCell<bool>,
    /// Boxed, since unoptimised code copies a lowerer on the stack.
    sites: Option<Box<Sites>>,
    origin: Option<&'a mut origin::OriginState>,
    text_styles: Option<(&'a mut warnings::TextStyles, &'a [Vec<usize>])>,
    pub types: &'a Types,
    sharing: sharing::Sharing<'a>,
    pub root: &'a contract_syntax::Component,
    /// Check keyed targets before repeated views become component calls.
    reveal_view: &'a [Node],
    pub(crate) visible_readers: Vec<visible_keys::Reader>,
    pub canvas_targets: std::collections::BTreeSet<String>,
    pub ty_ids: BTreeMap<String, TypesId>,
    pub slots: Vec<exact_plan::SlotsId>,
    pub derives: Vec<exact_plan::DerivesId>,
    /// Lazily materialized root constant derives `@data_<name>` (`LLP 1234` D4).
    pub(crate) static_data_derives: BTreeMap<String, exact_plan::DerivesId>,
    /// True only while lowering early root `state` initializers (`owner == None && !late`),
    /// where `data` bindings emit inline bytecode instead of `LoadDerive` (`LLP 1234` D4).
    pub(crate) in_early_root_slot_init: bool,
    pub resources: Vec<exact_plan::ResourcesId>,
    pub mutations: Vec<exact_plan::MutationsId>,
    /// Each mutation's `option<T>` slot, by mutation index.
    pub mutation_slots: Vec<exact_plan::SlotsId>,
    /// The root's states (`Ok`) and mutations (`Err`) by name ([`root_names`]).
    pub(crate) slot_names: std::collections::HashMap<&'a str, Result<usize, usize>>,
    pub(crate) action_names: std::collections::HashMap<&'a str, usize>,
    pub(crate) mutation_names: std::collections::HashMap<&'a str, usize>,
    pub(crate) source_params: BTreeMap<String, Vec<Ty>>,
    /// Each declared source whose request names a kept secret, with the first it names: a
    /// resource of one cannot say `keep` (LLP 1162.000 D2).
    pub(crate) source_secrets: BTreeMap<String, String>,
    /// Each declared `POST` that says `readonly`, so a resource of it can say `keep`.
    pub(crate) readonly_sources: BTreeSet<String>,
    pub actions: Vec<exact_plan::ActionsId>,
    /// The file's `style` declarations, by name (LLP 1017 P6).
    pub styles: BTreeMap<String, Vec<Attr>>,
    omitted_styles: BTreeMap<String, Vec<Attr>>,
    /// Literal decoration rows and the aliases visible to each source file.
    pub decorations: BTreeMap<String, serde_json::Value>,
    pub decoration_scopes: BTreeMap<u32, Vec<(String, String)>>,
    /// The `atom` declarations by name, and the aliases each source file sees
    /// (LLP 1045.000 D3).
    pub(crate) atoms: BTreeMap<String, atoms::Declared>,
    pub atom_scopes: BTreeMap<u32, Vec<(String, String)>>,
    /// The `keyframes` declarations, by name, with what each animates (LLP 1055 D5).
    pub keyframes: BTreeMap<String, Vec<exact_motion::Property>>,
    /// The `keyframes` that set `transform`, which is no [`exact_motion::Property`].
    pub transform_motion: transform_motion::TransformMotion,
    /// The file's `fn` declarations, by name, expanded inline at each call
    /// (LLP 1017 P5), each with its body's repeated calls bound once.
    pub fns: BTreeMap<&'a str, (&'a FnDecl, &'a Expr)>,
    /// The arm each region arm lowered to, by the inliner's tag and arm
    /// index, with the scope in force inside it: what a lifted child state
    /// owned by that arm is initialized in (LLP 1017 P4c).
    pub arm_scopes: BTreeMap<(u32, u8), (exact_plan::ArmsId, Scope)>,
    /// The arms that own a lifted state, resource or mutation (`grouped::declaration_arms`).
    declaration_arms: std::collections::HashSet<(u32, u8)>,
    /// Rows `var_tokens::carry` rewrote by this design's token names.
    carried_rows: &'a [Attr],
    /// Checked declarations and the stacks reached so far.
    font_stacks: BTreeMap<String, fonts::FontStack<'a>>,
    /// Declared families, for the literal weight/style synthesis diagnostic.
    declared_fonts: BTreeMap<String, DeclaredFont>,
    /// Each font file whose faces' weights `declare_fonts` read from it, as
    /// it was then (the design server's write check, `theme::rows`).
    font_files: Vec<theme::rows::FontFile>,
    /// Inline `fn` expansion depth and work budget (the type pass refuses a
    /// cycle).
    pub fn_budget: expr::FnBudget,
    /// Tags' fixed row values already built (`Lowerer::fixed`).
    fixed: BTreeMap<(bool, &'static str), Code>,
    /// Refusals so far: an element or attribute that fails is recorded and
    /// its siblings are lowered anyway.
    errors: Vec<LowerError>,
    /// The locale slot, once a `t` call made it (LLP 1060 D4).
    locale: Option<exact_plan::SlotsId>,
    /// A command-only catalog gets its slot after lowering the action bodies.
    sets_locale: bool,
    /// The format locale's slot, once the first localized formatter's call
    /// decided it: `Some(None)` when no table formats otherwise than `en`
    /// (LLP 1054.000.003 D6).
    format: Option<Option<exact_plan::SlotsId>>,
    format_fields: formats::UsedFields,
    /// Only keys read by runtime `t` calls enter the locale tables.
    texts_used: std::collections::BTreeSet<String>,
    /// The surface the plan is for: a terminal entry's block link is not tinted.
    profile: Profile,
    /// Each native button named as a part with the `control` group (LLP
    /// 1139 D6), by its node's span: one lowering draws as a bare box is
    /// refused where it is lowered, in its instance's context.
    pub(crate) control_parts: Vec<anatomy::ControlPart>,
    /// Each library `button` with a control's role, refused where it is drawn
    /// as a bare box (LLP 1139 D6).
    pub(crate) library_buttons: Vec<LowerError>,
    /// Each node named as a part, by its span, with the part's name: the
    /// source map's (LLP 1139 D5).
    pub(crate) part_names: Vec<(Span, String)>,
    /// Each element of an exported library component's own view, by its
    /// span, with the component's identity: the source map's (LLP 1139 D5).
    pub(crate) library_nodes: Vec<(Span, String)>,
    /// How many `svg` elements enclose the node being lowered: `text`
    /// inside one is SVG text, outside a box (LLP 1055.000 D11).
    pub(crate) svg_depth: u32,
    /// The node's parent is a `div` (`view`, `column`, `row`) in a `dl`: one of its groups.
    pub(crate) in_dl_group: bool,
    pub(crate) in_radio_row: bool,
    /// A `header` encloses the node being lowered.
    pub(crate) in_header: bool,
    /// A row that iOS shows as its bottom toolbar does.
    pub(crate) in_bottom_toolbar: bool,
    /// The parent is a bottom toolbar row on iOS.
    bottom_toolbar_parent: bool,
    /// The parent is a window toolbar on macOS.
    in_window_toolbar: bool,
    /// The element whose attributes are lowered has element children, which
    /// inherit its text rows (stage 6 C: no type token that varies there).
    pub(crate) element_children: bool,
    /// How many element levels below the node being lowered a list's rows
    /// are: 1 says it is one (LLP 1121 D8, `ElementStep::rows`).
    pub(crate) row_depth: u8,
    list_actions: list_actions::ListActions,
    /// The state that each bound list selects into, and the slot of its range anchor.
    list_anchors: Vec<(usize, exact_plan::SlotsId)>,
    /// Whether the enclosing element contains its exclusions (LLP 1043.000).
    parent_positioned: bool,
    /// The element whose children are being lowered, through any region arms between (an arm's root has no plan
    /// parent): the node a site is placed under, as a page's tree has it (`NodeSite::parent`, stage 15 D3).
    site_parent: Option<u32>,
    /// Enclosing compiled-once `slot` host instances (`Sites::instances` indices, outermost first)
    /// while lowering a `component_use_frames.slot_arm` fill.
    site_slot_hosts: Vec<u32>,
    parents: scroll_bounds::Parents,
    shortcut_direction: Option<std::rc::Rc<(Expr, Scope)>>,
    parent_horizontal_flex: Option<bool>,
    /// Where a native button may not be, from the nearest ancestor that says.
    pub(crate) button_context: Option<&'static str>,
    /// The other titles of the native button around the caption being lowered.
    pub(crate) sizing_titles: Option<(Attr, bool)>,
    /// Whether a text that is lowered now is the label of the button around it, in an app whose
    /// controls Exact draws.
    pub(crate) labels: bool,
    /// Which menu container, if any, supplies the element being lowered as a row.
    pub(crate) menu_parent: Option<menu_rows::Parent>,
    /// Where the element being lowered sits relative to a navigation root.
    nav_place: routes::NavPlace,
    /// Declarative `routes` metadata for implicit navigation IR synthesis (LLP 1212 D2/D3).
    declared_routes: Option<routes::DeclaredRoutesMeta>,
    /// The elements around this one whose states restyle a named child.
    naming: Vec<child_looks::Naming>,
    /// The slot contents being lowered, each with the node and the arm that its component is in.
    fills: Vec<(ArmsId, (Option<NodesId>, Option<ArmsId>))>,
    /// Active stack loop entry variable when lowering direct children of `for e in stack(nav)`.
    route_entry_var: Option<String>,
    /// Active route arm name when lowering `if e.name == "<route>"` inside a route stack loop.
    route_arm_name: Option<String>,
    /// Set when each view of a route gets room to grow.
    pub(crate) spacing: Option<spacing::Spacing>,
    anchors: values::Anchors,
    hint_ids: menu_rows::HintIds,
    host_transforms: std::collections::BTreeSet<(Span, u32)>,
    pub(crate) inherited_styles: Vec<Vec<Attr>>,
    pub(crate) components: components::Compiled<'a>,
    pub(crate) cx: cx::LowerCx,
}

/// What an element's children see of the elements around them.
struct Inside {
    svg_depth: u32,
    positioned: bool,
    button_context: Option<&'static str>,
    sizing_titles: Option<(Attr, bool)>,
    labels: bool,
    menu_parent: Option<menu_rows::Parent>,
    parents: scroll_bounds::Parents,
    nav_place: routes::NavPlace,
    shortcut_direction: Option<std::rc::Rc<(Expr, Scope)>>,
    horizontal_flex: Option<bool>,
    row_depth: u8,
    site_parent: Option<u32>,
    in_dl_group: bool,
    in_radio_row: bool,
    in_header: bool,
    in_bottom_toolbar: bool,
    bottom_toolbar_parent: bool,
    in_window_toolbar: bool,
    route_entry_var: Option<String>,
}

impl From<LowerError> for Vec<LowerError> {
    fn from(e: LowerError) -> Self {
        vec![e]
    }
}

/// Whether the plan is for a scene, which has no document to look an ID up in.
fn native_scene(profile: Profile, capture: CaptureSites) -> bool {
    profile != Profile::Terminal && !matches!(capture, CaptureSites::Publication { .. })
}

#[rustfmt::skip] // Keep cfg-only hooks from moving linked panic locations.
#[allow(clippy::too_many_arguments)]
fn lower_with_sites(
    file: &File,
    types: &contract_types::Types,
    full_ex: &contract_syntax::Expanded,
    carried_rows: &[Attr],
    (asset_root, targets): (Option<&Path>, Vec<icons::Target>),
    capture: CaptureSites,
    profile: Profile,
    text_styles: Option<&mut warnings::TextStyles>,
    origin: Option<&mut origin::Origin<'_>>,
    selective: Option<&components::Prepared>,
    cx: &mut cx::LowerCx,
    #[cfg(test)] svg_meter: Option<&mut sharing::SvgFold>,
    #[cfg(test)] sharing_meter: Option<&mut sharing::SharingMeter>,
) -> Result<(Plan, Option<Sites>), Vec<LowerError>> {
    let ex = selective.map_or(full_ex, |p| &p.expanded);
    if !ex.task_frames.is_empty() {
        return Err(task_frames::refused(file, &ex.task_frames));
    }
    let root = &ex.root;
    let types = selective.and_then(|p| p.types.as_ref()).unwrap_or(types);
    let is_fn = |name: &str| file.fns.iter().any(|f| f.name == name);
    let shared: Vec<Expr> = file
        .fns
        .iter()
        .map(|f| contract_syntax::share_calls(&f.body, &is_fn))
        .collect();
    cx.native_scene = native_scene(profile, capture);
    let instances = if text_styles.is_some() && ex.instances != full_ex.instances {
        components_frames::checked_instances(full_ex, ex, false)
    } else {
        Vec::new()
    };
    let mut l = Lowerer {
        file,
        authored_choices: (capture == CaptureSites::Selection).then(|| selection::Authored::new(file)),
        b: PlanBuilder::new(exact_kernel_style::SCHEMA_DIGEST, compiler_identity()),
        window_margin_themes: std::cell::OnceCell::new(),
        margin_values: &file.names.margin_values,
        field_defaults: file.names.vnext().map(|vn| &vn.field_defaults),
        theme: Vec::new(),
        inherited_dials: Vec::new(),
        sites: capture.is_mapped().then(|| Box::new(Sites::declared(file, ex, full_ex.page_task, capture))),
        text_styles: text_styles.map(|styles| (styles, instances.as_slice())),
        origin: origin.map(|origin| &mut origin.state),
        types,
        held: Default::default(),
        saves_events: Default::default(),
        sharing: sharing::Sharing::new(ex),
        root,
        reveal_view: &full_ex.root.view,
        visible_readers: Vec::new(),
        canvas_targets: file
            .components
            .iter()
            .flat_map(|c| stmts::canvas_targets(&c.view))
            .collect(),
        ty_ids: BTreeMap::new(),
        slots: Vec::new(),
        derives: Vec::new(),
        static_data_derives: BTreeMap::new(),
        in_early_root_slot_init: false,
        resources: Vec::new(),
        mutations: Vec::new(),
        mutation_slots: Vec::new(),
        slot_names: root_names::slots(root),
        action_names: root_names::first(root.actions.iter().map(|a| a.name.as_str())),
        mutation_names: root_names::first(root.mutations.iter().map(|m| m.name.as_str())),
        source_params: BTreeMap::new(),
        source_secrets: BTreeMap::new(),
        readonly_sources: Default::default(),
        actions: Vec::new(),
        styles: BTreeMap::new(),
        omitted_styles: BTreeMap::new(),
        decorations: BTreeMap::new(),
        decoration_scopes: file.decoration_scopes.clone(),
        atoms: BTreeMap::new(),
        atom_scopes: file.atom_scopes.clone(),
        keyframes: BTreeMap::new(),
        transform_motion: Default::default(),
        fns: file
            .fns
            .iter()
            .zip(&shared)
            .map(|(f, body)| (f.name.as_str(), (f, body)))
            .collect(),
        fn_budget: expr::FnBudget::new(
            file,
            root,
            selective,
            &types.shapes,
            !matches!(cx.shortcut_platform, None | Some("web")),
        ),
        svg_depth: 0,
        in_dl_group: false,
        in_radio_row: false,
        in_header: false,
        in_bottom_toolbar: false,
        bottom_toolbar_parent: false,
        in_window_toolbar: false,
        element_children: false,
        row_depth: 0,
        list_actions: Default::default(),
        list_anchors: Vec::new(),
        parent_positioned: true,
        site_parent: None,
        site_slot_hosts: Vec::new(),
        parents: scroll_bounds::Parents::ROOT,
        parent_horizontal_flex: Some(false),
        button_context: None,
        labels: false,
        shortcut_direction: None,
        sizing_titles: None,
        menu_parent: None,
        nav_place: Default::default(),
        declared_routes: routes::DeclaredRoutesMeta::from_file(file),
        naming: Vec::new(),
        fills: Vec::new(),
        route_entry_var: None,
        route_arm_name: None,
        spacing: None,
        anchors: Default::default(),
        hint_ids: Default::default(),
        host_transforms: Default::default(),
        inherited_styles: Vec::new(),
        arm_scopes: BTreeMap::new(),
        declaration_arms: grouped::declaration_arms(ex),
        carried_rows,
        font_stacks: BTreeMap::new(),
        declared_fonts: BTreeMap::new(),
        font_files: Vec::new(),
        fixed: BTreeMap::new(),
        errors: Vec::new(),
        locale: None,
        sets_locale: false,
        format: None,
        format_fields: Default::default(),
        texts_used: Default::default(),
        profile,
        control_parts: Vec::new(),
        library_buttons: Vec::new(),
        part_names: Vec::new(),
        library_nodes: Vec::new(),
        components: components::Compiled::default(),
        cx: std::mem::take(cx),
    };
    // A refusal that stops lowering is said after those collected before it
    // (a refused token, then a statement no plan can hold), never in their
    // place.
    #[cfg(test)] if let Some(meter) = &svg_meter { l.sharing.svg_fold.clone_seed = meter.clone_seed; }
    #[cfg(test)] if let Some(meter) = &sharing_meter {
        l.sharing.meter.global_bucket_seed = meter.global_bucket_seed;
        l.sharing.meter.wrong_sibling_seed = meter.wrong_sibling_seed;
    }
    let lowered = lower_body(
        &mut l,
        (file, types, full_ex),
        ex,
        selective,
        (asset_root, targets),
    );
    #[cfg(test)] if let Some(meter) = svg_meter { *meter = std::mem::take(&mut l.sharing.svg_fold); }
    #[cfg(test)] if let Some(meter) = sharing_meter { *meter = std::mem::take(&mut l.sharing.meter); }
    *cx = std::mem::take(&mut l.cx);
    match lowered {
        Ok(()) => {
            if let Some(sites) = &mut l.sites {
                sites.expansions = std::mem::take(&mut l.b.expansions);
            }
            l.anchors.check()?;
            // A canvas, a module's element or the site's own style sheet can ask for a
            // declared family by name, which no style of the view shows.
            for font in &file.fonts {
                l.single_family(&font.name);
            }
            let mut plan = std::mem::take(&mut l.b).finish().map_err(|e| LowerError {
                id: "lower-invalid-plan",
                message: format!("{e:?}"),
                span: root.span,
            })?;
            module_sources::mark_compiled_effects(&mut plan, &types.components[0].sources);
            // LLP 1101.003 D9: the plan says which medium it was written for.
            plan.surface = match profile {
                Profile::Terminal => "terminal",
                Profile::Web => "gui",
            }
            .into();
            l.selection_program(&plan, file)?;
            if let Some(sites) = &l.sites { sites.check_regions(plan.regions.len(), root.span)?; }
            Ok((plan, l.sites.map(|sites| *sites)))
        }
        Err(fatal) => Err(error::merge_refusals(
            std::mem::take(&mut l.errors),
            fatal,
        )),
    }
}

/// [`lower_with_sites`]'s declarations, bodies and view into `l`, for its
/// plan: a refusal of its own as `Err`, those collected left in `l.errors`
/// (an empty `Err` when only those stop it).
fn lower_body<'a>(
    l: &mut Lowerer<'a>,
    (file, types, full_ex): (
        &'a File,
        &'a contract_types::Types,
        &'a contract_syntax::Expanded,
    ),
    ex: &'a contract_syntax::Expanded,
    compiled: Option<&'a components::Prepared>,
    (asset_root, targets): (Option<&Path>, Vec<icons::Target>),
) -> Result<(), Vec<LowerError>> {
    let root = &ex.root;
    let root_types = &types.components[0];
    l.declare_fonts(file, asset_root)?;
    l.declare_sounds(file, asset_root)?;
    // Bound before any style is parsed, the profiles first: an entry may be
    // a profile's colour.
    let _profiles = l.declare_color_profiles(file);
    let _theme = l.declare_theme(
        file,
        &full_ex.root,
        names_tokens_outside_views(file, root_types),
        asset_root,
        targets,
    );
    // The design server's build: what it reads is known (`StopMode::RetentionOnly`).
    if l.cx.stops_at_retention() {
        return Err(Vec::new());
    }
    if l.cx.stops_at_refusal() && !l.errors.is_empty() {
        return Err(Vec::new());
    }
    l.declare_decorations(file)?;
    l.declare_atoms(file)?;
    // Styles: rows only, literal only (the parser holds the second), by name.
    l.declare_styles(file);
    // Each component's parts and the rows its classes bring them (LLP 1139 D2).
    l.check_anatomy(file);
    let refused = l.declare_keyframes(file);
    l.errors.extend(refused);
    l.declare_shapes(file)?;
    l.declare_origin()?;
    // Ids for every declaration before any body, so bodies may reference any
    // of them; each starts with the one placeholder body its own replaces.
    let placeholder = l.b.constant(&Value::Unit);
    for (i, s) in root.states.iter().enumerate() {
        let ty = l.ty_id(&root_types.slots[i])?;
        let id = l.b.slot(&s.name, ty, placeholder);
        l.b.set_slot_persist(id, root.persists(&s.name));
        if root.persist.iter().any(|p| p.restore && p.name == s.name) {
            l.b.restore_slot(id);
        }
        l.slots.push(id);
    }
    l.declare_routes(file);
    if l.cx.shortcut_platform == Some("macos") {
        if let Some(split) = file.routes.iter().flat_map(|r| &r.rows).find(|r| r.split) {
            l.declare_pane_slots(split.span)?;
        }
    }
    for (i, d) in root.derives.iter().enumerate() {
        let ty = l.ty_id(&root_types.derives[i])?;
        let id = l.b.derive(&d.name, ty, placeholder);
        theme::dials::declare(&mut l.b, root, d, id);
        l.derives.push(id);
    }
    for (i, r) in root.resources.iter().enumerate() {
        let ty = l.ty_id(&root_types.resources[i])?;
        let id = l.b.resource(&r.name, &r.source, &[], ty, None);
        if r.transient {
            l.b.set_resource_transient(id);
        }
        l.resources.push(id);
    }
    let interest = menu_rows::interest(full_ex, &mut l.hint_ids, &mut l.cx)?;
    let references = access_actions::check(&full_ex.root.view, &mut l.hint_ids)?;
    if let Some(sites) = &mut l.sites {
        sites.interest = interest;
        sites.access_actions = references.actions;
        sites.access_details = references.details;
        sites.slider_marks = references.marks;
        sites.field_suggestions = references.suggestions;
        sites.date_suggestions = references.dates;
        sites.picker_suggestions = references.picker;
    }
    l.declare_module_sources(file, root_types, &full_ex.root.view)?;
    // A mutation is a slot of `option<T>`, `none` at boot, plus its row.
    for (i, m) in root.mutations.iter().enumerate() {
        let t = l.ty_id(&root_types.mutations[i])?;
        let ot = l.b.option(t);
        let init = l.b.constant(&Value::Option(None));
        let slot = l.b.slot(&m.name, ot, init);
        let id = l.b.mutation(&m.name, slot, t);
        if ex.instance_mutations.contains(&m.name) {
            if let (Owner::Arm { tag, .. }, _) = ex.requests[&m.name] {
                l.sharing.mutation_arms.insert(tag);
            }
            // A keyed owner holds the keys of its outstanding sends, any other a flag.
            let (pending, idle) = match root_types.send_keys.get(&i) {
                Some(key) => (
                    Ty::List(Box::new(key.clone())),
                    Value::List(Vec::new().into()),
                ),
                None => (Ty::Bool, Value::Bool(false)),
            };
            let pending = l.ty_id(&pending)?;
            let failure = l.ty_id(&Ty::Option(Box::new(Ty::Record("Failure".into()))))?;
            let idle = l.b.constant(&idle);
            l.b.slot(&format!("@pending:{}", m.name), pending, idle);
            l.b.slot(&format!("@failed:{}", m.name), failure, init);
        }
        l.mutation_slots.push(slot);
        l.mutations.push(id);
        // @ref LLP 1054.000.000 D1 — the type check named only resources.
        let refreshes: Vec<_> = m
            .refreshes
            .iter()
            .map(|(name, _)| {
                l.resources[root.resources.iter().position(|r| &r.name == name).unwrap()]
            })
            .collect();
        if !refreshes.is_empty() {
            l.b.mutation_refreshes(id, &refreshes);
        }
    }
    let mut scope = types.component_scope(root, root_types);
    if let Some(routes) = &file.routes {
        scope.push(components::router_names(&routes.slot, Ref::Slot(0), false));
    }
    for (i, a) in root.actions.iter().enumerate() {
        // Tool callers use the plan's names. Only the body needs the
        // inliner's suffix to distinguish bindings (LLP 1089).
        let tool = root.tools.iter().any(|t| t.action.0 == a.name);
        let mut params_ref = Vec::with_capacity(a.params.len());
        for (pi, p) in a.params.iter().enumerate() {
            let mut name = p.name.as_str();
            if tool && !name.starts_with('@') {
                if let Some((declared, _)) = name.split_once("@c") {
                    name = declared;
                }
            }
            params_ref.push((name, l.ty_id(&root_types.actions[i][pi])?));
        }
        // @ref LLP 1035.005.000 D1 — the VM's allowlist is exactly what the
        // body assigns or sends through every branch, in slot order.
        let mut writes: Vec<_> = a.effects().iter().map(|e| l.slot_named(e.target)).collect();
        let invocation = if Ty::list_action(&root_types.actions[i]) {
            params_ref.push(("@list", l.ty_id(&Ty::Number)?));
            Some(l.declare_list_action(i, &mut writes)?)
        } else {
            None
        };
        l.local_write(a, ex.action_instances[i], &mut writes);
        l.pane_writes(&a.body, &mut writes)?;
        l.visit_asks(&a.body, root, &scope, &mut writes)?;
        writes.sort_unstable_by_key(|slot| slot.0);
        writes.dedup();
        let id = l.b.action(&a.name, &params_ref, &writes, placeholder);
        if let Some(invocation) = invocation {
            l.list_actions.actions.insert(id, invocation);
        }
        l.actions.push(id);
    }
    // Bodies.
    l.sharing.root_scope = scope.clone();
    for (i, s) in root.states.iter().enumerate() {
        if ex.owners[i] == Owner::Root && !(i == 0 && file.routes.is_some()) {
            l.in_early_root_slot_init = true;
            let code = l.expr_code(&s.expr, &scope, 0);
            l.in_early_root_slot_init = false;
            l.b.set_slot_init(l.slots[i], code?);
        }
    }
    for (i, d) in root.derives.iter().enumerate() {
        let code = l.sharing_general(|l| l.expr_code(&d.expr, &scope, 0))?;
        l.b.set_derive_body(l.derives[i], code);
    }
    let has_account_partition = file.collections().iter().any(|c| c.partition.is_some());
    l.kept_mutations(root, &scope)?;
    l.resource_args(root, &scope, &ex.owned, has_account_partition)?;
    // @ref LLP 1048.003 D6 — a declared placeholder is a row of its own,
    // after every authored row; its arguments read no state.
    for (i, r) in root.resources.iter().enumerate() {
        let Some(p) = &r.placeholder else { continue };
        // @ref LLP 1054.000.002 D3 — `empty(…)` rides the resource's row.
        if p.source == contract_types::placeholder::EMPTY {
            let value = contract_types::placeholder::for_resource(
                r,
                &root_types.resources[i],
                p,
                &l.types.shapes,
            )
            .map_err(|errors| LowerError {
                id: errors[0].id,
                message: errors[0].message.clone(),
                span: errors[0].span,
            })?;
            l.b.set_resource_placeholder_value(l.resources[i], &value);
            continue;
        }
        let ty = l.ty_id(&root_types.resources[i])?;
        let mut args = Vec::new();
        for a in &p.args {
            args.push(l.expr_code(a, &Scope::default(), 0)?);
        }
        let row =
            l.b.resource(&format!("{}#else", r.name), &p.source, &[], ty, None);
        let range = l.b.args(&args);
        l.b.set_resource_args(row, range);
        l.b.set_resource_placeholder(l.resources[i], row);
    }
    l.compile_route_guards(file, &scope)?;
    let body = |l: &mut Lowerer<'_>, i: usize, mut inner: Scope| -> Result<(), LowerError> {
        let a = &root.actions[i];
        let mut params = Vec::with_capacity(a.params.len());
        for (pi, p) in a.params.iter().enumerate() {
            let at: u16 = operand(pi, p.span, |most| {
                format!("parameter `{}` is number {pi} of action `{}`, past {most}, the last an instruction reads: pass a record instead", p.name, a.name)
            })?;
            let ty = root_types.actions[i][pi].clone();
            params.push((p.name.clone(), Ref::Param(u32::from(at)), ty));
        }
        inner.push(params);
        if let Some((assignment, value, path)) = file
            .routes
            .as_ref()
            .and_then(|r| contract_syntax::inline::routes::result_call(&a.body, &r.slot))
        {
            let (receiver, args) = if path.is_some() {
                let receiver = routes::receiver(ex, i, value)
                    .map(|idx| l.actions[idx])
                    .filter(|&id| l.b.plan().action(id).params.len == 1)
                    .ok_or_else(|| LowerError {
                        id: "route-result",
                        message: "Use a receiving action on the routed editor that reads only local state and its result parameter.".into(),
                        span: value.span(),
                    })?;
                (Some(receiver), l.b.args(&[]))
            } else {
                let code = l.expr_code(value, &inner, 0)?;
                (None, l.b.args(&[code]))
            };
            l.b.route_result(l.actions[i], receiver, args);
            return l.action_body(l.actions[i], &[assignment], &inner);
        }
        l.action_body(l.actions[i], &a.body, &inner)
    };
    // A continuation can read the row item or visit that supplies its props.
    // Its lexical scope becomes available when the view has been lowered.
    let mut callbacks = BTreeMap::new();
    for (i, slot) in root.states.iter().enumerate() {
        if let Some(key) = slot.name.strip_prefix("@report:") {
            if let owner @ Owner::Arm { .. } = ex.owners[i] {
                let action = format!("@read:{key}");
                callbacks.insert(
                    l.action_names[action.as_str()],
                    ((owner, ex.state_instances[i]), false),
                );
            }
        }
    }
    for m in &root.mutations {
        if ex.instance_mutations.contains(&m.name) {
            for (name, _) in m.continuations() {
                callbacks.insert(l.action_names[name.as_str()], (ex.requests[&m.name], false));
            }
        }
    }
    for (owner, instance, range) in &ex.visit_tasks {
        for task in &ex.framed_tasks[range.clone()] {
            if task.timer.1.starts_with("@task:") {
                callbacks.insert(
                    l.action_names[task.timer.1.as_str()],
                    ((*owner, *instance), true),
                );
            }
        }
    }
    for i in 0..root.actions.len() {
        if !callbacks.contains_key(&i) {
            body(l, i, scope.clone())?;
        }
    }
    for (i, m) in root.mutations.iter().enumerate() {
        let mode = match m.mode {
            contract_syntax::MutationMode::Newest => exact_plan::MutationMode::Newest,
            contract_syntax::MutationMode::Queue => exact_plan::MutationMode::Queue,
            contract_syntax::MutationMode::Parallel => exact_plan::MutationMode::Parallel,
        };
        l.b.set_mutation_mode(l.mutations[i], mode);
        if let Some(key) = root_types.send_keys.get(&i) {
            let ty = l.ty_id(key)?;
            l.b.send_key(l.mutations[i], ty);
        }
        if let Some((name, _)) = &m.failed {
            let action = l.actions[l.action_names[name.as_str()]];
            l.b.set_mutation_failure(l.mutations[i], action);
        }
        if let Some((name, _)) = &m.then {
            let action = l.actions[l.action_names[name.as_str()]];
            l.b.set_mutation_then(l.mutations[i], action);
        }
    }
    // Each module event the root hears, and the action it runs (LLP 1133.004 D6).
    for m in &file.modules {
        let Some(name) = &m.handler else { continue };
        let Some(&i) = l.action_names.get(name.as_str()) else {
            continue;
        };
        l.b.module_event(
            (&m.extension, &m.package),
            &m.declared,
            l.actions[i],
            &m.raised,
            m.hold,
            m.budget,
        );
    }
    l.tools(file)?;
    l.timers(&scope)?;
    l.sequences(&root.sequences, &scope)?;
    // The view, inlined (by `expand`, above).
    let view = &root.view;
    if view.is_empty() {
        return Err(err_one(
            "lower-one-root",
            "the view is empty: the root view is exactly one node",
            root.span,
        ));
    }
    // Peel transparent lexical wrappers (`Node::Let`, `Node::WithStyle`) that emit no DOM/Plan
    // wrapper node when verifying the single-element root invariant (`LLP 1223.001` D2/D5).
    let mut root_view = view;
    while root_view.len() == 1 {
        match &root_view[0] {
            Node::Let { body, .. } | Node::WithStyle { body, .. } => root_view = body,
            _ => break,
        }
    }
    if root_view.len() != 1 {
        // LLP 1116.018: a message that names no edit lets a repair regroup
        // the screen and drop what does not fit; this one keeps every node.
        let names: Vec<String> = root_view
            .iter()
            .map(|n| match n {
                Node::Element { tag, .. } => format!("`{tag}`"),
                Node::Use { name, .. } => format!("`{name}`"),
                _ => "a region".into(),
            })
            .collect();
        return Err(err_one(
            "lower-one-root",
            format!(
                "wrap the view's {} top-level nodes ({}) in one `column` to stack them, or one `row` to put them side by side, each node unchanged under it: the root view is exactly one node",
                root_view.len(),
                names.join(", ")
            ),
            root_view.get(1).map_or(root.span, Node::span),
        ));
    }
    if root_view[0].is_keyed_use() {
        return Err(err_one(
            "lower-root-region",
            "A call with `key=` needs a stable parent. Put the call inside a `column` or `main`.",
            root_view[0].span(),
        ));
    }
    if !matches!(root_view[0], Node::Element { .. }) {
        return Err(err_one(
            "lower-root-region",
            "the root of a view is a node; an `if`, `for`, or `match` cannot be the root (a keyed root could not reorder) — put it inside a `column` or a `main`",
            root_view[0].span(),
        ));
    }
    if l.cx.stops_before_view() {
        return Err(Vec::new());
    }
    l.host_transforms = tags::host_transform_recipients(l, view);
    if let Some(prep) = compiled {
        let kept = l.expandable(prep, full_ex);
        let (apart, in_box) = l.drawn_apart(prep, full_ex, &kept);
        let boxed = !in_box.is_empty();
        l.cx.apart = apart;
        l.cx.in_box.extend(in_box);
        let labelled = l.labelled_apart(&prep.called, &kept, full_ex);
        l.cx.apart.extend(labelled);
        if boxed || !l.cx.apart.is_empty() {
            return Err(Vec::new());
        }
        l.declare_component_defs(
            &prep.called,
            &prep.defs,
            &prep.site_contexts,
            &ex.body_instances,
            &ex.owners,
            &prep.keyed,
        )?;
    }
    if let Some(routes) = file.routes.as_ref().filter(|_| l.cx.spaced_views) {
        l.spacing = Some(spacing::Spacing::new(&routes.slot, root));
    }
    let view = l.scene_view(view);
    l.list_menus(&view, &scope)?;
    l.nodes(&view, None, None, &scope, 0, None);
    if !l.errors.is_empty() || file.excess().is_some() {
        // Row slots name regions a refused element may not have lowered.
        return Err(Vec::new());
    }
    // Child state (LLP 1017 P4c): each lifted state is initialized where its
    // instance is created — in its owning arm's scope, now that the arms
    // exist, or, for a use outside every region, at the boot render (or with
    // the root's, `early`).
    for (i, owner) in ex.owners.iter().enumerate() {
        l.sharing.instance = ex.state_instances[i];
        let state = &root.states[i];
        match *owner {
            Owner::Root => {}
            Owner::Instance => {
                let init = l.expr_code(&state.expr, &scope, 0)?;
                l.b.set_slot_init(l.slots[i], init);
                // A state a component-owned resource reads starts with the
                // root's, before the boot settlement that asks it.
                if !ex.early.contains(&i) {
                    l.b.set_slot_late(l.slots[i]);
                }
            }
            Owner::Arm { tag, arm } => {
                let (id, arm_scope) =
                    l.arm_scopes
                        .get(&(tag, arm))
                        .cloned()
                        .ok_or_else(|| LowerError {
                            id: "lower-row-slot",
                            message: format!(
                                "child state `{}` names a region that was not lowered",
                                state.name
                            ),
                            span: state.span,
                        })?;
                l.sharing.arm = Some(id);
                let init = l.expr_code(&state.expr, &arm_scope, 0)?;
                l.sharing.arm = None;
                l.b.set_slot_init(l.slots[i], init);
                l.b.set_slot_owner(l.slots[i], id);
                for &(_, anchor) in l.list_anchors.iter().filter(|(state, _)| *state == i) {
                    l.b.set_slot_owner(anchor, id);
                }
            }
        }
    }
    l.own_menu_captures()?;
    l.unsettle_late_properties();
    for (i, m) in root.mutations.iter().enumerate() {
        if let Some(&(Owner::Arm { tag, arm }, _)) = ex.requests.get(&m.name) {
            let (id, _) = l.arm_scopes.get(&(tag, arm)).ok_or_else(|| LowerError {
                id: "lower-row-slot",
                message: format!("mutation `{}` has no enclosing arm", m.name),
                span: m.span,
            })?;
            l.b.set_slot_owner(l.mutation_slots[i], *id);
            if let Some(slots) = l.b.plan().mutation_status(i) {
                for slot in slots {
                    l.b.set_slot_owner(slot, *id);
                }
            }
        }
    }
    for (i, ((owner, instance), timer)) in callbacks {
        let Owner::Arm { tag, arm } = owner else {
            unreachable!()
        };
        let (id, mut scope) = l.arm_scopes[&(tag, arm)].clone();
        if timer {
            scope.push_none();
        }
        l.sharing.arm = Some(id);
        l.sharing.instance = instance;
        body(l, i, scope)?;
        l.sharing.arm = None;
    }
    for &(resource, slot, initial_only) in &ex.visit_inputs {
        l.b.visit_input(l.resources[resource], l.slots[slot], initial_only);
    }
    l.lower_component_bodies()?;
    l.visit_timers(ex)?;
    if l.language_documents()? {
        l.locale_slot()?;
    }
    l.bake_texts()?;
    l.finish_transform_motion();
    // A refusal said after the elements' (none yet): never a plan beside it.
    if !l.errors.is_empty() {
        return Err(Vec::new());
    }
    // @ref LLP 1121 D10 — the icons a computed source may name.
    for icon in icons::kept(&l.cx) {
        l.b.icon(&icon.name, &icon.sf, &icon.view_box, &icon.path, &icon.svg);
    }
    Ok(())
}

impl<'a> Lowerer<'a> {
    /// The plan type id for a checked type.
    pub(crate) fn ty_id(&mut self, t: &Ty) -> Result<TypesId, LowerError> {
        Ok(match t {
            Ty::Number => self.b.primitive(TypeKind::Number),
            Ty::String => self.b.primitive(TypeKind::String),
            Ty::Enum(values) => self.b.string_enum(values),
            Ty::Id(_, contract_syntax::IdCarrier::Number) => self.b.primitive(TypeKind::Number),
            Ty::Id(_, contract_syntax::IdCarrier::String) => self.b.primitive(TypeKind::String),
            Ty::TaggedEnum(name) => tagged_enums::enum_ty_id(self, name)?,
            Ty::Bool => self.b.primitive(TypeKind::Bool),
            Ty::Unit => self.b.primitive(TypeKind::Unit),
            Ty::Option(inner) => {
                let e = self.ty_id(inner)?;
                self.b.option(e)
            }
            Ty::List(inner) | Ty::BoundedList(inner, _) => {
                let e = self.ty_id(inner)?;
                self.b
                    .list_with_maximum(e, t.list_maximum().and_then(std::num::NonZeroU32::new))
            }
            Ty::Record(name) => {
                if let Some(id) = self.ty_ids.get(name) {
                    return Ok(*id);
                }
                let mut fields = self.types.shapes.map.get(name).cloned().unwrap_or_default();
                if name == "ClipboardEvent" && !expr::reads_paste_html(self.file, self.types) {
                    fields.retain(|(field, _)| field != "html");
                }
                let mut resolved = Vec::new();
                for (field, ty) in &fields {
                    resolved.push((field.as_str(), self.ty_id(ty)?));
                }
                let id = self.b.record(name, &resolved);
                if let Some(defaults) = self.field_defaults.filter(|defaults| !defaults.is_empty())
                {
                    let ids = self.b.plan().type_(id).fields;
                    for (field, (key, _)) in ids.iter().zip(fields) {
                        if let Some(default) = defaults.get(&(name.clone(), key)) {
                            use contract_syntax::FieldLiteral;
                            let (kind, text) = match &default.literal {
                                FieldLiteral::Bool(true) => (TypeKind::Bool, "true"),
                                FieldLiteral::Bool(false) => (TypeKind::Bool, "false"),
                                FieldLiteral::Number(_, text) => (TypeKind::Number, text.as_str()),
                                FieldLiteral::String(text) => (TypeKind::String, text.as_str()),
                                FieldLiteral::None => (TypeKind::Option, ""),
                                FieldLiteral::EmptyList => (TypeKind::List, ""),
                            };
                            self.b.field_default(field, kind, text);
                        }
                    }
                }
                self.mark_skipped_fields(name, id);
                self.ty_ids.insert(name.clone(), id);
                id
            }
            Ty::Action(_) | Ty::Unknown => {
                return err(
                    "lower-unlowerable-type",
                    format!("`{t}` has no plan type"),
                    Span::default(),
                )
            }
        })
    }
    /// A tag's fixed row value as a constant body, built once per compile.
    fn fixed(&mut self, style: bool, value: &'static str) -> Code {
        if let Some(code) = self.fixed.get(&(style, value)) {
            return *code;
        }
        // A fixed style is an enum's name or a number in points.
        let v = match value.parse::<f64>() {
            Ok(n) if style => Value::Number(n),
            _ => Value::str(value),
        };
        let code = self.b.constant(&v);
        self.fixed.insert((style, value), code);
        code
    }

    pub(crate) fn expr_code(
        &mut self,
        e: &Expr,
        scope: &Scope,
        locals: u16,
    ) -> Result<Code, LowerError> {
        self.typed_code(e, scope, locals).map(|(code, _)| code)
    }

    /// A code body and the type of the value it leaves.
    pub(crate) fn typed_code(
        &mut self,
        e: &Expr,
        scope: &Scope,
        locals: u16,
    ) -> Result<(Code, Ty), LowerError> {
        self.typed_value(e, scope, locals, false)
    }

    pub(crate) fn typed_value(
        &mut self,
        e: &Expr,
        scope: &Scope,
        mut locals: u16,
        motion: bool,
    ) -> Result<(Code, Ty), LowerError> {
        let mut asm = Asm::new();
        let ty = expr::compile_value(self, &mut asm, e, scope, &mut locals, motion)?;
        Ok((self.b.code(asm), ty))
    }

    /// Lower a node under (`parent`, `arm`); `parent_tag` is the
    /// nearest enclosing element's tag (a region does not change it).
    #[allow(clippy::too_many_arguments)]
    fn node(
        &mut self,
        n: &Node,
        parent: Option<NodesId>,
        arm: Option<ArmsId>,
        order: u32,
        scope: &Scope,
        locals: u16,
        parent_tag: Option<&str>,
        svg_limit: Option<keyframes::Limit>,
    ) -> Result<(), LowerError> {
        if let Node::Element { tag, attrs, .. } = n {
            let inner = self.property_scope(tag, attrs, scope, arm, locals)?;
            let scope = inner.as_deref().unwrap_or(scope);
            let result = self.lower_element_node(n, parent, arm, order, scope, locals, parent_tag);
            if inner.is_some() {
                self.pop_properties();
            }
            return result;
        }
        self.lower_other_node(n, parent, arm, order, scope, locals, parent_tag, svg_limit)
    }

    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn lower_element_node(
        &mut self,
        n: &Node,
        parent: Option<NodesId>,
        arm: Option<ArmsId>,
        order: u32,
        scope: &Scope,
        locals: u16,
        parent_tag: Option<&str>,
    ) -> Result<(), LowerError> {
        // One nesting level of a page costs this frame, so what is not needed while the
        // children lower stays in functions of its own.
        if self.svg_depth == 0 {
            if let Some(done) = self.lower_hoisted(n, parent, arm, order, scope, locals, parent_tag)
            {
                return done;
            }
        }
        let (step, mut inside) = match self.enter(n, parent, arm, order, scope, locals, parent_tag)
        {
            Ok(entered) => entered,
            Err(e) => return Err(e),
        };
        self.swap_inside(&mut inside);
        let mut next = 0;
        let depth = self.inherited_styles.len();
        if !step.carried.is_empty() {
            self.inherited_styles.push(step.carried);
        }
        for (nodes, scope) in fieldset::parts(&step.children, scope, step.group.as_deref()) {
            self.nodes_ordered(
                nodes,
                Some(step.id),
                arm,
                &mut next,
                scope,
                locals,
                Some(step.tag),
            );
        }
        self.inherited_styles.truncate(depth);
        self.swap_inside(&mut inside);
        self.leave_children(step.id);
        Ok(())
    }

    /// LLP 1254.001 D2: if a top-level `<svg>` has a single non-constant conditional child whose
    /// arms are plain SVG geometry, distribute `<svg>` over the arms so each arm lowers and bakes
    /// as a static vector node.
    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn lower_hoisted(
        &mut self,
        n: &Node,
        parent: Option<NodesId>,
        arm: Option<ArmsId>,
        order: u32,
        scope: &Scope,
        locals: u16,
        parent_tag: Option<&str>,
    ) -> Option<Result<(), LowerError>> {
        let hoisted =
            self.sharing
                .svg_fold
                .hoist_svg(n, &self.fns, &self.sharing.svg_arm_owners)?;
        Some(self.node(
            &hoisted, parent, arm, order, scope, locals, parent_tag, None,
        ))
    }

    /// Prepares an element, and what its children see.
    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn enter<'n>(
        &mut self,
        n: &'n Node,
        parent: Option<NodesId>,
        arm: Option<ArmsId>,
        order: u32,
        scope: &Scope,
        locals: u16,
        parent_tag: Option<&str>,
    ) -> Result<(nodes::ElementStep<'n>, Inside), LowerError> {
        let shortcut_direction = self.shortcut_direction.clone();
        let sizing_titles = self.sizing_titles.clone();
        let mut step = self
            .prepare_element(n, parent, arm, order, scope, locals, parent_tag)
            .map_err(|e| native::name_the_fix(n, e))?;
        if let (Some((_, known)), "button", Node::Element { attrs, .. }) =
            (&mut self.sizing_titles, step.tag, n)
        {
            *known = buttons::known_face(attrs, &step.children);
        }
        let bottom = button_spinner::toolbar(n, "bottom");
        let inside = Inside {
            svg_depth: self.svg_depth + step.enters as u32,
            positioned: step.positioned,
            button_context: step.button_context.or(self.button_context),
            sizing_titles: std::mem::replace(&mut self.sizing_titles, sizing_titles),
            labels: self.cx.drawn_controls
                && step.tag == "button"
                && headings::texts(&step.children) == 1,
            menu_parent: step.menu_parent,
            parents: step.parents,
            nav_place: std::mem::take(&mut step.nav_place),
            shortcut_direction: std::mem::replace(&mut self.shortcut_direction, shortcut_direction),
            horizontal_flex: step.horizontal_flex,
            row_depth: match step.rows {
                0 if self.row_depth == 2 && step.tag != "column" => 0,
                0 => self.row_depth.saturating_sub(1),
                n => n,
            },
            site_parent: Some(step.id.0),
            in_radio_row: step.radio_group && step.horizontal_flex == Some(true),
            in_dl_group: parent_tag == Some("dl") && tables::is_div(step.tag),
            in_header: self.in_header || step.tag == "header",
            in_bottom_toolbar: self.in_bottom_toolbar || bottom,
            bottom_toolbar_parent: bottom
                && step.tag == "row"
                && matches!(n, Node::Element { attrs, .. } if menu_rows::literal(attrs, "role") == Some("toolbar")),
            in_window_toolbar: step.tag == "row" && button_spinner::toolbar(n, "window"),
            route_entry_var: None,
        };
        Ok((step, inside))
    }

    /// Enters an element's children, and leaves them when called again with the same value.
    #[inline(never)]
    fn swap_inside(&mut self, inside: &mut Inside) {
        use std::mem::swap;
        swap(&mut self.svg_depth, &mut inside.svg_depth);
        swap(&mut self.parent_positioned, &mut inside.positioned);
        swap(&mut self.button_context, &mut inside.button_context);
        swap(&mut self.shortcut_direction, &mut inside.shortcut_direction);
        swap(&mut self.sizing_titles, &mut inside.sizing_titles);
        swap(&mut self.labels, &mut inside.labels);
        swap(&mut self.menu_parent, &mut inside.menu_parent);
        swap(&mut self.parents, &mut inside.parents);
        swap(&mut self.nav_place, &mut inside.nav_place);
        swap(
            &mut self.parent_horizontal_flex,
            &mut inside.horizontal_flex,
        );
        swap(&mut self.row_depth, &mut inside.row_depth);
        swap(&mut self.site_parent, &mut inside.site_parent);
        swap(&mut self.in_radio_row, &mut inside.in_radio_row);
        swap(&mut self.in_dl_group, &mut inside.in_dl_group);
        swap(&mut self.in_header, &mut inside.in_header);
        swap(&mut self.in_bottom_toolbar, &mut inside.in_bottom_toolbar);
        swap(
            &mut self.bottom_toolbar_parent,
            &mut inside.bottom_toolbar_parent,
        );
        swap(&mut self.in_window_toolbar, &mut inside.in_window_toolbar);
        swap(&mut self.route_entry_var, &mut inside.route_entry_var);
    }
}
